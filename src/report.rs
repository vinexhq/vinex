//! Whole-file analysis for `check` and `calc`: errors, warnings, stale
//! annotations and the edits `calc` would make.

use crate::doc::{Annot, CellContent, Diag, Doc, Sev, TableDecl};
use crate::eval::Evaluator;
use crate::files::{Edit, Kind};
use crate::value::{display, display_cell, escape_controls, ListErrors, Value};
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub struct Analysis {
    pub diags: Vec<Diag>,
    pub edits: Vec<Edit>,
    /// Annotations or computed cells that would change.
    pub changes: Vec<Change>,
}

/// An annotation or computed cell `calc` writes: the value or cell `name`,
/// at 0-based `line`, byte `col` (its `# =>`, or the cell's text) for `len`
/// bytes, `old` text (`None` when missing).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub name: String,
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub old: Option<String>,
    /// Empty when `calc` removes the annotation, which `removed` says why.
    pub new: String,
    pub removed: Option<&'static str>,
}

/// What a `stale-annotation` warning suggests, for `file` as given: one
/// command to paste (the path quoted for a shell when it needs it, and
/// `--markdown -` for Markdown read from stdin).
pub fn stale_hint(file: &str, markdown: bool) -> String {
    let arg = if file == "-" {
        if markdown { "--markdown -" } else { "-" }.to_string()
    } else if !file.is_empty()
        && !file.starts_with('~')
        && file.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || "_-./:@%+=,~".contains(c)
                // `\` separates a Windows path; no Windows shell reads it.
                || (cfg!(windows) && c == '\\')
        })
    {
        file.to_string()
    } else {
        format!("'{}'", file.replace('\'', "'\\''"))
    };
    format!("run `vinex calc {arg}`")
}

/// What a `stale-annotation` warning suggests on `surface`: on the command
/// line, [`stale_hint`]; for `vinex mcp`, the tool call, its file as given
/// (JSON-escaped).
pub fn stale_hint_on(surface: crate::commands::Surface, file: &str, markdown: bool) -> String {
    match surface {
        crate::commands::Surface::Cli => stale_hint(file, markdown),
        crate::commands::Surface::Mcp => {
            format!(
                "call vinex_calc with {{\"file\": {}}}",
                serde_json::json!(file)
            )
        }
    }
}

/// The `pragma` warning's message on `surface`.
pub fn pragma_message(surface: crate::commands::Surface) -> &'static str {
    match surface {
        crate::commands::Surface::Cli => "missing version line `# vinex 0.1`; `vinex calc` adds it",
        crate::commands::Surface::Mcp => "missing version line `# vinex 0.1`; vinex_calc adds it",
    }
}

impl Change {
    /// A stale annotation's message: `` `3` → `2` ``.
    pub fn stale_message(&self) -> String {
        if let Some(why) = self.removed {
            let old = self.old.as_deref().unwrap_or_default();
            return format!("`{old}` is removed: {why}");
        }
        format!(
            "`{}` → `{}`",
            self.old.as_deref().unwrap_or_default(),
            self.new
        )
    }
}

/// A stale annotation (§11.1) as a `stale-annotation` warning, in text,
/// naming its value or cell.
pub fn render_stale(c: &Change, file: &str, doc: &Doc, hint: &str) -> String {
    let msg = c.stale_message();
    layout(
        Sev::Warning,
        "stale-annotation",
        &msg,
        Some(hint),
        Some(c.place(file, doc)),
        Some(affects_line(&[&c.name])),
    )
}

impl Change {
    /// Where the annotation (or cell text) is, for text.
    pub fn place<'a>(&self, file: &'a str, doc: &'a Doc) -> Place<'a> {
        Place {
            file,
            line: self.line + 1,
            col: doc.file_col(self.line, self.col),
            text: doc.line_text.get(&self.line).map_or("", String::as_str),
            span: (self.col, self.col + self.len),
        }
    }
}

impl Analysis {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.sev == Sev::Error).count()
    }
    pub fn stale(&self) -> usize {
        self.changes.iter().filter(|c| c.old.is_some()).count()
    }
}

struct ErrorSink<'a> {
    ev: &'a Evaluator<'a>,
    seen: HashMap<(usize, usize, &'static str), usize>,
    diags: Vec<Diag>,
    /// The names each diagnostic affects, in order, and as a set.
    names: Vec<(Vec<String>, HashSet<String>)>,
    static_lines: HashSet<(usize, usize)>,
}

impl<'a> ErrorSink<'a> {
    /// Notes `v` if it is an error; `name` names what holds it (built only
    /// then: most values aren't errors).
    fn report(&mut self, v: &Value, name: impl FnOnce() -> String, fallback_line: usize) {
        let Value::Error(e) = v else { return };
        let name = &name();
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
            let (list, set) = &mut self.names[i];
            if set.insert(name.to_string()) {
                list.push(name.to_string());
            }
            return;
        }
        self.seen.insert(key, self.diags.len());
        self.names
            .push((vec![name.to_string()], HashSet::from([name.to_string()])));
        self.diags.push(Diag {
            sev: Sev::Error,
            code: e.code.into(),
            msg: e.msg.clone(),
            hint: e.hint.clone(),
            line,
            col,
            len,
            name: None,
        });
    }

    /// An error found without evaluating (`unknown-name`, a static `ref`,
    /// §12.1), unless
    /// evaluation reported it already: it is in the formula `d.name` names
    /// (none for a function body).
    fn found(&mut self, d: Diag) {
        // `unknown-name`, a static `ref`, or a reference past the sheet's
        // `parse` (§12.1).
        let code = match d.code.as_str() {
            "ref" => "ref",
            "parse" => "parse",
            _ => "unknown-name",
        };
        let key = (d.line, d.col, code);
        let i = match self.seen.get(&key) {
            Some(&i) => i,
            None => {
                self.seen.insert(key, self.diags.len());
                self.names.push((Vec::new(), HashSet::new()));
                self.diags.push(d.clone());
                self.diags.len() - 1
            }
        };
        if let Some(name) = d.name {
            let (list, set) = &mut self.names[i];
            if set.insert(name.clone()) {
                list.push(name);
            }
        }
    }

    /// The diagnostics, each naming everything it affects.
    fn finish(mut self) -> Vec<Diag> {
        for (d, (names, _)) in self.diags.iter_mut().zip(self.names) {
            d.name = (!names.is_empty()).then(|| names.join(", "));
        }
        self.diags
    }
}

fn annotate(name: &str, a: &Annot, new: &str, line_text: &str, out: &mut Analysis) {
    if a.existing.as_deref() == Some(new) {
        return;
    }
    out.changes.push(Change {
        name: name.to_string(),
        line: a.line,
        col: a.at.unwrap_or(a.code_end),
        len: a
            .at
            .map_or(1, |k| line_text.get(k..).map_or(1, |t| t.trim_end().len())),
        old: a.existing.clone(),
        new: new.to_string(),
        removed: None,
    });
    match a.at {
        Some(k) => out.edits.push(Edit {
            line: a.line,
            start: k,
            end: line_text.len(),
            text: format!("# => {new}"),
            kind: Kind::Replace,
        }),
        None => out.edits.push(Edit {
            line: a.line,
            start: a.code_end,
            end: line_text.len(),
            text: format!("{}  # => {new}", line_text[a.code_end..].trim_end()),
            kind: Kind::Replace,
        }),
    }
}

/// A per-row override of a computed column (§9.4): cell `name`, its `=` at
/// 0-based `line`, byte `col`, the formula as written, the cell's value and
/// what the column's formula gives in that row.
pub struct Override {
    pub name: String,
    pub line: usize,
    pub col: usize,
    pub formula: String,
    pub value: Value,
    pub column_value: Value,
}

/// Every per-row override in `doc`, in file order (`check --overrides`).
pub fn overrides(doc: &Doc, ev: &Evaluator) -> Vec<Override> {
    let mut out = Vec::new();
    for (t, table) in doc.tables.iter().enumerate() {
        for (c, col) in table.cols.iter().enumerate() {
            if col.formula.is_none() {
                continue;
            }
            for (r, row) in table.rows.iter().enumerate() {
                let cell = &row[c];
                let CellContent::Formula(_, src) = &cell.content else {
                    continue;
                };
                if crate::limits::exceeded().is_some() {
                    return out;
                }
                let Some(column_value) = ev.column_formula_value(t, r, c) else {
                    continue;
                };
                let raw = doc.line_text.get(&cell.line).map_or("", String::as_str);
                let raw = raw.get(cell.start..cell.end).unwrap_or("");
                out.push(Override {
                    name: format!("{}[{}].{}", table.name, r + 1, col.name),
                    line: cell.line,
                    col: cell.start + raw.len() - raw.trim_start().len(),
                    formula: doc.sources[*src].text.trim().to_string(),
                    value: ev.cell(t, r, c),
                    column_value,
                });
            }
        }
    }
    out.sort_by_key(|o| (o.line, o.col));
    out
}

/// Removes the annotation `a` (`calc`), with the spaces before it: it is
/// in a place no annotation goes (§11.1), as `why` says.
fn unannotate(name: &str, a: &Annot, why: &'static str, line_text: &str, out: &mut Analysis) {
    let Some(at) = a.at else { return };
    let k = crate::doc::annot_cut(line_text).map_or(at, |c| c.min(at));
    out.changes.push(Change {
        name: name.to_string(),
        line: a.line,
        col: k,
        len: line_text.get(k..).map_or(1, |t| t.trim_end().len()),
        old: a.existing.clone(),
        new: String::new(),
        removed: Some(why),
    });
    out.edits.push(Edit {
        line: a.line,
        start: line_text[..k].trim_end().len(),
        end: line_text.len(),
        text: String::new(),
        kind: Kind::Replace,
    });
}

/// Text for a computed cell, padded to the existing width when it fits
/// (display width, as `fmt` pads, §14.7).
pub fn cell_text(old: &str, new: &str, right: bool) -> String {
    let width = crate::text::width(old);
    let len = crate::text::width(new);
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

/// The edit writing `new` in cell `c` of row `r`, padded to the cell's
/// width when it fits. The last cell of a row with no closing pipe gets no
/// trailing space: completing the row adds ` |` after it.
pub fn cell_edit(table: &TableDecl, r: usize, c: usize, line_text: &str, new: &str) -> Edit {
    let cell = &table.rows[r][c];
    let raw = &line_text[cell.start..cell.end];
    let mut text = cell_text(raw, new, table.cols[c].right);
    let shape = &table.shapes[r];
    if !shape.closed && c + 1 == shape.present {
        text.truncate(text.trim_end().len());
    }
    Edit {
        line: cell.line,
        start: cell.start,
        end: cell.end,
        text,
        kind: Kind::Replace,
    }
}

/// The edit that completes row `r` of `table` (§9.1): the cells missing from
/// its text, each ` {text} |` with `text(c)` for column `c`, and a closing
/// pipe if the row has none. `None` when the row is already complete.
pub fn complete_row(table: &TableDecl, r: usize, text: impl Fn(usize) -> String) -> Option<Edit> {
    let shape = &table.shapes[r];
    let n = table.cols.len();
    if shape.present >= n && shape.closed {
        return None;
    }
    let mut out = String::new();
    if !shape.closed {
        out.push_str(" |");
    }
    for c in shape.present..n {
        out.push_str(&format!(" {} |", text(c)));
    }
    Some(Edit {
        line: table.rows[r][0].line,
        start: shape.at,
        end: shape.end,
        text: out,
        kind: Kind::Replace,
    })
}

/// The static errors `check` reports (§12.1), without evaluating: the
/// document's, and those found by resolving names (`unknown-name`, …), in
/// file order, once per code and place.
pub fn static_errors(doc: &Doc, ev: &Evaluator) -> Vec<Diag> {
    let mut errors: Vec<Diag> = doc
        .diags
        .iter()
        .filter(|d| d.sev == Sev::Error)
        .cloned()
        .collect();
    let mut seen: HashSet<(usize, usize, String)> = errors
        .iter()
        .map(|d| (d.line, d.col, d.code.clone()))
        .collect();
    for d in crate::resolve::check_with(doc, ev.shadowed()) {
        if d.sev == Sev::Error && seen.insert((d.line, d.col, d.code.clone())) {
            errors.push(d);
        }
    }
    errors.sort_by_key(|d| (d.line, d.col));
    errors
}

pub fn analyze(doc: &Doc, ev: &Evaluator, markdown: bool) -> Analysis {
    analyze_with(doc, ev, markdown, true)
}

/// [`analyze`] for the stale-annotation check of `get`, `eval`, `set` and
/// `inputs`: annotations `calc` would add aren't made, so a value nothing
/// annotates is never shown (a huge one would run out of memory).
pub fn analyze_stale(doc: &Doc, ev: &Evaluator, markdown: bool) -> Analysis {
    analyze_with(doc, ev, markdown, false)
}

fn analyze_with(doc: &Doc, ev: &Evaluator, markdown: bool, new_annotations: bool) -> Analysis {
    let mut out = Analysis::default();
    let static_lines: HashSet<(usize, usize)> = doc
        .diags
        .iter()
        .filter(|d| d.sev == Sev::Error)
        .map(|d| (d.line, d.col))
        .collect();
    let mut sink = ErrorSink {
        ev,
        seen: HashMap::new(),
        diags: Vec::new(),
        names: Vec::new(),
        static_lines,
    };
    let text = |l: usize| doc.line_text.get(&l).map(|s| s.as_str()).unwrap_or("");

    // Out of a resource (§14.6), the analysis stops where it is: the file
    // fails with that one error.
    let out_of = || crate::limits::exceeded().is_some();
    for (i, decl) in doc.values.iter().enumerate() {
        if out_of() {
            return out;
        }
        let v = ev.value(i);
        sink.report(&v, || decl.name.clone(), decl.line);
        if decl.expr.is_ok() {
            let why = "an annotation goes on the last line of a declaration";
            for a in &decl.stray {
                unannotate(&decl.name, a, why, text(a.line), &mut out);
            }
        }
        if decl.is_literal() {
            let why = "a literal input isn't annotated";
            unannotate(
                &decl.name,
                &decl.annot,
                why,
                text(decl.annot.line),
                &mut out,
            );
        } else if decl.expr.is_ok() && (new_annotations || decl.annot.existing.is_some()) {
            annotate(
                &decl.name,
                &decl.annot,
                &display(&v, &ev.reg),
                text(decl.annot.line),
                &mut out,
            );
        }
    }
    // A list holding an error at any depth, in a value or a cell, counts
    // like a table holding an error cell (§14.4). Each list is looked
    // through once; another value or cell holding it is named by the path
    // to it.
    let mut lists = ListErrors::default();
    for (i, decl) in doc.values.iter().enumerate() {
        if out_of() {
            return out;
        }
        let v = ev.value(i);
        for (name, e) in lists.find(&v, &decl.name) {
            sink.report(&e, || name, decl.line);
        }
    }
    for (t, table) in doc.tables.iter().enumerate() {
        for (r, row) in table.rows.iter().enumerate() {
            if out_of() {
                return out;
            }
            let present = table.shapes[r].present;
            let mut written = false;
            let mut missing = vec![String::new(); row.len()];
            for (c, cell) in row.iter().enumerate() {
                let v = ev.cell(t, r, c);
                let name = || format!("{}[{}].{}", table.name, r + 1, table.cols[c].name);
                sink.report(&v, name, cell.line);
                if matches!(v, Value::List(_)) {
                    for (n, e) in lists.find(&v, &name()) {
                        sink.report(&e, || n, cell.line);
                    }
                }
                if let CellContent::Output(old) = &cell.content {
                    // Only a written value can be stale.
                    if !new_annotations && (c >= present || old.is_empty()) {
                        continue;
                    }
                    let new = display_cell(&v, &ev.reg, t);
                    let raw = text(cell.line).get(cell.start..cell.end).unwrap_or("");
                    let col = cell.start + raw.len() - raw.trim_start().len();
                    let change = |old: Option<String>| Change {
                        name: name(),
                        line: cell.line,
                        col,
                        len: raw.trim().len(),
                        old,
                        new: new.clone(),
                        removed: None,
                    };
                    if c >= present {
                        if !new.is_empty() {
                            out.changes.push(change(None));
                            missing[c] = new;
                            written = true;
                        }
                    } else if old != &new {
                        written = true;
                        out.changes
                            .push(change((!old.is_empty()).then(|| old.clone())));
                        out.edits
                            .push(cell_edit(table, r, c, text(cell.line), &new));
                    }
                }
            }
            if written {
                out.edits
                    .extend(complete_row(table, r, |c| missing[c].clone()));
            }
        }
    }
    for (g, grid) in doc.grids.iter().enumerate() {
        for ((row, col), (r, cell)) in &grid.cells {
            if out_of() {
                return out;
            }
            let v = ev.grid_cell(g, *row, *col);
            sink.report(&v, || format!("{}.{r}", grid.name), grid.line);
            let name = || format!("{}.{r}", grid.name);
            if matches!(v, Value::List(_)) {
                for (n, e) in lists.find(&v, &name()) {
                    sink.report(&e, || n, grid.line);
                }
            }
            match (&cell.annot, &cell.content) {
                (Some(a), CellContent::Formula(Ok(_), _))
                    if new_annotations || a.existing.is_some() =>
                {
                    annotate(&name(), a, &display(&v, &ev.reg), text(a.line), &mut out);
                }
                // A cell's written value is visible: like a literal input.
                (Some(a), CellContent::Lit(_) | CellContent::Blank) => {
                    let why = "a literal input isn't annotated";
                    unannotate(&name(), a, why, text(a.line), &mut out);
                }
                _ => {}
            }
        }
    }
    let mut warnings = Vec::new();
    let found = crate::resolve::check_with(doc, ev.shadowed());
    if out_of() {
        return out;
    }
    for d in found {
        match d.sev {
            Sev::Error => sink.found(d),
            Sev::Warning => warnings.push(d),
        }
    }
    // Warnings evaluation raised (`convention`, §12.1), where each started;
    // the text is made once per unit pair.
    let mut texts: HashMap<(String, String), (String, String)> = HashMap::new();
    for w in ev.warnings() {
        let (src, span) = w.origin;
        let (line, col) = ev.source(src).loc(span.0);
        let (msg, hint) = match texts.get(&(w.cal.clone(), w.fixed.clone())) {
            Some(t) => t.clone(),
            None => {
                let t = ev.warning_text(&w);
                texts.insert((w.cal.clone(), w.fixed.clone()), t.clone());
                t
            }
        };
        warnings.push(Diag {
            sev: Sev::Warning,
            code: w.code.into(),
            msg,
            hint: Some(hint),
            line,
            col,
            len: span.1.saturating_sub(span.0).max(1),
            name: None,
        });
    }
    out.diags = doc.diags.clone();
    out.diags.extend(sink.finish());
    out.diags.extend(warnings);
    out.diags.extend(crate::lookalike::check(doc));
    if !doc.pragma && !markdown && doc.refused.is_none() {
        out.diags.push(Diag {
            sev: Sev::Warning,
            code: "pragma".into(),
            msg: pragma_message(crate::commands::Surface::Cli).into(),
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
            kind: Kind::Insert,
        });
    }
    // A line with a character refused anywhere (§4.2) is an error `calc`
    // doesn't repair by rewriting the line: a person sees it and fixes it.
    let mut refused: HashMap<usize, bool> = HashMap::new();
    let mut blocked = |l: usize| {
        *refused
            .entry(l)
            .or_insert_with(|| crate::text::refused_anywhere(text(l)).is_some())
    };
    out.edits
        .retain(|e| e.kind == Kind::Insert || !blocked(e.line));
    out.changes.retain(|c| !blocked(c.line));
    out.diags.sort_by_key(|d| (d.line, d.col));
    out.changes.sort_by_key(|c| c.line);
    out
}

/// The most characters of a source line shown in a message.
const SHOWN: usize = 200;

/// Printable ASCII, each character as a string.
const ASCII_SHOWN: [&str; 95] = [
    " ", "!", "\"", "#", "$", "%", "&", "'", "(", ")", "*", "+", ",", "-", ".", "/", "0", "1", "2",
    "3", "4", "5", "6", "7", "8", "9", ":", ";", "<", "=", ">", "?", "@", "A", "B", "C", "D", "E",
    "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X",
    "Y", "Z", "[", "\\", "]", "^", "_", "`", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k",
    "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "{", "|", "}", "~",
];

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
        if c == ' ' || c.is_ascii_graphic() {
            return ASCII_SHOWN[c as usize - 0x20].into();
        }
        let mut b = [0; 4];
        match escape_controls(c.encode_utf8(&mut b)) {
            std::borrow::Cow::Borrowed(_) => String::from(c).into(),
            std::borrow::Cow::Owned(e) => e.into(),
        }
    };
    let width = |c: char| -> usize {
        // Printable ASCII is shown as itself: the common case, kept cheap
        // for a file with many diagnostics on long lines.
        if c == ' ' || c.is_ascii_graphic() {
            return 1;
        }
        let mut b = [0; 4];
        match escape_controls(c.encode_utf8(&mut b)) {
            std::borrow::Cow::Borrowed(_) => crate::text::display_width(c),
            std::borrow::Cow::Owned(e) => e.len(),
        }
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
            caret.extend(std::iter::repeat_n(' ', width(c)));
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
            let mut pad = String::new();
            for c in escape_each(p).chars() {
                if c == '\t' {
                    pad.push('\t');
                } else {
                    pad.extend(std::iter::repeat_n(' ', crate::text::display_width(c)));
                }
            }
            pad
        })
        .unwrap_or_default();
    let width = text
        .get(start..end)
        .map(|t| escape_each(t).chars().map(crate::text::display_width).sum())
        .unwrap_or(1)
        .max(1);
    caret.push_str(&"^".repeat(width));
    (escape_each(text), caret)
}

/// `s` with every character [`crate::text::is_escaped`] shown as its
/// escape, each on its own: a source line is cut and measured character by
/// character, so an emoji's joiner is escaped too.
fn escape_each(s: &str) -> String {
    s.chars()
        .map(|c| {
            if crate::text::is_escaped(c) {
                crate::text::escaped_char(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// A source line for a message, escaped and cut to 200 characters.
pub fn shown_line(text: &str) -> String {
    underline(text, 0, 0).0
}

/// The 1-based column, in characters, of byte `col` of `text`.
pub fn char_col(text: &str, col: usize) -> usize {
    text.get(..col.min(text.len()))
        .map_or(0, |s| s.chars().count())
        + 1
}

/// Compiler-style text (§12.3).
pub fn render(d: &Diag, file: &str, doc: &Doc) -> String {
    let text = doc.line_text.get(&d.line).map_or("", String::as_str);
    render_on(d, file, text, doc.file_col(d.line, d.col))
}

/// Like [`render`], for a diagnostic on the source line `line_text`, at the
/// 1-based file column `col`.
pub fn render_on(d: &Diag, file: &str, line_text: &str, col: usize) -> String {
    // A look-alike warning's names are in its message already.
    let lists_names = matches!(d.code.as_str(), "confusable-name" | "case-name");
    let affects = d
        .name
        .as_ref()
        .filter(|n| !lists_names && n.contains(", "))
        .map(|n| affects(n));
    let at = Place {
        file,
        line: d.line + 1,
        col,
        text: line_text,
        span: (d.col, d.col + d.len),
    };
    layout(d.sev, &d.code, &d.msg, d.hint.as_deref(), Some(at), affects)
}

/// Where a diagnostic is, for its text (§12.3).
pub struct Place<'a> {
    /// The file as given, or a command-line expression's label (`<expr>`).
    pub file: &'a str,
    /// 1-based line and column (in characters).
    pub line: usize,
    pub col: usize,
    /// The source line, and the bytes of it underlined.
    pub text: &'a str,
    pub span: (usize, usize),
}

/// One diagnostic in the layout every command prints (§12.3):
///
/// ```text
/// <file>:<line>:<col>: <severity>[<code>]: <message>
///  <line> | <source line>
///  <pad>  | <caret under the span>
///   hint: <hint>
///   affects: <names>
/// ```
///
/// Without a place, the first line is `<severity>[<code>]: <message>`; the
/// source line is left out when blank, `hint` and `affects` when `None`.
pub fn layout(
    sev: Sev,
    code: &str,
    msg: &str,
    hint: Option<&str>,
    at: Option<Place>,
    affects: Option<String>,
) -> String {
    let kind = if sev == Sev::Error {
        "error"
    } else {
        "warning"
    };
    let mut s = match &at {
        Some(p) => format!(
            "{}:{}:{}: {kind}[{code}]: {}\n",
            escape_controls(p.file),
            p.line,
            p.col,
            escape_controls(msg)
        ),
        None => format!("{kind}[{code}]: {}\n", escape_controls(msg)),
    };
    if let Some(p) = at.filter(|p| !p.text.trim().is_empty()) {
        let n = p.line.to_string();
        let pad = " ".repeat(n.len());
        let (shown, caret) = underline(p.text, p.span.0, p.span.1);
        s.push_str(&format!(" {n} | {shown}\n"));
        s.push_str(&format!(" {pad} | {caret}\n"));
    }
    if let Some(h) = hint {
        s.push_str(&format!("  hint: {}\n", escape_controls(h)));
    }
    if let Some(a) = affects {
        s.push_str(&format!("  {a}\n"));
    }
    s
}

/// What a diagnostic affects, from its comma-separated names.
fn affects(names: &str) -> String {
    let names: Vec<&str> = names.split(", ").collect();
    affects_line(&names)
}

/// What a diagnostic affects (§12.3): the values and cells it names, the
/// first 20, then how many more (a computed column can have millions).
pub fn affects_line<S: AsRef<str>>(names: &[S]) -> String {
    let shown: Vec<&str> = names
        .iter()
        .take(AFFECTS_SHOWN)
        .map(AsRef::as_ref)
        .collect();
    affects_line_of(&shown, names.len())
}

/// The most names an `affects:` line shows.
pub const AFFECTS_SHOWN: usize = 20;

/// [`affects_line`] from the names shown (the first 20 at most) and how
/// many there are in all.
pub fn affects_line_of<S: AsRef<str>>(shown: &[S], total: usize) -> String {
    let shown: Vec<&str> = shown
        .iter()
        .take(AFFECTS_SHOWN)
        .map(AsRef::as_ref)
        .collect();
    let mut s = format!("affects: {}", escape_controls(&shown.join(", ")));
    if total > shown.len() {
        let more = crate::num::group_thousands(&(total - shown.len()).to_string());
        s.push_str(&format!(" and {more} more"));
    }
    s
}

pub fn diag_json(d: &Diag, file: &str, doc: &Doc, caps: bool) -> serde_json::Value {
    diag_json_on(d, file, doc.file_col(d.line, d.col), caps)
}

/// Like [`diag_json`], at the 1-based file column `col`. Text fields show
/// control and invisible characters escaped, as text output does; the file
/// name is exact (§14.3). With `caps` (MCP), `names` keeps its first
/// [`LIST_CAP`](crate::commands::LIST_CAP) and counts the rest in
/// `names_omitted` (§15.4).
pub fn diag_json_on(d: &Diag, file: &str, col: usize, caps: bool) -> serde_json::Value {
    let all = d.name.as_deref().map(|n| n.split(", "));
    let total = all.clone().map_or(0, Iterator::count);
    let (shown, left) = crate::commands::cap(total, caps);
    let names: Vec<&str> = all.map_or(Vec::new(), |n| n.take(shown).collect());
    let mut j = json!({
        "severity": if d.sev == Sev::Error { "error" } else { "warning" },
        "code": d.code,
        "message": escape_controls(&d.msg),
        "hint": d.hint.as_deref().map(escape_controls),
        "file": file,
        "line": d.line + 1,
        "col": col,
        "names": names,
        "cause": [],
        "cause_omitted": 0,
    });
    if left > 0 {
        j["names_omitted"] = json!(left);
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::doc::{parse_doc, SrcLine};

    #[test]
    fn the_calc_hint_quotes_a_path_only_where_a_shell_would_change_it() {
        // `~` expands only at the start of a word; Windows paths have
        // `\` and short names like `RUNNER~1`.
        assert_eq!(
            stale_hint("d/RUNNER~1/a.vx", false),
            "run `vinex calc d/RUNNER~1/a.vx`"
        );
        assert_eq!(stale_hint("~a.vx", false), "run `vinex calc '~a.vx'`");
        assert_eq!(
            stale_hint("it's.vx", false),
            "run `vinex calc 'it'\\''s.vx'`"
        );
        let windows = r"C:\Users\a.vx";
        let expected = if cfg!(windows) {
            format!("run `vinex calc {windows}`")
        } else {
            format!("run `vinex calc '{windows}'`")
        };
        assert_eq!(stale_hint(windows, false), expected);
    }

    #[test]
    fn a_look_alike_warning_lists_its_names_in_its_message_only() {
        // Its `name` is for JSON; the message already lists them, and they
        // aren't values it affects.
        let lines = [
            SrcLine::new(0, "price = 1"),
            SrcLine::new(1, "pr\u{456}ce = 2"),
        ];
        let doc = parse_doc(&lines);
        let a = analyze(&doc, &Evaluator::new(&doc), false);
        let d = a
            .diags
            .iter()
            .find(|d| d.code == "confusable-name")
            .unwrap();
        assert_eq!(d.name.as_deref(), Some("pr\u{456}ce, price"));
        let text = render(d, "f.vx", &doc);
        assert!(!text.contains("affects"), "{text}");
    }

    /// What `calc` would change in `src`: (0-based line, old, new).
    fn changes_of(src: &str) -> Vec<(usize, Option<String>, String)> {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, true);
        a.changes
            .into_iter()
            .map(|c| (c.line, c.old, c.new))
            .collect()
    }

    #[test]
    fn a_list_of_literals_is_a_literal_input() {
        assert_eq!(changes_of("lst = [1, -2, \"a\", [3 USD, 2026-01-01]]"), []);
        assert_eq!(changes_of("lst = [1, 1 + 1]"), [(0, None, "[1, 2]".into())]);
    }

    /// `src` after `calc`'s edits (no line inserted).
    fn calc_of(src: &str) -> String {
        let mut lines: Vec<String> = src.lines().map(String::from).collect();
        let srcl: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&srcl);
        let ev = Evaluator::new(&doc);
        let mut edits = analyze(&doc, &ev, true).edits;
        edits.sort_by_key(|e| std::cmp::Reverse((e.line, e.start)));
        for e in edits {
            lines[e.line].replace_range(e.start..e.end, &e.text);
        }
        lines.join("\n")
    }

    #[test]
    fn an_annotation_on_a_literal_input_is_stale_and_removed_with_its_spaces() {
        let src = "lit = 5  # => 4\nneg = -2 USD # note  # => 1\nok = 3";
        assert_eq!(
            changes_of(src),
            [
                (0, Some("4".into()), String::new()),
                (1, Some("1".into()), String::new())
            ]
        );
        assert_eq!(calc_of(src), "lit = 5\nneg = -2 USD # note\nok = 3");
    }

    #[test]
    fn an_annotation_on_a_line_other_than_the_last_is_stale_and_removed() {
        let src = "x = 1 +  # => 99\n    2\nlit = 5  # => 4";
        assert_eq!(
            changes_of(src),
            [
                (0, Some("99".into()), String::new()),
                (1, None, "3".into()),
                (2, Some("4".into()), String::new())
            ]
        );
        assert_eq!(calc_of(src), "x = 1 +\n    2  # => 3\nlit = 5");
        assert_eq!(changes_of(&calc_of(src)), []);
    }

    #[test]
    fn an_annotation_on_a_grid_literal_cell_is_stale_and_removed() {
        let src = "grid g\n  A1: 5  # => 4\n  A2: Revenue  # note  # => 9\n  A3:  # => 1\n  B1: = A1  # => 4";
        assert_eq!(
            changes_of(src),
            [
                (1, Some("4".into()), String::new()),
                (2, Some("9".into()), String::new()),
                (3, Some("1".into()), String::new()),
                (4, Some("4".into()), "5".into())
            ]
        );
        assert_eq!(
            calc_of(src),
            "grid g\n  A1: 5\n  A2: Revenue  # note\n  A3:\n  B1: = A1  # => 5"
        );
    }

    #[test]
    fn an_override_is_listed_when_its_column_formula_does_not_parse() {
        let src = "table t\n| a | b = a + |\n| - | - |\n| 1 | = 5 |";
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let found = overrides(&doc, &ev);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].formula.as_str()),
            ("t[1].b", "5")
        );
        let Value::Error(e) = &found[0].column_value else {
            panic!("{:?}", found[0].column_value)
        };
        assert_eq!(e.code, "parse");
    }

    #[test]
    fn a_line_holding_only_a_comment_has_no_annotation() {
        // Inside a declaration, or after it: an ordinary comment.
        let src = "x = SUM([1,\n  # => 5\n  2])  # => 3\ny = 1 +\n    2  # => 3\n    # => 9";
        assert_eq!(changes_of(src), []);
    }

    #[test]
    fn removing_an_annotation_leaves_no_annotation_behind_it() {
        // Cut only at the last marker, the earlier `# =>` would become the
        // annotation, and a second calc would remove it too.
        let src = "lit = 5  # n  # => 1  (old)  # => 4\nx = 1 +  # a  # => 2  # => 9\n  2";
        assert_eq!(calc_of(src), "lit = 5  # n\nx = 1 +  # a\n  2  # => 3");
        assert_eq!(changes_of(&calc_of(src)), []);
    }

    #[test]
    fn ascii_shown_is_printable_ascii() {
        for (i, s) in ASCII_SHOWN.iter().enumerate() {
            assert_eq!(*s, char::from(0x20 + i as u8).to_string());
        }
    }

    fn rendered(line: &str) -> String {
        let doc = parse_doc(&[SrcLine::new(0, line)]);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, true);
        let d = a
            .diags
            .iter()
            .find(|d| d.sev == Sev::Error)
            .expect("an error");
        render(d, "f.vx", &doc)
    }

    /// The error diagnostics `check` gives for `lines`, rendered.
    fn errors(lines: &[&str]) -> Vec<String> {
        let lines: Vec<SrcLine> = lines
            .iter()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, *l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        analyze(&doc, &ev, true)
            .diags
            .iter()
            .filter(|d| d.sev == Sev::Error)
            .map(|d| render(d, "f.vx", &doc))
            .collect()
    }

    #[test]
    fn a_cycle_is_reported_once_with_what_it_affects() {
        assert_eq!(
            errors(&["b = a + 1", "a = IFERROR(b, 0)", "c = ISERROR(a)"]),
            ["f.vx:1:5: error[cycle]: circular dependency: b → a → b\n \
              1 | b = a + 1\n   |     ^^^^^\n  affects: b, a, c\n"]
        );
        let cells = errors(&[
            "x = t[1].c",
            "table t",
            "| a | c = c + a |",
            "| - | - |",
            "| 1 | |",
            "| 2 | |",
        ]);
        assert_eq!(cells.len(), 1, "{cells:?}");
        assert!(
            cells[0].ends_with("  affects: x, t[1].c, t[2].c\n"),
            "{}",
            cells[0]
        );
    }

    #[test]
    fn an_unknown_name_is_reported_wherever_it_is_and_once() {
        assert_eq!(
            errors(&[
                "x = IF(false, nosuch, 1)",
                "y = IFERROR(nosuch, 0)",
                "z = y"
            ]),
            [
                "f.vx:1:15: error[unknown-name]: unknown name `nosuch`\n \
                 1 | x = IF(false, nosuch, 1)\n   |               ^^^^^^\n",
                "f.vx:2:13: error[unknown-name]: unknown name `nosuch`\n \
                 2 | y = IFERROR(nosuch, 0)\n   |             ^^^^^^\n  affects: y, z\n",
            ]
        );
    }

    #[test]
    fn a_function_body_condition_over_a_parameter_warns_when_evaluated() {
        let lines: Vec<SrcLine> = [
            "seats = 1",
            "table c",
            "| seats |",
            "| - |",
            "| 2 |",
            "fn f(p) = ROWS(p where seats > 0) + ROWS(p where seats > 1)",
            "fn g(p) = ROWS(p where seats > 0)",
            "x = f(c) + f(c)",
        ]
        .iter()
        .enumerate()
        .map(|(no, l)| SrcLine::new(no, *l))
        .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let warnings: Vec<String> = analyze(&doc, &ev, true)
            .diags
            .iter()
            .filter(|d| d.code == "shadowed-name")
            .map(|d| format!("{}:{} {}", d.line + 1, d.col + 1, d.msg))
            .collect();
        // Once for `f` (not for `g`, never called), at the first place.
        assert_eq!(
            warnings,
            ["6:24 `seats` here is a column of the row being tested, not the top-level `seats`"]
        );
    }

    #[test]
    fn a_warning_in_the_cells_of_one_column_is_reported_once() {
        // The column's formula, and a cell formula in each row (review N1).
        let lines: Vec<SrcLine> = [
            "price = 1",
            "table t",
            "| price | b = price * 2 | c |",
            "| - | - | - |",
            "| 1 | | =price + 1 |",
            "| 2 | | =price + 2 |",
            "| 3 | =7 | =price + 3 |",
        ]
        .iter()
        .enumerate()
        .map(|(no, l)| SrcLine::new(no, *l))
        .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let warnings: Vec<String> = analyze(&doc, &ev, true)
            .diags
            .iter()
            .filter(|d| d.code == "shadowed-name")
            .map(|d| render(d, "f.vx", &doc))
            .collect();
        assert_eq!(warnings.len(), 2, "{warnings:#?}");
        // The third row's `b` is its own formula.
        assert!(warnings[0].starts_with("f.vx:3:15: "), "{}", warnings[0]);
        assert!(
            warnings[0].ends_with("  affects: t[1].b, t[2].b\n"),
            "{}",
            warnings[0]
        );
        assert!(warnings[1].starts_with("f.vx:5:10: "), "{}", warnings[1]);
        assert!(
            warnings[1].ends_with("  affects: t[1].c, t[2].c, t[3].c\n"),
            "{}",
            warnings[1]
        );
    }

    #[test]
    fn affects_names_values_and_cells_at_most_20_then_how_many_more() {
        let names = |n: usize| (0..n).map(|i| format!("v{i}")).collect::<Vec<_>>();
        let first20 = names(20).join(", ");
        assert_eq!(
            affects(&names(20).join(", ")),
            format!("affects: {first20}")
        );
        assert_eq!(
            affects(&names(100).join(", ")),
            format!("affects: {first20} and 80 more")
        );
        assert_eq!(affects("x, t[1].c, t[2].c"), "affects: x, t[1].c, t[2].c");
        let cells: Vec<String> = (1..=100_000).map(|r| format!("t[{r}].b")).collect();
        assert!(affects(&cells.join(", ")).ends_with(", t[20].b and 99,980 more"));
    }

    #[test]
    fn the_caret_lines_up_with_escaped_control_characters() {
        // Raw control characters are parse errors (§4.4), but a line with
        // one is still shown, escaped.
        let line = "x = \"\u{1b}\u{9b}\" & nope";
        let at = line.find("nope").unwrap();
        let (shown, caret) = underline(line, at, at + 4);
        assert_eq!(shown, "x = \"\\u{1b}\\u{9b}\" & nope");
        // `x = "` + two 6-character escapes + `" & `: 21 columns.
        assert_eq!(caret, format!("{}^^^^", " ".repeat(21)));
    }

    #[test]
    fn a_source_line_shows_every_joiner_escaped_and_the_caret_lines_up() {
        // A source line is shown character by character: an emoji's joiner
        // is escaped too, so the caret can't drift.
        let line = "x = \"\u{1f468}\u{200d}\u{1f469}\" & nope";
        let at = line.find("nope").unwrap();
        let (shown, caret) = underline(line, line.find('\u{200d}').unwrap() + 3, at + 4);
        assert_eq!(shown, "x = \"\u{1f468}\\u{200d}\u{1f469}\" & nope");
        // `x = "` + a wide emoji (2 columns) + the 8-character escape.
        assert_eq!(caret.find('^'), Some(5 + 2 + 8), "{caret:?}");
        let (_, caret) = underline(line, at, at + 4);
        assert_eq!(caret, format!("{}^^^^", " ".repeat(21)));
    }

    #[test]
    fn the_caret_lines_up_under_wide_and_combining_characters() {
        // `é` written `e` + U+0301 takes one column; a CJK character two.
        let line = "x = \"cafe\u{301}\" & (1/0)";
        let at = line.find("1/0").unwrap();
        assert_eq!(
            underline(line, at, at + 3).1,
            format!("{}^^^", " ".repeat(14))
        );
        let line = "名前 = \"日本\" & (1/0)";
        let at = line.find("1/0").unwrap();
        assert_eq!(
            underline(line, at, at + 3).1,
            format!("{}^^^", " ".repeat(17))
        );
        // The span's own width: two wide characters are four carets.
        let at = line.find("日本").unwrap();
        assert_eq!(
            underline(line, at, at + 6).1,
            format!("{}^^^^", " ".repeat(8))
        );
        // A long line is cut by display width too.
        let long = format!("{}{line}", "日".repeat(300));
        let at = long.find("1/0").unwrap();
        let (shown, caret) = underline(&long, at, at + 3);
        let col = caret.find('^').unwrap();
        let width: usize = shown
            .chars()
            .scan(0, |w, c| {
                let r = *w;
                *w += crate::text::display_width(c);
                Some((r, c))
            })
            .find(|&(_, c)| c == '1')
            .map(|(w, _)| w)
            .unwrap();
        assert_eq!(col, width, "{shown}\n{caret}");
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

    fn calc(src: &str) -> String {
        let file = crate::files::from_text(std::path::Path::new("t.vx"), src, false);
        let doc = parse_doc(&file.units[0].lines);
        let ev = Evaluator::new(&doc);
        crate::files::apply(&file, &analyze(&doc, &ev, false).edits).unwrap()
    }

    #[test]
    fn calc_leaves_a_line_with_a_refused_character_for_a_person_to_fix() {
        // Rewriting the annotation or the cell would make the error go away
        // unseen; the rest of the file is still written.
        let src = "# vinex 0.1\nx = 1 + 1 # => 3\u{1b}\ny = 2 + 2 # => 0\ntable t\n| a | b = a * 2 |\n| 1 | 5\u{2028} |\n| 2 | 0 |\n";
        assert_eq!(
            calc(src),
            "# vinex 0.1\nx = 1 + 1 # => 3\u{1b}\ny = 2 + 2 # => 4\ntable t\n| a | b = a * 2 |\n| 1 | 5\u{2028} |\n| 2 | 4 |\n"
        );
        let file = crate::files::from_text(std::path::Path::new("t.vx"), src, false);
        let doc = parse_doc(&file.units[0].lines);
        let ev = Evaluator::new(&doc);
        let lines: Vec<usize> = analyze(&doc, &ev, false)
            .changes
            .iter()
            .map(|c| c.line)
            .collect();
        assert_eq!(lines, [2, 6], "only what is written is a change");
    }

    #[test]
    fn a_row_without_its_closing_pipe_is_completed_around_a_changed_cell() {
        let head = "# vinex 0.1\ntable t\n| a | b = a * 2 | c = a * 3 |\n| - | - | - |\n";
        assert_eq!(
            calc(&format!("{head}| 3 | 7  \n")),
            format!("{head}| 3 | 6 | 9 |\n")
        );
    }

    #[test]
    fn a_short_row_warning_does_not_hide_a_cell_error() {
        let src = "table t\n| d: date | n |\n| - | - |\n|im\n";
        let file = crate::files::from_text(std::path::Path::new("t.vx"), src, false);
        let doc = parse_doc(&file.units[0].lines);
        let ev = Evaluator::new(&doc);
        let a = analyze(&doc, &ev, false);
        let codes: Vec<(&str, usize)> = a.diags.iter().map(|d| (d.code.as_str(), d.line)).collect();
        assert!(codes.contains(&("type", 3)), "{codes:?}");
    }

    #[test]
    fn json_diagnostics_have_one_shape() {
        let d = Diag {
            sev: Sev::Warning,
            code: "confusable-name".into(),
            msg: "m".into(),
            hint: None,
            line: 2,
            col: 0,
            len: 1,
            name: Some("pr\u{456}ce, price".into()),
        };
        assert_eq!(
            diag_json_on(&d, "f.vx", 1, false),
            json!({"severity": "warning", "code": "confusable-name", "message": "m",
                   "hint": null, "file": "f.vx", "line": 3, "col": 1,
                   "names": ["pr\u{456}ce", "price"], "cause": [], "cause_omitted": 0})
        );
        let d = Diag {
            name: None,
            sev: Sev::Error,
            ..d
        };
        let j = diag_json_on(&d, "f.vx", 1, false);
        assert_eq!((&j["severity"], &j["names"]), (&json!("error"), &json!([])));
    }

    #[test]
    fn json_messages_and_hints_show_invisible_characters_escaped() {
        let d = Diag {
            sev: Sev::Error,
            code: "type".into(),
            msg: "cannot use text \"a\u{200b}\" here".into(),
            hint: Some("\u{2060}".into()),
            line: 0,
            col: 0,
            len: 1,
            name: Some("x".into()),
        };
        let j = diag_json_on(&d, "f\u{200b}.vx", 1, false);
        assert_eq!(j["message"], "cannot use text \"a\\u{200b}\" here");
        assert_eq!(j["hint"], "\\u{2060}");
        // A file name is exact, as the report's own `file` is (§14.3).
        assert_eq!(j["file"], "f\u{200b}.vx");
    }
}
