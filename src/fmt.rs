//! `vinex fmt`: lays a file out canonically without changing what it means
//! (SPEC §14.7).

use crate::ast::{BinOp, Expr, Node};
use crate::doc::{
    parse_doc, row_cells, row_pipes, Align, CellContent, DeclLayout, Diag, Doc, Sev, SrcLine,
    TableLayout,
};
use crate::files::{File, Place};
use crate::functions::BUILTINS;
use crate::lexer::{Lexer, Tok};
use crate::text::width;
use crate::value::Value;
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};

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
    /// The text would be larger than the file limit (§14.7, "Size").
    TooLarge,
    /// The text wouldn't mean what the file means: a bug in `fmt`
    /// (§14.7, "Meaning"); what differs.
    Internal(String),
    /// The file has static `parse` or `limit` errors (D7): each one.
    Refused(Vec<Refusal>),
}

/// A static error that keeps `fmt` from laying a file out, with what its
/// text shows: its source line and its 1-based file column.
#[derive(Debug)]
pub struct Refusal {
    pub diag: Diag,
    pub text: String,
    pub col: usize,
}

/// The version line rule 1 adds.
const VERSION_LINE: &str = "# vinex 0.1";

/// Names wider than this aren't padded and don't set their block's width
/// (rule 6, D15).
const NAME_MAX: usize = 40;

/// Annotations after a lead wider than this aren't aligned, and the lead
/// doesn't set its block's column (rules 6 and 8, D15).
const LEAD_MAX: usize = 80;

/// A data cell wider than this doesn't set its column's width; a header
/// wider than [`HEADER_MAX`] sets only its own cell's and the separator's
/// (rule 7, D15).
const CELL_MAX: usize = 40;
const HEADER_MAX: usize = 80;

/// `file` laid out canonically (SPEC §14.7).
pub fn format(file: &File) -> Result<Formatted, FmtError> {
    format_within(file, crate::files::MAX_INPUT)
}

/// [`format`], refusing a text larger than `max` bytes (§14.7, "Size"):
/// its size is summed from the widths before any of it is built.
pub fn format_within(file: &File, max: u64) -> Result<Formatted, FmtError> {
    let mut lines = Lines {
        new: vec![None; file.lines.len()],
        inserts: Vec::new(),
        grow: 0,
    };
    // What each file line is, for the rules that lay out several lines.
    let mut kind = vec![Kind::Other; file.lines.len()];
    let mut units = Vec::with_capacity(file.units.len());
    let mut refused = Vec::new();
    for unit in &file.units {
        match plan(file, &unit.lines, &mut kind, &mut lines) {
            Ok(u) => units.push(u),
            Err(FmtError::Refused(r)) => refused.extend(r),
            Err(e) => return Err(e),
        }
    }
    if !refused.is_empty() {
        return Err(FmtError::Refused(refused));
    }
    let mut size = 3 * i128::from(file.bom);
    for (l, e) in file.lines.iter().zip(&file.endings) {
        size += (l.len() + e.len()) as i128;
    }
    size += lines.grow;
    for (before, text) in &lines.inserts {
        size += insert_cost(file, *before, text.len());
    }
    for u in &units {
        size += u.growth(file)?;
    }
    if size > i128::from(max) {
        return Err(FmtError::TooLarge);
    }
    let mut before = Vec::with_capacity(units.len());
    for u in units {
        before.push(u.render(file, &mut lines)?);
    }
    let formatted = lines.build(file);
    same_meaning(file, &formatted, before)?;
    Ok(formatted)
}

/// The meaning check (§14.7): `f`'s text read back means what `file`
/// means, unit by unit (`before`, each unit's meaning as read).
fn same_meaning(file: &File, f: &Formatted, before: Vec<Meaning>) -> Result<(), FmtError> {
    let out = crate::files::from_text(&file.path, &f.text, file.markdown);
    let moved = |line: usize| f.map.get(line).copied().unwrap_or(line);
    let said = |diags: &[Diag], at: &dyn Fn(usize) -> usize| {
        let mut said: Vec<Said> = diags.iter().map(|d| said(d, at)).collect();
        said.sort();
        said
    };
    if changed(&said(&file.diags, &moved), &said(&out.diags, &|l| l)).is_some() {
        return Err(FmtError::Internal(
            "formatting would change the file's blocks".into(),
        ));
    }
    if out.units.len() != before.len() {
        return Err(FmtError::Internal(
            "formatting would change the file's blocks".into(),
        ));
    }
    for (unit, was) in out.units.iter().zip(before) {
        let doc = parse_doc(&unit.lines);
        if crate::limits::exceeded().is_some() {
            return Err(FmtError::Resource);
        }
        let found = crate::resolve::check(&doc);
        let now = meaning(&doc, found);
        if let Some(k) = (0..was.parts.len().max(now.parts.len()))
            .find(|&k| was.parts.get(k) != now.parts.get(k))
        {
            let what = was.parts.get(k).or(now.parts.get(k)).map_or("", |p| &p.0);
            return Err(FmtError::Internal(format!(
                "formatting would change what {what} means"
            )));
        }
        let mut was_said: Vec<Said> = was
            .diags
            .into_iter()
            .map(|(l, code, err, name)| (moved(l), code, err, name))
            .collect();
        was_said.sort();
        let mut now_said = now.diags;
        now_said.sort();
        if let Some((l, code, ..)) = changed(&was_said, &now_said) {
            return Err(FmtError::Internal(format!(
                "formatting would change the diagnostics (`{code}` at line {})",
                l + 1
            )));
        }
    }
    Ok(())
}

/// A static diagnostic as the meaning check compares it: line, code,
/// whether it is an error, and the name it concerns.
type Said = (usize, String, bool, Option<String>);

fn said(d: &Diag, line: &dyn Fn(usize) -> usize) -> Said {
    (
        line(d.line),
        d.code.clone(),
        d.sev == Sev::Error,
        d.name.clone(),
    )
}

/// The diagnostics formatting fixes: it may remove them, never add one (a
/// `short-row` it made would be a lost cell).
fn fixed(s: &Said) -> bool {
    s.1 == "pragma" || s.1 == "short-row"
}

/// The first diagnostic that differs between `was` and `now` (each sorted):
/// any other than [`fixed`] ones that isn't in both, or a fixed one that
/// `now` has and `was` hasn't.
fn changed<'a>(was: &'a [Said], now: &'a [Said]) -> Option<&'a Said> {
    let mut a = was.iter().filter(|s| !fixed(s));
    let mut b = now.iter().filter(|s| !fixed(s));
    loop {
        match (a.next(), b.next()) {
            (None, None) => break,
            (x, y) if x == y => {}
            (x, y) => return x.or(y),
        }
    }
    now.iter()
        .filter(|s| fixed(s))
        .find(|s| was.binary_search(s).is_err())
}

/// What a unit means, as the meaning check compares it: each value,
/// function, table and grid (what it is, and a hash of what it holds), and
/// its static diagnostics.
#[derive(Debug, Default)]
struct Meaning {
    parts: Vec<(String, u64)>,
    diags: Vec<Said>,
}

fn meaning(doc: &Doc, found: Vec<Diag>) -> Meaning {
    let mut parts = Vec::new();
    let mut part = |what: String, each: &mut dyn FnMut(&mut DefaultHasher)| {
        let mut h = DefaultHasher::new();
        each(&mut h);
        parts.push((what, h.finish()));
    };
    part("the file".into(), &mut |h| {
        doc.refused.is_some().hash(h);
        for r in &doc.rates {
            (&r.from, &r.to, r.accepted).hash(h);
        }
    });
    for v in &doc.values {
        part(format!("`{}`", v.name), &mut |h| {
            v.name.hash(h);
            hash_parsed(&v.expr, h);
            v.annot.existing.hash(h);
            for a in &v.stray {
                a.existing.hash(h);
            }
            (&v.desc, &v.section).hash(h);
        });
    }
    let mut fns: Vec<_> = doc.fns.values().collect();
    fns.sort_by(|a, b| a.name.cmp(&b.name));
    for f in fns {
        part(format!("function `{}`", f.name), &mut |h| {
            (&f.name, &f.params).hash(h);
            hash_parsed(&f.body, h);
        });
    }
    for t in &doc.tables {
        part(format!("table `{}`", t.name), &mut |h| {
            (&t.name, t.excel, t.too_many_rows, &t.desc, &t.section).hash(h);
            for c in &t.cols {
                (&c.name, c.right).hash(h);
                debug(h, &c.spec);
                if let Some((e, _)) = &c.formula {
                    hash_parsed(e, h);
                }
            }
            for row in &t.rows {
                row.len().hash(h);
                for cell in row {
                    hash_content(&cell.content, h);
                }
            }
        });
    }
    for g in &doc.grids {
        part(format!("grid `{}`", g.name), &mut |h| {
            (&g.name, g.last).hash(h);
            for (at, (r, cell)) in &g.cells {
                (at, r).hash(h);
                hash_content(&cell.content, h);
                cell.annot.as_ref().map(|a| &a.existing).hash(h);
            }
        });
    }
    let like = crate::lookalike::check(doc);
    let diags = doc
        .diags
        .iter()
        .chain(&found)
        .chain(&like)
        .map(|d| said(d, &|l| l))
        .collect();
    Meaning { parts, diags }
}

/// Hashes `x` as `Debug` writes it.
fn debug(h: &mut DefaultHasher, x: &dyn std::fmt::Debug) {
    struct Out<'a>(&'a mut DefaultHasher);
    impl std::fmt::Write for Out<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let _ = write!(Out(h), "{x:?}");
}

fn hash_parsed(e: &Result<Expr, crate::parser::ParseError>, h: &mut DefaultHasher) {
    match e {
        Ok(e) => hash_expr(e, h),
        // A parse error is refused before formatting (D7).
        Err(_) => "error".hash(h),
    }
}

/// An expression's tree, not where it is written: built-in names in
/// uppercase, `<>` and `!=` the same operator.
fn hash_expr(e: &Expr, h: &mut DefaultHasher) {
    for node in e.nodes() {
        std::mem::discriminant(node).hash(h);
        match node {
            Node::Num(k, _) => debug(h, &**e.num(*k)),
            Node::Str(s, _) | Node::Name(s, _) | Node::Top(s, _) | Node::At(s, _) => s.hash(h),
            Node::Bool(b, _) => b.hash(h),
            Node::Date(d, _) => d.hash(h),
            Node::List(items, _) => items.len().hash(h),
            Node::Bin(op, ..) => (*op as u8).hash(h),
            Node::To { unit, hint, .. } => {
                debug(h, &unit.0);
                debug(h, hint);
            }
            Node::Call(c, _) => {
                let upper = c.name.to_uppercase();
                match BUILTINS.contains(&upper.as_str()) {
                    true => upper.hash(h),
                    false => c.name.hash(h),
                }
                c.args.len().hash(h);
            }
            Node::Member(_, name, _) => name.hash(h),
            Node::Range(r, _) => (r.grid.is_some(), &r.from, &r.to).hash(h),
            Node::Sort(_, keys, _) => {
                keys.len().hash(h);
                for (k, desc, _) in keys.iter() {
                    (k, desc).hash(h);
                }
            }
            Node::Select(_, cols, _) => {
                cols.len().hash(h);
                for (c, _) in cols.iter() {
                    c.hash(h);
                }
            }
            _ => {}
        }
    }
}

/// A cell's content; a literal by its value (an error by its code).
fn hash_content(c: &CellContent, h: &mut DefaultHasher) {
    std::mem::discriminant(c).hash(h);
    match c {
        CellContent::Blank => {}
        CellContent::Formula(e, _) => hash_parsed(e, h),
        CellContent::Output(s) => s.hash(h),
        CellContent::Lit(v) => {
            // A list's items without recursing.
            let mut stack = vec![v];
            while let Some(v) = stack.pop() {
                std::mem::discriminant(v).hash(h);
                match v {
                    Value::Num(n) => debug(h, &**n),
                    Value::Text(s) => s.hash(h),
                    Value::Bool(b) => b.hash(h),
                    Value::Date(d) => d.hash(h),
                    Value::Error(e) => e.code.hash(h),
                    Value::List(items) => {
                        items.len().hash(h);
                        stack.extend(items.iter().rev());
                    }
                    _ => {}
                }
            }
        }
    }
}

/// The bytes a line of `len` bytes inserted before line `before` adds,
/// its ending included, as [`Lines::build`] writes it.
fn insert_cost(file: &File, before: usize, len: usize) -> i128 {
    let first = first_ending(file);
    let prev = before.checked_sub(1).map_or(first, |k| file.endings[k]);
    let ending = match prev {
        "\n" | "\r\n" => prev,
        // After a last line without an ending (or a lone `\r`), which then
        // takes the first line's: as much as that one.
        _ => first,
    };
    (len + ending.len()) as i128
}

/// The ending a new line takes: the first line's, or `\n`.
fn first_ending(file: &File) -> &'static str {
    match file.endings.first() {
        Some(&"\r\n") => "\r\n",
        _ => "\n",
    }
}

/// A unit's layout, planned: what rules 6–8 write, not written yet.
struct Planned<'a> {
    lines: &'a [SrcLine],
    pieces: Vec<Piece>,
    tables: Vec<Table>,
    spelled: HashMap<usize, Vec<Rep>>,
    /// What the unit means as read.
    meaning: Meaning,
}

/// Rules 1–8 on a unit: the lines no other line sets the layout of are set
/// in `out`; the others are planned.
fn plan<'a>(
    file: &File,
    unit: &'a [SrcLine],
    kind: &mut [Kind],
    out: &mut Lines,
) -> Result<Planned<'a>, FmtError> {
    let doc = parse_doc(unit);
    let found = crate::resolve::check(&doc);
    // D7: a static `parse` or `limit` error, and nothing is laid out.
    let refusals: Vec<Refusal> = doc
        .diags
        .iter()
        .chain(&found)
        .filter(|d| d.sev == Sev::Error && matches!(d.code.as_str(), "parse" | "limit"))
        .map(|d| Refusal {
            diag: d.clone(),
            text: doc.line_text.get(&d.line).cloned().unwrap_or_default(),
            col: doc.file_col(d.line, d.col),
        })
        .collect();
    if !refusals.is_empty() {
        return Err(FmtError::Refused(refusals));
    }
    // Rule 1: a `.vx` file without its version line gets one, as `calc`
    // adds it.
    if !file.markdown && !doc.pragma && doc.refused.is_none() {
        out.inserts.push((0, VERSION_LINE.to_string()));
    }
    let mut spelled = spelling(&doc);
    let mut firsts: HashMap<usize, &DeclLayout> = HashMap::new();
    // A declaration's last line, where its annotation starts.
    let mut lasts: HashMap<usize, usize> = HashMap::new();
    for d in &doc.layout.decls {
        firsts.insert(d.first, d);
        if let Some(at) = d.annot {
            lasts.insert(d.last, at);
        }
        for k in kind.iter_mut().take(d.last + 1).skip(d.first) {
            *k = Kind::Decl;
        }
    }
    for t in &doc.layout.tables {
        for no in table_lines(t) {
            kind[no] = Kind::Table;
        }
    }
    let mut groups = 0;
    // Rule 8: a grid's cell lines, each with its run's group and where its
    // annotation starts.
    let mut cells: HashMap<usize, (usize, Option<usize>)> = HashMap::new();
    for run in doc.layout.grids.iter().flat_map(|g| &g.runs) {
        for &(no, at) in run {
            cells.insert(no, (groups, at));
        }
        groups += 1;
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut block: Option<usize> = None;
    // Each table header's line in the unit.
    let mut headers: HashMap<usize, usize> = HashMap::new();
    for (i, l) in unit.iter().enumerate() {
        // A step per line laid out (§14.6): the limits reach `fmt`, which
        // evaluates nothing.
        if !crate::limits::step(1) {
            return Err(FmtError::Resource);
        }
        // Only lines `calc` writes into: not a block it can't map back.
        let Some(&Place::At(col)) = file.places.get(l.no) else {
            block = None;
            continue;
        };
        // Tables are laid out after the other lines (rule 7).
        if kind[l.no] == Kind::Table {
            block = None;
            headers.insert(l.no, i);
            continue;
        }
        let reps = spelled.remove(&l.no).unwrap_or_default();
        let t = &l.text;
        let trim = t.trim();
        let comment = trim.starts_with('#')
            && (t.starts_with(char::is_whitespace) || !trim.starts_with("##"));
        if let Some(&(group, Some(at))) = cells.get(&l.no) {
            block = None;
            let text = trimmed(&respelled(&t[..at], 0, &reps)).to_string();
            pieces.push(Piece {
                no: l.no,
                col,
                lead_w: width(&text),
                text,
                name: 0,
                name_w: None,
                name_pad: 0,
                annot: Some(trimmed(&t[at..]).to_string()),
                annot_pad: 0,
                group,
            });
            continue;
        }
        if kind[l.no] != Kind::Decl && !comment {
            // Rule 6: a blank line, a heading or any other line ends a
            // block.
            block = None;
            out.set(file, l.no, col, trimmed(&respelled(t, 0, &reps)));
            continue;
        }
        let group = *block.get_or_insert_with(|| {
            groups += 1;
            groups - 1
        });
        let first = firsts.get(&l.no).copied();
        // The annotation, after the code (and, on a first line, after its
        // `=`).
        let at = lasts
            .get(&l.no)
            .copied()
            .filter(|&a| first.is_none_or(|d| a >= d.eq));
        if first.is_none() && at.is_none() {
            out.set(file, l.no, col, trimmed(&respelled(t, 0, &reps)));
            continue;
        }
        let code = &t[..at.unwrap_or(t.len())];
        let text = match first {
            Some(d) => declared(code, d, &reps),
            None => trimmed(&respelled(code, 0, &reps)).to_string(),
        };
        pieces.push(Piece {
            no: l.no,
            col,
            lead_w: width(&text),
            text,
            name: first.map_or(0, |d| d.name),
            name_w: first.map(|d| width(&t[..d.name])),
            name_pad: 0,
            annot: at.map(|a| trimmed(&t[a..]).to_string()),
            annot_pad: 0,
            group,
        });
    }
    align(&mut pieces, groups);
    let mut tables = Vec::new();
    for t in &doc.layout.tables {
        if let Some(&h) = headers.get(&t.header) {
            // Its computed columns, where the document reads the table.
            let computed: Vec<bool> = doc
                .tables
                .iter()
                .find(|d| d.header == t.header)
                .map_or_else(Vec::new, |d| {
                    d.cols.iter().map(|c| c.formula.is_some()).collect()
                });
            let planned = plan_table(file, &unit[h..], t, &computed, &spelled, out)?;
            tables.extend(planned.map(|t| Table { h, ..t }));
        }
    }
    Ok(Planned {
        lines: unit,
        pieces,
        tables,
        spelled,
        meaning: meaning(&doc, found),
    })
}

impl Planned<'_> {
    fn reps(&self, no: usize) -> &[Rep] {
        self.spelled.get(&no).map_or(&[], Vec::as_slice)
    }

    /// How many bytes larger the file gets from what is planned.
    fn growth(&self, file: &File) -> Result<i128, FmtError> {
        let mut grow = 0;
        for p in &self.pieces {
            let len = p.col + p.text.len() + p.name_pad;
            let annot = p.annot.as_ref().map_or(0, |a| p.annot_pad + a.len());
            grow += (len + annot) as i128 - file.lines[p.no].len() as i128;
        }
        let mut buf = Vec::new();
        for t in &self.tables {
            let mut count = Count(0);
            t.each_line(self, &mut buf, |no, line| {
                count.0 = 0;
                line(&mut count);
                let len = col_of(file, no.unwrap_or(t.layout.header)) + count.0;
                grow += match no {
                    Some(no) => len as i128 - file.lines[no].len() as i128,
                    None => insert_cost(file, t.layout.header + 1, len),
                };
            })?;
        }
        Ok(grow)
    }

    /// What is planned, written into `out`; what the unit means.
    fn render(self, file: &File, out: &mut Lines) -> Result<Meaning, FmtError> {
        let mut buf = Vec::new();
        let mut text = String::new();
        for t in &self.tables {
            t.each_line(&self, &mut buf, |no, line| {
                text.clear();
                line(&mut text);
                match no {
                    Some(no) => out.set(file, no, col_of(file, no), &text),
                    None => {
                        let h = t.layout.header;
                        let indent = &file.lines[h][..col_of(file, Some(h))];
                        out.inserts.push((h + 1, format!("{indent}{text}")));
                    }
                }
            })?;
        }
        for p in self.pieces {
            let mut text = p.text;
            text.insert_str(p.name, &" ".repeat(p.name_pad));
            if let Some(a) = &p.annot {
                text.extend(std::iter::repeat_n(' ', p.annot_pad));
                text.push_str(a);
            }
            out.set(file, p.no, p.col, &text);
        }
        Ok(self.meaning)
    }
}

/// The byte column line `no`'s unit text starts at.
fn col_of(file: &File, no: impl Into<Option<usize>>) -> usize {
    match no.into().and_then(|no| file.places.get(no)) {
        Some(&Place::At(col)) => col,
        _ => 0,
    }
}

/// A table's header, separator and data rows, by file line.
fn table_lines(t: &TableLayout) -> impl Iterator<Item = usize> + '_ {
    let sep = t.sep.as_ref().map(|s| s.0);
    [t.header]
        .into_iter()
        .chain(sep)
        .chain(t.rows.iter().copied())
}

/// A table planned (rule 7): each column's width, its separator cell's,
/// and its alignment.
struct Table {
    layout: TableLayout,
    /// Its header's line in the unit.
    h: usize,
    widths: Vec<usize>,
    seps: Vec<usize>,
    aligns: Vec<Align>,
}

/// Somewhere a line is written: a string, or a count of its bytes.
trait Sink {
    fn text(&mut self, s: &str);
    fn spaces(&mut self, n: usize);
}

impl Sink for String {
    fn text(&mut self, s: &str) {
        self.push_str(s);
    }
    fn spaces(&mut self, n: usize) {
        self.extend(std::iter::repeat_n(' ', n));
    }
}

/// A line's length, counted without building it.
struct Count(usize);

impl Sink for Count {
    fn text(&mut self, s: &str) {
        self.0 += s.len();
    }
    fn spaces(&mut self, n: usize) {
        self.0 += n;
    }
}

impl Table {
    /// Each of its lines laid out: its file line (`None` for a separator
    /// row inserted after the header) and what writes it.
    fn each_line(
        &self,
        unit: &Planned,
        buf: &mut Vec<(usize, usize)>,
        mut each: impl FnMut(Option<usize>, &mut dyn FnMut(&mut dyn Sink)),
    ) -> Result<(), FmtError> {
        let t = &self.layout;
        let lines = &unit.lines[self.h..];
        let head = &lines[0].text;
        let mut texts: Vec<Cow<str>> = row_cells(head)
            .into_iter()
            .map(|c| cell(head, c, unit.reps(t.header)))
            .collect();
        let comment = row_pipes(head).1.map(|c| &head[c..]);
        each(Some(t.header), &mut |s| {
            write_row(s, &texts, &self.widths, &self.aligns, comment)
        });
        let start = match &t.sep {
            Some((no, _)) => {
                let text = &lines[1].text;
                let comment = row_pipes(text).1.map(|c| &text[c..]);
                each(Some(*no), &mut |s| {
                    write_separator(s, &self.seps, &self.aligns, comment)
                });
                2
            }
            None => {
                each(None, &mut |s| {
                    write_separator(s, &self.seps, &self.aligns, None)
                });
                1
            }
        };
        let n = self.widths.len();
        for l in &lines[start..start + t.rows.len()] {
            let Some(c) = data_cells(&l.text, n, buf) else {
                continue;
            };
            cell_steps(buf.len())?;
            texts.clear();
            texts.extend(buf.iter().map(|&b| data_cell(&l.text, b, unit.reps(l.no))));
            let comment = c.map(|c| &l.text[c..]);
            each(Some(l.no), &mut |s| {
                write_row(s, &texts, &self.widths, &self.aligns, comment)
            });
        }
        Ok(())
    }
}

/// Rule 7: the table `t`, whose header is `lines[0]`, planned. A table
/// with a row of more cells than its header (a `parse` error where the
/// document reads it), or with a cell of a `computed` column that is only
/// `#`, keeps its layout, rules 2–4 aside: those are set in `out` now.
/// (Padded, that `#` would start a row comment; quoted, it would no longer
/// be stale where the column gives the text `#`.)
fn plan_table(
    file: &File,
    lines: &[SrcLine],
    t: &TableLayout,
    computed: &[bool],
    spelled: &HashMap<usize, Vec<Rep>>,
    out: &mut Lines,
) -> Result<Option<Table>, FmtError> {
    let reps = |no: usize| spelled.get(&no).map_or(&[][..], Vec::as_slice);
    let start = 1 + usize::from(t.sep.is_some());
    // Its lines, in the unit, as the layout records them.
    let Some(all) = lines.get(..start + t.rows.len()) else {
        return Ok(None);
    };
    if all.iter().zip(table_lines(t)).any(|(l, no)| l.no != no) {
        return Ok(None);
    }
    let head = &all[0].text;
    let header = row_cells(head);
    let n = header.len();
    let mut widths = vec![3; n];
    let mut seps = vec![3; n];
    for (k, &c) in header.iter().enumerate() {
        let w = width(&cell(head, c, reps(t.header)));
        if w <= HEADER_MAX {
            widths[k] = widths[k].max(w);
        }
        seps[k] = w;
    }
    let mut buf = Vec::new();
    let mut laid = n > 0;
    for l in &all[start..] {
        if data_cells(&l.text, n, &mut buf).is_none() {
            laid = false;
            break;
        }
        cell_steps(buf.len())?;
        let hash = |(k, &c): (usize, &(usize, usize))| {
            computed.get(k) == Some(&true) && cell(&l.text, c, &[]) == "#"
        };
        if buf.iter().enumerate().any(hash) {
            laid = false;
            break;
        }
        for (k, &c) in buf.iter().enumerate() {
            let w = width(&data_cell(&l.text, c, reps(l.no)));
            if w <= CELL_MAX {
                widths[k] = widths[k].max(w);
            }
        }
    }
    if !laid {
        for l in all {
            let text = respelled(&l.text, 0, reps(l.no));
            out.set(file, l.no, col_of(file, l.no), trimmed(&text));
        }
        return Ok(None);
    }
    for (s, &w) in seps.iter_mut().zip(&widths) {
        *s = w.max(*s);
    }
    let cells = t.sep.as_ref().map_or(&[][..], |s| &s.1[..]);
    let aligns = (0..n)
        .map(|k| cells.get(k).map_or(Align::Plain, |c| c.0))
        .collect();
    Ok(Some(Table {
        layout: t.clone(),
        h: 0,
        widths,
        seps,
        aligns,
    }))
}

/// A step per table cell laid out (§14.6): a wide row is as much work as
/// many lines.
fn cell_steps(cells: usize) -> Result<(), FmtError> {
    if crate::limits::step(cells as u64) {
        Ok(())
    } else {
        Err(FmtError::Resource)
    }
}

/// A data row's cells (at most `n`; byte ranges) into `out`, as the
/// document reads them (§9.1), and where its row comment starts; `None`
/// when it has more cells than the header.
fn data_cells(t: &str, n: usize, out: &mut Vec<(usize, usize)>) -> Option<Option<usize>> {
    let (p, comment) = row_pipes(t);
    let code_end = comment.unwrap_or(t.len());
    out.clear();
    let used = p.len().min(n + 1);
    for w in p[..used].windows(2) {
        out.push((w[0] + 1, w[1]));
    }
    let after = p.get(used.checked_sub(1)?).map_or(t.len(), |x| x + 1);
    if !t[after..code_end].trim().is_empty() {
        if out.len() < n && comment.is_none() {
            // A row may omit its closing pipe.
            out.push((after, t.trim_end().len()));
        } else {
            return None;
        }
    }
    Some(comment)
}

/// Bytes `a..b` of `t` (rules 3 and 4 written in) without the spaces and
/// tabs around them.
fn cell<'a>(t: &'a str, (a, b): (usize, usize), reps: &[Rep]) -> Cow<'a, str> {
    // `reps` are sorted: the cell's are a slice of them, found by halving,
    // so a row of many cells costs each cell its own.
    let from = reps.partition_point(|r| r.0 < a);
    let to = from + reps[from..].partition_point(|r| r.1 <= b);
    match respelled(&t[..b], a, &reps[from..to]) {
        Cow::Borrowed(s) => Cow::Borrowed(s.trim_matches([' ', '\t'])),
        Cow::Owned(s) => Cow::Owned(s.trim_matches([' ', '\t']).to_string()),
    }
}

/// A data cell's text as rule 7 writes it: [`cell`], and a lone `#`
/// written `"#"`, the same text, since padded (`| #   |`) it would start a
/// row comment (§9.1).
fn data_cell<'a>(t: &'a str, c: (usize, usize), reps: &[Rep]) -> Cow<'a, str> {
    match cell(t, c, reps) {
        c if c == "#" => Cow::Borrowed("\"#\""),
        c => c,
    }
}

/// A table row: each cell padded to its column's width as its alignment
/// says (one space each side; a cell too wide isn't padded), missing cells
/// empty, then the row comment `comment` two spaces after the closing
/// pipe.
fn write_row(
    out: &mut dyn Sink,
    cells: &[Cow<str>],
    widths: &[usize],
    aligns: &[Align],
    comment: Option<&str>,
) {
    out.text("|");
    for (k, (&w, &align)) in widths.iter().zip(aligns).enumerate() {
        let text = cells.get(k).map_or("", |c| c);
        let pad = w.saturating_sub(width(text));
        let (left, right) = match align {
            Align::Plain | Align::Left => (0, pad),
            Align::Right => (pad, 0),
            Align::Center => (pad / 2, pad - pad / 2),
        };
        out.spaces(1 + left);
        out.text(text);
        out.spaces(right);
        out.text(" |");
    }
    row_comment(out, comment);
}

/// A row comment, two spaces after the closing pipe.
fn row_comment(out: &mut dyn Sink, comment: Option<&str>) {
    if let Some(c) = comment {
        out.spaces(2);
        out.text(trimmed(c));
    }
}

/// A separator row: dashes to each column's width, with its colons; then
/// its row comment.
fn write_separator(out: &mut dyn Sink, widths: &[usize], aligns: &[Align], comment: Option<&str>) {
    out.text("|");
    for (&w, &align) in widths.iter().zip(aligns) {
        let (l, r) = match align {
            Align::Plain => ("-", "-"),
            Align::Left => (":", "-"),
            Align::Right => ("-", ":"),
            Align::Center => (":", ":"),
        };
        out.spaces(1);
        out.text(l);
        for _ in 2..w {
            out.text("-");
        }
        out.text(r);
        out.text(" |");
    }
    row_comment(out, comment);
}

/// What a line is, for rules 6–8.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Other,
    /// A line of a value declaration.
    Decl,
    /// A table's header, separator or data row.
    Table,
}

/// A line laid out with others (rules 6 and 8): its text after rules 2–5
/// (before its annotation, without the spaces that end it), and what
/// aligns it with the other lines of its group.
struct Piece {
    no: usize,
    col: usize,
    text: String,
    lead_w: usize,
    /// Bytes `0..name` of `text` write a declaration's name, `name_w` wide.
    name: usize,
    name_w: Option<usize>,
    name_pad: usize,
    /// Its annotation, written `annot_pad` spaces after the text.
    annot: Option<String>,
    annot_pad: usize,
    group: usize,
}

/// Rule 6: each name padded to the widest of its group, of [`NAME_MAX`] or
/// less; each annotation two spaces after the widest lead, of [`LEAD_MAX`]
/// or less (after its own lead when that is wider).
fn align(pieces: &mut [Piece], groups: usize) {
    let mut widest = vec![0; groups];
    for p in pieces.iter() {
        if let Some(w) = p.name_w.filter(|&w| w <= NAME_MAX) {
            widest[p.group] = widest[p.group].max(w);
        }
    }
    for p in pieces.iter_mut() {
        if let Some(w) = p.name_w.filter(|&w| w <= NAME_MAX) {
            p.name_pad = widest[p.group] - w;
        }
    }
    let mut column = vec![0; groups];
    for p in pieces.iter().filter(|p| p.annot.is_some()) {
        let lead = p.lead_w + p.name_pad;
        if lead <= LEAD_MAX {
            column[p.group] = column[p.group].max(lead);
        }
    }
    for p in pieces.iter_mut().filter(|p| p.annot.is_some()) {
        let lead = p.lead_w + p.name_pad;
        p.annot_pad = 2 + if lead <= LEAD_MAX {
            column[p.group] - lead
        } else {
            0
        };
    }
}

#[cfg(test)]
thread_local! {
    /// A test's planted bug: rule 4 writes `<>` as `==`, which the meaning
    /// check must catch.
    static PLANT_EQ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Rule 4's `!=`, or a test's planted bug.
fn not_equal() -> &'static str {
    #[cfg(test)]
    if PLANT_EQ.get() {
        return "==";
    }
    "!="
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
                        put(from + t.start, 2, not_equal());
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
    /// How many bytes larger the lines set make the file.
    grow: i128,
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
        self.grow += line.len() as i128 - old.len() as i128;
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

    /// `messy.vx` laid out (§1.5).
    const MESSY: &str = "# vinex 0.1
price     = 29 USD/month
discount  = 10%
net_price = price*(1-discount)                            # => 26.10 USD/month
label     = IF(net_price != price, \"discounted\", \"full\")  # => \"discounted\"

table plans
| name | seats | total = seats*net_price |
| ---- | ----- | ----------------------- |
| pro  | 12    | 313.20 USD/month        |
| team | 40    |                         |
big = ROWS(plans where seats > 20)  # => 1
";

    #[test]
    fn messy_is_laid_out_as_the_design_shows() {
        assert_eq!(vx(&fixture("messy.vx")), MESSY);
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
    fn names_in_a_block_are_padded_to_the_widest() {
        let text = "# vinex 0.1\nprice = 1\n# a comment\nnet_price = 2\n\nx = 3\n## Section\nlonger = 4\ny = 5\nfn f(a) = a\nz = 6\n";
        let want = "# vinex 0.1\nprice     = 1\n# a comment\nnet_price = 2\n\nx = 3\n## Section\nlonger = 4\ny      = 5\nfn f(a) = a\nz = 6\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn annotations_in_a_block_start_two_spaces_after_the_widest_lead() {
        let text = "# vinex 0.1\na = 1 # => 1\nlonger = 2 + 2    # => 4\nc = 3\n# note  # => x\n\nd = 5\t# => 5\n";
        let want = "# vinex 0.1\na      = 1      # => 1\nlonger = 2 + 2  # => 4\nc      = 3\n# note  # => x\n\nd = 5  # => 5\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn a_name_over_40_or_a_lead_over_80_is_left_out_of_the_alignment() {
        let long = "n".repeat(41);
        let list = format!("[{}1]", "1, ".repeat(30));
        let text = format!(
            "# vinex 0.1\na = 1\nbb = 2\n{long} = 3\n\nd = 1 # => 1\nee = 2  # => 2\nf = {list} # => x\n"
        );
        let want = format!(
            "# vinex 0.1\na  = 1\nbb = 2\n{long} = 3\n\nd  = 1  # => 1\nee = 2  # => 2\nf  = {list}  # => x\n"
        );
        assert_eq!(vx(&text), want);
    }

    #[test]
    fn widths_are_display_widths() {
        let text = "# vinex 0.1\n東京 = 1  # => 1\nabcde = 2 # => 2\n";
        let want = "# vinex 0.1\n東京  = 1  # => 1\nabcde = 2  # => 2\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn an_annotation_on_a_continuation_line_aligns_and_a_stray_one_is_kept() {
        // Case 23e: the annotations at column 22.
        let want = "# vinex 0.1\na           = 2 * 1  # => 2\nb           = (2 +\n  3)                 # => 5\nlonger_name = a + b  # => 7\n";
        assert_eq!(vx(&fixture("ml.vx")), want);
        // An annotation on another line of a declaration is kept as written.
        let text = "# vinex 0.1\nb = (2 +   # => 9\n  3)  # => 5\ncc = 1 # => 1\n";
        let want = "# vinex 0.1\nb  = (2 +   # => 9\n  3)    # => 5\ncc = 1  # => 1\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn grid_annotations_line_up_in_each_run() {
        let text = "# vinex 0.1\ngrid g\n  A1: 5  # => 5\n  A2: = sum([A1, 1]) # => 6\n  # note\n  B1: =A1*2   # => 10\n\n  C1: 1 # => 1\nx = 1 # => 1\n";
        let want = "# vinex 0.1\ngrid g\n  A1: 5               # => 5\n  A2: = SUM([A1, 1])  # => 6\n  # note\n  B1: =A1*2           # => 10\n\n  C1: 1  # => 1\nx = 1  # => 1\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn table_cells_are_padded_to_their_column_as_the_separator_aligns_them() {
        let text = "# vinex 0.1\ntable t\n| a | bb | c = a * 2 | d |\n| --- | ---: | :-: | :-- |\n| 1 | 2 |  | xxxxx |\n|10|3|=7|y|   # note\t\n";
        let want = "# vinex 0.1\ntable t\n\
                    | a   |  bb | c = a * 2 | d     |\n\
                    | --- | --: | :-------: | :---- |\n\
                    | 1   |   2 |           | xxxxx |\n\
                    | 10  |   3 |    =7     | y     |  # note\n";
        assert_eq!(vx(text), want);
    }

    #[test]
    fn a_data_cell_that_is_a_lone_hash_is_written_quoted() {
        // Padded, `| #   |` would start a row comment (§9.1); `"#"` is the
        // same text, as `add` and `calc` write it.
        let text = "# vinex 0.1\ntable t\n| a | b | c |\n|---|--:|:-:|\n| 1 |#|\t #|\n";
        let want = "# vinex 0.1\ntable t\n\
                    | a   |   b |  c  |\n\
                    | --- | --: | :-: |\n\
                    | 1   | \"#\" | \"#\" |\n";
        assert_eq!(vx(text), want);
        assert_eq!(vx(want), want);
    }

    #[test]
    fn a_computed_cell_that_is_a_lone_hash_keeps_its_tables_layout() {
        // Padded it would be a row comment, and quoted it would no longer
        // be stale where the column gives the text `#` (`calc --check`
        // would pass): its table keeps its layout, rules 2–4 aside, until
        // `calc` rewrites the cell.
        let text = "# vinex 0.1\ntable t\n| a | b = sum(a) * 2 |  \n|---|---|\n| 1 |#|\n";
        let want = "# vinex 0.1\ntable t\n| a | b = SUM(a) * 2 |\n|---|---|\n| 1 |#|\n";
        assert_eq!(vx(text), want);
        assert_eq!(vx(want), want);
    }

    #[test]
    fn a_cell_over_40_is_left_out_of_its_columns_width() {
        // Case 23f.
        let wide = "y".repeat(45);
        let mut text = String::from("# vinex 0.1\ntable t\n| id | v |\n| -- | - |\n");
        for i in 1..=9 {
            text.push_str(&format!("| {i} | x |\n"));
        }
        text.push_str(&format!("| 10 | {wide} |\n"));
        let f = vx(&text);
        let lines: Vec<&str> = f.lines().collect();
        assert_eq!(
            lines[2..5],
            ["| id  | v   |", "| --- | --- |", "| 1   | x   |"]
        );
        assert_eq!(lines[13], format!("| 10  | {wide} |"));
    }

    #[test]
    fn a_header_over_80_sets_only_its_own_cell_and_the_separator() {
        let header = format!("c = a + {}", "1 + ".repeat(44) + "1");
        assert_eq!(header.len(), 185);
        let mut text = format!("# vinex 0.1\ntable t\n| a | b | {header} |\n| - | - | - |\n");
        for _ in 0..200 {
            text.push_str("| 1 | x | =3 |\n");
        }
        let f = vx(&text);
        let lines: Vec<&str> = f.lines().collect();
        assert_eq!(lines[2], format!("| a   | b   | {header} |"));
        assert_eq!(lines[3], format!("| --- | --- | {} |", "-".repeat(185)));
        assert!(
            lines[4..].iter().all(|l| *l == "| 1   | x   | =3  |"),
            "{}",
            lines[4]
        );
    }

    #[test]
    fn pricing_changes_on_six_lines() {
        let file = crate::files::from_text(Path::new("p.vx"), &fixture("pricing.vx"), false);
        let f = format(&file).unwrap();
        let changed: Vec<(usize, &str)> = f
            .changes
            .iter()
            .map(|c| (c.line + 1, c.new.as_str()))
            .collect();
        assert_eq!(
            changed,
            [
                (6, "price = 29 USD/month"),
                (8, "churn = 4%/month"),
                (9, "cac   = 180 USD"),
                (15, "payback = cac / price    # => 6.2069 months"),
                (16, "ltv_cac = ltv / cac      # => 4.0278"),
                (
                    27,
                    "total_mrr = SUM(customers.mrr)          # => 4,276 USD/month"
                ),
            ]
        );
    }

    #[test]
    fn a_second_format_changes_nothing() {
        let wide = format!("| 10 | {} |\n", "y".repeat(45));
        let header = format!("| a | b | c = a + {}1 |\n", "1 + ".repeat(44));
        let inputs = [
            fixture("messy.vx"),
            fixture("pricing.vx"),
            fixture("ml.vx"),
            fixture("conf.vx"),
            fixture("c.vx"),
            format!("table t\n| id | v |\n| -- | - |\n| 1 | x |\n{wide}"),
            format!("table t\n{header}| - | - | - |\n| 1 | x | =3 |\n"),
            "grid g\n  A1: 5  # => 5\n  A2: = sum([A1, 1]) # => 6\n\n  C1: 1 # => 1\n".into(),
            "table t\n| a | b |\n| 1 |  # c\n| 東京 | x \\| y |\n".into(),
        ];
        for text in inputs {
            let once = vx(&text);
            let file = crate::files::from_text(Path::new("t.vx"), &once, false);
            let twice = format(&file).unwrap();
            assert_eq!(twice.changes, [], "{once}");
        }
        let notes = md(&fixture("notes.md"));
        let file = crate::files::from_text(Path::new("t.md"), &notes, true);
        assert_eq!(format(&file).unwrap().changes, [], "{notes}");
    }

    #[test]
    fn formatted_text_over_the_size_limit_is_refused() {
        let inputs = [
            (fixture("messy.vx"), false),
            ("\u{feff}x=1 \r\ny=2\nz=3".into(), false),
            ("table t\n| a | b |\r\n| 1 |".into(), false),
            ("table t\n| a | b |\n| 1 |\r".into(), false),
            ("table t\n| a | b |".into(), false),
            ("table t\r\n| a | b |\r".into(), false),
            (fixture("notes.md"), true),
        ];
        for (text, markdown) in inputs {
            let file = crate::files::from_text(Path::new("t"), &text, markdown);
            let size = format(&file).unwrap().text.len() as u64;
            assert!(format_within(&file, size).is_ok(), "{text}");
            let r = format_within(&file, size - 1);
            assert!(matches!(r, Err(FmtError::TooLarge)), "{text}: {r:?}");
        }
    }

    #[test]
    fn a_rule_that_would_change_the_meaning_is_caught() {
        let file =
            crate::files::from_text(Path::new("t.vx"), "# vinex 0.1\nx = 1\ny = x <> 2\n", false);
        PLANT_EQ.set(true);
        let r = format(&file);
        PLANT_EQ.set(false);
        match r {
            Err(FmtError::Internal(m)) => assert!(m.contains("`y`"), "{m}"),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn diagnostics_that_move_or_quote_a_line_keep_their_meaning() {
        // `conf.vx`'s look-alike names: the message quotes line 1, which
        // becomes line 2.
        assert_eq!(
            vx(&fixture("conf.vx")),
            format!("# vinex 0.1\n{}", fixture("conf.vx"))
        );
        // `c.vx` without its version line: every line moves down one.
        let c = fixture("c.vx");
        let bare = c.strip_prefix("# vinex 0.1\n").unwrap();
        assert_eq!(vx(bare), vx(&c));
    }

    #[test]
    fn a_static_parse_or_limit_error_refuses_the_file() {
        let file = crate::files::from_text(Path::new("b.vx"), &fixture("broken.vx"), false);
        let Err(FmtError::Refused(r)) = format(&file) else {
            panic!("not refused");
        };
        let seen: Vec<_> = r
            .iter()
            .map(|r| (&*r.diag.code, r.diag.line, r.col, &*r.text))
            .collect();
        assert_eq!(seen, [("parse", 1, 5, "a = (1 + 2")]);
        // In Markdown, each block's; a cell reference past the sheet is one
        // too (found resolving names).
        let text =
            "```vinex\na = (1\n```\n\n  ```vinex\n  grid g\n    A1: 1\n  x = g.XFE1\n  ```\n";
        let file = crate::files::from_text(Path::new("b.md"), text, true);
        let Err(FmtError::Refused(r)) = format(&file) else {
            panic!("not refused");
        };
        let seen: Vec<_> = r
            .iter()
            .map(|r| (&*r.diag.code, r.diag.line, r.col))
            .collect();
        assert_eq!(seen, [("parse", 1, 5), ("parse", 7, 7)]);
    }

    #[test]
    fn a_short_row_or_pragma_may_go_but_not_come() {
        let d = |l: usize, code: &str| (l, code.to_string(), false, None);
        let was = [d(1, "pragma"), d(4, "short-row"), d(6, "case-name")];
        // Formatting removes the two it fixes: the same meaning.
        assert_eq!(changed(&was, &[d(6, "case-name")]), None);
        // A short row it makes is a lost cell.
        let now = [d(5, "short-row"), d(6, "case-name")];
        assert_eq!(changed(&was, &now), Some(&d(5, "short-row")));
        // Any other diagnostic must stay.
        assert_eq!(changed(&was, &[]), Some(&d(6, "case-name")));
    }

    #[test]
    fn each_table_cell_is_a_step() {
        // Five lines, 2,000 cells: the limit stops a wide table's layout.
        let row = format!("|{}\n", " =SUM(1) |".repeat(1000));
        let head = format!(
            "|{}\n",
            (0..1000).map(|k| format!(" c{k} |")).collect::<String>()
        );
        let text = format!("# vinex 0.1\ntable t\n{head}{row}{row}");
        let file = crate::files::from_text(Path::new("t.vx"), &text, false);
        crate::limits::set(crate::limits::Limits {
            steps: 1000,
            ..Default::default()
        });
        let r = format(&file);
        let ran_out = crate::limits::exceeded();
        crate::limits::set(crate::limits::Limits::default());
        assert!(matches!(r, Err(FmtError::Resource)), "{:?}", r.err());
        assert_eq!(ran_out, Some(crate::limits::Exceeded::Steps(1000)));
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
