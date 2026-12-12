use clap::{Parser, Subcommand};
use serde_json::json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use vinex::ast::{Expr, Node};
use vinex::doc::{self, parse_doc, CellContent, Doc, Sev, Source};
use vinex::eval::{Ctx, Evaluator, Key, PlaceAt, WarnScope};
use vinex::files::{self, Edit, File, FileError, Mode};
use vinex::limits::Limits;
use vinex::parser::{parse_expression, parse_in_row, ParseError};
use vinex::report::{self, analyze};
use vinex::value::{display, display_cell, escape_controls, table_markdown, Origin, Value};
use vinex::value::{Frame, VxError};

type Json = serde_json::Value;

#[derive(Parser)]
#[command(
    name = "vinex",
    // Usage lines say `vinex`, not the file's name (`vinex.exe` on Windows).
    bin_name = "vinex",
    version,
    about = "Plain-text reactive calculations for humans and LLMs"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
    /// Read stdin (`-`) as Markdown instead of .vx
    #[arg(long, global = true)]
    markdown: bool,
    /// Most evaluation steps per file [default: 10,000,000,000]
    #[arg(long, global = true, value_name = "N", value_parser = clap::value_parser!(u64).range(1..))]
    max_steps: Option<u64>,
    /// Most memory in use, e.g. 512M or 4G [default: 2G]
    #[arg(long, global = true, value_name = "SIZE", value_parser = vinex::limits::parse_size)]
    max_memory: Option<usize>,
    /// Most time for the whole command, e.g. 30s or 500ms [default: none]
    #[arg(long, global = true, value_name = "DURATION", value_parser = vinex::limits::parse_duration)]
    timeout: Option<std::time::Duration>,
    /// Print one JSON report on stdout (SPEC §14.3)
    #[arg(long, global = true)]
    json: bool,
}

/// `--markdown`: stdin is read as Markdown.
static STDIN_MARKDOWN: AtomicBool = AtomicBool::new(false);

#[derive(Subcommand)]
enum Cmd {
    /// Evaluate an expression, optionally in the context of a file
    Eval {
        #[arg(allow_hyphen_values = true)]
        expr: String,
        #[arg(short, long)]
        file: Option<PathBuf>,
    },
    /// Print values or expressions from a file
    Get {
        file: PathBuf,
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// What-if: change inputs or table cells in memory (or with --write)
    Set {
        file: PathBuf,
        /// `name=value` or `table[row].column=value`
        assignments: Vec<String>,
        /// A value or expression to print after the change (repeatable)
        #[arg(long)]
        get: Vec<String>,
        /// Change a rate, e.g. --rate "EUR=1.10 USD"
        #[arg(long = "rate")]
        rates: Vec<String>,
        /// Save the change to the file
        #[arg(long)]
        write: bool,
        /// Allow overriding formulas and computed cells
        #[arg(long)]
        force: bool,
    },
    /// Report errors and warnings without writing anything
    Check {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Also list every per-row override of a computed column
        #[arg(long)]
        overrides: bool,
    },
    /// Recompute and write `# =>` annotations and computed cells
    Calc {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Don't write; exit 3 if anything would change
        #[arg(long)]
        check: bool,
    },
    /// List inputs with their values and descriptions
    Inputs { file: PathBuf },
}

/// Exit codes (§14.4). Precedence: 2, then 1, then 3.
fn combine(a: u8, b: u8) -> u8 {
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

// Memory in use is counted for --max-memory (§14.6). musl's own allocator is
// slow under heavy allocation, so the musl builds (the Linux release archives)
// use mimalloc; every other target uses the system allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<mimalloc::MiMalloc> =
    vinex::limits::Counting(mimalloc::MiMalloc);
#[cfg(not(target_env = "musl"))]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<std::alloc::System> =
    vinex::limits::Counting(std::alloc::System);

fn main() -> ExitCode {
    // A fixed stack, sized by a test for the deepest nesting allowed.
    let worker = std::thread::Builder::new()
        .stack_size(vinex::STACK_SIZE)
        .spawn(run)
        .expect("start worker thread");
    ExitCode::from(worker.join().unwrap_or(2))
}

fn run() -> u8 {
    // A usage error is JSON whenever `--json` is on the command line, even
    // where clap can't read it.
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let json = args.iter().skip(1).any(|a| a == "--json");
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(e) => return clap_error(&e, json),
    };
    if cli.markdown {
        let paths: Vec<&PathBuf> = match &cli.cmd {
            Cmd::Eval { file, .. } => file.iter().collect(),
            Cmd::Get { file, .. } | Cmd::Set { file, .. } | Cmd::Inputs { file, .. } => {
                vec![file]
            }
            Cmd::Check { files, .. } | Cmd::Calc { files, .. } => files.iter().collect(),
        };
        if paths.is_empty() || paths.iter().any(|p| p.as_os_str() != "-") {
            return usage_error(
                "--markdown applies to stdin (`-`) only; a file's extension decides how it is read",
                None,
                json,
            );
        }
    }
    STDIN_MARKDOWN.store(cli.markdown, Ordering::Relaxed);
    vinex::limits::set(Limits {
        steps: cli.max_steps.unwrap_or(vinex::limits::DEFAULT_STEPS),
        memory: cli.max_memory.unwrap_or(vinex::limits::DEFAULT_MEMORY),
        timeout: cli.timeout,
    });
    let json = cli.json;
    let code = match cli.cmd {
        Cmd::Eval { expr, file } => cmd_eval(&expr, file.as_deref(), json),
        Cmd::Get { file, names } => cmd_get(&file, &names, json),
        Cmd::Set {
            file,
            assignments,
            get,
            rates,
            write,
            force,
        } => cmd_set(&file, &assignments, &get, &rates, write, force, json),
        Cmd::Check { files, overrides } => cmd_check(&files, json, None, overrides),
        Cmd::Calc { files, check } => cmd_check(&files, json, Some(check), false),
        Cmd::Inputs { file } => cmd_inputs(&file, json),
    };
    code
}

/// Clap's own errors are `usage` errors (§12.1), followed by its tip and
/// usage lines (in JSON, its message whole and the rest as the hint).
/// `--help` and `--version` print as clap prints them, exit 0; `vinex`
/// alone prints its help, exit 2.
fn clap_error(e: &clap::Error, json: bool) -> u8 {
    use clap::error::ErrorKind;
    if e.exit_code() == 0 {
        let _ = e.print();
        return 0;
    }
    // `vinex` alone (with `--json` it is a missing command, below).
    if e.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        let _ = e.print();
        return 2;
    }
    let text = e.render().to_string();
    let text = text.strip_prefix("error: ").unwrap_or(&text);
    if !json {
        eprint!("error[usage]: {}", esc_lines(text));
        return 2;
    }
    let mut parts = text.split("\n\n").map(str::trim).filter(|p| !p.is_empty());
    // `…not provided:` then one argument per line.
    let mut lines = parts.next().unwrap_or_default().lines().map(str::trim);
    let mut msg = lines.next().unwrap_or_default().to_string();
    let listed: Vec<&str> = lines.collect();
    if !listed.is_empty() {
        msg.push(' ');
        msg.push_str(&listed.join(", "));
    }
    let hint: Vec<String> = parts
        .filter(|p| !p.starts_with("For more information"))
        .map(|p| {
            p.strip_prefix("tip: ")
                .unwrap_or(p)
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let hint = (!hint.is_empty()).then(|| hint.join("; "));
    usage_error(&msg, hint.as_deref(), true)
}

/// A `usage` error (§12.1): exit 2.
fn usage_error(msg: &str, hint: Option<&str>, json: bool) -> u8 {
    if json {
        let j = diagnostic("usage", msg, hint, None, None, None);
        print_envelope(&[j], &[], &[]);
    } else {
        eprintln!("error[usage]: {}", esc(msg));
        if let Some(h) = hint {
            eprintln!("  hint: {}", esc(h));
        }
    }
    2
}

fn load(path: &Path, json: bool) -> Result<File, u8> {
    files::load(path, STDIN_MARKDOWN.load(Ordering::Relaxed))
        .map_err(|e| load_failed(path, e, json))
}

/// A file that couldn't be read or written: its exit code, its JSON error
/// (§14.3) and its text.
fn file_error(path: &Path, e: FileError) -> (u8, serde_json::Value, String) {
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
fn load_failed(path: &Path, e: FileError, json: bool) -> u8 {
    let (exit, j, text) = file_error(path, e);
    if json {
        print_envelope(&[j], &[], &[]);
    } else {
        eprintln!("{text}");
    }
    exit
}

/// Text from a file or the command line, safe to print (SPEC §14.6).
fn esc(s: &str) -> std::borrow::Cow<'_, str> {
    escape_controls(s)
}

fn esc_path(p: &Path) -> String {
    escape_controls(&p.display().to_string()).into_owned()
}

/// Like `esc`, line by line.
fn esc_lines(s: &str) -> String {
    s.split('\n').map(esc).collect::<Vec<_>>().join("\n")
}

/// An error diagnostic (§14.3) not reported for any value.
fn diagnostic(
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
trait JsonItem {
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
fn list_text(items: &[impl JsonItem]) -> String {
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
fn print_envelope(errors: &[impl JsonItem], warnings: &[Json], fields: &[(&str, Vec<&str>)]) {
    let mut out = JsonOut::new();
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
struct Locator<'a> {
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
    fn new(ev: &'a Evaluator<'a>, file: Option<&'a str>) -> Self {
        Locator {
            ev,
            file,
            marks: Default::default(),
            labels: Default::default(),
        }
    }

    fn labelled(mut self, src: usize, label: String) -> Self {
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
    fn place(&self, origin: &Origin) -> Option<report::Place<'_>> {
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

    fn at(&self, origin: &Origin) -> (Json, Json, Json) {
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
                let more = vinex::num::group_thousands(&(total - 2).to_string());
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
fn value_json(ev: &Evaluator, v: &Value, file: Option<&str>) -> Json {
    ev.load_cells(v);
    let at = Locator::new(ev, file);
    vinex::value::to_json_at(v, &ev.reg, &|o| at.at(o))
}

/// [`value_json`] as text, written without building the tree.
fn value_json_text(ev: &Evaluator, v: &Value, file: Option<&str>) -> String {
    ev.load_cells(v);
    let at = Locator::new(ev, file);
    vinex::value::json_text_at(v, &ev.reg, &|o| at.at(o))
}

/// Standard output for JSON text, written in parts as it goes, with every
/// control, reordering, tag and invisible character escaped as JSON escapes
/// it (`\u009b`, `\u202e`, a surrogate pair above U+FFFF), so the bytes are
/// safe on a terminal and the text reads back exactly (SPEC §14.3). Such
/// characters only occur inside JSON strings. A write error (a closed pipe)
/// ends the output; there's nothing to tell.
struct JsonOut {
    w: std::io::BufWriter<std::io::StdoutLock<'static>>,
    failed: bool,
}

impl JsonOut {
    fn new() -> JsonOut {
        JsonOut {
            w: std::io::BufWriter::new(std::io::stdout().lock()),
            failed: false,
        }
    }

    fn part(&mut self, s: &str) {
        use std::io::Write;
        let mut rest = s;
        while !self.failed {
            let Some(at) = rest.find(vinex::text::is_json_escaped) else {
                self.failed = write!(self.w, "{rest}").is_err();
                return;
            };
            let c = rest[at..].chars().next().unwrap_or_default();
            self.failed = write!(self.w, "{}", &rest[..at]).is_err();
            let mut units = [0; 2];
            for u in c.encode_utf16(&mut units) {
                self.failed = self.failed || write!(self.w, "\\u{:04x}", u).is_err();
            }
            rest = &rest[at + c.len_utf8()..];
        }
    }

    /// Ends the output with a line break.
    fn end(&mut self) {
        use std::io::Write;
        if !self.failed {
            let _ = writeln!(self.w);
        }
    }
}

/// The namespace commands like `get` operate on.
fn main_doc(file: &File, json: bool) -> Result<Doc, u8> {
    match file.units.iter().find(|u| u.mode == Mode::Shared) {
        Some(u) => Ok(parse_doc(&u.lines)),
        None if file.markdown => {
            let msg = format!("{} has no shared ```vinex blocks", file.display);
            if json {
                let j = diagnostic("path", &msg, None, Some(&file.display), None, None);
                print_envelope(&[j], &[], &[]);
            } else {
                eprintln!("error[path]: {}", esc(&msg));
            }
            Err(2)
        }
        None => Ok(parse_doc(&[])),
    }
}

fn parse_error_value(e: &ParseError, src: usize) -> Value {
    vinex::eval::parse_error_value(e, src)
}

/// A command-line expression's value, its source, and the name of the
/// value or cell it is a read of, if it is one (`t[-1].run` is `t[30].run`):
/// what `affects` names it as.
fn eval_text(ev: &mut Evaluator, text: &str) -> (Value, usize, Option<String>) {
    let src = ev.add_source(Source {
        text: text.to_string(),
        map: vec![(0, usize::MAX, 0)],
    });
    if let Some(v) = &ev.doc.refused {
        return (v.clone(), src, None);
    }
    let known = |n: &str| ev.doc.value_idx.contains_key(n).then_some("value");
    match vinex::parser::parse_known(text, 0, &ev.reg, false, &known) {
        Ok(e) => {
            let (v, read) = ev.eval_read(&e, Ctx::top(src));
            (v, src, read.map(|k| ev.key_label(k)))
        }
        Err(e) => (parse_error_value(&e, src), src, None),
    }
}

/// A value as `get` and `eval` print it, with a line break.
fn show_value(v: &Value, ev: &Evaluator, label: Option<&str>) -> String {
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
fn stale_warnings(file: &File, doc: &Doc, ev: &Evaluator) -> (Vec<Json>, String) {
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
    if let Some(x) = vinex::limits::forgive() {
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
        let more = vinex::num::group_thousands(&(lines.len() - SHOWN).to_string());
        let last = listed.pop().unwrap_or_default();
        listed.push(format!("{last} and {more} more"));
    }
    let msg = format!(
        "{} stale annotation{} ({} {})",
        vinex::num::group_thousands(&count.to_string()),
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
fn request_warnings(ev: &Evaluator, n: usize, at: &Locator) -> (Vec<Json>, String) {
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
fn stale_json(stale: &[report::Change], doc: &Doc, file: &File) -> Vec<Json> {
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
fn shown_errors(name: &str, v: &Value, ev: &Evaluator) -> Vec<(String, Value)> {
    ev.load_cells(v);
    let cell =
        |t: usize, r: usize, col: &str| format!("{}[{}].{col}", ev.doc.tables[t].name, r + 1);
    // A cell is reported as itself, not as a place its error passed.
    let own = |c: &Value, t: usize, r: usize, k: usize| {
        vinex::eval::as_own(c.clone(), Key::Cell(t, r, k))
    };
    let mut lists = vinex::value::ListErrors::default();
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
fn errors_json(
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
        .take_while(|_| vinex::limits::check())
        .collect()
}

/// The errors the requested values show (§14.4) as text (§12.3): one per
/// place they started, with the values or cells it affects, at most 20
/// places. An error that started in a request's own command-line text
/// (`own`) names nothing more: its label says where it is.
fn errors_text(errors: &[(String, Value)], at: &Locator, own: &[usize]) -> String {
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
fn relabel(errors: &[(String, Value)], name: &str, label: &str) -> Vec<(String, Value)> {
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
fn ran_out(file: Option<&str>, json: bool) -> Option<u8> {
    // Memory and time once more at the end, for work that took no step.
    vinex::limits::check();
    let what = match file {
        Some(f) => format!("`{f}`"),
        None => "the expression".to_string(),
    };
    let msg = vinex::limits::exceeded()?.message(&what);
    if json {
        print_envelope(&[resource_json(&msg, file)], &[], &[]);
    } else {
        eprintln!("error[resource]: {}", esc(&msg));
    }
    Some(2)
}

/// The JSON error of a file that ran out of a resource (§14.3).
fn resource_json(msg: &str, file: Option<&str>) -> Json {
    diagnostic("resource", msg, None, file, None, None)
}

fn cmd_eval(expr: &str, file: Option<&Path>, json: bool) -> u8 {
    let loaded = match file.map(|f| load(f, json)).transpose() {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match &loaded {
        Some(f) => match main_doc(f, json) {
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
    let (mut out, mut err) = (String::new(), String::new());
    // JSON is written as text: a large table's tree wouldn't fit.
    let report = if json {
        let file = loaded.as_ref().map(|f| f.display.as_str());
        let errors = errors_json(&errors, &ev, file);
        Some((errors, value_json_text(&ev, &v, file)))
    } else {
        if !v.is_error() {
            out = show_value(&v, &ev, None);
        }
        let file = loaded.as_ref().map(|f| f.display.as_str());
        let at = Locator::new(&ev, file).labelled(src, "<expr>".into());
        let named = relabel(&errors, expr, read.as_deref().unwrap_or("<expr>"));
        err = errors_text(&named, &at, &[src]);
        None
    };
    if let Some(code) = ran_out(loaded.as_ref().map(|f| f.display.as_str()), json) {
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
        Some((errors, value)) => print_envelope(&errors, &warnings, &[("value", vec![&value])]),
        None => {
            print!("{out}");
            eprint!("{err}{raised}{warning}");
        }
    }
    u8::from(!errors.is_empty())
}

fn cmd_get(path: &Path, names: &[String], json: bool) -> u8 {
    let file = match load(path, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(&file, json) {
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
    for (n, name) in names.iter().enumerate() {
        // A name is shown as its NFKC form (§4.3); an expression as typed.
        let normal = vinex::text::ident(name).map(|n| n.into_owned());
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
            values.insert(name.clone(), value_json_text(&ev, &v, Some(&file.display)));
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
    if let Some(code) = ran_out(Some(&file.display), json) {
        return code;
    }
    // Checking the file's annotations evaluates all of it: if that runs out
    // of a resource, the values asked for are still right; say what wasn't
    // checked instead.
    let (stale, warning) = stale_warnings(&file, &doc, &ev);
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
        print_envelope(&errors, &warnings, &[("values", parts)]);
        return code;
    }
    for (to_stdout, text) in printed {
        if to_stdout {
            print!("{text}");
        } else {
            eprint!("{text}");
        }
    }
    eprint!("{warning}");
    code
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

#[derive(Debug, PartialEq)]
enum Target {
    Value(usize),
    Cell(usize, usize, usize),
}

#[allow(clippy::too_many_arguments)]
fn cmd_set(
    path: &Path,
    assignments: &[String],
    get: &[String],
    rates: &[String],
    write: bool,
    force: bool,
    json: bool,
) -> u8 {
    let file = match load(path, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    if write && path.as_os_str() != "-" {
        if let Err(e) = files::check_writable(path) {
            return load_failed(path, e, json);
        }
    }
    let doc = match main_doc(&file, json) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let fail_with = |code: &str, msg: String| {
        if json {
            let j = diagnostic(code, &msg, None, None, None, None);
            print_envelope(&[j], &[], &[]);
        } else {
            eprintln!("error[{code}]: {}", esc(&msg));
        }
        2u8
    };
    let fail = |msg: String| fail_with("usage", msg);
    // A value or formula that doesn't parse, with the parser's hint.
    let unparsed = |text: &str, pe: &vinex::parser::ParseError| {
        let msg = format!("cannot parse `{text}`: {}", pe.msg);
        if json {
            let j = diagnostic("usage", &msg, pe.hint.as_deref(), None, None, None);
            print_envelope(&[j], &[], &[]);
        } else {
            eprintln!("error[usage]: {}", esc(&msg));
            if let Some(h) = &pe.hint {
                eprintln!("  hint: {}", esc(h));
            }
        }
        2u8
    };
    // A unit literal naming a value hints how to use it (§8.3).
    let known = |n: &str| doc.value_idx.contains_key(n).then_some("value");
    // A number beyond the literal limits at bytes `span` of `text`, the
    // value given for `target` (§12.1): named by it, located in it.
    let too_big = |target: &str, text: &str, span: (usize, usize), msg: String| {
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
            let mut j = diagnostic("limit", &msg, None, None, Some(line), Some(col));
            j["names"] = json!([target]);
            print_envelope(&[j], &[], &[]);
        } else {
            let label = format!("<value of {target}>");
            let at = report::Place {
                file: &label,
                line,
                col,
                text: &text[start..end],
                span: (off - start, span.1.min(end).max(off) - start),
            };
            eprint!(
                "{}",
                report::layout(Sev::Error, "limit", &msg, None, Some(at), None)
            );
        }
        2u8
    };
    if assignments.is_empty() && rates.is_empty() {
        return fail("nothing to set: give `name=value` or --rate".into());
    }
    // A file for another vinex version is neither changed nor written:
    // every request is its error (§4.1).
    let refused: Vec<String> = match doc.refused {
        // Every request: each target, and each rate (as `--rate EUR`).
        Some(_) if get.is_empty() => assignments
            .iter()
            .map(|a| {
                split_assignment(a)
                    .map_or(a.as_str(), |(t, _)| t)
                    .to_string()
            })
            .chain(rates.iter().map(|r| {
                let code = r.split('=').next().unwrap_or(r).trim();
                format!("--rate {code}")
            }))
            .collect(),
        Some(_) => get.to_vec(),
        None => Vec::new(),
    };
    let (assignments, rates, write) = if doc.refused.is_some() {
        (&[][..], &[][..], false)
    } else {
        (assignments, rates, write)
    };
    let mut base = Evaluator::new(&doc);
    let mut ev = Evaluator::new(&doc);
    let mut edits: Vec<Edit> = Vec::new();
    let mut targets: Vec<(String, Target)> = Vec::new();
    // Each value's source and its target, which labels it in text (§12.3).
    let mut labels: Vec<(usize, String)> = Vec::new();
    // (table, row, column, cell text) for each cell assignment.
    let mut cell_writes: Vec<(usize, usize, usize, String)> = Vec::new();
    for a in assignments {
        let Some((target, value)) = split_assignment(a) else {
            let msg = format!("`{a}` is not an assignment; write `name=value`");
            // `t[1].b==5`: a cell override is written `= =5`.
            // Only a cell (`t[1].b`) takes a `=` formula override.
            let cell = |k: &usize| {
                let target = a[..*k].trim_end();
                target
                    .rsplit_once('.')
                    .is_some_and(|(t, _)| t.ends_with(']'))
            };
            let hint = assignment_split(a).err().flatten().filter(cell).map(|k| {
                format!(
                    "to write an override, write `{}= ={}`",
                    &a[..k],
                    &a[k + 2..]
                )
            });
            return usage_error(&msg, hint.as_deref(), json);
        };
        let typed = value;
        let value = doc::strip_grouping(value);
        // What --write puts in the file must stay on its line (§14.1).
        if write && typed.chars().any(|c| c == '\n' || c == '\r') {
            return fail("the value must be a single line".into());
        }
        // A name is its NFKC form (§4.3), however it is typed.
        if let Ok(name) = vinex::text::ident(target) {
            if write && vinex::text::needs_escape(typed) {
                return fail("the value must not contain control or invisible characters".into());
            }
            let Some(&i) = doc.value_idx.get(name.as_ref()) else {
                return fail(format!("`{target}` is not a value in {}", file.display));
            };
            let decl = &doc.values[i];
            if !decl.is_input() && !force {
                return fail(format!(
                    "`{target}` is a formula, not an input; use --force to override it"
                ));
            }
            let src = ev.add_source(Source {
                text: value.clone(),
                map: vec![(0, usize::MAX, 0)],
            });
            let e = vinex::parser::parse_known(&value, 0, &ev.reg, false, &known);
            match &e {
                Err(pe) if pe.code == "limit" => {
                    return too_big(&name, &value, pe.span, pe.msg.clone())
                }
                Err(pe) => return unparsed(&value, pe),
                Ok(_) => {}
            }
            ev.value_overrides.insert(i, (e, src));
            labels.push((src, name.to_string()));
            if write {
                match decl.rhs {
                    Some((line, start, end)) => edits.push(Edit {
                        line,
                        start,
                        end,
                        text: format!(" {value}"),
                        insert: false,
                    }),
                    None => {
                        return fail(format!("`{target}` spans several lines; edit it by hand"))
                    }
                }
            }
            if targets.iter().any(|(_, t)| *t == Target::Value(i)) {
                return fail(format!("`{target}` is assigned more than once"));
            }
            targets.push((name.into_owned(), Target::Value(i)));
            continue;
        }
        // table[row].column
        let e = match parse_expression(target, &ev.reg) {
            Ok(e) => e,
            Err(pe) => return fail(format!("cannot parse target `{target}`: {}", pe.msg)),
        };
        let Node::Member(inner, col, _) = e.root_node() else {
            return fail(format!(
                "`{target}` is not a name or a table cell like `t[2].col`"
            ));
        };
        let Node::Index(tname, sel, _) = &e[*inner] else {
            return fail(format!("`{target}` is not a table cell like `t[2].col`"));
        };
        let Node::Name(tname, _) = &e[*tname] else {
            return fail(format!("`{target}` is not a table cell"));
        };
        let Some(&t) = doc.table_idx.get(&**tname) else {
            return fail(format!("no table `{tname}`"));
        };
        let table = &doc.tables[t];
        let Some(c) = table.col(col) else {
            return fail(format!("no column `{col}` in `{tname}`"));
        };
        let sel_src = ev.add_source(Source {
            text: target.to_string(),
            map: vec![(0, usize::MAX, 0)],
        });
        let r = match ev.select_row(t, &e, *sel, sel_src) {
            Ok(r) => r,
            Err(v) => return fail(format!("{target}: {}", display_err(&v))),
        };
        if let Some((other, _)) = targets.iter().find(|(_, x)| *x == Target::Cell(t, r, c)) {
            return fail(format!("`{target}` and `{other}` are the same cell"));
        }
        // Shown with the table and column as they are named (§4.3).
        let shown_target = match (target.find('['), target.rfind(']')) {
            (Some(a), Some(b)) if a < b => format!("{tname}{}.{col}", &target[a..=b]),
            _ => target.to_string(),
        };
        let computed = table.cols[c].formula.is_some();
        if computed && !force {
            return fail(format!(
                "`{tname}.{col}` is a computed column; use --force to write a per-row override"
            ));
        }
        // What the user typed, classified as in §9.3: a data-cell literal,
        // a formula, an expression over declared names, or text.
        let literal = if computed || typed.is_empty() {
            None
        } else {
            doc::parse_data_literal(typed, &ev.reg)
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
                    || vinex::functions::BUILTINS.contains(&f.to_uppercase().as_str())
            })
        };
        let formula = match &literal {
            Some(_) => None,
            None if computed || typed.starts_with('=') => {
                Some(typed.trim_start_matches('=').trim().to_string())
            }
            None => match parse_in_row(typed, &ev.reg) {
                Ok(e) if !typed.is_empty() && (e.is_constant() || names_known(&e)) => {
                    Some(typed.to_string())
                }
                Err(pe) if pe.code == "limit" => {
                    return too_big(&shown_target, typed, pe.span, pe.msg.clone())
                }
                _ => None,
            },
        };
        let (content, shown) = match (literal, formula) {
            // A number beyond the literal limits: refuse, as for a value.
            (Some(Value::Error(e)), _) if e.code == "limit" => {
                return too_big(&shown_target, typed, (0, typed.len()), e.msg.clone())
            }
            // Read back the way the file reader reads the cell, so memory
            // and the file agree and a column's type error is the real one.
            (Some(v), _) => {
                let shown = match &v {
                    Value::Text(t) => vinex::value::text_cell(t, &ev.reg),
                    _ => typed.to_string(),
                };
                (
                    doc::literal_cell(&shown, &table.cols[c], &ev.reg, table.excel),
                    shown,
                )
            }
            (None, Some(f)) => {
                if write && vinex::text::needs_escape(&f) {
                    return fail(
                        "the value must not contain control or invisible characters".into(),
                    );
                }
                let parsed = vinex::parser::parse_known(&f, 0, &ev.reg, true, &known);
                match &parsed {
                    Err(pe) if pe.code == "limit" => {
                        return too_big(&shown_target, &f, pe.span, pe.msg.clone())
                    }
                    Err(pe) => return unparsed(&f, pe),
                    Ok(_) => {}
                }
                let src = ev.add_source(Source {
                    text: f.clone(),
                    map: vec![(0, usize::MAX, 0)],
                });
                let shown = format!("= {}", escape_pipes(&f));
                labels.push((src, shown_target.clone()));
                (CellContent::Formula(parsed, src), shown)
            }
            (None, None) if typed.is_empty() => (CellContent::Blank, String::new()),
            (None, None) => {
                let shown = vinex::value::text_cell(typed, &ev.reg);
                (
                    doc::literal_cell(&shown, &table.cols[c], &ev.reg, table.excel),
                    shown,
                )
            }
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
    for r in rates {
        let Some((code, value)) = split_assignment(r) else {
            return fail(format!("--rate expects \"EUR=1.10 USD\", got `{r}`"));
        };
        // A currency code is a name: `ＥＵＲ` is `EUR` (§4.3).
        let code = vinex::text::ident(code).map_or_else(|_| code.to_string(), |c| c.into_owned());
        let code = code.as_str();
        if rated.iter().any(|c| c == code) {
            return fail(format!("--rate `{code}` is given more than once"));
        }
        rated.push(code.to_string());
        if write && value.chars().any(|c| c == '\n' || c == '\r') {
            return fail("the value must be a single line".into());
        }
        if write && vinex::text::needs_escape(value) {
            return fail("the value must not contain control or invisible characters".into());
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
                return fail(vinex::units::RATE_ERROR.into())
            }
            _ if negative => return fail(vinex::units::RATE_ERROR.into()),
            Ok(Some(n))
                if n.unit.0.len() == 1
                    && ev.reg.is_currency(&n.unit.0[0].0)
                    && ev.reg.is_currency(code) =>
            {
                let to = n.unit.0[0].0.clone();
                if to == code {
                    return fail("a rate converts one currency to another".into());
                }
                ev.reg.set_rate(code, n.v.clone(), &to);
                if write {
                    // The declaration the parser read, in the evaluated
                    // namespace: never prose, a skip block or another file.
                    let lines = |pred: &dyn Fn(&doc::RateDecl) -> bool| -> Vec<&doc::RateDecl> {
                        doc.rates.iter().filter(|d| pred(d)).collect()
                    };
                    let numbers = |ds: &[&doc::RateDecl]| -> String {
                        ds.iter()
                            .map(|d| (d.line + 1).to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    match lines(&|d| d.from == code && d.to == to).as_slice() {
                        [d] => edits.push(Edit {
                            line: d.line,
                            start: 0,
                            end: d.end,
                            text: format!("rate {code} = {value}"),
                            insert: false,
                        }),
                        [] => {
                            let other = lines(&|d| d.from == code);
                            let reverse = lines(&|d| d.from == to && d.to == code);
                            return fail(if let Some(d) = other.first() {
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
                            });
                        }
                        many => {
                            return fail(format!(
                                "`rate {code}` is declared more than once (lines {})",
                                numbers(many)
                            ))
                        }
                    }
                }
            }
            Err(pe) if pe.code == "limit" => {
                return too_big(&format!("--rate {code}"), value, pe.span, pe.msg.clone())
            }
            _ => return fail(format!("--rate expects \"EUR=1.10 USD\", got `{r}`")),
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
    let to_stdout = write && path.as_os_str() == "-";
    // What is printed, in order: (to stdout, text).
    let mut printed: Vec<(bool, String)> = Vec::new();
    let mut code = 0;
    let mut out = serde_json::Map::new();
    let mut errors = Vec::new();
    for (k, name) in shown.iter().enumerate() {
        // JSON has one entry per request: a repeated one is reported once.
        if json && out.contains_key(name) {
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
            out.insert(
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
        if let Some(e) = edits
            .iter()
            .find(|e| file.places.get(e.line) == Some(&files::Place::Unmapped))
        {
            return fail(format!(
                "line {} is in a block vinex can't write into (see `vinex check`)",
                e.line + 1
            ));
        }
        let text = match files::apply(&file, &edits) {
            Ok(t) => t,
            Err(m) => return load_failed(&file.path, FileError::Internal(m), json),
        };
        // The file must read back as what was set.
        let new_file = files::from_text(&file.path, &text, file.markdown);
        let new_doc = match main_doc(&new_file, json) {
            Ok(d) => d,
            Err(c) => return c,
        };
        let new_ev = Evaluator::new(&new_doc);
        let back = read_back(&doc, &ev, &new_doc, &new_ev, &targets);
        if let Some(code) = ran_out(Some(&file.display), json) {
            return code;
        }
        if let Err(m) = back {
            return fail(m);
        }
        Some(text)
    } else {
        None
    };
    if let Some(code) = ran_out(Some(&file.display), json) {
        return code;
    }
    let mut at = Locator::new(&ev, Some(&file.display));
    for (src, target) in &labels {
        at = at.labelled(*src, format!("<value of {target}>"));
    }
    let (mut warnings, raised) = request_warnings(&ev, raised, &at);
    // The file's own annotations, as it is.
    let (stale, warning) = stale_warnings(&file, &doc, &base);
    warnings.extend(stale);
    if !json {
        printed.push((false, raised));
        printed.push((false, warning));
    }
    for (to_stdout, text) in printed {
        if to_stdout {
            print!("{text}");
        } else {
            eprint!("{text}");
        }
    }
    let mut fields = vec![
        ("values", Json::from(out).to_string()),
        ("written", (write && !to_stdout).to_string()),
    ];
    if let (true, Some(text)) = (to_stdout, &new_text) {
        if json {
            fields.push(("content", Json::from(text.as_str()).to_string()));
            fields.push(("stdout", "true".into()));
        } else {
            print!("{text}");
        }
    } else if let (true, Some(text)) = (!edits.is_empty(), &new_text) {
        if let Err(e) = files::save(&file.path, text) {
            return load_failed(&file.path, e, json);
        }
        if !json {
            eprintln!(
                "saved {}; run `vinex calc {}` to update annotations",
                esc(&file.display),
                esc(&file.display)
            );
        }
    }
    if json {
        let fields: Vec<(&str, Vec<&str>)> =
            fields.iter().map(|(k, v)| (*k, vec![v.as_str()])).collect();
        print_envelope(&errors, &warnings, &fields);
    }
    code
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
    let out_of = || vinex::limits::exceeded().is_some();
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

fn display_err(v: &Value) -> String {
    match v {
        Value::Error(e) => e.msg.clone(),
        _ => String::new(),
    }
}

fn cmd_check(paths: &[PathBuf], json: bool, calc: Option<bool>, list_overrides: bool) -> u8 {
    let mut code = 0u8;
    // `check --overrides`: every file's overrides, as JSON.
    let mut all_overrides: Vec<Json> = Vec::new();
    let mut reports = Vec::new();
    // Every file's diagnostics, each with its `file` (§14.3).
    let mut all_errors: Vec<Json> = Vec::new();
    let mut all_warnings: Vec<Json> = Vec::new();
    // A file that failed before its work was done: its entry, unwritten.
    let failed_entry =
        |file: &str| json!({"file": file, "ok": false, "written": false, "changes": []});
    for path in paths {
        // A file that can't be read (or, for `calc`, written) gets an entry
        // and that one error; the other files are still processed.
        let refused = |e: FileError, reports: &mut Vec<Json>, errors: &mut Vec<Json>| -> u8 {
            let (exit, j, text) = file_error(path, e);
            if json {
                reports.push(failed_entry(&path.display().to_string()));
                errors.push(j);
            } else {
                eprintln!("{text}");
                if exit == 1 {
                    eprintln!("{}: failed, 1 error(s)", esc_path(path));
                }
            }
            exit
        };
        vinex::limits::start_file();
        let file = match files::load(path, STDIN_MARKDOWN.load(Ordering::Relaxed)) {
            Ok(f) => f,
            Err(e) => {
                code = combine(code, refused(e, &mut reports, &mut all_errors));
                continue;
            }
        };
        if calc == Some(false) && path.as_os_str() != "-" {
            if let Err(e) = files::check_writable(path) {
                code = combine(code, refused(e, &mut reports, &mut all_errors));
                continue;
            }
        }
        let mut edits = Vec::new();
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        // The changes as JSON (only for --json), how many, and how many stale.
        let mut changes = Vec::new();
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
            let j = report::diag_json_on(d, &file.display, col);
            if d.sev == Sev::Error {
                n_errors += 1;
                errors.push(j);
            } else {
                n_warnings += 1;
                warnings.push(j);
            }
            text_out.push_str(&report::render_on(d, &file.display, line, col));
        }
        let unmapped = |line: usize| file.places.get(line) == Some(&files::Place::Unmapped);
        for unit in &file.units {
            let doc = parse_doc(&unit.lines);
            let ev = Evaluator::new(&doc);
            let a = analyze(&doc, &ev, file.markdown);
            for d in &a.diags {
                // `calc` adds the missing version line rather than warn about it.
                if calc == Some(false) && d.code == "pragma" {
                    continue;
                }
                let j = report::diag_json(d, &file.display, &doc);
                if d.sev == Sev::Error {
                    n_errors += 1;
                    errors.push(j);
                } else {
                    n_warnings += 1;
                    warnings.push(j);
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
                    let old = old.as_deref().map(esc);
                    let mut change = json!({"line": line + 1, "old": old, "new": esc(new)});
                    if c.removed.is_some() {
                        change["removed"] = json!(true);
                    }
                    changes.push(change);
                    // Stale annotations are warnings, unless calc fixes them.
                    if c.old.is_some() && calc != Some(false) {
                        warnings.extend(stale_json(std::slice::from_ref(c), &doc, &file));
                    }
                }
                if calc.is_none() && old.is_some() {
                    if !json {
                        let hint = report::stale_hint(&file.display, file.markdown);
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
                            vinex::value::to_json_at(v, &ev.reg, &|x| at.at(x))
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
        vinex::limits::check();
        if let Some(x) = vinex::limits::exceeded() {
            let msg = x.message(&format!("`{}`", file.display));
            if json {
                reports.push(failed_entry(&file.display));
                all_errors.push(resource_json(&msg, Some(&file.display)));
            } else {
                eprintln!("error[resource]: {}", esc(&msg));
            }
            code = combine(code, 2);
            continue;
        }
        let mut file_code = if n_errors > 0 { 1 } else { 0 };
        // `written`: saved to disk; `changed`: the document changed (on disk
        // or on stdout).
        let mut wrote = false;
        let mut changed = false;
        // `calc -` writes the document to stdout instead of a file.
        let mut document = None;
        match calc {
            Some(true) if n_changes > 0 || edits.iter().any(|e| e.insert) => {
                file_code = combine(file_code, 3)
            }
            Some(false) if file.path.as_os_str() == "-" => match files::apply(&file, &edits) {
                Ok(d) => {
                    document = Some(d);
                    changed = !edits.is_empty();
                }
                Err(m) => {
                    let (exit, j, text) = file_error(&file.path, FileError::Internal(m));
                    file_code = exit;
                    errors.push(j);
                    text_out.push_str(&text);
                    text_out.push('\n');
                }
            },
            Some(false) if !edits.is_empty() => {
                let saved = files::apply(&file, &edits)
                    .map_err(FileError::Internal)
                    .and_then(|text| files::save(&file.path, &text));
                match saved {
                    Ok(()) => {
                        wrote = true;
                        changed = true;
                    }
                    Err(e) => {
                        let (exit, j, text) = file_error(&file.path, e);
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
                "ok": errors.is_empty(),
                "written": wrote,
                "changes": changes,
            });
            all_errors.append(&mut errors);
            all_warnings.append(&mut warnings);
            all_overrides.append(&mut overrides);
            if let Some(d) = document {
                report["content"] = json!(d);
                report["stdout"] = json!(true);
            }
            reports.push(report);
        } else {
            if let Some(d) = document {
                print!("{d}");
            }
            eprint!("{text_out}{overrides_text}");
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
                    if edits.iter().any(|e| e.insert) {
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
                eprintln!("{}: {mark}", esc(&file.display));
            } else {
                eprintln!("{}: {mark}, {}", esc(&file.display), summary.join(", "));
            }
        }
    }
    if json {
        let files = Json::from(reports).to_string();
        let overrides = Json::from(all_overrides).to_string();
        let mut fields = vec![("files", vec![files.as_str()])];
        if list_overrides {
            fields.push(("overrides", vec![overrides.as_str()]));
        }
        print_envelope(&all_errors, &all_warnings, &fields);
    }
    code
}

fn cmd_inputs(path: &Path, json: bool) -> u8 {
    let file = match load(path, json) {
        Ok(f) => f,
        Err(c) => return c,
    };
    let doc = match main_doc(&file, json) {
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
    let mut items = Vec::new();
    let mut errors: Vec<std::rc::Rc<str>> = statics
        .iter()
        .map(|d| report::diag_json(d, &file.display, &doc).to_string().into())
        .collect();
    // Reported once per code and place, in linear time.
    let place =
        |code: &str, line: &Json, col: &Json| (code.to_string(), line.as_u64(), col.as_u64());
    let mut seen: std::collections::HashSet<_> = statics
        .iter()
        .map(|d| {
            let j = report::diag_json(d, &file.display, &doc);
            place(d.code.as_str(), &j["line"], &j["col"])
        })
        .collect();
    let locator = Locator::new(&ev, Some(&file.display));
    // Exit 1 on any error, as `check` would (§14.4).
    let mut failed = !statics.is_empty();
    let mut out = String::new();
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
            items.push(json!({
                "name": d.name,
                "file": file.display,
                "line": d.line + 1,
                "col": doc.file_col(d.line, 0),
                "section": d.section.as_deref().map(esc),
                "description": if d.desc.is_empty() { Json::Null } else { json!(esc(&d.desc.join(" "))) },
                "value": value_json(&ev, &v, at),
            }));
            continue;
        }
        if d.section.as_ref() != section {
            if let Some(s) = &d.section {
                out.push_str(&format!("## {}\n", esc(s)));
            }
            section = d.section.as_ref();
        }
        let desc = if d.desc.is_empty() {
            String::new()
        } else {
            format!("  # {}", esc(&d.desc.join(" ")))
        };
        out.push_str(&format!("{} = {}{desc}\n", d.name, display(&v, &ev.reg)));
    }
    if let Some(code) = ran_out(Some(&file.display), json) {
        return code;
    }
    let (warnings, warning) = stale_warnings(&file, &doc, &ev);
    if json {
        let inputs = Json::from(items).to_string();
        print_envelope(&errors, &warnings, &[("inputs", vec![&inputs])]);
    } else {
        err.push_str(&errors_text(
            &new_errors,
            &Locator::new(&ev, Some(&file.display)),
            &[],
        ));
        err.push_str(&warning);
        print!("{out}");
        eprint!("{err}");
    }
    u8::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_of(src: &str) -> Doc {
        let lines: Vec<doc::SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, text)| doc::SrcLine::new(no, text))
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
}
