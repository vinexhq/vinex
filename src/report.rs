//! Whole-file analysis for `check` and `calc`: errors, warnings, stale
//! annotations and the edits `calc` would make.

use crate::doc::{Annot, CellContent, Diag, Doc, Sev};
use crate::eval::Evaluator;
use crate::files::Edit;
use crate::value::{display, display_cell, Value};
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
            text: format!("{}  # => {new}", &line_text[a.code_end..].trim_end()),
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
        "{file}:{}:{}: {kind}[{}]: {}\n",
        d.line + 1,
        col_chars + 1,
        d.code,
        d.msg
    );
    if !line_text.trim().is_empty() {
        let n = format!("{}", d.line + 1);
        let pad = " ".repeat(n.len());
        let width = line_text
            .get(d.col.min(line_text.len())..(d.col + d.len).min(line_text.len()))
            .map(|s| s.chars().count())
            .unwrap_or(1)
            .max(1);
        s.push_str(&format!(" {n} | {line_text}\n"));
        s.push_str(&format!(
            " {pad} | {}{}\n",
            " ".repeat(col_chars),
            "^".repeat(width)
        ));
    }
    if let Some(h) = &d.hint {
        s.push_str(&format!("  hint: {h}\n"));
    }
    if let Some(n) = &d.name {
        if n.contains(", ") {
            s.push_str(&format!("  affects: {n}\n"));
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
