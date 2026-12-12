//! The commands as library functions (`plans/m5-agents-mcp.md` §7):
//! each writes its report to an [`Output`], the CLI's streams or, for
//! `vinex mcp`, a buffer. `eval` lives here; the other commands still live
//! in `src/main.rs` and use the shared helpers below.

use crate::doc::{parse_doc, Doc, Sev, Source};
use crate::eval::{Ctx, Evaluator, Key, PlaceAt};
use crate::files::{self, File, FileError, Mode};
use crate::parser::ParseError;
use crate::report;
use crate::value::{display, escape_controls, table_markdown, Origin, Value};
use crate::value::{Frame, VxError};
use serde_json::json;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

type Json = serde_json::Value;

/// Who asked for a command: the command line or an MCP client. Some
/// wording differs (which flag raises a limit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Cli,
    Mcp,
}

/// Where a command writes.
pub enum Output {
    /// The CLI: stdout and stderr, written as produced (streamed).
    Streams,
    /// MCP: stdout's bytes collected, at most `limit` bytes; stderr text
    /// dropped (MCP always runs with `json = true`).
    Buffer {
        json: Vec<u8>,
        limit: usize,
        overflowed: bool,
    },
}

impl Output {
    pub fn cli() -> Output {
        Output::Streams
    }

    pub fn buffer(limit: usize) -> Output {
        Output::Buffer {
            json: Vec::new(),
            limit,
            overflowed: false,
        }
    }

    /// Whether the report was larger than the buffer's limit.
    pub fn overflowed(&self) -> bool {
        matches!(
            self,
            Output::Buffer {
                overflowed: true,
                ..
            }
        )
    }

    /// The report's bytes, without the final line break (empty for
    /// `Streams`).
    pub fn into_json(self) -> Vec<u8> {
        match self {
            Output::Streams => Vec::new(),
            Output::Buffer { json, .. } => json,
        }
    }

    /// Text for stdout (not JSON): printed on the CLI, dropped for MCP.
    pub fn print(&mut self, s: &str) {
        if let Output::Streams = self {
            print!("{s}");
        }
    }

    /// Text for stderr: printed on the CLI, dropped for MCP.
    pub fn eprint(&mut self, s: &str) {
        if let Output::Streams = self {
            eprint!("{s}");
        }
    }
}

/// `--markdown`: stdin is read as Markdown.
static STDIN_MARKDOWN: AtomicBool = AtomicBool::new(false);

/// Sets `--markdown`: stdin (`-`) is read as Markdown.
pub fn set_stdin_markdown(on: bool) {
    STDIN_MARKDOWN.store(on, Ordering::Relaxed);
}

/// Whether stdin (`-`) is read as Markdown.
pub fn stdin_markdown() -> bool {
    STDIN_MARKDOWN.load(Ordering::Relaxed)
}

/// A `usage` error (§12.1): exit 2.
pub fn usage_error(out: &mut Output, msg: &str, hint: Option<&str>, json: bool) -> u8 {
    if json {
        let j = diagnostic("usage", msg, hint, None, None, None);
        print_envelope(out, &[j], &[], &[]);
    } else {
        let mut text = format!("error[usage]: {}\n", esc(msg));
        if let Some(h) = hint {
            text.push_str(&format!("  hint: {}\n", esc(h)));
        }
        out.eprint(&text);
    }
    2
}

pub fn load(out: &mut Output, path: &Path, json: bool) -> Result<File, u8> {
    files::load(path, stdin_markdown()).map_err(|e| load_failed(out, path, e, json))
}

/// A file that couldn't be read or written: its exit code, its JSON error
/// (§14.3) and its text.
pub fn file_error(path: &Path, e: FileError) -> (u8, serde_json::Value, String) {
    let file = path.display().to_string();
    let mut hint = None;
    let (code, exit, msg, at) = match e {
        FileError::Path(msg) => ("path", 2, msg, None),
        FileError::TooLarge => ("limit", 1, files::TOO_LARGE.to_string(), Some((1, 1))),
        FileError::Encoding {
            line,
            col,
            msg,
            hint: h,
        } => {
            hint = h;
            ("parse", 1, msg, Some((line, col)))
        }
        FileError::Io(e) => ("path", 2, format!("cannot read `{file}`: {e}"), None),
        FileError::Write(e) => ("path", 2, format!("cannot write `{file}`: {e}"), None),
        FileError::Internal(m) => (
            "internal",
            2,
            format!("internal error: {m}; nothing was written (please report this)"),
            None,
        ),
    };
    let mut text = match at {
        Some((l, c)) => format!("{}:{l}:{c}: error[{code}]: {}", esc(&file), esc(&msg)),
        None => format!("error[{code}]: {}", esc(&msg)),
    };
    if let Some(h) = hint {
        text.push_str(&format!("\n  hint: {h}"));
    }
    let (line, col) = at.unzip();
    // The 50 MB limit is about the whole file: at line 1, no column.
    let col = col.filter(|_| code != "limit");
    let j = diagnostic(code, &msg, hint, Some(&file), line, col);
    (exit, j, text)
}

/// Reports why `path` couldn't be read or written; returns the exit code.
pub fn load_failed(out: &mut Output, path: &Path, e: FileError, json: bool) -> u8 {
    let (exit, j, text) = file_error(path, e);
    if json {
        print_envelope(out, &[j], &[], &[]);
    } else {
        out.eprint(&format!("{text}\n"));
    }
    exit
}

/// Text from a file or the command line, safe to print (SPEC §14.6).
pub fn esc(s: &str) -> std::borrow::Cow<'_, str> {
    escape_controls(s)
}

pub fn esc_path(p: &Path) -> String {
    escape_controls(&p.display().to_string()).into_owned()
}

/// Like `esc`, line by line.
pub fn esc_lines(s: &str) -> String {
    s.split('\n').map(esc).collect::<Vec<_>>().join("\n")
}

/// An error diagnostic (§14.3) not reported for any value.
pub fn diagnostic(
    code: &str,
    msg: &str,
    hint: Option<&str>,
    file: Option<&str>,
    line: Option<usize>,
    col: Option<usize>,
) -> Json {
    json!({"severity": "error", "code": code, "message": esc(msg), "hint": hint.map(esc),
           "file": file, "line": line, "col": col, "names": [], "cause": [],
           "cause_omitted": 0})
}

/// Something written in a JSON array: a value, or its text.
pub trait JsonItem {
    fn write_to(&self, out: &mut String);
    /// Prints it; `scratch` holds a value's text meanwhile.
    fn write_part(&self, out: &mut JsonOut, scratch: &mut String) {
        scratch.clear();
        self.write_to(scratch);
        out.part(scratch);
    }
}

impl JsonItem for Json {
    fn write_to(&self, out: &mut String) {
        out.push_str(&self.to_string());
    }
}

impl JsonItem for std::rc::Rc<str> {
    fn write_to(&self, out: &mut String) {
        out.push_str(self);
    }
    fn write_part(&self, out: &mut JsonOut, _: &mut String) {
        out.part(self);
    }
}

/// A JSON array of these values, as text (not copied into a tree).
pub fn list_text(items: &[impl JsonItem]) -> String {
    let mut out = String::from("[");
    for (i, j) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        j.write_to(&mut out);
    }
    out.push(']');
    out
}

/// Prints the JSON envelope (§14.3): `schema`, `ok` (no errors), `errors`,
/// `warnings`, then each field, its JSON text in parts. Written part by
/// part as [`JsonOut`] writes text: nothing is copied first, so
/// the memory checked while the parts were built is what printing needs.
pub fn print_envelope(
    out: &mut Output,
    errors: &[impl JsonItem],
    warnings: &[Json],
    fields: &[(&str, Vec<&str>)],
) {
    let mut out = JsonOut::new(out);
    out.part(&format!(
        "{{\"schema\":1,\"ok\":{},\"errors\":[",
        errors.is_empty()
    ));
    let mut item = String::new();
    for (i, e) in errors.iter().enumerate() {
        if i > 0 {
            out.part(",");
        }
        e.write_part(&mut out, &mut item);
    }
    out.part("],\"warnings\":");
    out.part(&list_text(warnings));
    for (k, parts) in fields {
        out.part(&format!(",{}:", Json::from(*k)));
        for p in parts {
            out.part(p);
        }
    }
    out.part("}");
    out.end();
}

/// Where an error value started (§14.3): `(file, line, col)`, 1-based. In
/// the document, `file` is the file shown as `file`; in a command-line
/// expression, `file` is null and `line`/`col` are within the expression.
pub struct Locator<'a> {
    ev: &'a Evaluator<'a>,
    file: Option<&'a str>,
    /// Per command-line expression, `(byte, line, column)` every
    /// [`MARK_BYTES`] bytes: many errors in a long expression each cost a
    /// bounded count.
    marks: std::cell::RefCell<std::collections::HashMap<usize, Vec<Mark>>>,
    /// The label of each command-line expression in text: `<expr>`,
    /// `<expr 2>` (§12.3); `<expr>` when it has none.
    labels: std::collections::HashMap<usize, String>,
}

/// `(byte, line, column)` of a place in a command-line expression.
type Mark = (usize, usize, usize);

const MARK_BYTES: usize = 256;

impl<'a> Locator<'a> {
    pub fn new(ev: &'a Evaluator<'a>, file: Option<&'a str>) -> Self {
        Locator {
            ev,
            file,
            marks: Default::default(),
            labels: Default::default(),
        }
    }

    pub fn labelled(mut self, src: usize, label: String) -> Self {
        self.labels.insert(src, label);
        self
    }

    /// Whether source `src` is text of the file: the document's, or a cell
    /// a command writes. A command-line expression has no file line.
    fn in_file(&self, src: usize) -> bool {
        src < self.ev.doc.sources.len()
            || self
                .ev
                .source(src)
                .map
                .first()
                .is_some_and(|m| m.1 != usize::MAX)
    }

    /// Where an error started, for its text (§12.3); `None` without an
    /// origin.
    pub fn place(&self, origin: &Origin) -> Option<report::Place<'_>> {
        let (src, span) = (*origin)?;
        let ev = self.ev;
        let source = ev.source(src);
        let len = span.1.saturating_sub(span.0);
        if self.in_file(src) {
            let (line, col) = source.loc(span.0);
            // A cell a command writes is shown as its line will read.
            let text = if src < ev.doc.sources.len() {
                ev.doc.line_text.get(&line).map_or("", String::as_str)
            } else {
                source.text.as_str()
            };
            return Some(report::Place {
                file: self.file.unwrap_or_default(),
                line: line + 1,
                col: ev.doc.file_col(line, col),
                text,
                span: (col, col + len),
            });
        }
        let text = source.text.as_str();
        let mut off = span.0.min(text.len());
        while !text.is_char_boundary(off) {
            off -= 1;
        }
        let (line, col) = self.expr_loc(src, off);
        let start = text[..off].rfind('\n').map_or(0, |k| k + 1);
        let end = text[off..].find('\n').map_or(text.len(), |k| off + k);
        Some(report::Place {
            file: self.labels.get(&src).map_or("<expr>", String::as_str),
            line,
            col,
            text: &text[start..end],
            span: (off - start, off - start + len),
        })
    }

    pub fn at(&self, origin: &Origin) -> (Json, Json, Json) {
        let Some((src, span)) = *origin else {
            return (Json::Null, Json::Null, Json::Null);
        };
        let ev = self.ev;
        let source = ev.source(src);
        if self.in_file(src) {
            let (line, col) = source.loc(span.0);
            return (
                json!(self.file),
                json!(line + 1),
                json!(ev.doc.file_col(line, col)),
            );
        }
        let (line, col) = self.expr_loc(src, span.0.min(source.text.len()));
        (Json::Null, json!(line), json!(col))
    }

    /// Where a place in an error's `cause` is: (file, line, column), as
    /// JSON.
    fn frame_at(&self, p: &Frame) -> (Json, Json, Json) {
        match self.ev.frame_at(p) {
            PlaceAt::Src(src, off) => self.at(&Some((src, (off, off)))),
            PlaceAt::Line(line, col) => (
                json!(self.file),
                json!(line + 1),
                json!(self.ev.doc.file_col(line, col)),
            ),
        }
    }

    /// A place in an error's `cause` (§12.2).
    fn frame_json(&self, p: &Frame) -> Json {
        let kind = match p {
            Frame::Value(_) => "value",
            Frame::Cell(..) | Frame::GridCell(..) => "cell",
            Frame::Call(_) => "call",
        };
        let (file, line, col) = self.frame_at(p);
        json!({"kind": kind, "name": self.ev.frame_name(p), "file": file, "line": line,
               "col": col})
    }

    /// The places an error passed through, as text after the name it is
    /// reported for (§12.3): ` (through ltv)`, ` (through f() at 2:5)`, up to
    /// 3 places, else the nearest and the first with how many are between
    /// (` (through t[99999].run → … 99,997 more … → t[1].run)`); nothing
    /// when it started there.
    fn through(&self, e: &VxError) -> String {
        let (frames, _) = e.cause();
        let shown = |p: &Frame| match p {
            Frame::Call(site) => {
                // A call is always in a source: the file's, or a
                // command-line expression's (with its label).
                let at = self.place(&Some((site.src, (site.at, site.at))));
                let at = at.map_or(String::new(), |p| {
                    if site.src < self.ev.doc.sources.len() {
                        format!(" at {}:{}", p.line, p.col)
                    } else {
                        format!(" at {}:{}:{}", p.file, p.line, p.col)
                    }
                });
                format!("{}(){at}", site.name)
            }
            p => self.ev.frame_name(p),
        };
        let total = e.cause_len();
        let parts: Vec<String> = match (frames.first(), frames.last()) {
            (Some(first), Some(last)) if total > 3 => {
                let more = crate::num::group_thousands(&(total - 2).to_string());
                vec![shown(first), format!("… {more} more …"), shown(last)]
            }
            _ => frames.iter().map(|p| shown(p)).collect(),
        };
        if parts.is_empty() {
            return String::new();
        }
        format!(" (through {})", parts.join(" → "))
    }

    /// 1-based line and column of byte `off` of command-line expression
    /// `src`.
    fn expr_loc(&self, src: usize, off: usize) -> (usize, usize) {
        let text = &self.ev.source(src).text;
        let mut marks = self.marks.borrow_mut();
        let marks = marks.entry(src).or_insert_with(|| {
            let mut m = vec![(0, 1, 1)];
            let (mut line, mut col) = (1, 1);
            for (i, c) in text.char_indices() {
                if i >= m[m.len() - 1].0 + MARK_BYTES {
                    m.push((i, line, col));
                }
                (line, col) = if c == '\n' {
                    (line + 1, 1)
                } else {
                    (line, col + 1)
                };
            }
            m
        });
        let (byte, mut line, mut col) = marks[marks.partition_point(|m| m.0 <= off) - 1];
        for c in text.get(byte..off).unwrap_or("").chars() {
            (line, col) = if c == '\n' {
                (line + 1, 1)
            } else {
                (line, col + 1)
            };
        }
        (line, col)
    }
}

/// A value's JSON (§14.3), its error values located in `file`.
pub fn value_json(ev: &Evaluator, v: &Value, file: Option<&str>) -> Json {
    ev.load_cells(v);
    let at = Locator::new(ev, file);
    crate::value::to_json_at(v, &ev.reg, &|o| at.at(o))
}

/// [`value_json`] as text, written without building the tree.
pub fn value_json_text(ev: &Evaluator, v: &Value, file: Option<&str>) -> String {
    ev.load_cells(v);
    let at = Locator::new(ev, file);
    crate::value::json_text_at(v, &ev.reg, &|o| at.at(o))
}

/// Standard output for JSON text, written in parts as it goes, with every
/// control, reordering, tag and invisible character escaped as JSON escapes
/// it (`\u009b`, `\u202e`, a surrogate pair above U+FFFF), so the bytes are
/// safe on a terminal and the text reads back exactly (SPEC §14.3). Such
/// characters only occur inside JSON strings. A write error (a closed pipe)
/// ends the output; there's nothing to tell.
pub struct JsonOut<'o> {
    sink: Sink<'o>,
    failed: bool,
}

/// Where [`JsonOut`] writes: stdout, or an [`Output::Buffer`].
enum Sink<'o> {
    Stdout(std::io::BufWriter<std::io::StdoutLock<'static>>),
    Buffer {
        json: &'o mut Vec<u8>,
        limit: usize,
        overflowed: &'o mut bool,
    },
}

impl<'o> JsonOut<'o> {
    pub fn new(out: &'o mut Output) -> JsonOut<'o> {
        let sink = match out {
            Output::Streams => Sink::Stdout(std::io::BufWriter::new(std::io::stdout().lock())),
            Output::Buffer {
                json,
                limit,
                overflowed,
            } => Sink::Buffer {
                json,
                limit: *limit,
                overflowed,
            },
        };
        JsonOut {
            sink,
            failed: false,
        }
    }

    /// Writes `s` as it is; a write that fails, or that would pass the
    /// buffer's limit, ends the output.
    fn write(&mut self, s: &str) {
        use std::io::Write;
        if self.failed {
            return;
        }
        match &mut self.sink {
            Sink::Stdout(w) => self.failed = w.write_all(s.as_bytes()).is_err(),
            Sink::Buffer {
                json,
                limit,
                overflowed,
            } => {
                if json.len().saturating_add(s.len()) > *limit {
                    **overflowed = true;
                    self.failed = true;
                } else {
                    json.extend_from_slice(s.as_bytes());
                }
            }
        }
    }

    pub fn part(&mut self, s: &str) {
        let mut rest = s;
        while !self.failed {
            let Some(at) = rest.find(crate::text::is_json_escaped) else {
                self.write(rest);
                return;
            };
            let c = rest[at..].chars().next().unwrap_or_default();
            self.write(&rest[..at]);
            let mut units = [0; 2];
            for u in c.encode_utf16(&mut units) {
                self.write(&format!("\\u{:04x}", u));
            }
            rest = &rest[at + c.len_utf8()..];
        }
    }

    /// Ends the output: a line break on stdout, nothing in a buffer.
    pub fn end(&mut self) {
        use std::io::Write;
        if let (false, Sink::Stdout(w)) = (self.failed, &mut self.sink) {
            let _ = writeln!(w);
        }
    }
}

/// The namespace commands like `get` operate on.
pub fn main_doc(out: &mut Output, file: &File, json: bool) -> Result<Doc, u8> {
    match file.units.iter().find(|u| u.mode == Mode::Shared) {
        Some(u) => Ok(parse_doc(&u.lines)),
        None if file.markdown => {
            let msg = format!("{} has no shared ```vinex blocks", file.display);
            if json {
                let j = diagnostic("path", &msg, None, Some(&file.display), None, None);
                print_envelope(out, &[j], &[], &[]);
            } else {
                out.eprint(&format!("error[path]: {}\n", esc(&msg)));
            }
            Err(2)
        }
        None => Ok(parse_doc(&[])),
    }
}

fn parse_error_value(e: &ParseError, src: usize) -> Value {
    crate::eval::parse_error_value(e, src)
}

/// A command-line expression's value, its source, and the name of the
/// value or cell it is a read of, if it is one (`t[-1].run` is `t[30].run`):
/// what `affects` names it as.
pub fn eval_text(ev: &mut Evaluator, text: &str) -> (Value, usize, Option<String>) {
    let src = ev.add_source(Source {
        text: text.to_string(),
        map: vec![(0, usize::MAX, 0)],
    });
    if let Some(v) = &ev.doc.refused {
        return (v.clone(), src, None);
    }
    let known = |n: &str| ev.doc.value_idx.contains_key(n).then_some("value");
    match crate::parser::parse_known(text, 0, &ev.reg, false, &known) {
        Ok(e) => {
            let (v, read) = ev.eval_read(&e, Ctx::top(src));
            (v, src, read.map(|k| ev.key_label(k)))
        }
        Err(e) => (parse_error_value(&e, src), src, None),
    }
}

/// A value as `get` and `eval` print it, with a line break.
pub fn show_value(v: &Value, ev: &Evaluator, label: Option<&str>) -> String {
    ev.load_cells(v);
    match (v, label) {
        (Value::Table(t), Some(l)) => format!(
            "{} =\n{}\n",
            esc(l),
            esc_lines(table_markdown(t, &ev.reg).trim_end())
        ),
        (Value::Table(t), None) => esc_lines(&table_markdown(t, &ev.reg)),
        (_, Some(l)) => format!("{} = {}\n", esc(l), display(v, &ev.reg)),
        (_, None) => format!("{}\n", display(v, &ev.reg)),
    }
}

/// The stale annotations (§11.1) of every `vinex` block of `file` (the
/// shared namespace `doc`, evaluated by `ev`, and each isolated block) as
/// warnings: one per annotation in JSON, one summary at the first in text.
/// If checking them runs out of a resource, the values already computed
/// are still right: `annotations-unchecked` says what wasn't checked.
pub fn stale_warnings(file: &File, doc: &Doc, ev: &Evaluator) -> (Vec<Json>, String) {
    let mut json = Vec::new();
    let mut lines = Vec::new();
    // The first stale annotation's line and column, and its source line.
    let mut first: Option<(usize, usize, String, (usize, usize))> = None;
    let mut note = |changes: Vec<report::Change>, d: &Doc| {
        let stale: Vec<_> = changes.into_iter().filter(|c| c.old.is_some()).collect();
        json.extend(stale_json(&stale, d, file));
        lines.extend(stale.iter().map(|c| c.line + 1));
        if let Some(c) = stale.first() {
            if first.as_ref().is_none_or(|f| c.line + 1 < f.0) {
                let p = c.place("", d);
                first = Some((p.line, p.col, p.text.to_string(), p.span));
            }
        }
    };
    note(report::analyze_stale(doc, ev, file.markdown).changes, doc);
    for unit in file.units.iter().filter(|u| u.mode == Mode::Isolated) {
        let d = parse_doc(&unit.lines);
        let e = Evaluator::new(&d);
        note(report::analyze_stale(&d, &e, file.markdown).changes, &d);
    }
    if let Some(x) = crate::limits::forgive() {
        let msg = format!(
            "annotations not checked: {}",
            x.message(&format!("`{}`", file.display))
        );
        let mut j = diagnostic(
            "annotations-unchecked",
            &msg,
            None,
            Some(&file.display),
            None,
            None,
        );
        j["severity"] = json!("warning");
        let text = report::layout(
            Sev::Warning,
            "annotations-unchecked",
            &msg,
            None,
            None,
            None,
        );
        return (vec![j], text);
    }
    let Some((line, col, text, span)) = first else {
        return (json, String::new());
    };
    let count = lines.len();
    lines.sort_unstable();
    lines.dedup();
    const SHOWN: usize = 20;
    let mut listed: Vec<String> = lines.iter().take(SHOWN).map(usize::to_string).collect();
    if lines.len() > SHOWN {
        let more = crate::num::group_thousands(&(lines.len() - SHOWN).to_string());
        let last = listed.pop().unwrap_or_default();
        listed.push(format!("{last} and {more} more"));
    }
    let msg = format!(
        "{} stale annotation{} ({} {})",
        crate::num::group_thousands(&count.to_string()),
        if count == 1 { "" } else { "s" },
        if lines.len() == 1 { "line" } else { "lines" },
        listed.join(", ")
    );
    let hint = report::stale_hint(&file.display, file.markdown);
    let at = report::Place {
        file: &file.display,
        line,
        col,
        text: &text,
        span,
    };
    let text = report::layout(
        Sev::Warning,
        "stale-annotation",
        &msg,
        Some(&hint),
        Some(at),
        None,
    );
    (json, text)
}

/// The first `n` warnings evaluation raised (`convention`, §12.1): those of
/// the request, as JSON and as text.
pub fn request_warnings(ev: &Evaluator, n: usize, at: &Locator) -> (Vec<Json>, String) {
    let mut json = Vec::new();
    let mut text = String::new();
    for w in ev.warnings().into_iter().take(n) {
        let origin = Some(w.origin);
        let (msg, hint) = ev.warning_text(&w);
        let (file, line, col) = at.at(&origin);
        json.push(
            json!({"severity": "warning", "code": w.code, "message": esc(&msg),
                         "hint": esc(&hint), "file": file, "line": line, "col": col,
                         "names": [], "cause": [], "cause_omitted": 0}),
        );
        text.push_str(&report::layout(
            Sev::Warning,
            w.code,
            &msg,
            Some(&hint),
            at.place(&origin),
            None,
        ));
    }
    (json, text)
}

/// A `stale-annotation` warning (§14.3) for each change, at its `# =>`.
pub fn stale_json(stale: &[report::Change], doc: &Doc, file: &File) -> Vec<Json> {
    let hint = report::stale_hint(&file.display, file.markdown);
    let file = &file.display;
    stale
        .iter()
        .map(|c| {
            json!({"severity": "warning", "code": "stale-annotation",
                   "message": esc(&c.stale_message()), "hint": hint,
                   "file": file, "line": c.line + 1, "col": doc.file_col(c.line, c.col),
                   "names": [c.name], "cause": [], "cause_omitted": 0})
        })
        .collect()
}

/// The errors a requested value shows (§14.4): the value itself, the cells
/// of a table or row that are errors, or the errors a list (or a list in a
/// cell) holds at any depth, each with its name.
pub fn shown_errors(name: &str, v: &Value, ev: &Evaluator) -> Vec<(String, Value)> {
    ev.load_cells(v);
    let cell =
        |t: usize, r: usize, col: &str| format!("{}[{}].{col}", ev.doc.tables[t].name, r + 1);
    // A cell is reported as itself, not as a place its error passed.
    let own = |c: &Value, t: usize, r: usize, k: usize| {
        crate::eval::as_own(c.clone(), Key::Cell(t, r, k))
    };
    let mut lists = crate::value::ListErrors::default();
    let mut out = Vec::new();
    let mut row_errors = |t: usize, r: usize, row: &[Value], cols: &[String], idx: &[usize]| {
        for (c, (col, &k)) in row.iter().zip(cols.iter().zip(idx.iter())) {
            match c {
                Value::Error(_) => out.push((cell(t, r, col), own(c, t, r, k))),
                Value::List(_) => out.extend(lists.find(c, &cell(t, r, col))),
                _ => {}
            }
        }
    };
    match v {
        Value::Error(_) => vec![(name.to_string(), v.clone())],
        Value::Table(t) => {
            for (i, row) in t.loaded().iter().enumerate() {
                row_errors(t.table, t.rows.get(i), row, &t.cols, &t.col_idx);
            }
            out
        }
        Value::Row(r) => {
            row_errors(r.table, r.row, r.loaded(), &r.cols, &r.col_idx);
            out
        }
        Value::List(_) => lists.find(v, name),
        _ => Vec::new(),
    }
}

/// The errors as diagnostics (§14.3), each located where it started, as
/// JSON texts. Each frame of their causes is written once, however many
/// errors passed it (a chain of cells passes each up to 20 times).
pub fn errors_json(
    errors: &[(String, Value)],
    ev: &Evaluator,
    file: Option<&str>,
) -> Vec<std::rc::Rc<str>> {
    let at = Locator::new(ev, file);
    let mut frames: std::collections::HashMap<&Frame, String> = Default::default();
    errors
        .iter()
        .filter_map(|(name, v)| {
            let Value::Error(e) = v else { return None };
            let (file, line, col) = at.at(&e.origin);
            let (shown, omitted) = e.cause();
            let mut cause = String::from("[");
            for (i, f) in shown.into_iter().enumerate() {
                if i > 0 {
                    cause.push(',');
                }
                let text = frames
                    .entry(f)
                    .or_insert_with(|| at.frame_json(f).to_string());
                cause.push_str(text);
            }
            cause.push(']');
            let rest = json!({"severity": "error", "code": e.code, "message": esc(&e.msg),
                              "hint": e.hint.as_deref().map(esc), "file": file, "line": line,
                              "col": col, "names": [name], "cause_omitted": omitted})
            .to_string();
            // Keys in order, as everywhere: `cause` first.
            Some(format!("{{\"cause\":{cause},{}", &rest[1..]).into())
        })
        // Out of memory, the command fails (`ran_out`): stop building.
        .take_while(|_| crate::limits::check())
        .collect()
}

/// The errors the requested values show (§14.4) as text (§12.3): one per
/// place they started, with the values or cells it affects, at most 20
/// places. An error that started in a request's own command-line text
/// (`own`) names nothing more: its label says where it is.
pub fn errors_text(errors: &[(String, Value)], at: &Locator, own: &[usize]) -> String {
    const SHOWN: usize = 20;
    // Each place's error, and the names it affects with their errors, in
    // order, and as a set.
    type Group<'e> = (&'e VxError, Vec<(&'e str, &'e VxError)>, HashSet<&'e str>);
    let mut groups: Vec<Group> = Vec::new();
    let mut index = std::collections::HashMap::new();
    let mut more = 0;
    for (name, v) in errors {
        let Value::Error(e) = v else { continue };
        let key = (e.code, e.origin, e.msg.as_str());
        match index.get(&key) {
            Some(&i) => {
                let (_, names, seen): &mut Group = &mut groups[i];
                // Several requests may reach one cell or value.
                if seen.insert(name) {
                    names.push((name, e));
                }
            }
            None if groups.len() < SHOWN => {
                index.insert(key, groups.len());
                groups.push((e, vec![(name, e)], HashSet::from([name.as_str()])));
            }
            None => more += 1,
        }
    }
    let mut s = String::new();
    for (e, names, _) in &groups {
        let affects = match e.origin {
            Some((src, _)) if own.contains(&src) => None,
            // The cause of only the names shown.
            _ => {
                let shown: Vec<String> = names
                    .iter()
                    .take(report::AFFECTS_SHOWN)
                    .map(|(n, e)| format!("{n}{}", at.through(e)))
                    .collect();
                Some(report::affects_line_of(&shown, names.len()))
            }
        };
        let place = at.place(&e.origin);
        s.push_str(&report::layout(
            Sev::Error,
            e.code,
            &e.msg,
            e.hint.as_deref(),
            place,
            affects,
        ));
    }
    if more > 0 {
        s.push_str(&format!("… and {more} more cells with errors\n"));
    }
    s
}

/// `errors` with the request `name` (a command-line expression) shown as
/// its `label` (`<expr 2>`): an expression in `affects` would be ambiguous.
pub fn relabel(errors: &[(String, Value)], name: &str, label: &str) -> Vec<(String, Value)> {
    errors
        .iter()
        .map(|(n, v)| {
            let n = if n == name { label } else { n };
            (n.to_string(), v.clone())
        })
        .collect()
}

/// Reports that the work on `file` (or, for `None`, the expression) ran
/// out of a resource (§14.6), if it did: exit 2, and nothing else is
/// printed.
pub fn ran_out(out: &mut Output, file: Option<&str>, json: bool) -> Option<u8> {
    // Memory and time once more at the end, for work that took no step.
    crate::limits::check();
    let what = match file {
        Some(f) => format!("`{f}`"),
        None => "the expression".to_string(),
    };
    let msg = crate::limits::exceeded()?.message(&what);
    if json {
        print_envelope(out, &[resource_json(&msg, file)], &[], &[]);
    } else {
        out.eprint(&format!("error[resource]: {}\n", esc(&msg)));
    }
    Some(2)
}

/// The JSON error of a file that ran out of a resource (§14.3).
pub fn resource_json(msg: &str, file: Option<&str>) -> Json {
    diagnostic("resource", msg, None, file, None, None)
}

/// `vinex eval <expr> [-f file]`; returns the exit code (0–3, §14.4).
pub fn eval(
    out: &mut Output,
    _surface: Surface,
    expr: &str,
    file: Option<&Path>,
    json: bool,
) -> u8 {
    let loaded = match file.map(|f| load(out, f, json)).transpose() {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match &loaded {
        Some(f) => match main_doc(out, f, json) {
            Ok(d) => d,
            Err(c) => return c,
        },
        None => parse_doc(&[]),
    };
    let mut ev = Evaluator::new(&doc);
    let (v, src, read) = eval_text(&mut ev, expr);
    // The request's warnings: those raised before the stale check (§12.1).
    let raised = ev.warning_count();
    let errors = shown_errors(expr, &v, &ev);
    let (mut text, mut err) = (String::new(), String::new());
    // JSON is written as text: a large table's tree wouldn't fit.
    let report = if json {
        let file = loaded.as_ref().map(|f| f.display.as_str());
        let errors = errors_json(&errors, &ev, file);
        Some((errors, value_json_text(&ev, &v, file)))
    } else {
        if !v.is_error() {
            text = show_value(&v, &ev, None);
        }
        let file = loaded.as_ref().map(|f| f.display.as_str());
        let at = Locator::new(&ev, file).labelled(src, "<expr>".into());
        let named = relabel(&errors, expr, read.as_deref().unwrap_or("<expr>"));
        err = errors_text(&named, &at, &[src]);
        None
    };
    if let Some(code) = ran_out(out, loaded.as_ref().map(|f| f.display.as_str()), json) {
        return code;
    }
    let (stale, warning) = match &loaded {
        Some(f) => stale_warnings(f, &doc, &ev),
        None => Default::default(),
    };
    let file = loaded.as_ref().map(|f| f.display.as_str());
    let at = Locator::new(&ev, file).labelled(src, "<expr>".into());
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    warnings.extend(stale);
    match report {
        Some((errors, value)) => {
            print_envelope(out, &errors, &warnings, &[("value", vec![&value])])
        }
        None => {
            out.print(&text);
            out.eprint(&format!("{err}{raised}{warning}"));
        }
    }
    u8::from(!errors.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_keeps_a_report_up_to_its_limit() {
        let report = r#"{"schema":1,"ok":true,"xy"#;
        assert_eq!(report.len(), 25);
        let mut small = Output::buffer(10);
        let mut j = JsonOut::new(&mut small);
        j.part(report);
        j.end();
        assert!(small.overflowed());
        assert!(small.into_json().len() <= 10);
        let mut large = Output::buffer(100);
        let mut j = JsonOut::new(&mut large);
        j.part(report);
        j.end();
        assert!(!large.overflowed());
        assert_eq!(large.into_json(), report.as_bytes());
    }
}
