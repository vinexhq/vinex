//! Runs the `vinex` binary for every test file: the one place that does
//! (`tests/contract.rs` checks it). Whenever the arguments include `--json`,
//! stdout is validated against the closed overlay of `schema/v1.json` for
//! the subcommand, and a violation fails the calling test.

// Each test file uses part of this module; the rest is dead code there.
#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What a run of the binary gave.
#[derive(Debug, Default)]
pub struct Out {
    /// `None` when killed (timed out) or ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub elapsed: Duration,
    /// Peak resident memory in MB, when asked for and measurable here.
    pub peak_mb: Option<u64>,
}

impl Out {
    /// A panic, a stack overflow, or an exit that isn't one of vinex's codes
    /// (§14.4: 0–3) — e.g. killed by a signal, or a Windows exception status
    /// (a Windows stack overflow prints nothing). Only the runtime's own
    /// `thread '…'` lines count, not source lines vinex echoes in an error.
    pub fn crashed(&self) -> bool {
        !matches!(self.code, Some(0..=3))
            || self.stderr.lines().any(|l| {
                l.starts_with("thread '")
                    && (l.contains(" panicked at ") || l.contains(" has overflowed its stack"))
            })
    }

    /// stdout then stderr.
    pub fn all(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }

    pub fn describe(&self) -> String {
        format!(
            "exit {:?}{}\n--- stdout\n{}\n--- stderr\n{}",
            self.code,
            if self.timed_out { " (timed out)" } else { "" },
            truncate(&self.stdout),
            truncate(&self.stderr)
        )
    }
}

/// At most 2,000 bytes of `s`, for failure messages.
pub fn truncate(s: &str) -> String {
    if s.len() <= 2000 {
        return s.to_string();
    }
    let mut end = 2000;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… ({} bytes)", &s[..end], s.len())
}

/// A run of the binary being set up: `vinex(args).dir(d).stdin(b).run()`.
#[derive(Clone, Debug, Default)]
pub struct Vinex {
    args: Vec<OsString>,
    dir: Option<PathBuf>,
    stdin: Option<Vec<u8>>,
    limit: Option<Duration>,
    env: Vec<(OsString, OsString)>,
    memory: bool,
}

/// The binary with these arguments.
pub fn vinex<I, S>(args: I) -> Vinex
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    Vinex {
        args: args.into_iter().map(|a| a.as_ref().to_owned()).collect(),
        ..Vinex::default()
    }
}

/// The path of the binary, for tests that only need to name it (e.g. in a
/// message); running it goes through [`vinex`].
pub fn binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_vinex"))
}

impl Vinex {
    /// Runs in `dir` (default: the test's working directory).
    pub fn dir(mut self, dir: impl AsRef<Path>) -> Self {
        self.dir = Some(dir.as_ref().to_owned());
        self
    }

    /// Writes these bytes to stdin (default: stdin is empty).
    pub fn stdin(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.stdin = Some(bytes.into());
        self
    }

    /// Kills the binary after `limit` (the result says `timed_out`).
    pub fn limit(mut self, limit: Duration) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.env
            .push((key.as_ref().to_owned(), value.as_ref().to_owned()));
        self
    }

    /// Measures peak resident memory (macOS and Linux; `peak_mb` is `None`
    /// elsewhere).
    pub fn peak_memory(mut self) -> Self {
        self.memory = true;
        self
    }

    pub fn run(self) -> Out {
        // On macOS the child is `/usr/bin/time`: killing it at the limit
        // would leave vinex running.
        assert!(
            !(self.memory && self.limit.is_some()),
            "peak_memory() can't be combined with limit()"
        );
        let out = self.spawn_and_wait();
        if let Err(e) = validate(&self.args, &out) {
            panic!(
                "vinex {:?}: --json output violates schema/v1.json: {e}\n{}",
                self.args,
                out.describe()
            );
        }
        out
    }

    fn spawn_and_wait(&self) -> Out {
        // BSD `time -l` reports the maximum resident set size in bytes.
        let timed = self.memory && cfg!(target_os = "macos");
        let mut cmd = if timed {
            let mut c = Command::new("/usr/bin/time");
            c.arg("-l").arg(binary());
            c
        } else {
            Command::new(binary())
        };
        cmd.args(&self.args)
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = &self.dir {
            cmd.current_dir(d);
        }
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        let start = Instant::now();
        let mut child = cmd.spawn().expect("spawn vinex");
        let writer = self.stdin.clone().map(|bytes| {
            let mut pipe = child.stdin.take().unwrap();
            // The child may stop reading early (size limit) or be killed.
            std::thread::spawn(move || {
                let _ = pipe.write_all(&bytes);
            })
        });
        let drain = |mut r: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = r.read_to_end(&mut buf);
                String::from_utf8_lossy(&buf).into_owned()
            })
        };
        let stdout = drain(Box::new(child.stdout.take().unwrap()));
        let stderr = drain(Box::new(child.stderr.take().unwrap()));
        let proc_status = format!("/proc/{}/status", child.id());
        let mut peak_kb = 0u64;
        let mut timed_out = false;
        let status = loop {
            if self.memory && cfg!(target_os = "linux") {
                peak_kb = peak_kb.max(vm_hwm_kb(&proc_status).unwrap_or(0));
            }
            if let Some(s) = child.try_wait().expect("wait for vinex") {
                break Some(s);
            }
            if self.limit.is_some_and(|l| start.elapsed() > l) {
                let _ = child.kill();
                let _ = child.wait();
                timed_out = true;
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let elapsed = start.elapsed();
        if let Some(w) = writer {
            let _ = w.join();
        }
        let mut stderr = stderr.join().unwrap();
        let mut peak_mb = None;
        if timed {
            // `time` appends its report to stderr, from its line of times on.
            let lines: Vec<&str> = stderr.split_inclusive('\n').collect();
            let at = lines
                .iter()
                .rposition(|l| l.contains(" real ") && l.contains(" user "));
            if let Some(i) = at {
                peak_mb = lines[i..]
                    .iter()
                    .find(|l| l.contains("maximum resident set size"))
                    .and_then(|l| l.split_whitespace().next())
                    .and_then(|n| n.parse::<u64>().ok())
                    .map(|b| b / 1_000_000);
                stderr = lines[..i].concat();
            }
        } else if self.memory && cfg!(target_os = "linux") {
            peak_mb = Some(peak_kb / 1000);
        }
        Out {
            code: status.and_then(|s| s.code()),
            stdout: stdout.join().unwrap(),
            stderr,
            timed_out,
            elapsed,
            peak_mb,
        }
    }
}

fn vm_hwm_kb(status: &str) -> Option<u64> {
    std::fs::read_to_string(status)
        .ok()?
        .lines()
        .find(|l| l.starts_with("VmHWM:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

/// The commands whose `--json` output is validated (all of them once
/// converted to schema v1).
pub const VALIDATED: &[&str] = &[
    "eval",
    "get",
    "set",
    "check",
    "calc",
    "inputs",
    "explain",
    "query",
    "add",
    "delete",
    "fmt",
    "agent-instructions",
];

/// The options before the subcommand that take a value (`--max-steps 1`).
const GLOBAL_VALUES: &[&str] = &["--max-steps", "--max-memory", "--timeout"];

/// The subcommand of these arguments: the first one that isn't an option
/// or the value of a global option.
pub fn subcommand(args: &[OsString]) -> Option<&str> {
    let mut args = args.iter().filter_map(|a| a.to_str());
    while let Some(a) = args.next() {
        if GLOBAL_VALUES.contains(&a) {
            args.next();
        } else if !a.starts_with('-') {
            return Some(a);
        }
    }
    None
}

/// Validates stdout of a `--json` run against the schema, and that stderr
/// is empty, when it applies: a finished run (no crash, no timeout) of a
/// converted command, other than `--help` and `--version`.
pub fn validate(args: &[OsString], out: &Out) -> Result<(), String> {
    // `vinex mcp`'s stdout is the protocol (checked by `Mcp`), and its
    // refusals are text whatever `--json` says.
    if subcommand(args) == Some("mcp") {
        return Ok(());
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    if !has("--json") || has("--help") || has("-h") || has("--version") || has("-V") {
        return Ok(());
    }
    if out.timed_out || out.crashed() {
        return Ok(());
    }
    // Under --json, stdout is the whole report: `2>&1` must still parse.
    if !out.stderr.is_empty() {
        return Err(format!(
            "stderr is not empty under --json: {:?}",
            out.stderr
        ));
    }
    match subcommand(args) {
        Some(cmd) if VALIDATED.contains(&cmd) => schema::check_output(cmd, &out.stdout),
        // No command: only a usage error can be printed.
        None => schema::check_output("request-error", &out.stdout),
        cmd => Err(format!("no schema for the command {cmd:?}")),
    }
}

/// `schema/v1.json`, the published (open) schema, and the tests' closed
/// overlay of it.
pub mod schema {
    use serde_json::{json, Value as Json};
    use std::path::Path;
    use std::sync::OnceLock;

    /// The published schema.
    pub fn published() -> Result<Json, String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/v1.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The closed overlay of `schema`: every object schema gets
    /// `unevaluatedProperties: false`, every open set of strings (an
    /// `anyOf` of an `enum` and any string) keeps only its `enum`, and the
    /// catch-all value branch (a `type` that is `not` a known one) is
    /// dropped. So any drift in vinex's own output fails a test.
    pub fn overlay(schema: &Json) -> Json {
        let mut s = schema.clone();
        close(&mut s);
        s
    }

    fn close(node: &mut Json) {
        match node {
            Json::Object(o) => {
                let object = o.get("type") == Some(&json!("object"));
                if object && o.contains_key("properties") && !o.contains_key("additionalProperties")
                {
                    o.insert("unevaluatedProperties".into(), json!(false));
                }
                if let Some(Json::Array(any)) = o.get_mut("anyOf") {
                    if any.iter().any(|s| s.get("enum").is_some()) {
                        any.retain(|s| *s != json!({"type": "string"}));
                    }
                }
                if let Some(Json::Array(one)) = o.get_mut("oneOf") {
                    one.retain(|s| s["properties"]["type"].get("not").is_none());
                }
                o.values_mut().for_each(close);
            }
            Json::Array(a) => a.iter_mut().for_each(close),
            _ => {}
        }
    }

    /// Validates `output` against `schema`'s definition `def` (a command,
    /// or `request-error`).
    pub fn validate(schema: &Json, def: &str, output: &Json) -> Result<(), String> {
        let mut schemas = boon::Schemas::new();
        let mut compiler = boon::Compiler::new();
        let url = "mem:///v1.json";
        compiler
            .add_resource(url, schema.clone())
            .map_err(|e| format!("{e:#}"))?;
        let id = compiler
            .compile(&format!("{url}#/$defs/{def}"), &mut schemas)
            .map_err(|e| format!("{e:#}"))?;
        schemas.validate(output, id).map_err(|e| format!("{e:#}"))
    }

    /// The closed overlay of the published schema, read once.
    pub fn closed() -> Result<&'static Json, String> {
        static CLOSED: OnceLock<Result<Json, String>> = OnceLock::new();
        CLOSED
            .get_or_init(|| published().map(|s| overlay(&s)))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Validates the `--json` output of the command `cmd` against the
    /// closed overlay: its own definition, or the request-error envelope.
    pub fn check_output(cmd: &str, stdout: &str) -> Result<(), String> {
        // Values nest 256 levels deep: parse, validate and drop them on a
        // stack of their own, with no recursion limit.
        let (cmd, stdout) = (cmd.to_string(), stdout.to_string());
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                let mut de = serde_json::Deserializer::from_str(&stdout);
                de.disable_recursion_limit();
                let mut values = de.into_iter::<Json>();
                let j = match (values.next(), values.next()) {
                    (Some(Ok(j)), None) => j,
                    (Some(Err(e)), _) => return Err(format!("stdout is not JSON: {e}")),
                    _ => return Err("stdout is not one JSON value".into()),
                };
                let closed = closed()?;
                // check and calc always list their files (§14.3), unless
                // the command line itself is wrong.
                let usage = j["errors"]
                    .as_array()
                    .is_some_and(|es| !es.is_empty() && es.iter().all(|e| e["code"] == "usage"));
                let stoppable = usage || !matches!(cmd.as_str(), "check" | "calc");
                validate(closed, &cmd, &j).or_else(|e| match stoppable {
                    true => validate(closed, "request-error", &j).map_err(|_| e),
                    false => Err(e),
                })
            })
            .expect("start the validator")
            .join()
            .unwrap_or_else(|_| Err("the validator panicked".into()))
    }
}

/// A `vinex mcp` server being talked to over its stdio: one reader thread
/// per output stream feeding a channel. Every stdout line is checked as it
/// is claimed: one `\n`-terminated line of JSON, no raw control character,
/// never `"id": null`.
pub struct Mcp {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    /// stdout, when it isn't read (`start_unread`).
    stdout: Option<std::process::ChildStdout>,
    lines: Option<std::sync::mpsc::Receiver<String>>,
    errs: std::sync::mpsc::Receiver<String>,
    /// stdout lines received but not yet claimed.
    unclaimed: std::collections::VecDeque<(serde_json::Value, String)>,
    /// Every stderr line seen.
    stderr: Vec<String>,
    /// The revision `initialize` negotiated, if any.
    pub revision: Option<String>,
    /// Each request sent, by its id's JSON text: its method, the revision
    /// that serves it and the tool it calls, for checking its response.
    sent: std::collections::HashMap<String, Sent>,
    start: Instant,
}

thread_local! {
    /// Whether a wait of an `Mcp` on this thread ran out of time (a case
    /// runs on a thread of its own).
    static MCP_TIMED_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// stderr lines of an `Mcp` on this thread other than the `serving`
    /// line and the `ignored` lines (SPEC §15.2).
    static MCP_STRAY: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The stray stderr lines of the `Mcp`s ended on this thread since the
/// last call.
pub fn mcp_stray_stderr() -> Vec<String> {
    MCP_STRAY.with(|s| s.take())
}

/// Whether an `Mcp` wait on this thread timed out since the last call.
pub fn mcp_timed_out() -> bool {
    MCP_TIMED_OUT.with(|t| t.replace(false))
}

/// How long `Mcp::call` waits for a response.
pub const MCP_WAIT: Duration = Duration::from_secs(10);

impl Mcp {
    /// Spawns `vinex mcp <args>` in `dir` with piped stdin, stdout and
    /// stderr, `HOME` and `USERPROFILE` set to `<dir>/home/alice` (created)
    /// unless `env` sets them.
    pub fn start(dir: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Mcp {
        Mcp::spawn(dir, args, env, true)
    }

    /// The same, but stdout is not read; [`Mcp::close_stdout`] drops it.
    pub fn start_unread(dir: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Mcp {
        Mcp::spawn(dir, args, env, false)
    }

    fn spawn(dir: &Path, args: &[&str], env: &[(&str, &OsStr)], read: bool) -> Mcp {
        let home = dir.join("home").join("alice");
        std::fs::create_dir_all(&home).unwrap();
        let mut cmd = Command::new(binary());
        cmd.arg("mcp")
            .args(args)
            .current_dir(dir)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("spawn vinex mcp");
        let lines_of = |r: Box<dyn Read + Send>| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut r = std::io::BufReader::new(r);
                loop {
                    let mut buf = Vec::new();
                    match std::io::BufRead::read_until(&mut r, b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
            rx
        };
        let stdout = child.stdout.take().unwrap();
        let (stdout, lines) = if read {
            (None, Some(lines_of(Box::new(stdout))))
        } else {
            (Some(stdout), None)
        };
        let errs = lines_of(Box::new(child.stderr.take().unwrap()));
        Mcp {
            stdin: child.stdin.take(),
            child,
            stdout,
            lines,
            errs,
            unclaimed: Default::default(),
            stderr: Vec::new(),
            revision: None,
            sent: Default::default(),
            start: Instant::now(),
        }
    }

    /// Whether the server exits within `wait` (stdin left open).
    pub fn exited_within(&mut self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            if self.child.try_wait().ok().flatten().is_some() {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Closes the read end of the server's stdout (`start_unread` only).
    pub fn close_stdout(&mut self) {
        self.stdout = None;
    }

    /// Writes exactly these bytes to the server's stdin (a server that has
    /// exited is not an error here).
    pub fn send_raw(&mut self, bytes: &[u8]) {
        for line in bytes.split(|&b| b == b'\n') {
            if let Ok(j) = serde_json::from_slice::<serde_json::Value>(line) {
                self.record(&j);
            }
        }
        if let Some(w) = self.stdin.as_mut() {
            let _ = w.write_all(bytes).and_then(|_| w.flush());
        }
    }

    /// Sends a notification (no response is waited for).
    pub fn notify(&mut self, message: serde_json::Value) {
        self.send_raw(format!("{message}\n").as_bytes());
    }

    /// Sends `request` and waits up to [`MCP_WAIT`] for the response with
    /// its `id`.
    pub fn call(&mut self, request: serde_json::Value) -> serde_json::Value {
        self.call_within(request, MCP_WAIT)
    }

    pub fn call_within(&mut self, request: serde_json::Value, wait: Duration) -> serde_json::Value {
        self.call_raw_within(request, wait).0
    }

    /// [`Mcp::call`], with the response's line as received.
    pub fn call_raw(&mut self, request: serde_json::Value) -> (serde_json::Value, String) {
        self.call_raw_within(request, MCP_WAIT)
    }

    pub fn call_raw_within(
        &mut self,
        request: serde_json::Value,
        wait: Duration,
    ) -> (serde_json::Value, String) {
        let id = request.get("id").cloned().expect("a request has an id");
        self.notify(request.clone());
        let deadline = Instant::now() + wait;
        let found = loop {
            if let Some(k) = self
                .unclaimed
                .iter()
                .position(|(j, _)| j.get("id") == Some(&id))
            {
                break self.unclaimed.remove(k).unwrap();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receive(left) {
                Some(line) => self.unclaimed.push_back(line),
                None => {
                    MCP_TIMED_OUT.with(|t| t.set(true));
                    panic!(
                        "no response with id {id} within {wait:?} to {request}\nstderr: {:?}",
                        self.stderr_lines()
                    );
                }
            }
        };
        if request["method"] == "initialize" {
            if let Some(v) = found.0["result"]["protocolVersion"].as_str() {
                self.revision = Some(v.to_string());
            }
        }
        found
    }

    /// Sends `request` and returns its response's line, not checked against
    /// the schemas: for a loop of thousands of calls, where the checks
    /// would take most of the time. Check one such call with [`Mcp::call`].
    pub fn call_unchecked(&mut self, request: serde_json::Value) -> String {
        assert!(self.unclaimed.is_empty(), "unclaimed lines");
        if let Some(w) = self.stdin.as_mut() {
            let _ = w
                .write_all(format!("{request}\n").as_bytes())
                .and_then(|_| w.flush());
        }
        let raw = self
            .lines
            .as_ref()
            .and_then(|l| l.recv_timeout(MCP_WAIT).ok())
            .unwrap_or_else(|| panic!("no response within {MCP_WAIT:?} to {request}"));
        let j: serde_json::Value = serde_json::from_str(&raw).expect("a JSON line");
        assert_eq!(j.get("id"), request.get("id"), "{raw}");
        raw
    }

    /// The next stdout line, waiting up to `wait`: one received earlier and
    /// not claimed, else a new one.
    pub fn next_line(&mut self, wait: Duration) -> Option<serde_json::Value> {
        if let Some((j, _)) = self.unclaimed.pop_front() {
            return Some(j);
        }
        let line = self.receive(wait);
        if line.is_none() {
            MCP_TIMED_OUT.with(|t| t.set(true));
        }
        line.map(|(j, _)| j)
    }

    /// How many lines arrived and wait to be claimed.
    pub fn unclaimed(&self) -> usize {
        self.unclaimed.len()
    }

    /// Asserts that no stdout line arrives within `ms` milliseconds.
    pub fn silent_for(&mut self, ms: u64) {
        assert!(
            self.unclaimed.is_empty(),
            "unclaimed lines: {:?}",
            self.unclaimed
        );
        if let Some((_, raw)) = self.receive(Duration::from_millis(ms)) {
            panic!("expected no response, got {raw}");
        }
    }

    /// Every stderr line so far (without line breaks).
    pub fn stderr_lines(&mut self) -> Vec<String> {
        while let Ok(l) = self.errs.try_recv() {
            self.stderr
                .push(l.trim_end_matches(['\r', '\n']).to_string());
        }
        self.stderr.clone()
    }

    /// Waits up to `wait` for a stderr line holding `needle`.
    pub fn wait_stderr(&mut self, needle: &str, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            if self.stderr_lines().iter().any(|l| l.contains(needle)) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.errs.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(l) => self
                    .stderr
                    .push(l.trim_end_matches(['\r', '\n']).to_string()),
                Err(_) if left.is_zero() => return false,
                Err(_) => {}
            }
        }
    }

    /// Notes a request being sent: which revision serves it (§15.2).
    fn record(&mut self, j: &serde_json::Value) {
        let (Some(id), Some(method)) = (j.get("id"), j["method"].as_str()) else {
            return;
        };
        let modern = j["params"]["_meta"]
            .get("io.modelcontextprotocol/protocolVersion")
            .is_some();
        let revision = if modern {
            "2026-07-28".to_string()
        } else {
            self.revision.clone().unwrap_or_else(|| "2025-11-25".into())
        };
        let sent = Sent {
            method: method.to_string(),
            revision,
            tool: j["params"]["name"].as_str().map(str::to_string),
        };
        // A request reusing the id of one not answered yet is ignored by
        // the server (SPEC §15.2): the response is the first one's.
        self.sent.entry(id.to_string()).or_insert(sent);
    }

    /// A stdout line received within `wait`, checked.
    fn receive(&mut self, wait: Duration) -> Option<(serde_json::Value, String)> {
        let raw = self.lines.as_ref()?.recv_timeout(wait).ok()?;
        let j = self.check_line(&raw);
        if let Some(id) = j.get("id") {
            self.sent.remove(&id.to_string());
        }
        Some((j, raw))
    }

    /// One line the server wrote, as MCP stdio and SPEC §15.2 require.
    fn check_line(&self, raw: &str) -> serde_json::Value {
        let line = raw
            .strip_suffix('\n')
            .unwrap_or_else(|| panic!("a line without its line break: {raw:?}"));
        if let Some(c) = line.chars().find(|c| c.is_control()) {
            panic!("a raw control character {c:?} in {line:?}");
        }
        let j: serde_json::Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("a line that isn't JSON ({e}): {line}"));
        assert!(j.is_object(), "a line that isn't an object: {line}");
        assert!(
            j.get("id") != Some(&serde_json::Value::Null),
            "`\"id\": null` in {line}"
        );
        let sent = j.get("id").and_then(|id| self.sent.get(&id.to_string()));
        let method = sent.map(|s| s.method.as_str());
        let revision = match sent {
            // `initialize` is answered in the revision it negotiates.
            Some(_) if method == Some("initialize") => j["result"]["protocolVersion"]
                .as_str()
                .filter(|v| ["2025-06-18", "2025-11-25"].contains(v))
                .unwrap_or("2025-11-25"),
            Some(s) => s.revision.as_str(),
            None => self.revision.as_deref().unwrap_or("2025-11-25"),
        };
        if let Err(e) = mcp_schema::check_response(revision, method, &j) {
            panic!("a line that isn't a valid {revision} response: {e}\n{line}");
        }
        if let Some(content) = j["result"].get("structuredContent") {
            let cmd = sent
                .and_then(|s| s.tool.as_deref())
                .and_then(|t| t.strip_prefix("vinex_"))
                .unwrap_or("request-error");
            // A request-level error (a refused path, `--max-output`) has
            // no command fields, even for check and calc (SPEC §15.4).
            let text = content.to_string();
            let checked =
                schema::check_output(cmd, &text).or_else(|e| match content.get("files") {
                    None => schema::check_output("request-error", &text).map_err(|_| e),
                    Some(_) => Err(e),
                });
            if let Err(e) = checked {
                panic!("structuredContent violates schema/v1.json ({cmd}): {e}\n{line}");
            }
        }
        j
    }

    /// Closes stdin and waits up to 5 s for the exit; stdout holds the
    /// lines not claimed, stderr every line.
    pub fn close(mut self) -> Out {
        self.stdin = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut timed_out = false;
        let status = loop {
            if let Some(s) = self.child.try_wait().expect("wait for vinex mcp") {
                break Some(s);
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                timed_out = true;
                MCP_TIMED_OUT.with(|t| t.set(true));
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let mut stdout: String = self.unclaimed.drain(..).map(|(_, raw)| raw).collect();
        if let Some(rx) = self.lines.take() {
            for raw in rx.iter() {
                self.check_line(&raw);
                stdout.push_str(&raw);
            }
        }
        let stderr: String = self.errs.iter().collect();
        let earlier: String = self.stderr.iter().map(|l| format!("{l}\n")).collect();
        self.stderr
            .extend(stderr.lines().map(|l| l.trim_end_matches('\r').to_string()));
        Out {
            code: status.and_then(|s| s.code()),
            stdout,
            stderr: earlier + &stderr,
            timed_out,
            elapsed: self.start.elapsed(),
            peak_mb: None,
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let stray: Vec<String> = self
            .stderr_lines()
            .into_iter()
            .filter(|l| {
                !l.starts_with("vinex mcp: serving ") && !l.starts_with("vinex mcp: ignored ")
            })
            .collect();
        MCP_STRAY.with(|s| s.borrow_mut().extend(stray));
    }
}

/// A request an `Mcp` sent.
struct Sent {
    method: String,
    revision: String,
    tool: Option<String>,
}

/// MCP's published JSON schemas, vendored in `tests/mcp/` (test data from
/// `modelcontextprotocol/modelcontextprotocol`, `schema/<rev>/schema.json`).
pub mod mcp_schema {
    use serde_json::Value as Json;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{Mutex, OnceLock};

    type Compiled = (boon::Schemas, boon::SchemaIndex);

    /// Validates `value` against the definition `def` of `revision`'s
    /// schema.
    pub fn validate(revision: &str, def: &str, value: &Json) -> Result<(), String> {
        static CACHE: OnceLock<Mutex<HashMap<(String, String), Compiled>>> = OnceLock::new();
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let key = (revision.to_string(), def.to_string());
        if !cache.contains_key(&key) {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/mcp")
                .join(format!("schema-{revision}.json"));
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            let schema: Json = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            // 2025-06-18's schema is draft-07 (`definitions`); the later
            // ones are 2020-12 (`$defs`).
            let defs = if schema.get("$defs").is_some() {
                "$defs"
            } else {
                "definitions"
            };
            let url = format!("mem:///schema-{revision}.json");
            let mut schemas = boon::Schemas::new();
            let mut compiler = boon::Compiler::new();
            compiler
                .add_resource(&url, schema)
                .map_err(|e| format!("{e:#}"))?;
            let id = compiler
                .compile(&format!("{url}#/{defs}/{def}"), &mut schemas)
                .map_err(|e| format!("{e:#}"))?;
            cache.insert(key.clone(), (schemas, id));
        }
        let (schemas, id) = &cache[&key];
        schemas.validate(value, *id).map_err(|e| format!("{e:#}"))
    }

    /// Validates a response line of `revision` to a request of `method`
    /// (`None`: its request isn't known, as for an error without `id`):
    /// the envelope, and a result against the method's result definition.
    pub fn check_response(revision: &str, method: Option<&str>, j: &Json) -> Result<(), String> {
        let old = revision == "2025-06-18";
        if j.get("error").is_some() {
            let def = if old {
                "JSONRPCError"
            } else {
                "JSONRPCErrorResponse"
            };
            return validate(revision, def, j);
        }
        let def = if old {
            "JSONRPCResponse"
        } else {
            "JSONRPCResultResponse"
        };
        validate(revision, def, j)?;
        let result = match method {
            Some("initialize") => "InitializeResult",
            Some("tools/list") => "ListToolsResult",
            Some("tools/call") => "CallToolResult",
            Some("server/discover") => "DiscoverResult",
            Some("ping") => "EmptyResult",
            other => return Err(format!("a result to an unknown request ({other:?})")),
        };
        validate(revision, result, &j["result"])
    }
}
