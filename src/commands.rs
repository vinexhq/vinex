//! The commands as library functions (`plans/m5-agents-mcp.md` §7):
//! each writes its report to an [`Output`], the CLI's streams or, for
//! `vinex mcp`, a buffer: `eval`, `get`, `set`, `check` (and `calc`
//! through it) and `inputs`.

use crate::ast::{Expr, Node};
use crate::doc::{parse_doc, CellContent, Diag, Doc, Sev, Source};
use crate::eval::{Ctx, Evaluator, Key, PlaceAt, WarnScope};
use crate::files::{self, Dest, File, FileError, Mode};
use crate::parser::{parse_expression, parse_in_row, ParseError};
use crate::report::{self, analyze};
use crate::value::{display, display_cell, escape_controls, table_markdown, Origin, Value};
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

    /// Whether long report lists are capped (SPEC §15.4): only for MCP.
    pub fn caps(&self) -> bool {
        matches!(self, Output::Buffer { .. })
    }

    /// How many bytes a report may take: unbounded on the CLI.
    pub fn room(&self) -> usize {
        match self {
            Output::Streams => usize::MAX,
            Output::Buffer { json, limit, .. } => limit.saturating_sub(json.len()),
        }
    }

    /// Lifts the limit: for a request's own error (`usage`, `path`, a file
    /// that can't be read), short apart from what it echoes, never cut.
    pub fn unbounded(&mut self) {
        if let Output::Buffer { limit, .. } = self {
            *limit = usize::MAX;
        }
    }

    /// Notes that the report is larger than the limit, before writing it.
    pub fn overflow(&mut self) {
        if let Output::Buffer { overflowed, .. } = self {
            *overflowed = true;
        }
    }

    /// Drops what was written, to write the report again.
    pub fn reset(&mut self) {
        if let Output::Buffer {
            json, overflowed, ..
        } = self
        {
            json.clear();
            *overflowed = false;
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
    out.unbounded();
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

/// A command's file argument: a path from the command line, or an MCP
/// request's `file`, resolved under the root (SPEC §15.5).
#[derive(Clone, Copy)]
pub enum FileArg<'a> {
    Path(&'a Path),
    Request(&'a crate::root::RequestPath),
}

impl FileArg<'_> {
    /// The path read: as given on the command line, or resolved.
    pub fn path(&self) -> &Path {
        match self {
            FileArg::Path(p) => p,
            FileArg::Request(r) => &r.resolved,
        }
    }

    /// The file as reports name it: as given.
    pub fn display(&self) -> String {
        match self {
            FileArg::Path(p) => p.display().to_string(),
            FileArg::Request(r) => r.display.clone(),
        }
    }

    /// Where writing it goes; checked writable (§14.6).
    pub fn writable(&self) -> Result<Dest, FileError> {
        let dest = match self {
            FileArg::Path(p) => Dest::path(p)?,
            FileArg::Request(r) => r.dest()?,
        };
        files::check_writable(&dest)?;
        Ok(dest)
    }

    /// Loads it, named as given.
    pub fn load(&self) -> Result<File, FileError> {
        match self {
            FileArg::Path(p) => files::load(p, stdin_markdown()),
            FileArg::Request(r) => files::load_request(r),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Runs once the next MCP report is built, before its last check of the
    /// limits: for a test that runs out of time there.
    pub(crate) static BEFORE_LAST_CHECK: std::cell::Cell<Option<fn()>> =
        const { std::cell::Cell::new(None) };
}

/// The last check of the limits before an MCP call writes, its report
/// built: whether one is exceeded.
fn last_check() -> bool {
    #[cfg(test)]
    if let Some(f) = BEFORE_LAST_CHECK.take() {
        f();
    }
    !crate::limits::check()
}

/// Held while a file is written, so the process never exits (or another
/// call writes) in the middle of a write.
pub static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Writes `text` over `dest`, which `file` was read from as `arg`: refused
/// if the file changed since (D7, SPEC §14.6) or, for MCP, if its path no
/// longer leads to it (SPEC §15.5).
pub fn save(arg: FileArg, dest: &Dest, file: &File, text: &str) -> Result<(), FileError> {
    let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    // Tests widen the window between reading a file and writing it, the
    // write already under way (the lock held).
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("VINEX_TEST_PAUSE_BEFORE_SAVE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    fits(text)?;
    if let FileArg::Request(r) = arg {
        r.recheck()?;
    }
    files::save(dest, file, text)
}

/// A document vinex wouldn't read back is never written, to a file or to
/// stdout (§14.6).
fn fits(text: &str) -> Result<(), FileError> {
    if text.len() as u64 > files::MAX_INPUT {
        return Err(FileError::WouldBeTooLarge);
    }
    Ok(())
}

pub fn load(out: &mut Output, arg: FileArg, json: bool) -> Result<File, u8> {
    arg.load()
        .map_err(|e| load_failed(out, &arg.display(), e, json))
}

/// A file that couldn't be read or written: its exit code, its JSON error
/// (§14.3) and its text.
pub fn file_error(file: &str, e: FileError) -> (u8, serde_json::Value, String) {
    let file = file.to_string();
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
        FileError::Changed(msg) => {
            hint = Some("run the command again");
            ("path", 2, msg, None)
        }
        FileError::WouldBeTooLarge => (
            "limit",
            2,
            format!(
                "`{file}` would be larger than 50 MB, the most vinex reads; nothing was written"
            ),
            None,
        ),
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
pub fn load_failed(out: &mut Output, file: &str, e: FileError, json: bool) -> u8 {
    out.unbounded();
    let (exit, j, text) = file_error(file, e);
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

/// The most items an MCP result keeps of a long report list (SPEC §15.4).
pub const LIST_CAP: usize = 1000;

/// How many of `n` items a list shows, and how many it leaves out.
pub fn cap(n: usize, caps: bool) -> (usize, usize) {
    let shown = if caps { n.min(LIST_CAP) } else { n };
    (shown, n - shown)
}

/// `,"<list>_omitted":n` when `n` is above 0, else nothing.
fn omitted(list: &str, n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        format!(",\"{list}_omitted\":{n}")
    }
}

/// Prints the JSON envelope (§14.3): `schema`, `ok` (no errors), `errors`,
/// `warnings`, then each field, its JSON text in parts. Written part by
/// part as [`JsonOut`] writes text: nothing is copied first, so
/// the memory checked while the parts were built is what printing needs.
/// For MCP, `errors` and `warnings` keep their first [`LIST_CAP`] items;
/// the rest are counted, never written.
pub fn print_envelope(
    out: &mut Output,
    errors: &[impl JsonItem],
    warnings: &[Json],
    fields: &[(&str, Vec<&str>)],
) {
    print_report(out, (errors, 0), (warnings, 0), fields);
}

/// [`print_envelope`] for lists a command capped as it built them: each
/// with the number of items it left out already.
pub fn print_report(
    out: &mut Output,
    (errors, errors_left): (&[impl JsonItem], usize),
    (warnings, warnings_left): (&[Json], usize),
    fields: &[(&str, Vec<&str>)],
) {
    let caps = out.caps();
    let mut out = JsonOut::new(out);
    out.part(&format!(
        "{{\"schema\":1,\"ok\":{},\"errors\":[",
        errors.is_empty()
    ));
    let mut item = String::new();
    let (shown, left) = cap(errors.len(), caps);
    for (i, e) in errors[..shown].iter().enumerate() {
        if i > 0 {
            out.part(",");
        }
        e.write_part(&mut out, &mut item);
    }
    out.part("]");
    out.part(&omitted("errors", left + errors_left));
    out.part(",\"warnings\":");
    let (shown, left) = cap(warnings.len(), caps);
    out.part(&list_text(&warnings[..shown]));
    out.part(&omitted("warnings", left + warnings_left));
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
    /// Where each line of the file evaluated is in the file shown, when
    /// they differ (`add` and `delete`, [`crate::edit::LineMap`]); `None`
    /// for a line that isn't there, which then has no position.
    moved: Option<&'a dyn Fn(usize) -> Option<usize>>,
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
            moved: None,
        }
    }

    /// Shows each line of the file at `moved(line)` (0-based), and an
    /// error on a line it maps to `None` without a position.
    pub fn moved(mut self, moved: &'a dyn Fn(usize) -> Option<usize>) -> Self {
        self.moved = Some(moved);
        self
    }

    /// Where line `line` of the file evaluated is shown.
    fn shown_line(&self, line: usize) -> Option<usize> {
        self.moved.map_or(Some(line), |m| m(line))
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
            let shown = self.shown_line(line)?;
            // A cell a command writes is shown as its line will read.
            let text = if src < ev.doc.sources.len() {
                ev.doc.line_text.get(&line).map_or("", String::as_str)
            } else {
                source.text.as_str()
            };
            return Some(report::Place {
                file: self.file.unwrap_or_default(),
                line: shown + 1,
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
            let Some(shown) = self.shown_line(line) else {
                return (json!(self.file), Json::Null, Json::Null);
            };
            return (
                json!(self.file),
                json!(shown + 1),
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
            PlaceAt::Line(line, col) => match self.shown_line(line) {
                Some(shown) => (
                    json!(self.file),
                    json!(shown + 1),
                    json!(self.ev.doc.file_col(line, col)),
                ),
                None => (json!(self.file), Json::Null, Json::Null),
            },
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

/// [`value_json`] as text, written without building the tree; past
/// `budget` bytes, cut short (longer than `budget`).
pub fn value_json_text(ev: &Evaluator, v: &Value, file: Option<&str>, budget: usize) -> String {
    ev.load_cells(v);
    let at = Locator::new(ev, file);
    crate::value::json_text_at(v, &ev.reg, &|o| at.at(o), budget)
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
pub fn stale_warnings(
    surface: Surface,
    file: &File,
    doc: &Doc,
    ev: &Evaluator,
) -> (Vec<Json>, String) {
    stale_warnings_moved(surface, file, doc, ev, &|l| Some(l), None)
}

/// The rows of a table an edit renumbers: its name, and where each row
/// (0-based) goes, `None` for one deleted.
pub type Renumbered<'a> = (&'a str, &'a dyn Fn(usize) -> Option<usize>);

/// [`stale_warnings`], each annotation at line `moved(line)` (0-based) of
/// the file shown, and left out when that is `None` (a deleted row's
/// computed cell); a cell of the table `rows` renumbers named by its row
/// in the file shown.
pub fn stale_warnings_moved(
    surface: Surface,
    file: &File,
    doc: &Doc,
    ev: &Evaluator,
    moved: &dyn Fn(usize) -> Option<usize>,
    rows: Option<Renumbered>,
) -> (Vec<Json>, String) {
    // `t[3].b` as `t[2].b` when row 3 moved up.
    let rename = |name: &mut String| {
        let Some((table, row)) = rows else { return };
        let Some(rest) = name.strip_prefix(table).and_then(|r| r.strip_prefix('[')) else {
            return;
        };
        let Some((n, col)) = rest.split_once("].") else {
            return;
        };
        if let Some(to) = n.parse::<usize>().ok().and_then(|n| row(n.checked_sub(1)?)) {
            *name = format!("{table}[{}].{col}", to + 1);
        }
    };
    let mut json = Vec::new();
    let mut lines = Vec::new();
    // The first stale annotation's line and column, and its source line.
    let mut first: Option<(usize, usize, String, (usize, usize))> = None;
    let mut note = |changes: Vec<report::Change>, d: &Doc, main: bool| {
        let stale: Vec<_> = changes
            .into_iter()
            .filter(|c| c.old.is_some())
            .filter_map(|mut c| {
                if main {
                    rename(&mut c.name);
                }
                Some((moved(c.line)?, c))
            })
            .collect();
        for (line, c) in &stale {
            let mut j = stale_json(surface, std::slice::from_ref(c), d, file);
            j[0]["line"] = json!(line + 1);
            json.extend(j);
        }
        lines.extend(stale.iter().map(|(line, _)| line + 1));
        if let Some((line, c)) = stale.first() {
            if first.as_ref().is_none_or(|f| line + 1 < f.0) {
                let p = c.place("", d);
                first = Some((line + 1, p.col, p.text.to_string(), p.span));
            }
        }
    };
    note(
        report::analyze_stale(doc, ev, file.markdown).changes,
        doc,
        true,
    );
    for unit in file.units.iter().filter(|u| u.mode == Mode::Isolated) {
        let d = parse_doc(&unit.lines);
        let e = Evaluator::new(&d);
        note(
            report::analyze_stale(&d, &e, file.markdown).changes,
            &d,
            false,
        );
    }
    if let Some(x) = crate::limits::forgive() {
        let msg = format!(
            "annotations not checked: {}",
            x.message(&format!("`{}`", file.display), surface)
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
    let hint = report::stale_hint_on(surface, &file.display, file.markdown);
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
pub fn stale_json(surface: Surface, stale: &[report::Change], doc: &Doc, file: &File) -> Vec<Json> {
    let hint = report::stale_hint_on(surface, &file.display, file.markdown);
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
    errors_json_at(errors, &Locator::new(ev, file))
}

/// [`errors_json`], each located by `at`.
pub fn errors_json_at(errors: &[(String, Value)], at: &Locator) -> Vec<std::rc::Rc<str>> {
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
pub fn ran_out(out: &mut Output, surface: Surface, file: Option<&str>, json: bool) -> Option<u8> {
    // Memory and time once more at the end, for work that took no step.
    crate::limits::check();
    let what = match file {
        Some(f) => format!("`{f}`"),
        None => "the expression".to_string(),
    };
    let msg = crate::limits::exceeded()?.message(&what, surface);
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
    surface: Surface,
    expr: &str,
    file: Option<FileArg>,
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
        Some((errors, value_json_text(&ev, &v, file, out.room())))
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
    if let Some(code) = ran_out(
        out,
        surface,
        loaded.as_ref().map(|f| f.display.as_str()),
        json,
    ) {
        return code;
    }
    if report.as_ref().is_some_and(|(_, v)| v.len() > out.room()) {
        // Larger than `--max-output`: cut short, never sent.
        out.overflow();
        return 2;
    }
    let (stale, warning) = match &loaded {
        Some(f) => stale_warnings(surface, f, &doc, &ev),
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

/// Exit codes (§14.4). Precedence: 2, then 1, then 3.
pub fn combine(a: u8, b: u8) -> u8 {
    let rank = |c: u8| match c {
        2 => 3,
        1 => 2,
        3 => 1,
        _ => 0,
    };
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

/// `vinex get <file> <name>…`; returns the exit code (0–2, §14.4).
pub fn get(out: &mut Output, surface: Surface, arg: FileArg, names: &[String], json: bool) -> u8 {
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let mut ev = Evaluator::new(&doc);
    let mut code = 0;
    // Each value's JSON text, by name (sorted, as serde_json's maps are).
    let mut values = std::collections::BTreeMap::new();
    let mut errors = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // For text: every request's errors, its expressions' labels and sources.
    let mut text_errors = Vec::new();
    let mut labels = Vec::new();
    let mut own = Vec::new();
    // What is printed, in order: (to stdout, text).
    let mut printed: Vec<(bool, String)> = Vec::new();
    // The bytes the values may still take (`--max-output`).
    let mut room = out.room();
    let mut too_large = false;
    for (n, name) in names.iter().enumerate() {
        // A name is shown as its NFKC form (§4.3); an expression as typed.
        let normal = crate::text::ident(name).map(|n| n.into_owned());
        let name = normal.as_ref().unwrap_or(name);
        // JSON has one entry per request: a repeated one is reported once.
        if json && values.contains_key(name) {
            continue;
        }
        let (v, src, read) = match ev.value_by_name(name) {
            Some(v) => (v, None, None),
            None => {
                let (v, s, read) = eval_text(&mut ev, name);
                (v, Some(s), read)
            }
        };
        let shown = shown_errors(name, &v, &ev);
        if !shown.is_empty() {
            code = 1;
        }
        if json {
            // Once per place and name, however many requests reach it.
            for e in errors_json(&shown, &ev, Some(&file.display)) {
                if seen.insert(e.clone()) {
                    errors.push(e);
                }
            }
            let text = value_json_text(&ev, &v, Some(&file.display), room);
            too_large = text.len() > room;
            room = room.saturating_sub(text.len());
            values.insert(name.clone(), text);
            if too_large {
                // Cut short: nothing more is built.
                break;
            }
        } else {
            if !v.is_error() {
                let label = (names.len() > 1).then_some(name.as_str());
                printed.push((true, show_value(&v, &ev, label)));
            }
            // A command-line expression is `<expr>`, or `<expr N>` among
            // several requests (§12.3).
            match src {
                Some(src) => {
                    let label = if names.len() > 1 {
                        format!("<expr {}>", n + 1)
                    } else {
                        "<expr>".into()
                    };
                    text_errors.extend(relabel(&shown, name, read.as_ref().unwrap_or(&label)));
                    labels.push((src, label));
                    own.push(src);
                }
                None => text_errors.extend(shown),
            }
        }
    }
    // The request's warnings: those raised before the stale check (§12.1).
    let raised = ev.warning_count();
    let mut at = Locator::new(&ev, Some(&file.display));
    for (src, label) in labels {
        at = at.labelled(src, label);
    }
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    if !json {
        printed.push((false, errors_text(&text_errors, &at, &own)));
        printed.push((false, raised));
    }
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    if too_large {
        out.overflow();
        return 2;
    }
    // Checking the file's annotations evaluates all of it: if that runs out
    // of a resource, the values asked for are still right; say what wasn't
    // checked instead.
    let (stale, warning) = stale_warnings(surface, &file, &doc, &ev);
    warnings.extend(stale);
    if json {
        let keys: Vec<String> = values
            .keys()
            .enumerate()
            .map(|(i, name)| format!("{}{}:", if i > 0 { "," } else { "{" }, json!(name)))
            .collect();
        let mut parts: Vec<&str> = Vec::with_capacity(2 * values.len() + 1);
        for (k, v) in keys.iter().zip(values.values()) {
            parts.extend([k.as_str(), v.as_str()]);
        }
        if values.is_empty() {
            parts.push("{");
        }
        parts.push("}");
        print_envelope(out, &errors, &warnings, &[("values", parts)]);
        return code;
    }
    for (to_stdout, text) in printed {
        if to_stdout {
            out.print(&text);
        } else {
            out.eprint(&text);
        }
    }
    out.eprint(&warning);
    code
}

/// `vinex query <file> <table-expr>` (SPEC §14.1): a table expression,
/// evaluated as `get` evaluates it, printed as a Markdown table; returns
/// the exit code (§14.4).
pub fn query(out: &mut Output, surface: Surface, arg: FileArg, expr: &str, json: bool) -> u8 {
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let mut ev = Evaluator::new(&doc);
    // As `get` reads one request: a name as its NFKC form (§4.3), an
    // expression as typed.
    let normal = crate::text::ident(expr).map(|n| n.into_owned());
    let name = normal.as_deref().unwrap_or(expr);
    let (v, src, read) = match ev.value_by_name(name) {
        Some(v) => (v, None, None),
        None => {
            let (v, s, read) = eval_text(&mut ev, name);
            (v, Some(s), read)
        }
    };
    if !matches!(v, Value::Table(_) | Value::Error(_)) {
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        let msg = format!("`{name}` is a {}, not a table", v.type_name());
        let hint = match surface {
            Surface::Cli => {
                // A command that runs: stdin read as Markdown is read so
                // again, and an argument starting with `-` (stdin aside)
                // comes after `--`, not read as an option.
                let markdown = if file.display == "-" && stdin_markdown() {
                    "--markdown "
                } else {
                    ""
                };
                let dash = |a: &str| a.starts_with('-') && a != "-";
                let end = if dash(&file.display) || dash(name) {
                    "-- "
                } else {
                    ""
                };
                format!(
                    "read it with `vinex get {markdown}{end}{} {}`",
                    shell_word(&file.display),
                    shell_word(name)
                )
            }
            Surface::Mcp => format!(
                "call vinex_get with {{\"file\": {}, \"names\": [{}]}}",
                json!(file.display),
                json!(name)
            ),
        };
        return usage_error(out, &msg, Some(&hint), json);
    }
    let shown = shown_errors(name, &v, &ev);
    let code = u8::from(!shown.is_empty());
    // For JSON: the declared table and its row numbers, 1-based, in one
    // pass; then the errors and the value.
    let source = |v: &Value| match v {
        Value::Table(t) => {
            let mut rows = String::with_capacity(8 * t.rows.len() + 2);
            rows.push('[');
            for i in 0..t.rows.len() {
                if i > 0 {
                    rows.push(',');
                }
                rows.push_str(&(t.rows.get(i) + 1).to_string());
            }
            rows.push(']');
            let table = json!(doc.tables[t.table].name).to_string();
            format!("{{\"rows\":{rows},\"table\":{table}}}")
        }
        _ => "null".to_string(),
    };
    let report = json.then(|| {
        let source = source(&v);
        let errors = errors_json(&shown, &ev, Some(&file.display));
        let room = out.room().saturating_sub(source.len());
        (
            source,
            errors,
            value_json_text(&ev, &v, Some(&file.display), room),
        )
    });
    // The request's warnings: those raised before the stale check (§12.1).
    let raised = ev.warning_count();
    let mut at = Locator::new(&ev, Some(&file.display));
    if let Some(src) = src {
        at = at.labelled(src, "<expr>".into());
    }
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    let text = (!json).then(|| {
        let printed = if v.is_error() {
            String::new()
        } else {
            show_value(&v, &ev, None)
        };
        let errors = match src {
            Some(src) => {
                let named = relabel(&shown, name, read.as_deref().unwrap_or("<expr>"));
                errors_text(&named, &at, &[src])
            }
            None => errors_text(&shown, &at, &[]),
        };
        (printed, errors)
    });
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    if let Some((source, _, value)) = &report {
        if source.len() + value.len() > out.room() {
            // Larger than `--max-output`: never cut, never sent.
            out.overflow();
            return 2;
        }
    }
    let (stale, warning) = stale_warnings(surface, &file, &doc, &ev);
    warnings.extend(stale);
    if let Some((source, errors, value)) = report {
        let fields = [("source", vec![source.as_str()]), ("value", vec![&value])];
        print_envelope(out, &errors, &warnings, &fields);
        return code;
    }
    if let Some((printed, errors)) = text {
        out.print(&printed);
        out.eprint(&format!("{errors}{raised}{warning}"));
    }
    code
}

/// `text` as one word for a POSIX shell: as it is when it holds only
/// letters, digits and `_./-`, else quoted ([`shell_quoted`]).
fn shell_word(text: &str) -> std::borrow::Cow<'_, str> {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '-');
    if !text.is_empty() && text.chars().all(plain) {
        text.into()
    } else {
        shell_quoted(text).into()
    }
}

/// `vinex explain <file> <name>` (SPEC §14.1): how one value or table cell
/// is computed, from its formula, the values evaluating it read, and its
/// value; returns the exit code (§14.4).
pub fn explain(out: &mut Output, surface: Surface, arg: FileArg, name: &str, json: bool) -> u8 {
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let mut ev = Evaluator::new(&doc);
    // A file for another vinex version stops `explain` before it looks the
    // name up (§4.1).
    if let Some(code) = version_refused(out, &file, &ev, json) {
        return code;
    }
    let key = match explain_target(&mut ev, surface, &file.display, name) {
        Ok(k) => k,
        Err((msg, hint)) => {
            if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
                return code;
            }
            return usage_error(out, &msg, hint.as_deref(), json);
        }
    };
    let x = crate::explain::explain(&mut ev, key);
    let label = ev.key_label(key);
    let shown = shown_errors(&label, &x.value, &ev);
    let code = u8::from(!shown.is_empty());
    let errors = errors_json(&shown, &ev, Some(&file.display));
    // What the column's formula gives in place of a per-row override.
    let override_of = match key {
        Key::Cell(t, r, c) => match (
            &doc.tables[t].rows[r][c].content,
            &doc.tables[t].cols[c].formula,
        ) {
            (CellContent::Formula(..), Some((_, src))) => ev
                .column_formula_value(t, r, c)
                .map(|v| (crate::explain::one_line(&ev.source(*src).text), v)),
            _ => None,
        },
        _ => None,
    };
    let raised = ev.warning_count();
    let at = Locator::new(&ev, Some(&file.display));
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    // Where it is declared, its section and description: a cell's are its
    // table's.
    let (line, col, section, desc) = match key {
        Key::Val(i) => {
            let d = &doc.values[i];
            (d.line, 0, &d.section, &d.desc)
        }
        Key::Cell(t, r, c) => {
            let (line, col) = match ev.frame_at(&Frame::Cell(t as u32, r as u32, c as u32)) {
                PlaceAt::Line(l, c) => (l, c),
                PlaceAt::Src(..) => unreachable!("a cell is in the file"),
            };
            let table = &doc.tables[t];
            (line, col, &table.section, &table.desc)
        }
        _ => unreachable!("only values and table cells are explained"),
    };
    if json {
        let kind = match key {
            Key::Val(i) if doc.values[i].is_input() => "input",
            Key::Val(_) => "formula",
            Key::Cell(t, r, c) => {
                let computed = doc.tables[t].cols[c].formula.is_some();
                match (&doc.tables[t].rows[r][c].content, computed) {
                    (CellContent::Formula(..), true) => "override",
                    (CellContent::Formula(..), false) => "cell-formula",
                    (_, true) => "computed",
                    (_, false) => "data",
                }
            }
            _ => unreachable!("only values and table cells are explained"),
        };
        let value = |v: &Value| {
            ev.load_cells(v);
            crate::value::to_json_at(v, &ev.reg, &|x| at.at(x))
        };
        // MCP keeps the first `LIST_CAP` (§15.4).
        let (shown_reads, reads_omitted) = cap(x.reads.len(), out.caps());
        let reads: Vec<Json> = x
            .reads
            .iter()
            .take(shown_reads)
            .map(|r| {
                let place = r.key.and_then(|k| crate::explain::declared_at(&doc, k));
                let (file, line, col) = match place {
                    Some((l, c)) => (json!(file.display), json!(l + 1), json!(doc.file_col(l, c))),
                    None => (Json::Null, Json::Null, Json::Null),
                };
                json!({
                    "text": esc(&r.text), "name": r.key.map(|k| esc(&ev.key_label(k)).into_owned()),
                    "display": r.display, "file": file, "line": line, "col": col,
                })
            })
            .collect();
        let mut head = json!({
            "name": esc(&label), "kind": kind, "file": file.display, "line": line + 1,
            "col": doc.file_col(line, col), "formula": esc(&x.formula),
            "substituted": x.substituted.as_deref().map(esc), "reads": reads,
            "section": section.as_deref().map(esc),
            "description": if desc.is_empty() { Json::Null } else { json!(esc(&desc.join(" "))) },
        });
        if reads_omitted > 0 {
            head["reads_omitted"] = json!(reads_omitted);
        }
        if let Some((formula, v)) = &override_of {
            head["column_formula"] = json!(esc(formula));
            head["column_value"] = value(v);
        }
        let head = head.to_string();
        // `value` sorts last, as serde_json writes the keys; never cut.
        let room = out.room();
        let v = value_json_text(&ev, &x.value, Some(&file.display), room);
        if head.len() + v.len() > room {
            out.overflow();
            return 2;
        }
        let (stale, _) = stale_warnings(surface, &file, &doc, &ev);
        warnings.extend(stale);
        let parts = vec![&head[..head.len() - 1], ",\"value\":", &v, "}"];
        print_envelope(out, &errors, &warnings, &[("explain", parts)]);
        return code;
    }
    let mut text = String::new();
    if let Some(s) = section {
        text.push_str(&format!("## {}\n", esc(s)));
    }
    for d in desc {
        text.push_str(&format!("# {}\n", esc(d)));
    }
    let label = esc(&label);
    let indent = " ".repeat(label.chars().map(crate::text::display_width).sum());
    text.push_str(&format!("{label} = {}\n", esc(&x.formula)));
    let mut last = x.formula.clone();
    if let Some(sub) = x.substituted.filter(|s| *s != last) {
        text.push_str(&format!("{indent} = {}\n", esc(&sub)));
        last = sub;
    }
    ev.load_cells(&x.value);
    let shown_value = display(&x.value, &ev.reg);
    if shown_value != last {
        text.push_str(&format!("{indent} = {}\n", esc(&shown_value)));
    }
    if let Some((formula, v)) = &override_of {
        text.push_str(&format!(
            "  note: a per-row override; the column's formula, {}, gives {}\n",
            esc(formula),
            esc(&display(v, &ev.reg))
        ));
    }
    let (_, stale) = stale_warnings(surface, &file, &doc, &ev);
    out.print(&text);
    out.eprint(&errors_text(&shown, &at, &[]));
    out.eprint(&raised);
    out.eprint(&stale);
    code
}

/// The value or table cell `name` names for `explain`, or why it names
/// none (a `usage` message and hint): a table, a row, a column, a grid, a
/// grid cell, a function, an expression, or nothing in the file.
/// A file for another vinex version (§4.1), evaluated by `ev`: its error,
/// naming nothing, and exit 1; `None` for a file of this version.
fn version_refused(out: &mut Output, file: &File, ev: &Evaluator, json: bool) -> Option<u8> {
    let Some(v @ Value::Error(e)) = &ev.doc.refused else {
        return None;
    };
    let at = Locator::new(ev, Some(&file.display));
    if json {
        let mut d = diagnostic(e.code, &e.msg, e.hint.as_deref(), None, None, None);
        (d["file"], d["line"], d["col"]) = at.at(&e.origin);
        let d: std::rc::Rc<str> = d.to_string().into();
        print_envelope(out, &[d], &[], &[]);
    } else {
        let own: Vec<usize> = e.origin.iter().map(|o| o.0).collect();
        out.eprint(&errors_text(&[(String::new(), v.clone())], &at, &own));
    }
    Some(1)
}

fn explain_target(
    ev: &mut Evaluator,
    surface: Surface,
    file: &str,
    name: &str,
) -> Result<Key, (String, Option<String>)> {
    let doc = ev.doc;
    // Blanks around a name are not part of it (as `set`'s targets).
    let name = name.trim();
    if name.is_empty() {
        let msg = "the name is empty; explain takes a value or a table cell";
        return Err((msg.into(), None));
    }
    // A cell to explain in table `t`: its first computed column, or its
    // first column.
    let example = |t: usize| {
        let cols = &doc.tables[t].cols;
        let c = cols.iter().find(|c| c.formula.is_some()).or(cols.first());
        c.map_or("col", |c| c.name.as_str())
    };
    let neither = || format!("`{name}` is not a value or a table cell in {file}");
    let grid = |what: &str| format!("`{name}` is a {what}; explain takes a value or a table cell");
    if let Ok(n) = crate::text::ident(name) {
        let n = n.as_ref();
        if let Some(&i) = doc.value_idx.get(n) {
            return Ok(Key::Val(i));
        }
        if let Some(&t) = doc.table_idx.get(n) {
            let msg = format!(
                "`{n}` is a table; explain one of its cells, such as `{n}[1].{}`",
                example(t)
            );
            return Err((msg, None));
        }
        if doc.grid_idx.contains_key(n) {
            return Err((grid("grid"), None));
        }
        if doc.fns.contains_key(n) {
            let msg = format!("`{n}` is a function; explain a value that calls it");
            return Err((msg, None));
        }
        let names = doc.value_idx.keys().chain(doc.table_idx.keys());
        let hint = crate::util::closest(n, names)
            .first()
            .map(|c| format!("did you mean `{c}`?"));
        return Err((neither(), hint));
    }
    let expression = || {
        let quoted = shell_quoted(name);
        let msg = "explain takes a value or a table cell, not an expression".to_string();
        let hint = match surface {
            Surface::Cli => format!("for an expression, use `vinex eval -f {file} {quoted}`"),
            Surface::Mcp => format!(
                "call vinex_eval with {{\"expr\": {}, \"file\": {}}}",
                json!(name),
                json!(file)
            ),
        };
        Err((msg, Some(hint)))
    };
    let Ok(e) = parse_expression(name, &ev.reg) else {
        return Err((neither(), None));
    };
    let table = |id| match &e[id] {
        Node::Name(t, _) => doc.table_idx.get(&***t).copied(),
        _ => None,
    };
    match e.root_node() {
        Node::Member(inner, col, _) => match &e[*inner] {
            Node::Index(base, sel, _) => {
                let Node::Name(tname, _) = &e[*base] else {
                    return expression();
                };
                let Some(t) = table(*base) else {
                    let value = doc.value_idx.contains_key(&***tname);
                    let hint = value
                        .then(|| format!("`{tname}` is a value; explain it, or a cell of a table"));
                    return Err((format!("no table `{tname}`"), hint));
                };
                let Some(c) = doc.tables[t].col(col) else {
                    return Err((format!("no column `{col}` in `{tname}`"), None));
                };
                let r = target_row(ev, t, &e, *sel, name).map_err(|m| (m, None))?;
                Ok(Key::Cell(t, r, c))
            }
            Node::Name(g, _) if doc.grid_idx.contains_key(&***g) => Err((grid("grid cell"), None)),
            _ => match table(*inner) {
                Some(t) if doc.tables[t].col(col).is_some() => {
                    let msg = format!(
                        "`{name}` is a column; explain one of its cells, such as `{}[1].{col}`",
                        doc.tables[t].name
                    );
                    Err((msg, None))
                }
                _ => expression(),
            },
        },
        Node::Index(base, ..) => match table(*base) {
            Some(t) => {
                let msg = format!(
                    "`{name}` is a row; explain one of its cells, such as `{name}.{}`",
                    example(t)
                );
                Err((msg, None))
            }
            None => expression(),
        },
        _ => expression(),
    }
}

/// `text` quoted for a POSIX shell: in double quotes, or in single ones
/// when double ones would change it (`"`, `$`, `` ` ``, `\`, `!`).
fn shell_quoted(text: &str) -> String {
    let special = |c: char| matches!(c, '"' | '$' | '`' | '\\' | '!');
    if !text.contains(special) {
        format!("\"{text}\"")
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// `vinex check <file>… [--overrides]`, and `vinex calc` (`calc`: whether
/// it is `--check`); returns the exit code (0–3, §14.4).
pub fn check(
    out: &mut Output,
    surface: Surface,
    args: &[FileArg],
    json: bool,
    calc: Option<bool>,
    list_overrides: bool,
) -> u8 {
    // MCP caps long lists (§15.4).
    let caps = out.caps();
    let mut code = 0u8;
    // `check --overrides`: every file's overrides, as JSON.
    let mut all_overrides: Vec<Json> = Vec::new();
    let mut reports = Vec::new();
    // Every file's diagnostics, each with its `file` (§14.3).
    let mut all_errors: Vec<Json> = Vec::new();
    let mut all_warnings: Vec<Json> = Vec::new();
    // For MCP: the errors and warnings past the cap, counted, not built.
    let (mut errors_left, mut warnings_left) = (0usize, 0usize);
    // A file that failed before its work was done: its entry, unwritten.
    let failed_entry =
        |file: &str| json!({"file": file, "ok": false, "written": false, "changes": []});
    // For MCP, the writes wait until the report is built (SPEC §15.6): each
    // file's entry in `reports`, where it goes, its text, and what was read.
    let mut writes: Vec<(usize, FileArg, Dest, String, File)> = Vec::new();
    for arg in args {
        let path = arg.path();
        // A file that can't be read (or, for `calc`, written) gets an entry
        // and that one error; the other files are still processed.
        let refused = |out: &mut Output,
                       e: FileError,
                       reports: &mut Vec<Json>,
                       errors: &mut Vec<Json>|
         -> u8 {
            let (exit, j, text) = file_error(&arg.display(), e);
            if json {
                reports.push(failed_entry(&arg.display()));
                errors.push(j);
            } else {
                out.eprint(&format!("{text}\n"));
                if exit == 1 {
                    out.eprint(&format!("{}: failed, 1 error(s)\n", esc(&arg.display())));
                }
            }
            exit
        };
        crate::limits::start_file();
        let file = match arg.load() {
            Ok(f) => f,
            Err(e) => {
                code = combine(code, refused(out, e, &mut reports, &mut all_errors));
                continue;
            }
        };
        let mut dest = None;
        if calc == Some(false) && path.as_os_str() != "-" {
            match arg.writable() {
                Ok(d) => dest = Some(d),
                Err(e) => {
                    code = combine(code, refused(out, e, &mut reports, &mut all_errors));
                    continue;
                }
            }
        }
        let mut edits = Vec::new();
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        // The changes as JSON (only for --json; for MCP, the first
        // `LIST_CAP`, the rest counted), how many, and how many stale.
        let mut changes = Vec::new();
        let mut changes_omitted = 0usize;
        // This file's errors and warnings past the cap (MCP), counted.
        let (mut file_errors_left, mut file_warnings_left) = (0usize, 0usize);
        let (mut n_changes, mut stale) = (0, 0);
        let mut text_out = String::new();
        let mut n_errors = 0;
        let mut n_warnings = 0;
        let mut n_overrides = 0;
        let mut overrides = Vec::new();
        let mut overrides_text = String::new();
        for d in &file.diags {
            let line = file.lines.get(d.line).map_or("", String::as_str);
            let col = report::char_col(line, d.col);
            let j = || report::diag_json_on(d, &file.display, col, caps);
            if d.sev == Sev::Error {
                n_errors += 1;
                if caps && all_errors.len() + errors.len() >= LIST_CAP {
                    file_errors_left += 1;
                } else {
                    errors.push(j());
                }
            } else {
                n_warnings += 1;
                if caps && all_warnings.len() + warnings.len() >= LIST_CAP {
                    file_warnings_left += 1;
                } else {
                    warnings.push(j());
                }
            }
            text_out.push_str(&report::render_on(d, &file.display, line, col));
        }
        let unmapped = |line: usize| file.places.get(line) == Some(&files::Place::Unmapped);
        for unit in &file.units {
            let doc = parse_doc(&unit.lines);
            let ev = Evaluator::new(&doc);
            let mut a = analyze(&doc, &ev, file.markdown);
            for d in a.diags.iter_mut().filter(|d| d.code == "pragma") {
                d.msg = report::pragma_message(surface).into();
            }
            for d in &a.diags {
                // `calc` adds the missing version line rather than warn about it.
                if calc == Some(false) && d.code == "pragma" {
                    continue;
                }
                let j = || report::diag_json(d, &file.display, &doc, caps);
                if d.sev == Sev::Error {
                    n_errors += 1;
                    if caps && all_errors.len() + errors.len() >= LIST_CAP {
                        file_errors_left += 1;
                    } else {
                        errors.push(j());
                    }
                } else {
                    n_warnings += 1;
                    if caps && all_warnings.len() + warnings.len() >= LIST_CAP {
                        file_warnings_left += 1;
                    } else {
                        warnings.push(j());
                    }
                }
                text_out.push_str(&report::render(d, &file.display, &doc));
            }
            // `calc` doesn't write into a block it can't map back (its
            // warning says so); `check` and `calc --check` still report it.
            let shown = a
                .changes
                .iter()
                .filter(|c| calc != Some(false) || !unmapped(c.line));
            for c in shown {
                let (line, old, new) = (c.line, &c.old, &c.new);
                n_changes += 1;
                stale += usize::from(old.is_some());
                if json {
                    if caps && changes.len() == LIST_CAP {
                        changes_omitted += 1;
                    } else {
                        let old = old.as_deref().map(esc);
                        let mut change = json!({"line": line + 1, "old": old, "new": esc(new)});
                        if c.removed.is_some() {
                            change["removed"] = json!(true);
                        }
                        changes.push(change);
                    }
                    // Stale annotations are warnings, unless calc fixes them.
                    if c.old.is_some() && calc != Some(false) {
                        if caps && all_warnings.len() + warnings.len() >= LIST_CAP {
                            file_warnings_left += 1;
                        } else {
                            let one = std::slice::from_ref(c);
                            warnings.extend(stale_json(surface, one, &doc, &file));
                        }
                    }
                }
                if calc.is_none() && old.is_some() {
                    if !json {
                        let hint = report::stale_hint_on(surface, &file.display, file.markdown);
                        text_out.push_str(&report::render_stale(c, &file.display, &doc, &hint));
                    }
                    n_warnings += 1;
                } else if calc == Some(true) {
                    let what = match old {
                        Some(o) if c.removed.is_some() => format!("`{}` → removed", esc(o)),
                        Some(o) => format!("`{}` → `{}`", esc(o), esc(new)),
                        None => format!("missing → `{}`", esc(new)),
                    };
                    text_out.push_str(&format!(
                        "{}:{}: would change: {what}\n",
                        esc(&file.display),
                        line + 1
                    ));
                }
            }
            edits.extend(a.edits.into_iter().filter(|e| !unmapped(e.line)));
            if list_overrides {
                let at = Locator::new(&ev, Some(&file.display));
                for o in report::overrides(&doc, &ev) {
                    n_overrides += 1;
                    let col = doc.file_col(o.line, o.col);
                    if json {
                        let value = |v: &Value| {
                            ev.load_cells(v);
                            crate::value::to_json_at(v, &ev.reg, &|x| at.at(x))
                        };
                        overrides.push(json!({
                            "name": esc(&o.name), "file": file.display, "line": o.line + 1,
                            "col": col, "formula": esc(&o.formula), "value": value(&o.value),
                            "column_value": value(&o.column_value),
                        }));
                    } else {
                        overrides_text.push_str(&format!(
                            "{}:{}:{col}: override: {} = {} (the column formula gives {})\n",
                            esc(&file.display),
                            o.line + 1,
                            esc(&o.name),
                            esc(&o.formula),
                            esc(&display(&o.column_value, &ev.reg)),
                        ));
                    }
                }
            }
        }
        // Out of a resource: the file fails with that one error, unwritten.
        // Memory and time are checked once more for work that took no step.
        crate::limits::check();
        if let Some(x) = crate::limits::exceeded() {
            let msg = x.message(&format!("`{}`", file.display), surface);
            if json {
                reports.push(failed_entry(&file.display));
                all_errors.push(resource_json(&msg, Some(&file.display)));
            } else {
                out.eprint(&format!("error[resource]: {}\n", esc(&msg)));
            }
            code = combine(code, 2);
            continue;
        }
        let mut file_code = if n_errors > 0 { 1 } else { 0 };
        // `written`: saved to disk; `changed`: the document changed (on disk
        // or on stdout).
        let mut wrote = false;
        let mut changed = false;
        // MCP: the text to write, once the report is built.
        let mut write = None;
        // `calc -` writes the document to stdout instead of a file.
        let mut document = None;
        match calc {
            Some(true) if n_changes > 0 || edits.iter().any(|e| e.kind == files::Kind::Insert) => {
                file_code = combine(file_code, 3)
            }
            Some(false) if file.path.as_os_str() == "-" => match files::apply(&file, &edits)
                .map_err(FileError::Internal)
                .and_then(|d| fits(&d).map(|()| d))
            {
                Ok(d) => {
                    document = Some(d);
                    changed = !edits.is_empty();
                }
                Err(e) => {
                    let (exit, j, text) = file_error(&file.display, e);
                    file_code = exit;
                    errors.push(j);
                    text_out.push_str(&text);
                    text_out.push('\n');
                }
            },
            Some(false) if !edits.is_empty() => {
                let saved = files::apply(&file, &edits)
                    .map_err(FileError::Internal)
                    .and_then(|text| match dest.take() {
                        // Written once the report is built.
                        Some(d) if caps => {
                            write = Some((d, text));
                            Ok(())
                        }
                        Some(d) => save(*arg, &d, &file, &text),
                        None => Err(FileError::Internal("no file to write".into())),
                    });
                match saved {
                    Ok(()) => {
                        wrote = true;
                        changed = true;
                    }
                    Err(e) => {
                        let (exit, j, text) = file_error(&file.display, e);
                        file_code = exit;
                        errors.push(j);
                        text_out.push_str(&text);
                        text_out.push('\n');
                    }
                }
            }
            _ => {}
        }
        code = combine(code, file_code);
        if json {
            let mut report = json!({
                "file": file.display,
                "ok": n_errors == 0 && errors.is_empty(),
                "written": wrote,
                "changes": changes,
            });
            if changes_omitted > 0 {
                report["changes_omitted"] = json!(changes_omitted);
            }
            all_errors.append(&mut errors);
            all_warnings.append(&mut warnings);
            errors_left += file_errors_left;
            warnings_left += file_warnings_left;
            all_overrides.append(&mut overrides);
            if let Some(d) = document {
                report["content"] = json!(d);
                report["stdout"] = json!(true);
            }
            reports.push(report);
            if let Some((dest, text)) = write {
                writes.push((reports.len() - 1, *arg, dest, text, file));
            }
        } else {
            if let Some(d) = document {
                out.print(&d);
            }
            out.eprint(&format!("{text_out}{overrides_text}"));
            let mut summary = vec![];
            if n_errors > 0 {
                summary.push(format!("{n_errors} error(s)"));
            }
            if n_warnings > 0 {
                summary.push(format!("{n_warnings} warning(s)"));
            }
            match calc {
                Some(false) if changed => {
                    if n_changes > 0 {
                        summary.push(format!("updated {n_changes} result(s)"));
                    }
                    if edits.iter().any(|e| e.kind == files::Kind::Insert) {
                        summary.push("added the version line".into());
                    }
                }
                Some(true) if n_changes > 0 => {
                    summary.push(format!("{n_changes} result(s) out of date"))
                }
                None if stale > 0 => {}
                _ => {}
            }
            if list_overrides {
                summary.push(format!("{n_overrides} override(s)"));
            }
            let mark = if file_code == 0 { "ok" } else { "failed" };
            if summary.is_empty() {
                out.eprint(&format!("{}: {mark}\n", esc(&file.display)));
            } else {
                out.eprint(&format!(
                    "{}: {mark}, {}\n",
                    esc(&file.display),
                    summary.join(", ")
                ));
            }
        }
    }
    if json {
        let overrides = Json::from(all_overrides).to_string();
        let print = |out: &mut Output, reports: &[Json], all_errors: &[Json]| {
            let files = Json::from(reports).to_string();
            let mut fields = vec![("files", vec![files.as_str()])];
            if list_overrides {
                fields.push(("overrides", vec![overrides.as_str()]));
            }
            print_report(
                out,
                (all_errors, errors_left),
                (&all_warnings, warnings_left),
                &fields,
            );
        };
        print(out, &reports, &all_errors);
        // MCP: the report fits; now the files are written, unless the call
        // ran out of time meanwhile. A write that fails is reported.
        if !writes.is_empty() && !out.overflowed() {
            last_check();
            let mut failed = false;
            for (i, arg, dest, text, file) in writes {
                if let Some(x) = crate::limits::exceeded() {
                    let msg = x.message(&format!("`{}`", file.display), surface);
                    reports[i] = failed_entry(&file.display);
                    all_errors.push(resource_json(&msg, Some(&file.display)));
                    code = combine(code, 2);
                    failed = true;
                } else if let Err(e) = save(arg, &dest, &file, &text) {
                    let (exit, j, _) = file_error(&file.display, e);
                    reports[i]["written"] = json!(false);
                    reports[i]["ok"] = json!(false);
                    all_errors.push(j);
                    code = combine(code, exit);
                    failed = true;
                }
            }
            if failed {
                out.reset();
                print(out, &reports, &all_errors);
            }
        }
    }
    code
}

/// `vinex fmt <file>… [--check]` (§14.7): each file laid out canonically,
/// or with `check` the lines that would change; returns the exit code
/// (0–3, §14.4). Streams as `calc`: the report and each file's summary on
/// stderr, `fmt -`'s document on stdout.
pub fn fmt(out: &mut Output, surface: Surface, args: &[FileArg], check: bool, json: bool) -> u8 {
    let caps = out.caps();
    let mut code = 0u8;
    let mut reports = Vec::new();
    let mut all_errors: Vec<Json> = Vec::new();
    let mut all_warnings: Vec<Json> = Vec::new();
    let (mut errors_left, mut warnings_left) = (0usize, 0usize);
    let failed_entry =
        |file: &str| json!({"file": file, "ok": false, "written": false, "changes": []});
    // For MCP, the writes wait until the report is built (SPEC §15.6).
    let mut writes: Vec<(usize, FileArg, Dest, String, File)> = Vec::new();
    for arg in args {
        let path = arg.path();
        // A file that can't be read or written gets an entry and that one
        // error; the other files are still processed.
        let refused = |out: &mut Output,
                       e: FileError,
                       reports: &mut Vec<Json>,
                       errors: &mut Vec<Json>|
         -> u8 {
            let (exit, j, text) = file_error(&arg.display(), e);
            if json {
                reports.push(failed_entry(&arg.display()));
                errors.push(j);
            } else {
                out.eprint(&format!("{text}\n"));
                if exit == 1 {
                    let file = esc(&arg.display()).into_owned();
                    out.eprint(&format!(
                        "{file}: failed, 1 error(s); nothing was written\n"
                    ));
                }
            }
            exit
        };
        crate::limits::start_file();
        let file = match arg.load() {
            Ok(f) => f,
            Err(e) => {
                code = combine(code, refused(out, e, &mut reports, &mut all_errors));
                continue;
            }
        };
        // Every refusal holds even when nothing would change (§14.6).
        let mut dest = None;
        if !check && path.as_os_str() != "-" {
            match arg.writable() {
                Ok(d) => dest = Some(d),
                Err(e) => {
                    code = combine(code, refused(out, e, &mut reports, &mut all_errors));
                    continue;
                }
            }
        }
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let (mut file_errors_left, mut file_warnings_left) = (0usize, 0usize);
        let mut text_out = String::new();
        let (mut n_errors, mut n_warnings) = (0, 0);
        let mut push = |d: &Diag, j: &dyn Fn() -> Json, text: String| {
            if d.sev == Sev::Error {
                n_errors += 1;
                if caps && all_errors.len() + errors.len() >= LIST_CAP {
                    file_errors_left += 1;
                } else {
                    errors.push(j());
                }
            } else {
                n_warnings += 1;
                if caps && all_warnings.len() + warnings.len() >= LIST_CAP {
                    file_warnings_left += 1;
                } else {
                    warnings.push(j());
                }
            }
            text_out.push_str(&text);
        };
        // The Markdown structure: a `fence-attribute` error refuses the
        // file (D7); its warnings are reported.
        for d in &file.diags {
            let line = file.lines.get(d.line).map_or("", String::as_str);
            let col = report::char_col(line, d.col);
            let j = || report::diag_json_on(d, &file.display, col, caps);
            push(d, &j, report::render_on(d, &file.display, line, col));
        }
        let formatted = match file.diags.iter().any(|d| d.sev == Sev::Error) {
            true => Err(crate::fmt::FmtError::Refused(Vec::new())),
            false => crate::fmt::format(&file),
        };
        if let Err(crate::fmt::FmtError::Refused(list)) = &formatted {
            for r in list {
                let d = &r.diag;
                let j = || report::diag_json_on(d, &file.display, r.col, caps);
                push(d, &j, report::render_on(d, &file.display, &r.text, r.col));
            }
        }
        // Out of a resource: the file fails with that one error, unwritten.
        crate::limits::check();
        if let Some(x) = crate::limits::exceeded() {
            let msg = x.message(&format!("`{}`", file.display), surface);
            if json {
                reports.push(failed_entry(&file.display));
                all_errors.push(resource_json(&msg, Some(&file.display)));
            } else {
                out.eprint(&format!("error[resource]: {}\n", esc(&msg)));
            }
            code = combine(code, 2);
            continue;
        }
        let mut file_code = 0;
        // The changes as JSON; for MCP, the first `LIST_CAP`, the rest
        // counted (§15.4).
        let mut changes = Vec::new();
        let mut changes_omitted = 0usize;
        let mut n_changes = 0;
        let mut wrote = false;
        // MCP: the text to write, once the report is built.
        let mut write = None;
        // `fmt -` writes the document to stdout instead of a file.
        let mut document = None;
        let failed = |e: FileError, errors: &mut Vec<Json>, text_out: &mut String| {
            let (exit, j, text) = file_error(&file.display, e);
            errors.push(j);
            text_out.push_str(&text);
            text_out.push('\n');
            exit
        };
        match formatted {
            Err(crate::fmt::FmtError::Refused(_)) => file_code = 1,
            Err(crate::fmt::FmtError::TooLarge) => {
                let msg = format!(
                    "`{}` formatted would be larger than 50 MB, the most vinex reads; nothing was written",
                    file.display
                );
                errors.push(diagnostic(
                    "limit",
                    &msg,
                    None,
                    Some(&file.display),
                    None,
                    None,
                ));
                text_out.push_str(&format!("error[limit]: {}\n", esc(&msg)));
                n_errors += 1;
                file_code = 1;
            }
            Err(crate::fmt::FmtError::Internal(m)) => {
                file_code = failed(FileError::Internal(m), &mut errors, &mut text_out);
            }
            // Ran out of a resource: reported above.
            Err(crate::fmt::FmtError::Resource) => {}
            Ok(f) => {
                n_changes = f.changes.len();
                for c in &f.changes {
                    let old = c.old.as_deref().map(esc);
                    if json && caps && changes.len() == LIST_CAP {
                        changes_omitted += 1;
                    } else if json {
                        changes.push(json!({"line": c.line + 1, "old": old, "new": esc(&c.new)}));
                    } else if check {
                        let what = match &old {
                            Some(o) => format!("would change: `{o}` → `{}`", esc(&c.new)),
                            None => format!("would insert: `{}`", esc(&c.new)),
                        };
                        let file = esc(&file.display);
                        text_out.push_str(&format!("{file}:{}: {what}\n", c.line + 1));
                    }
                }
                if check {
                    if n_changes > 0 {
                        file_code = 3;
                    }
                } else if path.as_os_str() == "-" {
                    document = Some(f.text);
                } else if n_changes > 0 {
                    let saved = match dest.take() {
                        // Written once the report is built.
                        Some(d) if caps => {
                            write = Some((d, f.text));
                            Ok(())
                        }
                        Some(d) => save(*arg, &d, &file, &f.text),
                        None => Err(FileError::Internal("no file to write".into())),
                    };
                    match saved {
                        Ok(()) => wrote = true,
                        Err(e) => file_code = failed(e, &mut errors, &mut text_out),
                    }
                }
            }
        }
        code = combine(code, file_code);
        if json {
            let mut report = json!({
                "file": file.display,
                "ok": n_errors == 0 && errors.is_empty(),
                "written": wrote,
                "changes": changes,
            });
            if changes_omitted > 0 {
                report["changes_omitted"] = json!(changes_omitted);
            }
            all_errors.append(&mut errors);
            all_warnings.append(&mut warnings);
            errors_left += file_errors_left;
            warnings_left += file_warnings_left;
            if let Some(d) = document {
                report["content"] = json!(d);
                report["stdout"] = json!(true);
            }
            reports.push(report);
            if let Some((dest, text)) = write {
                writes.push((reports.len() - 1, *arg, dest, text, file));
            }
        } else {
            if let Some(d) = document {
                out.print(&d);
            }
            out.eprint(&text_out);
            let mut summary = vec![];
            if n_errors > 0 {
                summary.push(format!("{n_errors} error(s)"));
            }
            if n_warnings > 0 {
                summary.push(format!("{n_warnings} warning(s)"));
            }
            match file_code {
                0 if n_changes > 0 => summary.push(format!("reformatted {n_changes} line(s)")),
                3 => summary.push(format!("{n_changes} line(s) not formatted")),
                _ => {}
            }
            let mark = if file_code == 0 { "ok" } else { "failed" };
            let mut line = format!("{}: {mark}", esc(&file.display));
            if !summary.is_empty() {
                line.push_str(&format!(", {}", summary.join(", ")));
            }
            if file_code == 1 {
                line.push_str("; nothing was written");
            }
            out.eprint(&format!("{line}\n"));
        }
    }
    if json {
        let print = |out: &mut Output, reports: &[Json], all_errors: &[Json]| {
            let files = Json::from(reports).to_string();
            let fields = [("files", vec![files.as_str()])];
            print_report(
                out,
                (all_errors, errors_left),
                (&all_warnings, warnings_left),
                &fields,
            );
        };
        print(out, &reports, &all_errors);
        // MCP: the report fits; now the files are written, unless the call
        // ran out of time meanwhile. A write that fails is reported.
        if !writes.is_empty() && !out.overflowed() {
            last_check();
            let mut failed = false;
            for (i, arg, dest, text, file) in writes {
                if let Some(x) = crate::limits::exceeded() {
                    let msg = x.message(&format!("`{}`", file.display), surface);
                    reports[i] = failed_entry(&file.display);
                    all_errors.push(resource_json(&msg, Some(&file.display)));
                    code = combine(code, 2);
                    failed = true;
                } else if let Err(e) = save(arg, &dest, &file, &text) {
                    let (exit, j, _) = file_error(&file.display, e);
                    reports[i]["written"] = json!(false);
                    reports[i]["ok"] = json!(false);
                    all_errors.push(j);
                    code = combine(code, exit);
                    failed = true;
                }
            }
            if failed {
                out.reset();
                print(out, &reports, &all_errors);
            }
        }
    }
    code
}

/// `vinex inputs <file>`; returns the exit code (0–2, §14.4).
pub fn inputs(out: &mut Output, surface: Surface, arg: FileArg, json: bool) -> u8 {
    let caps = out.caps();
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let ev = Evaluator::new(&doc);
    // Every static error `check` finds (it reports on the whole file), then
    // each input whose value is an error that started elsewhere.
    let statics = report::static_errors(&doc, &ev);
    let mut err: String = statics
        .iter()
        .map(|d| report::render(d, &file.display, &doc))
        .collect();
    // The inputs' errors not reported yet, for text.
    let mut new_errors = Vec::new();
    // The inputs' JSON array, as text, while it fits (`--max-output`).
    let mut items = String::from("[");
    let room = out.room();
    let mut errors: Vec<std::rc::Rc<str>> = statics
        .iter()
        .map(|d| {
            report::diag_json(d, &file.display, &doc, caps)
                .to_string()
                .into()
        })
        .collect();
    // Reported once per code and place, in linear time.
    let place =
        |code: &str, line: &Json, col: &Json| (code.to_string(), line.as_u64(), col.as_u64());
    let mut seen: std::collections::HashSet<_> = statics
        .iter()
        .map(|d| {
            let j = report::diag_json(d, &file.display, &doc, caps);
            place(d.code.as_str(), &j["line"], &j["col"])
        })
        .collect();
    let locator = Locator::new(&ev, Some(&file.display));
    // Exit 1 on any error, as `check` would (§14.4).
    let mut failed = !statics.is_empty();
    let mut listing = String::new();
    let mut section: Option<&String> = None;
    for (i, d) in doc.values.iter().enumerate() {
        // A declaration that doesn't parse is listed too, as its error.
        if !d.is_input() && d.expr.is_ok() {
            continue;
        }
        let v = ev.value(i);
        let shown = shown_errors(&d.name, &v, &ev);
        failed |= !shown.is_empty();
        let at = Some(file.display.as_str());
        for (e, error) in errors_json(&shown, &ev, at).into_iter().zip(shown) {
            let Value::Error(x) = &error.1 else { continue };
            let (_, line, col) = locator.at(&x.origin);
            if seen.insert(place(x.code, &line, &col)) {
                errors.push(e);
                new_errors.push(error);
            }
        }
        if json {
            if items.len() > room {
                // Too large to send: nothing more is built.
                continue;
            }
            let head = json!({
                "name": d.name,
                "file": file.display,
                "line": d.line + 1,
                "col": doc.file_col(d.line, 0),
                "section": d.section.as_deref().map(esc),
                "description": if d.desc.is_empty() { Json::Null } else { json!(esc(&d.desc.join(" "))) },
            })
            .to_string();
            if items.len() > 1 {
                items.push(',');
            }
            // `value` sorts last, as serde_json writes the keys.
            items.push_str(&head[..head.len() - 1]);
            items.push_str(",\"value\":");
            let left = room.saturating_sub(items.len());
            items.push_str(&value_json_text(&ev, &v, at, left));
            items.push('}');
            continue;
        }
        if d.section.as_ref() != section {
            if let Some(s) = &d.section {
                listing.push_str(&format!("## {}\n", esc(s)));
            }
            section = d.section.as_ref();
        }
        let desc = if d.desc.is_empty() {
            String::new()
        } else {
            format!("  # {}", esc(&d.desc.join(" ")))
        };
        listing.push_str(&format!("{} = {}{desc}\n", d.name, display(&v, &ev.reg)));
    }
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    if json && items.len() > room {
        out.overflow();
        return 2;
    }
    let (warnings, warning) = stale_warnings(surface, &file, &doc, &ev);
    if json {
        items.push(']');
        print_envelope(out, &errors, &warnings, &[("inputs", vec![&items])]);
    } else {
        err.push_str(&errors_text(
            &new_errors,
            &Locator::new(&ev, Some(&file.display)),
            &[],
        ));
        err.push_str(&warning);
        out.print(&listing);
        out.eprint(&err);
    }
    u8::from(failed)
}

/// Refuses a value or formula given on the command line that doesn't
/// parse (`usage`, exit 2), with the parser's hint.
fn refuse_unparsed(out: &mut Output, text: &str, pe: &ParseError, json: bool) -> u8 {
    out.unbounded();
    let msg = format!("cannot parse `{text}`: {}", pe.msg);
    if json {
        let j = diagnostic("usage", &msg, pe.hint.as_deref(), None, None, None);
        print_envelope(out, &[j], &[], &[]);
    } else {
        let mut text = format!("error[usage]: {}\n", esc(&msg));
        if let Some(h) = &pe.hint {
            text.push_str(&format!("  hint: {}\n", esc(h)));
        }
        out.eprint(&text);
    }
    2
}

/// Refuses a number beyond the literal limits at bytes `span` of `text`,
/// the value given for `target` (§12.1): `limit`, exit 2, named by it,
/// located in it.
fn refuse_too_big(
    out: &mut Output,
    target: &str,
    text: &str,
    span: (usize, usize),
    msg: &str,
    json: bool,
) -> u8 {
    out.unbounded();
    let off = span.0.min(text.len());
    let off = (0..=off)
        .rev()
        .find(|&k| text.is_char_boundary(k))
        .unwrap_or(0);
    let start = text[..off].rfind('\n').map_or(0, |k| k + 1);
    let end = text[off..].find('\n').map_or(text.len(), |k| off + k);
    let line = text[..off].matches('\n').count() + 1;
    let col = text[start..off].chars().count() + 1;
    if json {
        let mut j = diagnostic("limit", msg, None, None, Some(line), Some(col));
        j["names"] = json!([target]);
        print_envelope(out, &[j], &[], &[]);
    } else {
        let label = format!("<value of {target}>");
        let at = report::Place {
            file: &label,
            line,
            col,
            text: &text[start..end],
            span: (off - start, span.1.min(end).max(off) - start),
        };
        out.eprint(&report::layout(
            Sev::Error,
            "limit",
            msg,
            None,
            Some(at),
            None,
        ));
    }
    2
}

/// One assignment of `set`: as typed on the command line (`name=value`,
/// split here), or a target and its value (an MCP `assignments` entry).
pub enum Assign {
    Text(String),
    Pair(String, String),
}

/// What `set` is asked to do, besides the file.
pub struct SetArgs<'a> {
    pub assignments: &'a [Assign],
    /// Values or expressions to show (`--get`, `get`).
    pub get: &'a [String],
    /// Rates: `EUR=1.10 USD` as typed, or MCP `rates` entries.
    pub rates: &'a [Assign],
    pub write: bool,
    pub force: bool,
}

/// Where `s` is split as an assignment (§14.1): its first `=` outside
/// strings and brackets that isn't part of `==`, `!=`, `<=` or `>=`; or, with
/// `Err`, the byte offset of a top-level `==` (`t[1].b==5`), if any.
fn assignment_split(s: &str) -> Result<usize, Option<usize>> {
    let b = s.as_bytes();
    let (mut depth, mut in_str, mut escape) = (0i64, false, false);
    let mut double = None;
    let mut k = 0;
    while k < b.len() {
        let c = b[k];
        if in_str {
            if escape {
                escape = false;
            } else if c == b'\\' {
                escape = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b'=' if depth == 0 => {
                    if b.get(k + 1) == Some(&b'=') {
                        double.get_or_insert(k);
                        k += 2;
                        continue;
                    }
                    if k == 0 || !b"!<>".contains(&b[k - 1]) {
                        return Ok(k);
                    }
                }
                _ => {}
            }
        }
        k += 1;
    }
    Err(double)
}

fn split_assignment(s: &str) -> Option<(&str, &str)> {
    let k = assignment_split(s).ok()?;
    Some((s[..k].trim(), s[k + 1..].trim()))
}

impl Assign {
    /// The target (or currency) and the value, trimmed; `None` for text
    /// that isn't an assignment.
    fn split(&self) -> Option<(&str, &str)> {
        match self {
            Assign::Text(s) => split_assignment(s),
            Assign::Pair(t, v) => Some((t.trim(), v.trim())),
        }
    }

    /// As the request wrote it: `name=value`, or `"name": "value"`.
    fn shown(&self) -> String {
        match self {
            Assign::Text(s) => s.clone(),
            Assign::Pair(t, v) => format!("{}: {}", json!(t), json!(v)),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Target {
    Value(usize),
    Cell(usize, usize, usize),
}

/// How a request names a rate in a message: `--rate EUR`, or `rates.EUR`.
fn rate_name(surface: Surface, code: &str) -> String {
    match surface {
        Surface::Cli => format!("--rate {code}"),
        Surface::Mcp => format!("rates.{code}"),
    }
}

/// How to allow overriding a formula: `use --force`, or `set "force": true`.
fn force_wording(surface: Surface) -> &'static str {
    match surface {
        Surface::Cli => "use --force",
        Surface::Mcp => "set \"force\": true",
    }
}

/// `vinex set <file> <assignment>… [--get …] [--rate …] [--write] [--force]`;
/// returns the exit code (0–2, §14.4).
pub fn set(out: &mut Output, surface: Surface, arg: FileArg, a: &SetArgs, json: bool) -> u8 {
    let (get, force) = (a.get, a.force);
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let stdin = arg.path().as_os_str() == "-";
    let mut dest = None;
    if a.write && !stdin {
        match arg.writable() {
            Ok(d) => dest = Some(d),
            Err(e) => return load_failed(out, &arg.display(), e, json),
        }
    }
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let fail_with = |out: &mut Output, code: &str, msg: String| {
        if json {
            let j = diagnostic(code, &msg, None, None, None, None);
            print_envelope(out, &[j], &[], &[]);
        } else {
            out.eprint(&format!("error[{code}]: {}\n", esc(&msg)));
        }
        2u8
    };
    // Out of time or memory, the file was read in part (§14.6): what looks
    // like a wrong target (`no table t`) is that, reported as such.
    let fail = |out: &mut Output, msg: String| {
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        out.unbounded();
        fail_with(out, "usage", msg)
    };
    // A value or formula that doesn't parse, with the parser's hint.
    let unparsed =
        |out: &mut Output, text: &str, pe: &ParseError| refuse_unparsed(out, text, pe, json);
    // A unit literal naming a value hints how to use it (§8.3).
    let known = |n: &str| doc.value_idx.contains_key(n).then_some("value");
    let too_big =
        |out: &mut Output, target: &str, text: &str, span: (usize, usize), msg: String| {
            refuse_too_big(out, target, text, span, &msg, json)
        };
    if a.assignments.is_empty() && a.rates.is_empty() {
        let msg = match surface {
            Surface::Cli => "nothing to set: give `name=value` or --rate",
            Surface::Mcp => "nothing to set: give assignments or rates",
        };
        return fail(out, msg.into());
    }
    // A file for another vinex version is neither changed nor written:
    // every request is its error (§4.1).
    let refused: Vec<String> = match doc.refused {
        // Every request: each target, and each rate (as `--rate EUR`).
        Some(_) if get.is_empty() => a
            .assignments
            .iter()
            .map(|x| x.split().map_or_else(|| x.shown(), |(t, _)| t.to_string()))
            .chain(a.rates.iter().map(|r| {
                let code = match r {
                    Assign::Text(r) => r.split('=').next().unwrap_or(r).trim(),
                    Assign::Pair(c, _) => c.trim(),
                };
                rate_name(surface, code)
            }))
            .collect(),
        Some(_) => get.to_vec(),
        None => Vec::new(),
    };
    let (assignments, rates, write) = if doc.refused.is_some() {
        (&[][..], &[][..], false)
    } else {
        (a.assignments, a.rates, a.write)
    };
    let mut base = Evaluator::new(&doc);
    let mut ev = Evaluator::new(&doc);
    let mut edits: Vec<files::Edit> = Vec::new();
    let mut targets: Vec<(String, Target)> = Vec::new();
    // Each value's source and its target, which labels it in text (§12.3).
    let mut labels: Vec<(usize, String)> = Vec::new();
    // (table, row, column, cell text) for each cell assignment.
    let mut cell_writes: Vec<(usize, usize, usize, String)> = Vec::new();
    for x in assignments {
        let Some((target, value)) = x.split() else {
            let a = x.shown();
            let msg = format!("`{a}` is not an assignment; write `name=value`");
            // `t[1].b==5`: a cell override is written `= =5`.
            // Only a cell (`t[1].b`) takes a `=` formula override.
            let cell = |k: &usize| {
                let target = a[..*k].trim_end();
                target
                    .rsplit_once('.')
                    .is_some_and(|(t, _)| t.ends_with(']'))
            };
            let hint = assignment_split(&a).err().flatten().filter(cell).map(|k| {
                format!(
                    "to write an override, write `{}= ={}`",
                    &a[..k],
                    &a[k + 2..]
                )
            });
            return usage_error(out, &msg, hint.as_deref(), json);
        };
        let typed = value;
        let value = crate::doc::strip_grouping(value);
        // What --write puts in the file must stay on its line (§14.1).
        if write && typed.chars().any(|c| c == '\n' || c == '\r') {
            return fail(out, "the value must be a single line".into());
        }
        // A name is its NFKC form (§4.3), however it is typed.
        if let Ok(name) = crate::text::ident(target) {
            if write && crate::text::needs_escape(typed) {
                return fail(
                    out,
                    "the value must not contain control or invisible characters".into(),
                );
            }
            let Some(&i) = doc.value_idx.get(name.as_ref()) else {
                return fail(
                    out,
                    format!("`{target}` is not a value in {}", file.display),
                );
            };
            let decl = &doc.values[i];
            if !decl.is_input() && !force {
                return fail(
                    out,
                    format!(
                        "`{target}` is a formula, not an input; {} to override it",
                        force_wording(surface)
                    ),
                );
            }
            let src = ev.add_source(Source {
                text: value.clone(),
                map: vec![(0, usize::MAX, 0)],
            });
            let e = crate::parser::parse_known(&value, 0, &ev.reg, false, &known);
            match &e {
                Err(pe) if pe.code == "limit" => {
                    return too_big(out, &name, &value, pe.span, pe.msg.clone())
                }
                Err(pe) => return unparsed(out, &value, pe),
                Ok(_) => {}
            }
            ev.value_overrides.insert(i, (e, src));
            labels.push((src, name.to_string()));
            if write {
                match decl.rhs {
                    Some((line, start, end)) => edits.push(files::Edit {
                        line,
                        start,
                        end,
                        text: format!(" {value}"),
                        kind: files::Kind::Replace,
                    }),
                    None => {
                        return fail(
                            out,
                            format!("`{target}` spans several lines; edit it by hand"),
                        )
                    }
                }
            }
            if targets.iter().any(|(_, t)| *t == Target::Value(i)) {
                return fail(out, format!("`{target}` is assigned more than once"));
            }
            targets.push((name.into_owned(), Target::Value(i)));
            continue;
        }
        // table[row].column
        let e = match parse_expression(target, &ev.reg) {
            Ok(e) => e,
            Err(pe) => return fail(out, format!("cannot parse target `{target}`: {}", pe.msg)),
        };
        let Node::Member(inner, col, _) = e.root_node() else {
            return fail(
                out,
                format!("`{target}` is not a name or a table cell like `t[2].col`"),
            );
        };
        let Node::Index(tname, sel, _) = &e[*inner] else {
            return fail(
                out,
                format!("`{target}` is not a table cell like `t[2].col`"),
            );
        };
        let Node::Name(tname, _) = &e[*tname] else {
            return fail(out, format!("`{target}` is not a table cell"));
        };
        let Some(&t) = doc.table_idx.get(&**tname) else {
            return fail(out, format!("no table `{tname}`"));
        };
        let table = &doc.tables[t];
        let Some(c) = table.col(col) else {
            return fail(out, format!("no column `{col}` in `{tname}`"));
        };
        let r = match target_row(&mut ev, t, &e, *sel, target) {
            Ok(r) => r,
            Err(msg) => return fail(out, msg),
        };
        if let Some((other, _)) = targets.iter().find(|(_, x)| *x == Target::Cell(t, r, c)) {
            return fail(out, format!("`{target}` and `{other}` are the same cell"));
        }
        // Shown with the table and column as they are named (§4.3).
        let shown_target = match (target.find('['), target.rfind(']')) {
            (Some(a), Some(b)) if a < b => format!("{tname}{}.{col}", &target[a..=b]),
            _ => target.to_string(),
        };
        let computed = table.cols[c].formula.is_some();
        if computed && !force {
            return fail(
                out,
                format!(
                    "`{tname}.{col}` is a computed column; {} to write a per-row override",
                    force_wording(surface)
                ),
            );
        }
        let (content, shown) = match read_cell(typed, computed, &doc, t, c, &ev.reg, write) {
            Ok(CellRead::Data(content, shown)) => (content, shown),
            Ok(CellRead::Formula(parsed, f)) => {
                let src = ev.add_source(Source {
                    text: f.clone(),
                    map: vec![(0, usize::MAX, 0)],
                });
                let shown = format!("= {}", escape_pipes(&f));
                labels.push((src, shown_target.clone()));
                (CellContent::Formula(parsed, src), shown)
            }
            Err(CellRefused::Usage(m)) => return fail(out, m),
            Err(CellRefused::TooBig(text, span, msg)) => {
                return too_big(out, &shown_target, &text, span, msg)
            }
            Err(CellRefused::Unparsed(text, pe)) => return unparsed(out, &text, &pe),
        };
        // A literal converted into the column's unit between calendar and
        // fixed time warns, at the cell (§8.3).
        // Its source is the cell's line with the new text: where `--write`
        // puts it (after one blank), or else where the cell's text is now.
        if ev.reg.noted() {
            let cell = &table.rows[r][c];
            let line = doc.line_text.get(&cell.line).map_or("", String::as_str);
            let raw = line.get(cell.start..cell.end).unwrap_or("");
            let (before, after) = (
                line.get(..cell.start).unwrap_or(""),
                line.get(cell.end..).unwrap_or(""),
            );
            let (text, from) = if write {
                (format!("{before} {shown} {after}"), cell.start + 1)
            } else if raw.trim().is_empty() {
                let k = raw.len().min(1);
                (
                    format!("{before}{}{shown}{after}", &raw[..k]),
                    cell.start + k,
                )
            } else {
                let lead = raw.len() - raw.trim_start().len();
                let tail = &raw[raw.trim_end().len()..];
                (
                    format!("{before}{}{shown}{tail}{after}", &raw[..lead]),
                    cell.start + lead,
                )
            };
            let src = ev.add_source(Source {
                text,
                map: vec![(0, cell.line, 0)],
            });
            ev.conventions(WarnScope::Column(t, c), (src, (from, from + shown.len())));
        }
        ev.cell_overrides.insert((t, r, c), content);
        cell_writes.push((t, r, c, shown));
        targets.push((shown_target, Target::Cell(t, r, c)));
    }
    let mut rated: Vec<String> = Vec::new();
    let malformed = |r: &Assign| match surface {
        Surface::Cli => format!("--rate expects \"EUR=1.10 USD\", got `{}`", r.shown()),
        Surface::Mcp => format!(
            "rates expects {{\"EUR\": \"1.10 USD\"}}, got `{{{}}}`",
            r.shown()
        ),
    };
    for r in rates {
        let Some((code, value)) = r.split() else {
            return fail(out, malformed(r));
        };
        // A currency code is a name: `ＥＵＲ` is `EUR` (§4.3).
        let code = crate::text::ident(code).map_or_else(|_| code.to_string(), |c| c.into_owned());
        let code = code.as_str();
        if rated.iter().any(|c| c == code) {
            let name = match surface {
                Surface::Cli => format!("--rate `{code}`"),
                Surface::Mcp => format!("`rates.{code}`"),
            };
            return fail(out, format!("{name} is given more than once"));
        }
        rated.push(code.to_string());
        if write && value.chars().any(|c| c == '\n' || c == '\r') {
            return fail(out, "the value must be a single line".into());
        }
        if write && crate::text::needs_escape(value) {
            return fail(
                out,
                "the value must not contain control or invisible characters".into(),
            );
        }
        let parsed = parse_expression(value, &ev.reg);
        // `-2 USD` reads as a negation; its sign is refused like a zero.
        let negative =
            matches!(&parsed, Ok(e) if e.is_literal() && matches!(e.root_node(), Node::Neg(..)));
        let lit = parsed.as_ref().map(|e| match e.root_node() {
            Node::Num(k, _) => Some(e.num(*k)),
            _ => None,
        });
        match lit {
            Ok(Some(n)) if !num_traits::Signed::is_positive(&n.v) => {
                return fail(out, crate::units::RATE_ERROR.into())
            }
            _ if negative => return fail(out, crate::units::RATE_ERROR.into()),
            Ok(Some(n))
                if n.unit.0.len() == 1
                    && ev.reg.is_currency(&n.unit.0[0].0)
                    && ev.reg.is_currency(code) =>
            {
                let to = n.unit.0[0].0.clone();
                if to == code {
                    return fail(out, "a rate converts one currency to another".into());
                }
                ev.reg.set_rate(code, n.v.clone(), &to);
                if write {
                    // The declaration the parser read, in the evaluated
                    // namespace: never prose, a skip block or another file.
                    let lines = |pred: &dyn Fn(&crate::doc::RateDecl) -> bool| -> Vec<&crate::doc::RateDecl> {
                        doc.rates.iter().filter(|d| pred(d)).collect()
                    };
                    let numbers = |ds: &[&crate::doc::RateDecl]| -> String {
                        ds.iter()
                            .map(|d| (d.line + 1).to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    match lines(&|d| d.from == code && d.to == to).as_slice() {
                        [d] => edits.push(files::Edit {
                            line: d.line,
                            start: 0,
                            end: d.end,
                            text: format!("rate {code} = {value}"),
                            kind: files::Kind::Replace,
                        }),
                        [] => {
                            let other = lines(&|d| d.from == code);
                            let reverse = lines(&|d| d.from == to && d.to == code);
                            return fail(
                                out,
                                if let Some(d) = other.first() {
                                    format!(
                                        "`rate {code}` converts to {} (line {}); edit it by hand",
                                        d.to,
                                        d.line + 1
                                    )
                                } else if reverse.is_empty() {
                                    format!("no `rate {code} = … {to}` declaration to update")
                                } else {
                                    format!(
                                        "only the reverse rate is declared (line {}); edit it by hand",
                                        numbers(&reverse)
                                    )
                                },
                            );
                        }
                        many => {
                            return fail(
                                out,
                                format!(
                                    "`rate {code}` is declared more than once (lines {})",
                                    numbers(many)
                                ),
                            )
                        }
                    }
                }
            }
            Err(pe) if pe.code == "limit" => {
                return too_big(
                    out,
                    &rate_name(surface, code),
                    value,
                    pe.span,
                    pe.msg.clone(),
                )
            }
            _ => return fail(out, malformed(r)),
        }
    }
    ev.reset();
    // The request is evaluated first: the warnings it raises are those
    // raised before the read-back and the stale check evaluate the rest
    // of the file (§12.1).
    let shown: Vec<String> = if doc.refused.is_some() {
        refused
    } else if get.is_empty() {
        targets.iter().map(|(n, _)| n.clone()).collect()
    } else {
        get.to_vec()
    };
    // `set - --write` prints the document to stdout; the values go to stderr.
    let to_stdout = write && stdin;
    // What is printed, in order: (to stdout, text).
    let mut printed: Vec<(bool, String)> = Vec::new();
    let mut code = 0;
    let mut values = serde_json::Map::new();
    let mut errors = Vec::new();
    for (k, name) in shown.iter().enumerate() {
        // JSON has one entry per request: a repeated one is reported once.
        if json && values.contains_key(name) {
            continue;
        }
        // A target, a name, or else an expression (labelled as in `get`);
        // `own`: the command-line text the value comes from.
        let target = targets.iter().find(|(n, _)| n == name).map(|(_, t)| t);
        let (old, new, own, label) = match target {
            Some(t) => {
                let at = |e: &Evaluator| match t {
                    Target::Value(i) => e.value(*i),
                    Target::Cell(t, r, c) => e.cell(*t, *r, *c),
                };
                let own = labels.iter().find(|(_, n)| n == name).map(|(s, _)| *s);
                (at(&base), at(&ev), own, None)
            }
            None => match (base.value_by_name(name), ev.value_by_name(name)) {
                (Some(o), Some(n)) => (o, n, None, None),
                _ => {
                    let (o, _, _) = eval_text(&mut base, name);
                    let (n, src, read) = eval_text(&mut ev, name);
                    let label = if shown.len() > 1 {
                        format!("<expr {}>", k + 1)
                    } else {
                        "<expr>".to_string()
                    };
                    let named = read.unwrap_or_else(|| label.clone());
                    (o, n, Some(src), Some((src, label, named)))
                }
            },
        };
        let shown_errs = shown_errors(name, &new, &ev);
        if !shown_errs.is_empty() {
            code = 1;
        }
        if json {
            let at = Some(file.display.as_str());
            errors.extend(errors_json(&shown_errs, &ev, at));
            values.insert(
                name.clone(),
                json!({"value": value_json(&ev, &new, at), "was": value_json(&base, &old, at)}),
            );
        } else {
            let (o, n) = (display(&old, &ev.reg), display(&new, &ev.reg));
            let name = esc(name);
            let line = if o == n {
                format!("{name} = {n}\n")
            } else {
                format!("{name} = {n}    (was {o})\n")
            };
            printed.push((!to_stdout, line));
            let mut at = Locator::new(&ev, Some(&file.display));
            for (src, target) in &labels {
                at = at.labelled(*src, format!("<value of {target}>"));
            }
            let named = match label {
                Some((src, label, named)) => {
                    at = at.labelled(src, label.clone());
                    relabel(&shown_errs, &shown[k], &named)
                }
                None => shown_errs,
            };
            printed.push((false, errors_text(&named, &at, own.as_slice())));
        }
    }
    let raised = ev.warning_count();
    let new_text = if write {
        // One edit per written cell, and one completion per short row (§9.1).
        let mut rows: Vec<(usize, usize)> = cell_writes.iter().map(|w| (w.0, w.1)).collect();
        rows.sort_unstable();
        rows.dedup();
        for (t, r) in rows {
            let table = &doc.tables[t];
            let here: Vec<&(usize, usize, usize, String)> = cell_writes
                .iter()
                .filter(|w| (w.0, w.1) == (t, r))
                .collect();
            for w in &here {
                if w.2 < table.shapes[r].present {
                    // Cells are placed in the unit's text, not the file's.
                    let line = doc
                        .line_text
                        .get(&table.rows[r][w.2].line)
                        .map_or("", String::as_str);
                    edits.push(report::cell_edit(table, r, w.2, line, &w.3));
                }
            }
            edits.extend(report::complete_row(table, r, |c| {
                match here.iter().find(|w| w.2 == c) {
                    Some(w) => w.3.clone(),
                    None if table.cols[c].formula.is_some() => {
                        display_cell(&ev.cell(t, r, c), &ev.reg, t)
                    }
                    None => String::new(),
                }
            }));
        }
        if let Some(line) = files::unwritable(&file, &edits) {
            return fail(out, files::unwritable_message(line));
        }
        let text = match files::apply(&file, &edits) {
            Ok(t) => t,
            Err(m) => return load_failed(out, &file.display, FileError::Internal(m), json),
        };
        // The file must read back as what was set.
        let new_file = files::from_text(&file.path, &text, file.markdown);
        let new_doc = match main_doc(out, &new_file, json) {
            Ok(d) => d,
            Err(c) => return c,
        };
        let new_ev = Evaluator::new(&new_doc);
        let back = read_back(&doc, &ev, &new_doc, &new_ev, &targets);
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        if let Err(m) = back {
            return fail(out, m);
        }
        Some(text)
    } else {
        None
    };
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    let mut at = Locator::new(&ev, Some(&file.display));
    for (src, target) in &labels {
        at = at.labelled(*src, format!("<value of {target}>"));
    }
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    // The file's own annotations, as it is.
    let (stale, warning) = stale_warnings(surface, &file, &doc, &base);
    warnings.extend(stale);
    if !json {
        printed.push((false, raised));
        printed.push((false, warning));
    }
    // The CLI saves before it prints: a write refused (a file changed since
    // it was read) prints nothing from the file (§12.1). MCP builds its
    // result first and writes after (SPEC §15.6).
    let saving = match (&new_text, &dest) {
        (Some(text), Some(dest)) if !to_stdout && !edits.is_empty() => Some((dest, text)),
        _ => None,
    };
    let saved = match (out.caps(), saving, &new_text) {
        (false, Some((dest, text)), _) => save(arg, dest, &file, text),
        (_, _, Some(text)) if to_stdout => fits(text),
        _ => Ok(()),
    };
    if let Err(e) = saved {
        return load_failed(out, &file.display, e, json);
    }
    for (to_stdout, text) in printed {
        if to_stdout {
            out.print(&text);
        } else {
            out.eprint(&text);
        }
    }
    let mut fields = vec![
        ("values", Json::from(values).to_string()),
        ("written", (write && !to_stdout).to_string()),
    ];
    let mut later = None;
    if let (true, Some(text)) = (to_stdout, &new_text) {
        if json {
            fields.push(("content", Json::from(text.as_str()).to_string()));
            fields.push(("stdout", "true".into()));
        } else {
            out.print(text);
        }
    } else if let Some((dest, text)) = saving {
        // MCP: written once the report is built (SPEC §15.6).
        if out.caps() {
            later = Some((dest, text));
        }
        if surface == Surface::Cli && !json {
            out.eprint(&format!(
                "saved {}; run `vinex calc {}` to update annotations\n",
                esc(&file.display),
                esc(&file.display)
            ));
        }
    }
    if json {
        let fields: Vec<(&str, Vec<&str>)> =
            fields.iter().map(|(k, v)| (*k, vec![v.as_str()])).collect();
        print_envelope(out, &errors, &warnings, &fields);
    }
    if let Some((dest, text)) = later {
        if out.overflowed() {
            return code;
        }
        if last_check() {
            out.reset();
            return ran_out(out, surface, Some(&file.display), json).unwrap_or(2);
        }
        if let Err(e) = save(arg, dest, &file, text) {
            out.reset();
            return load_failed(out, &file.display, e, json);
        }
    }
    code
}

/// A value given for a table cell, read as SPEC §14.1 reads it (`set` and
/// `add`).
enum CellRead {
    /// A data cell: what it holds, and the text written for it.
    Data(CellContent, String),
    /// A formula: parsed, and its text without the `=`.
    Formula(Result<Expr, ParseError>, String),
}

/// Why a value given for a cell is refused.
enum CellRefused {
    /// `error[usage]` with this message.
    Usage(String),
    /// A number beyond the literal limits: the text, the bytes of it, and
    /// the message.
    TooBig(String, (usize, usize), String),
    /// A formula that doesn't parse: its text and the parser's error.
    Unparsed(String, ParseError),
}

/// `typed`, given for cell `c` of table `t` (`computed` when its column is,
/// and the value then a per-row override), classified as in §9.3: a
/// data-cell literal, a formula, an expression over declared names, or
/// text. With `write`, a formula with a control or invisible character is
/// refused (text is quoted with escapes instead).
fn read_cell(
    typed: &str,
    computed: bool,
    doc: &Doc,
    t: usize,
    c: usize,
    reg: &crate::units::Registry,
    write: bool,
) -> Result<CellRead, CellRefused> {
    let table = &doc.tables[t];
    let known = |n: &str| doc.value_idx.contains_key(n).then_some("value");
    let literal = if computed || typed.is_empty() {
        None
    } else {
        crate::doc::parse_data_literal(typed, reg)
    };
    let names_known = |e: &Expr| {
        let (names, fns) = e.names();
        names.iter().all(|n| {
            doc.value_idx.contains_key(*n)
                || doc.table_idx.contains_key(*n)
                || doc.grid_idx.contains_key(*n)
                || table.col(n).is_some()
        }) && fns.iter().all(|f| {
            doc.fns.contains_key(*f)
                || crate::functions::BUILTINS.contains(&f.to_uppercase().as_str())
        })
    };
    let formula = match &literal {
        Some(_) => None,
        None if computed || typed.starts_with('=') => {
            Some(typed.trim_start_matches('=').trim().to_string())
        }
        None => match parse_in_row(typed, reg) {
            Ok(e) if !typed.is_empty() && (e.is_constant() || names_known(&e)) => {
                Some(typed.to_string())
            }
            Err(pe) if pe.code == "limit" => {
                return Err(CellRefused::TooBig(typed.into(), pe.span, pe.msg))
            }
            _ => None,
        },
    };
    match (literal, formula) {
        // A number beyond the literal limits: refuse, as for a value.
        (Some(Value::Error(e)), _) if e.code == "limit" => Err(CellRefused::TooBig(
            typed.into(),
            (0, typed.len()),
            e.msg.clone(),
        )),
        // Read back the way the file reader reads the cell, so memory
        // and the file agree and a column's type error is the real one.
        (Some(v), _) => {
            let shown = match &v {
                Value::Text(t) => crate::value::text_cell(t, reg),
                _ => typed.to_string(),
            };
            let content = crate::doc::literal_cell(&shown, &table.cols[c], reg, table.excel);
            Ok(CellRead::Data(content, shown))
        }
        (None, Some(f)) => {
            if write && crate::text::needs_escape(&f) {
                let msg = "the value must not contain control or invisible characters";
                return Err(CellRefused::Usage(msg.into()));
            }
            let parsed = crate::parser::parse_known(&f, 0, reg, true, &known);
            match parsed {
                Err(pe) if pe.code == "limit" => Err(CellRefused::TooBig(f, pe.span, pe.msg)),
                Err(pe) => Err(CellRefused::Unparsed(f, pe)),
                Ok(_) => Ok(CellRead::Formula(parsed, f)),
            }
        }
        (None, None) if typed.is_empty() => Ok(CellRead::Data(CellContent::Blank, String::new())),
        (None, None) => {
            let shown = crate::value::text_cell(typed, reg);
            let content = crate::doc::literal_cell(&shown, &table.cols[c], reg, table.excel);
            Ok(CellRead::Data(content, shown))
        }
    }
}

/// What `add` or `delete` would write, checked for new errors (D4), and how
/// to report it (SPEC §14.1).
struct RowEdit<'a, 'b> {
    surface: Surface,
    arg: FileArg<'a>,
    json: bool,
    force: bool,
    file: &'a File,
    /// The stale annotations of the file as read, at their lines after the
    /// edit: as JSON warnings and as text.
    stale: (Vec<Json>, String),
    /// The file after the edit, evaluated.
    after: &'a Evaluator<'b>,
    /// Whether `after`'s lines are numbered as the file was read (`delete`
    /// evaluates the document it read, without the rows) rather than as
    /// written (`add` parses the edited text).
    as_read: bool,
    /// Where it is written; `None` for `-`.
    dest: Option<Dest>,
    /// The file's text after the edit.
    text: String,
    /// Where its lines go.
    map: crate::edit::LineMap,
    new: Vec<crate::edit::NewError>,
    /// What was done: `added row 4 to customers (mrr = 145 USD/month)`.
    done: String,
    /// What a refusal names: `adding this row to customers`.
    refusal: String,
    /// The command's JSON fields, their JSON text, besides `written` (and
    /// `content` and `stdout` for `-`).
    fields: Vec<(&'static str, String)>,
}

/// How many values and static errors an edit would make, in words: `1
/// value an error`, `2 values an error and add 1 error to the file`.
fn new_errors_words(values: usize, statics: usize) -> String {
    let plural = |n: usize, one: &str, many: &str| {
        let n_text = crate::num::group_thousands(&n.to_string());
        format!("{n_text} {}", if n == 1 { one } else { many })
    };
    let values_text = format!("make {} an error", plural(values, "value", "values"));
    let statics_text = format!("add {} to the file", plural(statics, "error", "errors"));
    match (values, statics) {
        (_, 0) => values_text,
        (0, _) => statics_text,
        _ => format!("{values_text} and {statics_text}"),
    }
}

/// Reports `e` and writes it, or refuses it (D4): the exit code.
fn finish_row_edit(out: &mut Output, e: RowEdit) -> u8 {
    let (file, json, surface) = (e.file, e.json, e.surface);
    let stdin = e.dest.is_none();
    let refused = !e.new.is_empty() && !e.force;
    // Positions are in the file as it is when the command ends: as read
    // when the edit is refused, as written otherwise.
    let back = |l: usize| e.map.back(l);
    let forward = |l: usize| e.map.forward(l);
    let same = |l: usize| Some(l);
    let moved: &dyn Fn(usize) -> Option<usize> = match (refused, e.as_read) {
        (true, false) => &back,
        (false, true) => &forward,
        _ => &same,
    };
    let at = Locator::new(e.after, Some(&file.display)).moved(moved);
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut statics: Vec<&Diag> = Vec::new();
    for n in &e.new {
        match n {
            crate::edit::NewError::Value(name, v) => values.push((name.clone(), v.clone())),
            crate::edit::NewError::Static(d) => statics.push(d),
        }
    }
    let after_doc = e.after.doc;
    // A static error at its line in the file shown, or without one.
    let static_place = |d: &Diag| -> (Diag, usize, &str, bool) {
        let col = after_doc.file_col(d.line, d.col);
        let text = after_doc.line_text.get(&d.line).map_or("", String::as_str);
        let mut shown = d.clone();
        let placed = match moved(d.line) {
            Some(l) => {
                shown.line = l;
                true
            }
            None => false,
        };
        (shown, col, text, placed)
    };
    let statics_json = || -> Vec<std::rc::Rc<str>> {
        statics
            .iter()
            .map(|d| {
                let (shown, col, _, placed) = static_place(d);
                let mut j = report::diag_json_on(&shown, &file.display, col, out_caps(surface));
                if !placed {
                    (j["line"], j["col"]) = (Json::Null, Json::Null);
                }
                j.to_string().into()
            })
            .collect()
    };
    let statics_text = || -> String {
        statics
            .iter()
            .map(|d| {
                let (shown, col, text, placed) = static_place(d);
                if placed {
                    report::render_on(&shown, &file.display, text, col)
                } else {
                    report::layout(Sev::Error, &d.code, &d.msg, d.hint.as_deref(), None, None)
                }
            })
            .collect()
    };
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    if refused {
        let msg = format!(
            "{} would {}; nothing was written",
            e.refusal,
            new_errors_words(values.len(), statics.len())
        );
        let hint = match surface {
            Surface::Cli => "to write it anyway, give --force",
            Surface::Mcp => "to write it anyway, set \"force\": true",
        };
        if json {
            let usage = diagnostic("usage", &msg, Some(hint), None, None, None);
            let mut all: Vec<std::rc::Rc<str>> = vec![usage.to_string().into()];
            all.extend(errors_json_at(&values, &at));
            all.extend(statics_json());
            print_envelope(out, &all, &[], &[]);
        } else {
            let mut text = errors_text(&values, &at, &[]);
            text.push_str(&statics_text());
            text.push_str(&format!("error[usage]: {}\n  hint: {hint}\n", esc(&msg)));
            out.eprint(&text);
        }
        return 2;
    }
    let code = u8::from(!e.new.is_empty());
    let errors_text_now = errors_text(&values, &at, &[]) + &statics_text();
    let mut errors_json_now = errors_json_at(&values, &at);
    errors_json_now.extend(statics_json());
    // The file's annotations as it was read, at their lines now.
    let (warnings, stale) = e.stale;
    // The CLI saves before it prints: a write refused (a file changed since
    // it was read) prints nothing from the file (§12.1). MCP builds its
    // result first and writes after (SPEC §15.6).
    let saved = match (out.caps(), &e.dest) {
        (false, Some(dest)) => save(e.arg, dest, file, &e.text),
        _ if stdin => fits(&e.text),
        _ => Ok(()),
    };
    if let Err(err) = saved {
        return load_failed(out, &file.display, err, json);
    }
    if json {
        let mut fields = e.fields;
        fields.push(("written", (!stdin).to_string()));
        if stdin {
            fields.push(("content", Json::from(e.text.as_str()).to_string()));
            fields.push(("stdout", "true".into()));
        }
        fields.sort_by_key(|(k, _)| *k);
        let fields: Vec<(&str, Vec<&str>)> =
            fields.iter().map(|(k, v)| (*k, vec![v.as_str()])).collect();
        print_envelope(out, &errors_json_now, &warnings, &fields);
    } else {
        let done = format!("{}\n", esc(&e.done));
        if stdin {
            out.eprint(&done);
        } else {
            out.print(&done);
        }
        out.eprint(&errors_text_now);
        out.eprint(&stale);
        if stdin {
            out.print(&e.text);
        } else if surface == Surface::Cli {
            out.eprint(&format!(
                "saved {}; run `vinex calc {}` to update annotations\n",
                esc(&file.display),
                esc(&file.display)
            ));
        }
    }
    if let (true, Some(dest)) = (out.caps(), &e.dest) {
        // MCP: written once the report is built (SPEC §15.6).
        if out.overflowed() {
            return code;
        }
        if last_check() {
            out.reset();
            return ran_out(out, surface, Some(&file.display), json).unwrap_or(2);
        }
        if let Err(err) = save(e.arg, dest, file, &e.text) {
            out.reset();
            return load_failed(out, &file.display, err, json);
        }
    }
    code
}

/// Whether a report's lists are capped: MCP's are (SPEC §15.4).
fn out_caps(surface: Surface) -> bool {
    surface == Surface::Mcp
}

/// `vinex add <file> <table> <column>=<value>… [--force]`: appends a row
/// (SPEC §14.1); returns the exit code (0–2, §14.4).
pub fn add(
    out: &mut Output,
    surface: Surface,
    arg: FileArg,
    table: &str,
    cells: &[Assign],
    force: bool,
    json: bool,
) -> u8 {
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let stdin = arg.path().as_os_str() == "-";
    let dest = if stdin {
        None
    } else {
        match arg.writable() {
            Ok(d) => Some(d),
            Err(e) => return load_failed(out, &arg.display(), e, json),
        }
    };
    let doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let base = Evaluator::new(&doc);
    if let Some(code) = version_refused(out, &file, &base, json) {
        return code;
    }
    // Out of time or memory, the file was read in part (§14.6): what looks
    // like a wrong table or column is that, reported as such.
    let fail = |out: &mut Output, msg: String, hint: Option<String>| {
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        usage_error(out, &msg, hint.as_deref(), json)
    };
    if cells.is_empty() {
        let msg = match surface {
            Surface::Cli => "nothing to add: give column=value",
            Surface::Mcp => "nothing to add: give cells",
        };
        return fail(out, msg.into(), None);
    }
    let tname = table.trim();
    let found = crate::text::ident(tname)
        .ok()
        .and_then(|n| doc.table_idx.get(n.as_ref()).copied());
    let Some(t) = found else {
        let hint = crate::util::closest(tname, doc.table_idx.keys())
            .first()
            .map(|c| format!("did you mean `{c}`?"));
        return fail(out, format!("no table `{tname}`"), hint);
    };
    let td = &doc.tables[t];
    let n = td.rows.len();
    // The value given for each column, as typed and as read.
    let mut given: Vec<Option<(String, CellRead)>> = (0..td.cols.len()).map(|_| None).collect();
    for x in cells {
        let Some((col, typed)) = x.split() else {
            let a = x.shown();
            let msg = format!("`{a}` is not an assignment; write `column=value`");
            // `since==d`: a formula cell is written `= d`.
            let hint = assignment_split(&a)
                .err()
                .flatten()
                .map(|k| format!("to write a formula, write `{}= ={}`", &a[..k], &a[k + 2..]));
            return fail(out, msg, hint);
        };
        let name = crate::text::ident(col).map_or_else(|_| col.to_string(), |c| c.into_owned());
        let Some(c) = td.col(&name) else {
            let names: Vec<String> = td.cols.iter().map(|c| c.name.clone()).collect();
            let hint = crate::util::closest(col, names.iter())
                .first()
                .map(|c| format!("did you mean `{c}`?"));
            return fail(out, format!("no column `{col}` in `{}`", td.name), hint);
        };
        if given[c].is_some() {
            return fail(out, format!("`{col}` is given more than once"), None);
        }
        // What is written must stay on its line (§14.1).
        if typed.chars().any(|ch| ch == '\n' || ch == '\r') {
            return fail(out, "the value must be a single line".into(), None);
        }
        let computed = td.cols[c].formula.is_some();
        if computed && !typed.starts_with('=') {
            let fix = match surface {
                Surface::Cli => format!("write `{col}= ={typed}`"),
                Surface::Mcp => format!("give {}: {}", json!(col), json!(format!("= {typed}"))),
            };
            let msg = format!(
                "`{}.{col}` is a computed column; to override it in this row, {fix}",
                td.name
            );
            return fail(out, msg, None);
        }
        let shown_target = format!("{}[{}].{col}", td.name, n + 1);
        let read = match read_cell(typed, computed, &doc, t, c, &base.reg, true) {
            Ok(r) => r,
            Err(CellRefused::Usage(m)) => return fail(out, m, None),
            Err(CellRefused::TooBig(text, span, msg)) => {
                return refuse_too_big(out, &shown_target, &text, span, &msg, json)
            }
            Err(CellRefused::Unparsed(text, pe)) => return refuse_unparsed(out, &text, &pe, json),
        };
        given[c] = Some((typed.to_string(), read));
    }
    // The text written for each given cell: a formula as typed after its
    // `=`, or `= …` for an expression given without one.
    let written: Vec<String> = given
        .iter()
        .map(|g| match g {
            None => String::new(),
            Some((_, CellRead::Data(_, shown))) => shown.clone(),
            Some((typed, CellRead::Formula(_, f))) => match typed.strip_prefix('=') {
                Some(rest) if !rest.trim_start().starts_with('=') => {
                    format!("={}", escape_pipes(rest))
                }
                _ => format!("= {}", escape_pipes(f)),
            },
        })
        .collect();
    // A table without a separator row gets one first (§9.1).
    let sep_line = td
        .sep
        .map(|l| doc.line_text.get(&l).cloned().unwrap_or_default());
    let new_sep = td.sep.is_none().then(|| separator_row(td.cols.len()));
    let sep_text = sep_line.or_else(|| new_sep.clone());
    let last = td
        .rows
        .last()
        .map(|r| r[0].line)
        .or(td.sep)
        .unwrap_or(td.header);
    let header = td.header;
    let edits_for = |row: &str| {
        let mut edits = Vec::new();
        if let Some(s) = &new_sep {
            edits.push(insert_line(header + 1, s));
        }
        edits.push(insert_line(last + 1, row));
        edits
    };
    let row1 = crate::edit::row_text(&written, sep_text.as_deref());
    let edits = edits_for(&row1);
    if let Some(line) = files::unwritable(&file, &edits) {
        return fail(out, files::unwritable_message(line), None);
    }
    let mut inserted = vec![last + 1];
    if new_sep.is_some() {
        inserted.push(header + 1);
    }
    let map = crate::edit::LineMap::new(file.lines.len(), inserted, Vec::new());
    // The file as read is done with: what was an error, and its stale
    // annotations at their lines after the edit. It isn't kept while the
    // edited file is evaluated.
    let before = crate::edit::errors_before(&base);
    let stale = stale_warnings_moved(surface, &file, &doc, &base, &|l| map.forward(l), None);
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    let tname = td.name.clone();
    let cols: Vec<(String, bool)> = td
        .cols
        .iter()
        .map(|c| (c.name.clone(), c.formula.is_some()))
        .collect();
    drop(base);
    drop(doc);
    let text1 = match files::apply(&file, &edits) {
        Ok(t) => t,
        Err(m) => return load_failed(out, &file.display, FileError::Internal(m), json),
    };
    let file1 = files::from_text(&file.path, &text1, file.markdown);
    let doc1 = match main_doc(out, &file1, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    drop(file1);
    let has_row = doc1.tables.get(t).is_some_and(|x| x.rows.len() == n + 1);
    let mut filled = written.clone();
    if has_row {
        let ev1 = Evaluator::new(&doc1);
        // The given cells read back from the file as given (as `set`).
        let mut given_ev = Evaluator::new(&doc1);
        for (c, g) in given.iter().enumerate() {
            let Some((_, read)) = g else { continue };
            let content = match read {
                CellRead::Data(content, _) => content.clone(),
                CellRead::Formula(parsed, f) => {
                    let src = given_ev.add_source(Source {
                        text: f.clone(),
                        map: vec![(0, usize::MAX, 0)],
                    });
                    CellContent::Formula(parsed.clone(), src)
                }
            };
            given_ev.cell_overrides.insert((t, n, c), content);
        }
        for (c, g) in given.iter().enumerate() {
            if g.is_none() {
                continue;
            }
            let (a, b) = (ev1.cell(t, n, c), given_ev.cell(t, n, c));
            let same = match (&a, &b) {
                (Value::Error(x), Value::Error(y)) => x.code == y.code,
                _ => ev1.json(&a) == given_ev.json(&b),
            };
            if !same && crate::limits::exceeded().is_none() {
                let msg = format!(
                    "`{tname}[{}].{}` would not read back from the file as the value given; nothing was written",
                    n + 1,
                    cols[c].0
                );
                return fail(out, msg, None);
            }
        }
        // The new row's computed cells, filled with their values (as
        // `calc`).
        for (c, (_, computed)) in cols.iter().enumerate() {
            if *computed && given[c].is_none() {
                filled[c] = display_cell(&ev1.cell(t, n, c), &ev1.reg, t);
            }
        }
    }
    let row2 = crate::edit::row_text(&filled, sep_text.as_deref());
    let (after_doc, text) = if row2 == row1 {
        (doc1, text1)
    } else {
        drop(doc1);
        let text2 = match files::apply(&file, &edits_for(&row2)) {
            Ok(t) => t,
            Err(m) => return load_failed(out, &file.display, FileError::Internal(m), json),
        };
        let file2 = files::from_text(&file.path, &text2, file.markdown);
        match main_doc(out, &file2, json) {
            Ok(d) => (d, text2),
            Err(c) => return c,
        }
    };
    let mut after = Evaluator::new(&after_doc);
    let rows = crate::edit::RowMap::Added { table: t, row: n };
    let new = crate::edit::new_errors(&before, &after, &rows, &|l| map.back(l));
    drop(before);
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    // What was added: the row's number and its computed cells.
    let computed: Vec<String> = cols
        .iter()
        .enumerate()
        .filter(|(_, (_, computed))| *computed && has_row)
        .map(|(c, (name, _))| format!("{name} = {}", display(&after.cell(t, n, c), &after.reg)))
        .collect();
    let mut done = format!("added row {} to {tname}", n + 1);
    if !computed.is_empty() {
        done.push_str(&format!(" ({})", computed.join(", ")));
    }
    let mut fields = vec![
        ("added", (n + 1).to_string()),
        ("table", Json::from(tname.as_str()).to_string()),
    ];
    if json {
        let (row, _, _) = eval_text(&mut after, &format!("{tname}[{}]", n + 1));
        fields.push((
            "value",
            value_json(&after, &row, Some(&file.display)).to_string(),
        ));
    }
    finish_row_edit(
        out,
        RowEdit {
            surface,
            arg,
            json,
            force,
            file: &file,
            stale,
            after: &after,
            as_read: false,
            dest,
            text,
            map,
            new,
            done,
            refusal: format!("adding this row to {tname}"),
            fields,
        },
    )
}

/// A separator row of `n` columns, `| --- |` each (§9.1).
fn separator_row(n: usize) -> String {
    let mut s = String::from("|");
    for _ in 0..n {
        s.push_str(" --- |");
    }
    s
}

/// The edit inserting `text` as a new line before `line`.
fn insert_line(line: usize, text: &str) -> files::Edit {
    files::Edit {
        line,
        start: 0,
        end: 0,
        text: text.to_string(),
        kind: files::Kind::Insert,
    }
}

/// Row numbers (0-based) as a list for text, 1-based: `2, 3`; past 20,
/// the first 20 and `and N more`.
fn rows_listed(rows: &[usize]) -> String {
    const SHOWN: usize = 20;
    let mut s = rows
        .iter()
        .take(SHOWN)
        .map(|r| (r + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if rows.len() > SHOWN {
        let more = crate::num::group_thousands(&(rows.len() - SHOWN).to_string());
        s.push_str(&format!(" and {more} more"));
    }
    s
}

/// How to name a row of table `t`, as `delete` takes it: by number and,
/// when its first row has a plain first cell, by a condition.
fn row_examples(ev: &Evaluator, t: usize) -> String {
    let td = &ev.doc.tables[t];
    let index = format!("`{}[{}]`", td.name, td.rows.len().clamp(1, 2));
    let first = (!td.rows.is_empty() && !td.cols.is_empty()).then(|| ev.cell(t, 0, 0));
    match first {
        Some(v @ (Value::Text(_) | Value::Num(_) | Value::Bool(_))) => format!(
            "{index} or `{}[{} == {}]`",
            td.name,
            td.cols[0].name,
            display(&v, &ev.reg)
        ),
        _ => index,
    }
}

/// `vinex delete <file> <table>[<row>] [--all] [--force]`: deletes the row
/// an index or condition names, or with `all` every row the condition
/// matches (SPEC §14.1); returns the exit code (0–2, §14.4).
pub fn delete(
    out: &mut Output,
    surface: Surface,
    arg: FileArg,
    rows: &str,
    all: bool,
    force: bool,
    json: bool,
) -> u8 {
    let file = match load(out, arg, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let stdin = arg.path().as_os_str() == "-";
    let dest = if stdin {
        None
    } else {
        match arg.writable() {
            Ok(d) => Some(d),
            Err(e) => return load_failed(out, &arg.display(), e, json),
        }
    };
    let mut doc = match main_doc(out, &file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let mut base = Evaluator::new(&doc);
    if let Some(code) = version_refused(out, &file, &base, json) {
        return code;
    }
    let fail = |out: &mut Output, msg: String, hint: Option<String>| {
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        usage_error(out, &msg, hint.as_deref(), json)
    };
    let target = rows.trim();
    let table_of = |name: &str| {
        crate::text::ident(name)
            .ok()
            .and_then(|n| doc.table_idx.get(n.as_ref()).copied())
    };
    let no_table = |name: &str| {
        let hint = crate::util::closest(name, doc.table_idx.keys())
            .first()
            .map(|c| format!("did you mean `{c}`?"));
        (format!("no table `{name}`"), hint)
    };
    if target.is_empty() {
        let msg = "the row is empty; name one, like `t[2]` or `t[name == \"x\"]`";
        return fail(out, msg.into(), None);
    }
    let not_a_row = format!("`{target}` is not a table row, like `t[2]` or `t[name == \"x\"]`");
    let e = match parse_expression(target, &base.reg) {
        Ok(e) => e,
        Err(_) => return fail(out, not_a_row, None),
    };
    let (t, sel) = match e.root_node() {
        Node::Index(base_node, sel, _) => match &e[*base_node] {
            Node::Name(n, _) => match table_of(n) {
                Some(t) => (t, *sel),
                None => {
                    let (msg, hint) = no_table(n);
                    return fail(out, msg, hint);
                }
            },
            _ => return fail(out, not_a_row, None),
        },
        Node::Name(n, _) => match table_of(n) {
            Some(t) if doc.tables[t].rows.is_empty() => {
                return fail(out, format!("`{target}` has no rows"), None);
            }
            Some(t) => {
                let msg = format!(
                    "`{target}` is not a row; name one: {}",
                    row_examples(&base, t)
                );
                return fail(out, msg, None);
            }
            None => {
                let hint = no_table(n).1;
                return fail(out, not_a_row, hint);
            }
        },
        Node::Member(inner, _, _) => match &e[*inner] {
            Node::Index(b, _, _) if matches!(&e[*b], Node::Name(n, _) if table_of(n).is_some()) => {
                let row = target
                    .rsplit_once('.')
                    .map_or(target, |(r, _)| r.trim_end());
                let msg = format!("`{target}` is a cell; name its row: `{row}`");
                return fail(out, msg, None);
            }
            Node::Name(n, _) => match table_of(n) {
                Some(t) => {
                    let td = &doc.tables[t];
                    let row = format!("{}[{}]", td.name, td.rows.len().clamp(1, 2));
                    let msg = format!("`{target}` is a column; name a row: `{row}`");
                    return fail(out, msg, None);
                }
                None => return fail(out, not_a_row, None),
            },
            _ => return fail(out, not_a_row, None),
        },
        _ => return fail(out, not_a_row, None),
    };
    let td = &doc.tables[t];
    // An empty table has no row to name; `--all` deletes none of them.
    if td.rows.is_empty() && !all {
        return fail(out, format!("{target}: `{}` has no rows", td.name), None);
    }
    let src = base.add_source(Source {
        text: target.to_string(),
        map: vec![(0, usize::MAX, 0)],
    });
    let found = match base.select_rows(t, &e, sel, src) {
        _ if td.rows.is_empty() => Vec::new(),
        Ok(f) => f,
        Err(v) => return fail(out, format!("{target}: {}", display_err(&v)), None),
    };
    if found.len() > 1 && !all {
        let k = crate::num::group_thousands(&found.len().to_string());
        let msg = format!("{target}: {k} rows match (rows {})", rows_listed(&found));
        let all_wording = match surface {
            Surface::Cli => "give --all",
            Surface::Mcp => "set \"all\": true",
        };
        let hint = format!(
            "to delete them all, {all_wording}; to delete one, name it: {}[{}]",
            td.name,
            found[0] + 1
        );
        return fail(out, msg, Some(hint));
    }
    if found.is_empty() && !all {
        return fail(out, format!("{target}: no row matches"), None);
    }
    if found.is_empty() {
        // Nothing to delete: nothing is written (exit 0).
        if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
            return code;
        }
        let (warnings, stale) = stale_warnings(surface, &file, &doc, &base);
        let content = stdin.then(|| files::apply(&file, &[]).unwrap_or_default());
        if json {
            let table = Json::from(td.name.as_str()).to_string();
            let content = content.map(|c| Json::from(c).to_string());
            let mut fields = vec![("deleted", vec!["[]"])];
            if let Some(c) = &content {
                fields.push(("content", vec![c.as_str()]));
            }
            fields.push(("table", vec![table.as_str()]));
            if content.is_some() {
                fields.push(("stdout", vec!["true"]));
            }
            fields.push(("written", vec!["false"]));
            // In the order the one-row case gives them.
            fields.sort_by_key(|(k, _)| *k);
            let none: &[Json] = &[];
            print_envelope(out, none, &warnings, &fields);
        } else {
            let done = format!("deleted no rows of {}\n", esc(&td.name));
            if stdin {
                out.eprint(&done);
            } else {
                out.print(&done);
            }
            out.eprint(&stale);
            if let Some(c) = content {
                out.print(&c);
            }
        }
        return 0;
    }
    // A table without a separator row gets one first (§9.1): otherwise a
    // row of dashes could become it.
    let mut edits = Vec::new();
    let mut inserted = Vec::new();
    if td.sep.is_none() {
        edits.push(insert_line(td.header + 1, &separator_row(td.cols.len())));
        inserted.push(td.header + 1);
    }
    let removed: Vec<usize> = found.iter().map(|&r| td.rows[r][0].line).collect();
    for &line in &removed {
        edits.push(files::Edit {
            line,
            start: 0,
            end: 0,
            text: String::new(),
            kind: files::Kind::Remove,
        });
    }
    if let Some(line) = files::unwritable(&file, &edits) {
        return fail(out, files::unwritable_message(line), None);
    }
    let map = crate::edit::LineMap::new(file.lines.len(), inserted, removed);
    // The file as read is done with (see `add`).
    let before = crate::edit::errors_before(&base);
    // The rows after a deleted one move up.
    let renumbered = |r: usize| {
        let gone = found.partition_point(|&d| d < r);
        (found.get(gone) != Some(&r)).then(|| r - gone)
    };
    let rows_moved: Renumbered = (&td.name, &renumbered);
    let stale = stale_warnings_moved(
        surface,
        &file,
        &doc,
        &base,
        &|l| map.forward(l),
        Some(rows_moved),
    );
    if let Some(code) = ran_out(out, surface, Some(&file.display), json) {
        return code;
    }
    let tname = td.name.clone();
    let text = match files::apply(&file, &edits) {
        Ok(t) => t,
        Err(m) => return load_failed(out, &file.display, FileError::Internal(m), json),
    };
    drop(edits);
    // The file without the rows is the document without them: not parsed
    // again (a large file would take twice the time), its lines numbered
    // as read.
    drop(base);
    doc.remove_rows(t, &found);
    let after = Evaluator::new(&doc);
    let rows_map = crate::edit::RowMap::Deleted {
        table: t,
        rows: found.clone(),
    };
    let new = crate::edit::new_errors(&before, &after, &rows_map, &Some);
    drop(before);
    let (shown, left) = cap(found.len(), out.caps());
    let numbers: Vec<String> = found[..shown].iter().map(|r| (r + 1).to_string()).collect();
    let mut fields = vec![
        ("deleted", format!("[{}]", numbers.join(","))),
        ("table", Json::from(tname.as_str()).to_string()),
    ];
    if left > 0 {
        fields.push(("deleted_omitted", left.to_string()));
    }
    let (one, these) = if found.len() == 1 {
        ("row", "this row")
    } else {
        ("rows", "these rows")
    };
    finish_row_edit(
        out,
        RowEdit {
            surface,
            arg,
            json,
            force,
            file: &file,
            stale,
            after: &after,
            as_read: true,
            dest,
            text,
            map,
            new,
            done: format!("deleted {one} {} of {tname}", rows_listed(&found)),
            refusal: format!("deleting {these} from {tname}"),
            fields,
        },
    )
}

/// A formula for a cell: each `|` written `\|`, leaving escapes (`\|`,
/// `\\`) as they are, so the cell reads back as the same formula.
fn escape_pipes(f: &str) -> String {
    let mut out = String::with_capacity(f.len());
    let mut chars = f.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            '|' => out.push_str("\\|"),
            c => out.push(c),
        }
    }
    out
}

/// Checks that the edited file (`new_doc`) holds what `set` computed in
/// memory (`ev`, with the assignments): every target, and every other value
/// and cell too, so an edit can't change or break anything else.
fn read_back(
    doc: &Doc,
    ev: &Evaluator,
    new_doc: &Doc,
    new_ev: &Evaluator,
    targets: &[(String, Target)],
) -> Result<(), String> {
    let same_shape = new_doc.values.len() == doc.values.len()
        && new_doc.tables.len() == doc.tables.len()
        && new_doc
            .tables
            .iter()
            .zip(&doc.tables)
            .all(|(a, b)| a.rows.len() == b.rows.len() && a.cols.len() == b.cols.len());
    let same = |a: &Value, b: &Value| match (a, b) {
        // Messages may cite positions in the command line; the code is enough.
        (Value::Error(x), Value::Error(y)) => x.code == y.code,
        _ => new_ev.json(a) == ev.json(b),
    };
    for (name, t) in targets {
        let ok = same_shape && {
            let (a, b) = match t {
                Target::Value(i) => (new_ev.value(*i), ev.value(*i)),
                Target::Cell(t, r, c) => (new_ev.cell(*t, *r, *c), ev.cell(*t, *r, *c)),
            };
            same(&a, &b)
        };
        if !ok {
            return Err(format!(
                "`{name}` would not read back from the file as the value given; nothing was written"
            ));
        }
    }
    if !same_shape {
        return Err("writing would change the file's declarations; nothing was written".into());
    }
    let mut all: Vec<(String, Value, Value)> = Vec::new();
    let out_of = || crate::limits::exceeded().is_some();
    for (i, d) in doc.values.iter().enumerate() {
        if out_of() {
            return Ok(());
        }
        all.push((d.name.clone(), ev.value(i), new_ev.value(i)));
    }
    for (t, table) in doc.tables.iter().enumerate() {
        for r in 0..table.rows.len() {
            if out_of() {
                return Ok(());
            }
            for (c, col) in table.cols.iter().enumerate() {
                let name = format!("{}[{}].{}", table.name, r + 1, col.name);
                all.push((name, ev.cell(t, r, c), new_ev.cell(t, r, c)));
            }
        }
    }
    for (name, before, after) in all {
        if !same(&after, &before) {
            return Err(format!(
                "writing would also change `{name}` ({} → {}); nothing was written",
                display(&before, &ev.reg),
                display(&after, &new_ev.reg)
            ));
        }
    }
    let static_errors = |d: &Doc| d.diags.iter().filter(|d| d.sev == Sev::Error).count();
    if static_errors(new_doc) > static_errors(doc) {
        return Err("writing would add an error to the file; nothing was written".into());
    }
    Ok(())
}

/// The row `t[<index or condition>]` names in `target` (SPEC §14.1,
/// "Target rows"; `set`, `explain` and `delete` share it): one row, or the
/// `usage` message saying why not.
fn target_row(
    ev: &mut Evaluator,
    t: usize,
    e: &Expr,
    sel: crate::ast::NodeId,
    target: &str,
) -> Result<usize, String> {
    let src = ev.add_source(Source {
        text: target.to_string(),
        map: vec![(0, usize::MAX, 0)],
    });
    ev.select_row(t, e, sel, src)
        .map_err(|v| format!("{target}: {}", display_err(&v)))
}

fn display_err(v: &Value) -> String {
    match v {
        Value::Error(e) => e.msg.clone(),
        _ => String::new(),
    }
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

    #[test]
    fn a_call_out_of_time_once_its_report_is_built_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("vinex-last-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stale.vx");
        let stale = "# vinex 0.1\nx = 1 + 1  # => 3\n";
        std::fs::write(&path, stale).unwrap();
        crate::limits::set(crate::limits::Limits {
            timeout: Some(std::time::Duration::from_millis(200)),
            ..Default::default()
        });
        BEFORE_LAST_CHECK.set(Some(|| {
            std::thread::sleep(std::time::Duration::from_millis(400))
        }));
        let mut out = Output::buffer(usize::MAX);
        let code = check(
            &mut out,
            Surface::Mcp,
            &[FileArg::Path(&path)],
            true,
            Some(false),
            false,
        );
        crate::limits::set(crate::limits::Limits::default());
        let report: Json = serde_json::from_slice(&out.into_json()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(code, 2);
        assert_eq!(written, stale);
        assert_eq!(report["files"][0]["written"], false, "{report}");
        let msg = format!(
            "`{}` took longer than 200ms; restart vinex mcp with a higher --timeout",
            path.display()
        );
        assert_eq!(report["errors"][0]["code"], "resource", "{report}");
        assert_eq!(report["errors"][0]["message"], msg.as_str(), "{report}");
    }

    #[test]
    fn a_set_out_of_time_once_its_report_is_built_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("vinex-set-last-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("m.vx");
        let model = "# vinex 0.1\nx = 1\n";
        std::fs::write(&path, model).unwrap();
        crate::limits::set(crate::limits::Limits {
            timeout: Some(std::time::Duration::from_millis(200)),
            ..Default::default()
        });
        BEFORE_LAST_CHECK.set(Some(|| {
            std::thread::sleep(std::time::Duration::from_millis(400))
        }));
        let mut out = Output::buffer(usize::MAX);
        let args = SetArgs {
            assignments: &[Assign::Text("x=2".into())],
            get: &[],
            rates: &[],
            write: true,
            force: false,
        };
        let code = set(&mut out, Surface::Mcp, FileArg::Path(&path), &args, true);
        crate::limits::set(crate::limits::Limits::default());
        let report: Json = serde_json::from_slice(&out.into_json()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(code, 2);
        assert_eq!(written, model);
        let msg = format!(
            "`{}` took longer than 200ms; restart vinex mcp with a higher --timeout",
            path.display()
        );
        assert_eq!(report["errors"][0]["code"], "resource", "{report}");
        assert_eq!(report["errors"][0]["message"], msg.as_str(), "{report}");
        assert!(report.get("written").is_none(), "{report}");
    }

    fn doc_of(src: &str) -> Doc {
        let lines: Vec<crate::doc::SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, text)| crate::doc::SrcLine::new(no, text))
            .collect();
        parse_doc(&lines)
    }

    #[test]
    fn the_read_back_refuses_any_value_that_changed_besides_the_targets() {
        let before = doc_of("x = 1\ny = 2\ntable t\n| a |\n| - |\n| 5 |");
        let after = doc_of("x = 1\ny = 2 / 0\ntable t\n| a |\n| - |\n| 6 |");
        let (a, b) = (Evaluator::new(&before), Evaluator::new(&after));
        let targets = vec![("x".to_string(), Target::Value(0))];
        assert_eq!(
            read_back(&before, &a, &after, &b, &targets),
            Err("writing would also change `y` (2 → !div-zero); nothing was written".into())
        );
        let targets = vec![("y".to_string(), Target::Value(1))];
        assert_eq!(
            read_back(&before, &a, &after, &b, &targets),
            Err(
                "`y` would not read back from the file as the value given; nothing was written"
                    .into()
            )
        );
        let same = doc_of("x = 1\ny = 2 / 0\ntable t\n| a |\n| - |\n| 5 |");
        let c = Evaluator::new(&same);
        assert_eq!(
            read_back(&before, &a, &same, &c, &[]),
            Err("writing would also change `y` (2 → !div-zero); nothing was written".into())
        );
        let targets = vec![("y".to_string(), Target::Value(1))];
        assert_eq!(read_back(&same, &c, &same, &c, &targets), Ok(()));
    }

    #[test]
    fn an_expression_is_quoted_for_a_shell_as_it_is_written() {
        assert_eq!(shell_quoted("ltv * 2"), "\"ltv * 2\"");
        for text in ["a \"b\"", "$ltv", "`x`", "a\\b", "x!"] {
            assert_eq!(shell_quoted(text), format!("'{text}'"), "{text}");
        }
        assert_eq!(shell_quoted("\"it's\""), "'\"it'\\''s\"'");
    }
}
