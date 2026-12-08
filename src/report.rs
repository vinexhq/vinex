//! Whole-file analysis for `check` and `calc`: errors, warnings, stale
//! annotations and the edits `calc` would make.

use crate::doc::{Annot, CellContent, Diag, Doc, Sev};
use crate::eval::Evaluator;
use crate::files::Edit;
use crate::value::{display, display_cell, escape_controls, Value};
use serde_json::json;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Analysis {
    pub diags: Vec<Diag>,
    pub edits: Vec<Edit>,
    /// (line, old, new) for annotations or computed cells that would change.
    pub changes: Vec<(usize, Option<String>, String)>,
}

impl Analysis {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.sev == Sev::Error).count()
    }
    pub fn stale(&self) -> usize {
        self.changes.iter().filter(|c| c.1.is_some()).count()
    }
}

struct ErrorSink<'a> {
    ev: &'a Evaluator<'a>,
    seen: HashMap<(usize, usize, &'static str), usize>,
    diags: Vec<Diag>,
    static_lines: Vec<(usize, usize)>,
}

impl<'a> ErrorSink<'a> {
    fn report(&mut self, v: &Value, name: &str, fallback_line: usize) {
        let Value::Error(e) = v else { return };
        let (line, col, len) = match e.origin {
            Some((src, span)) => {
                let s = self.ev.source(src);
                let (l, c) = s.loc(span.0);
                (l, c, span.1.saturating_sub(span.0).max(1))
            }
            None => (fallback_line, 0, 1),
        };
        // Parse errors were already reported when the file was read.
        if self.static_lines.contains(&(line, col)) {
            return;
        }
        let key = (line, col, e.code);
        if let Some(&i) = self.seen.get(&key) {
            let d: &mut Diag = &mut self.diags[i];
            let names = d.name.get_or_insert_with(String::new);
            if !names.split(", ").any(|n| n == name) {
                names.push_str(", ");
                names.push_str(name);
            }
            return;
        }
        self.seen.insert(key, self.diags.len());
        self.diags.push(Diag {
            sev: Sev::Error,
            code: e.code.into(),
            msg: e.msg.clone(),
            hint: e.hint.clone(),
            line,
            col,
            len,
            name: Some(name.to_string()),
        });
    }
}

fn annotate(a: &Annot, new: &str, line_text: &str, out: &mut Analysis) {
    if a.existing.as_deref() == Some(new) {
        return;
    }
    out.changes
        .push((a.line, a.existing.clone(), new.to_string()));
    match a.at {
        Some(k) => out.edits.push(Edit {
            line: a.line,
            start: k,
            end: line_text.len(),
            text: format!("# => {new}"),
            insert: false,
        }),
        None => out.edits.push(Edit {
            line: a.line,
            start: a.code_end,
            end: line_text.len(),
            text: format!("{}  # => {new}", line_text[a.code_end..].trim_end()),
            insert: false,
        }),
    }
}

/// Text for a computed cell, padded to the existing width when it fits.
pub fn cell_text(old: &str, new: &str, right: bool) -> String {
    let width = old.chars().count();
    let len = new.chars().count();
    if len + 2 <= width {
        let pad = width - len - 1;
        if right {
            format!("{}{new} ", " ".repeat(pad))
        } else {
            format!(" {new}{}", " ".repeat(pad))
        }
    } else {
        format!(" {new} ")
    }
}

pub fn analyze(doc: &Doc, ev: &Evaluator, markdown: bool) -> Analysis {
    let mut out = Analysis::default();
    let static_lines: Vec<(usize, usize)> = doc.diags.iter().map(|d| (d.line, d.col)).collect();
    let mut sink = ErrorSink {
        ev,
        seen: HashMap::new(),
        diags: Vec::new(),
        static_lines,
    };
    let text = |l: usize| doc.line_text.get(&l).map(|s| s.as_str()).unwrap_or("");

    for (i, decl) in doc.values.iter().enumerate() {
        let v = ev.value(i);
        sink.report(&v, &decl.name, decl.line);
        if !decl.is_literal() && decl.expr.is_ok() {
            annotate(
                &decl.annot,
                &display(&v, &ev.reg),
                text(decl.annot.line),
                &mut out,
            );
        }
    }
    for (t, table) in doc.tables.iter().enumerate() {
        for (r, row) in table.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let v = ev.cell(t, r, c);
                let name = format!("{}[{}].{}", table.name, r + 1, table.cols[c].name);
                sink.report(&v, &name, cell.line);
                if let CellContent::Output(old) = &cell.content {
                    let new = display_cell(&v, &ev.reg);
                    if old != &new {
                        let raw = &text(cell.line)[cell.start..cell.end];
                        out.changes.push((
                            cell.line,
                            if old.is_empty() {
                                None
                            } else {
                                Some(old.clone())
                            },
                            new.clone(),
                        ));
                        out.edits.push(Edit {
                            line: cell.line,
                            start: cell.start,
                            end: cell.end,
                            text: cell_text(raw, &new, table.cols[c].right),
                            insert: false,
                        });
                    }
                }
            }
        }
    }
    for (g, grid) in doc.grids.iter().enumerate() {
        for ((row, col), (r, cell)) in &grid.cells {
            let v = ev.grid_cell(g, *row, *col);
            sink.report(&v, &format!("{}.{r}", grid.name), grid.line);
            if let (Some(a), CellContent::Formula(Ok(_), _)) = (&cell.annot, &cell.content) {
                annotate(a, &display(&v, &ev.reg), text(a.line), &mut out);
            }
        }
    }
    out.diags = doc.diags.clone();
    out.diags.extend(sink.diags);
    if !doc.pragma && !markdown {
        out.diags.push(Diag {
            sev: Sev::Warning,
            code: "pragma".into(),
            msg: "missing version line `# vinex 0.1`; `vinex calc` adds it".into(),
            hint: None,
            line: 0,
            col: 0,
            len: 1,
            name: None,
        });
        out.edits.push(Edit {
            line: 0,
            start: 0,
            end: 0,
            text: "# vinex 0.1".into(),
            insert: true,
        });
    }
    out.diags.sort_by_key(|d| (d.line, d.col));
    out.changes.sort_by_key(|c| c.0);
    out
}

/// The most characters of a source line shown in a message.
const SHOWN: usize = 200;

/// A source line as shown (control characters escaped) and the caret line
/// under bytes `start..end` of it. The carets line up with the escaped text,
/// and tabs before them are kept so they line up whatever the tab width. A
/// line longer than 200 characters is cut to a window around the caret, with
/// `…` where text was left out; only that window is escaped, so a huge line
/// costs one pass.
pub fn underline(text: &str, start: usize, end: usize) -> (String, String) {
    let start = start.min(text.len());
    let end = end.min(text.len()).max(start);
    // Each character as shown: itself, or its escape.
    let unit = |c: char| -> std::borrow::Cow<'static, str> {
        let mut b = [0; 4];
        match escape_controls(c.encode_utf8(&mut b)) {
            std::borrow::Cow::Borrowed(_) => String::from(c).into(),
            std::borrow::Cow::Owned(e) => e.into(),
        }
    };
    let width = |c: char| -> usize {
        let mut b = [0; 4];
        escape_controls(c.encode_utf8(&mut b)).chars().count()
    };
    // Only the start of a long line is measured, and only a window around
    // the caret is looked at, so a huge line costs nothing extra.
    let mut total = 0;
    if text.chars().all(|c| {
        total += width(c);
        total <= SHOWN
    }) {
        return underline_short(text, start, end);
    }
    let (mut start, mut end) = (start, end);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = end.max(start);
    let mut chars: Vec<char> = text[..start].chars().rev().take(SHOWN).collect();
    chars.reverse();
    let base = start - chars.iter().map(|c| c.len_utf8()).sum::<usize>();
    let at = chars.len();
    chars.extend(text[start..].chars().take(SHOWN + 1));
    let span = text[start..end].chars().take(SHOWN + 1).count();
    // Up to a quarter of the window before the caret, then as much as fits,
    // never cutting an escape.
    let mut from = at;
    let mut before = 0;
    while from > 0 && before + width(chars[from - 1]) <= SHOWN / 4 {
        from -= 1;
        before += width(chars[from]);
    }
    let mut to = from;
    let mut used = 0;
    while to < chars.len() && used + width(chars[to]) <= SHOWN {
        used += width(chars[to]);
        to += 1;
    }
    let first = base + chars[..from].iter().map(|c| c.len_utf8()).sum::<usize>();
    let last = base + chars[..to].iter().map(|c| c.len_utf8()).sum::<usize>();
    let mut shown = String::new();
    let mut caret = String::new();
    if first > 0 {
        shown.push('…');
        caret.push(' ');
    }
    for &c in &chars[from..to] {
        shown.push_str(&unit(c));
    }
    if last < text.len() {
        shown.push('…');
    }
    for &c in &chars[from..at.min(to)] {
        if c == '\t' {
            caret.push('\t');
        } else {
            caret.push_str(&" ".repeat(width(c)));
        }
    }
    let marked: usize = chars[at.min(to)..(at + span).min(to)]
        .iter()
        .map(|&c| width(c))
        .sum();
    caret.push_str(&"^".repeat(marked.max(1)));
    (shown, caret)
}

fn underline_short(text: &str, start: usize, end: usize) -> (String, String) {
    let mut caret: String = text
        .get(..start)
        .map(|p| {
            escape_controls(p)
                .chars()
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect()
        })
        .unwrap_or_default();
    let width = text
        .get(start..end)
        .map(|t| escape_controls(t).chars().count())
        .unwrap_or(1)
        .max(1);
    caret.push_str(&"^".repeat(width));
    (escape_controls(text).into_owned(), caret)
}

/// A source line for a message, escaped and cut to 200 characters.
pub fn shown_line(text: &str) -> String {
    underline(text, 0, 0).0
}

/// Compiler-style text (§12.3).
pub fn render(d: &Diag, file: &str, doc: &Doc) -> String {
    let line_text = doc.line_text.get(&d.line).cloned().unwrap_or_default();
    let col_chars = line_text
        .get(..d.col.min(line_text.len()))
        .map(|s| s.chars().count())
        .unwrap_or(0);
    let kind = if d.sev == Sev::Error {
        "error"
    } else {
        "warning"
    };
    let mut s = format!(
        "{}:{}:{}: {kind}[{}]: {}\n",
        escape_controls(file),
        d.line + 1,
        col_chars + 1,
        d.code,
        escape_controls(&d.msg)
    );
    if !line_text.trim().is_empty() {
        let n = format!("{}", d.line + 1);
        let pad = " ".repeat(n.len());
        let (shown, caret) = underline(&line_text, d.col, d.col + d.len);
        s.push_str(&format!(" {n} | {shown}\n"));
        s.push_str(&format!(" {pad} | {caret}\n"));
    }
    if let Some(h) = &d.hint {
        s.push_str(&format!("  hint: {}\n", escape_controls(h)));
    }
    if let Some(n) = &d.name {
        if n.contains(", ") {
            s.push_str(&format!("  affects: {}\n", escape_controls(n)));
        }
    }
    s
}

pub fn diag_json(d: &Diag, file: &str, doc: &Doc) -> serde_json::Value {
    let line_text = doc.line_text.get(&d.line).cloned().unwrap_or_default();
    let col_chars = line_text
        .get(..d.col.min(line_text.len()))
        .map(|s| s.chars().count())
        .unwrap_or(0);
    json!({
        "code": d.code,
        "message": d.msg,
        "hint": d.hint,
        "file": file,
        "line": d.line + 1,
        "col": col_chars + 1,
        "name": d.name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{parse_doc, SrcLine};

    fn rendered(line: &str) -> String {
        let doc = parse_doc(&[SrcLine {
            no: 0,
            text: line.into(),
        }]);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, true);
        let d = a
            .diags
            .iter()
            .find(|d| d.sev == Sev::Error)
            .expect("an error");
        render(d, "f.vx", &doc)
    }

    #[test]
    fn the_caret_lines_up_with_escaped_control_characters() {
        let out = rendered("x = \"\u{1b}\u{9b}\" & nope");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], " 1 | x = \"\\u{1b}\\u{9b}\" & nope", "{out}");
        // `x = "` + two 6-character escapes + `" & `: 21 columns.
        assert_eq!(lines[2], format!("   | {}^^^^", " ".repeat(21)), "{out}");
    }

    #[test]
    fn the_caret_keeps_tabs_from_the_line() {
        let out = rendered("x = 1 +\tnope");
        assert_eq!(out.lines().nth(2), Some("   |        \t^^^^"), "{out}");
    }

    #[test]
    fn long_source_lines_are_shown_as_a_window_around_the_caret() {
        let line = format!(
            "x = 1 + {}nope + {}",
            "1 + ".repeat(300),
            "2 + ".repeat(300)
        );
        let (shown, caret) = underline(
            &line,
            line.find("nope").unwrap(),
            line.find("nope").unwrap() + 4,
        );
        assert!(shown.chars().count() <= 202, "{}", shown.len());
        assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
        let col = caret.find('^').unwrap();
        assert_eq!(&shown.chars().skip(col).take(4).collect::<String>(), "nope");
        assert_eq!(caret.trim_start(), "^^^^");
        // Short lines are unchanged.
        assert_eq!(
            underline("x = nope", 4, 8),
            ("x = nope".into(), "    ^^^^".into())
        );
    }

    #[test]
    fn the_window_keeps_the_caret_and_whole_escapes() {
        let line = format!("y = \"{}{}\" + nope", "a".repeat(300), "\u{1b}".repeat(60));
        let at = line.find("nope").unwrap();
        let (shown, caret) = underline(&line, at, at + 4);
        assert!(shown.chars().count() <= 202, "{}", shown.chars().count());
        let col = caret.find('^').expect("a caret");
        assert_eq!(caret[col..].trim_end(), "^^^^");
        assert_eq!(shown.chars().skip(col).take(4).collect::<String>(), "nope");
        // No escape is cut: every `\u{` is a whole `\u{1b}`.
        let body = shown.trim_start_matches('…').trim_end_matches('…');
        assert_eq!(
            body.matches("\\u{").count(),
            body.matches("\\u{1b}").count(),
            "{shown}"
        );
        assert!(
            !body.starts_with("u{") && !body.starts_with('{') && !body.starts_with("1b}"),
            "{shown}"
        );
    }
}
