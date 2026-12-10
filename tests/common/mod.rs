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
pub const VALIDATED: &[&str] = &["eval", "get", "set", "check", "calc", "inputs"];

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
