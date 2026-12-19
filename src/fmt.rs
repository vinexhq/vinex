//! `vinex fmt`: lays a file out canonically without changing what it means
//! (SPEC §14.7).

use crate::ast::{BinOp, Expr, Node};
use crate::doc::{parse_doc, CellContent, DeclLayout, Doc};
use crate::files::{File, Place};
use crate::functions::BUILTINS;
use crate::lexer::{Lexer, Tok};
use std::borrow::Cow;
use std::collections::HashMap;

/// A line `fmt` changes or inserts.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The line in the file as read (0-based); an inserted line has the
    /// number of the line it is inserted before.
    pub line: usize,
    /// `None` for an inserted line.
    pub old: Option<String>,
    pub new: String,
}

/// A file laid out.
#[derive(Debug)]
pub struct Formatted {
    pub text: String,
    /// Whole lines, in file order; an inserted line before the line it
    /// precedes.
    pub changes: Vec<Change>,
    /// For each line of the file as read, its line in `text` (0-based).
    pub map: Vec<usize>,
}

/// Why a file wasn't laid out.
#[derive(Debug)]
pub enum FmtError {
    /// Out of a resource limit (`limits::exceeded` says which).
    Resource,
}

/// The version line rule 1 adds.
const VERSION_LINE: &str = "# vinex 0.1";

/// `file` laid out canonically (SPEC §14.7).
pub fn format(file: &File) -> Result<Formatted, FmtError> {
    let mut lines = Lines {
        new: vec![None; file.lines.len()],
        inserts: Vec::new(),
    };
    for unit in &file.units {
        let doc = parse_doc(&unit.lines);
        // Rule 1: a `.vx` file without its version line gets one, as `calc`
        // adds it.
        if !file.markdown && !doc.pragma && doc.refused.is_none() {
            lines.inserts.push((0, VERSION_LINE.to_string()));
        }
        let mut spelled = spelling(&doc);
        let firsts: HashMap<usize, &DeclLayout> =
            doc.layout.decls.iter().map(|d| (d.first, d)).collect();
        for l in &unit.lines {
            // A step per line laid out (§14.6): the limits reach `fmt`,
            // which evaluates nothing.
            if !crate::limits::step(1) {
                return Err(FmtError::Resource);
            }
            // Only lines `calc` writes into: not a block it can't map back.
            let Some(&Place::At(col)) = file.places.get(l.no) else {
                continue;
            };
            let reps = spelled.remove(&l.no).unwrap_or_default();
            let text = match firsts.get(&l.no) {
                Some(d) => declared(&l.text, d, &reps),
                None => respelled(&l.text, 0, &reps).into_owned(),
            };
            lines.set(file, l.no, col, trimmed(&text));
        }
    }
    Ok(lines.build(file))
}

/// Bytes `.0..1` of a line's unit text written `.2` instead.
type Rep = (usize, usize, &'static str);

/// Rules 3 and 4 in every formula of `doc` (values, functions, column
/// headers, cells and grids): by line, what to write instead. A built-in
/// function's name where it is called, in uppercase; the operator `<>`,
/// `!=`. Found from each expression's tree, never from its text: `not (a)`
/// is the operator `not`, not a call.
fn spelling(doc: &Doc) -> HashMap<usize, Vec<Rep>> {
    let mut out: HashMap<usize, Vec<Rep>> = HashMap::new();
    let mut each = |e: &Expr, src: usize| {
        let source = &doc.sources[src];
        let mut put = |at: usize, len: usize, text: &'static str| {
            let (line, col) = source.loc(at);
            out.entry(line).or_default().push((col, col + len, text));
        };
        for node in e.nodes() {
            match node {
                Node::Call(c, sp) => {
                    let upper = c.name.to_uppercase();
                    let Some(&name) = BUILTINS.iter().find(|&&b| b == upper) else {
                        continue;
                    };
                    let at = sp.get().0;
                    let Some(Ok(tok)) = Lexer::new(&source.text[at..]).next() else {
                        continue;
                    };
                    if source.text[at..at + tok.end] != *name {
                        put(at + tok.start, tok.end - tok.start, name);
                    }
                }
                Node::Bin(BinOp::Ne, a, b, _) => {
                    let (from, to) = (e[*a].span().1, e[*b].span().0);
                    let Some(gap) = source.text.get(from..to) else {
                        continue;
                    };
                    let ne = Lexer::new(gap).flatten().find(|t| t.tok == Tok::Sym("<>"));
                    if let Some(t) = ne {
                        put(from + t.start, 2, "!=");
                    }
                }
                _ => {}
            }
        }
    };
    for v in &doc.values {
        if let Ok(e) = &v.expr {
            each(e, v.src);
        }
    }
    for f in doc.fns.values() {
        if let Ok(e) = &f.body {
            each(e, f.src);
        }
    }
    for t in &doc.tables {
        for c in &t.cols {
            if let Some((Ok(e), src)) = &c.formula {
                each(e, *src);
            }
        }
        for cell in t.rows.iter().flatten() {
            if let CellContent::Formula(Ok(e), src) = &cell.content {
                each(e, *src);
            }
        }
    }
    for g in &doc.grids {
        for (_, cell) in g.cells.values() {
            if let CellContent::Formula(Ok(e), src) = &cell.content {
                each(e, *src);
            }
        }
    }
    for reps in out.values_mut() {
        reps.sort_unstable();
        reps.dedup();
    }
    out
}

/// `t` from byte `from` with `reps` (in order, each at or after `from`)
/// written in.
fn respelled<'a>(t: &'a str, from: usize, reps: &[Rep]) -> Cow<'a, str> {
    if reps.is_empty() {
        return Cow::Borrowed(&t[from..]);
    }
    let mut out = String::with_capacity(t.len() - from);
    let mut at = from;
    for &(a, b, text) in reps {
        // Overlapping or misplaced: a bug the meaning check reports.
        if a < at || b > t.len() || !t.is_char_boundary(a) || !t.is_char_boundary(b) {
            continue;
        }
        out.push_str(&t[at..a]);
        out.push_str(text);
        at = b;
    }
    out.push_str(&t[at..]);
    Cow::Owned(out)
}

/// Rule 5: the first line `t` of declaration `d` as its name, ` = ` and
/// the rest of the line from its first non-space character (`reps` written
/// in), or ` =` when nothing follows.
fn declared(t: &str, d: &DeclLayout, reps: &[Rep]) -> String {
    let after = &t[d.eq..];
    let rest = respelled(t, d.eq + after.len() - after.trim_start().len(), reps);
    match trimmed(&rest) {
        "" => format!("{} =", &t[..d.name]),
        rest => format!("{} = {rest}", &t[..d.name]),
    }
}

/// `s` without its trailing spaces and tabs (rule 2).
fn trimmed(s: &str) -> &str {
    s.trim_end_matches([' ', '\t'])
}

/// What formatting makes of a file's lines: each line's new text (whole,
/// `None` when unchanged), and the lines inserted before a line.
struct Lines {
    new: Vec<Option<String>>,
    inserts: Vec<(usize, String)>,
}

impl Lines {
    /// Line `no`, whose unit text starts at byte `col`, becomes `text` in
    /// the unit: after the block's indentation, or with nothing after it
    /// when it is empty.
    fn set(&mut self, file: &File, no: usize, col: usize, text: &str) {
        let old = &file.lines[no];
        let line = if text.is_empty() {
            trimmed(old).to_string()
        } else {
            format!("{}{text}", &old[..col.min(old.len())])
        };
        if line != *old {
            self.new[no] = Some(line);
        }
    }

    /// The text, its changes and the line map. A new line takes the ending
    /// of the line before it (before the first line, the first line's), or
    /// `\n`; one added after a last line with no ending gives that line the
    /// first line's ending (or `\n`) and ends without one itself, as
    /// `files::apply` writes them.
    fn build(mut self, file: &File) -> Formatted {
        self.inserts.sort_by_key(|&(l, _)| l);
        let n = file.lines.len();
        let first = match file.endings.first() {
            Some(&"\r\n") => "\r\n",
            _ => "\n",
        };
        let mut text = String::new();
        if file.bom {
            text.push('\u{feff}');
        }
        let mut changes = Vec::new();
        let mut map = Vec::with_capacity(n);
        let mut out_line = 0;
        let mut ins = 0;
        for i in 0..=n {
            let here = ins;
            while ins < self.inserts.len() && self.inserts[ins].0 == i {
                ins += 1;
            }
            let before = match i.checked_sub(1) {
                None => first,
                Some(k) => file.endings[k],
            };
            let last = ins.saturating_sub(here + 1);
            for (k, (_, line)) in self.inserts[here..ins].iter().enumerate() {
                text.push_str(line);
                text.push_str(match before {
                    "\n" | "\r\n" => before,
                    _ if k == last => before,
                    _ => first,
                });
                changes.push(Change {
                    line: i,
                    old: None,
                    new: line.clone(),
                });
                out_line += 1;
            }
            if i == n {
                break;
            }
            map.push(out_line);
            out_line += 1;
            let old = &file.lines[i];
            let ending = match file.endings[i] {
                // Lines were added after this last line: it takes an ending.
                "" | "\r" if ins < self.inserts.len() => first,
                e => e,
            };
            match self.new[i].take() {
                Some(line) if line != *old => {
                    text.push_str(&line);
                    changes.push(Change {
                        line: i,
                        old: Some(old.clone()),
                        new: line,
                    });
                }
                _ => text.push_str(old),
            }
            text.push_str(ending);
        }
        Formatted { text, changes, map }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// `text` as a `.vx` file, laid out.
    fn vx(text: &str) -> String {
        let file = crate::files::from_text(Path::new("t.vx"), text, false);
        format(&file).unwrap().text
    }

    #[test]
    fn a_file_without_a_version_line_gets_one() {
        assert_eq!(vx("x = 1\n"), "# vinex 0.1\nx = 1\n");
    }

    #[test]
    fn trailing_spaces_and_tabs_are_removed() {
        let text = "# vinex 0.1 \nx = 1  \t\n# note\t\n \n";
        assert_eq!(vx(text), "# vinex 0.1\nx = 1\n# note\n\n");
    }

    #[test]
    fn built_in_calls_are_written_in_uppercase() {
        let text = "# vinex 0.1\nx = sum([1, 2]) + Abs(-1)  # sum(1)\ny = not (true) == false\nz = \"sum(1)\"\nfn twice(a) = round(a * 2, 0)\nw = twice(1)\n";
        let want = "# vinex 0.1\nx = SUM([1, 2]) + ABS(-1)  # sum(1)\ny = not (true) == false\nz = \"sum(1)\"\nfn twice(a) = ROUND(a * 2, 0)\nw = twice(1)\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn the_operator_not_equal_is_written_bang_equal() {
        let text = "# vinex 0.1\nx = 1 <> 2  # 1 <> 2\ny = \"a <> b\"\ntable t\n\
                    | a      | b = (a)<>1 |\n| ------ | ---------- |\n\
                    | a <> b |            |\n| 2      | = 1<>(a)   |\n";
        let want = text
            .replacen("1 <> 2", "1 != 2", 1)
            .replace(")<>", ")!=")
            .replace("1<>", "1!=");
        assert_eq!(vx(text), want);
    }

    #[test]
    fn a_declarations_first_line_is_its_name_then_equals_and_the_rest() {
        let text = "# vinex 0.1\nx=1\n\nyy   =   2  # => 2\n\nz=\n  1 +\n  2\n\nw=\t# note\n  3\n";
        let want = "# vinex 0.1\nx = 1\n\nyy = 2  # => 2\n\nz =\n  1 +\n  2\n\nw = # note\n  3\n";
        assert_eq!(vx(text), want);
    }

    fn fixture(name: &str) -> String {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
        std::fs::read_to_string(format!("{dir}{name}")).unwrap()
    }

    #[test]
    fn messy_declarations_take_rules_one_to_five() {
        let f = vx(&fixture("messy.vx"));
        let lines: Vec<&str> = f.lines().collect();
        assert_eq!(
            lines[..5],
            [
                "# vinex 0.1",
                "price = 29 USD/month",
                "discount = 10%",
                "net_price = price*(1-discount)  # => 26.10 USD/month",
                "label = IF(net_price != price, \"discounted\", \"full\")  # => \"discounted\"",
            ]
        );
        assert_eq!(lines[10], "big = ROWS(plans where seats > 20)  # => 1");
    }

    /// `text` as a Markdown file, laid out.
    fn md(text: &str) -> String {
        let file = crate::files::from_text(Path::new("t.md"), text, true);
        format(&file).unwrap().text
    }

    #[test]
    fn in_markdown_only_vinex_blocks_are_laid_out() {
        let text = "# Title  \nprose=1  \n\n```vinex\nx=1  \n```\n\n```vinex skip\ny=2  \n```\n\n  ```vinex isolated\n  z=sum([1])  \n   \n  ```\n\n```python\nw=1  \n```\n";
        let want = "# Title  \nprose=1  \n\n```vinex\nx = 1\n```\n\n```vinex skip\ny=2  \n```\n\n  ```vinex isolated\n  z = SUM([1])\n\n  ```\n\n```python\nw=1  \n```\n";
        assert_eq!(md(text), want);
    }

    #[test]
    fn line_endings_and_a_byte_order_mark_are_kept() {
        let text = "\u{feff}x=1 \r\ny=2\nz=3";
        assert_eq!(vx(text), "\u{feff}# vinex 0.1\r\nx = 1\r\ny = 2\nz = 3");
    }

    #[test]
    fn changes_are_whole_lines_and_the_map_follows_inserted_ones() {
        let file = crate::files::from_text(Path::new("t.vx"), "x=1\n# ok\ny=2", false);
        let f = format(&file).unwrap();
        let change = |line, old: Option<&str>, new: &str| Change {
            line,
            old: old.map(str::to_string),
            new: new.to_string(),
        };
        assert_eq!(
            f.changes,
            [
                change(0, None, "# vinex 0.1"),
                change(0, Some("x=1"), "x = 1"),
                change(2, Some("y=2"), "y = 2"),
            ]
        );
        assert_eq!(f.map, [1, 2, 3]);
    }

    #[test]
    fn each_line_is_a_step() {
        let text = "# vinex 0.1\n".repeat(40);
        let file = crate::files::from_text(Path::new("t.vx"), &text, false);
        crate::limits::set(crate::limits::Limits {
            steps: 30,
            ..Default::default()
        });
        let r = format(&file);
        let ran_out = crate::limits::exceeded();
        crate::limits::set(crate::limits::Limits::default());
        assert!(matches!(r, Err(FmtError::Resource)), "{r:?}");
        assert_eq!(ran_out, Some(crate::limits::Exceeded::Steps(30)));
    }
}
