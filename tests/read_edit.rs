//! M6 acceptance test ("read and edit commands"): every case of
//! `plans/m6-read-edit.md` §8.2, driven through the real binary on copies
//! of `tests/fixtures/`.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that
//! every delivered case passes and that every pending case **still fails**,
//! so a phase that makes a case pass must move it out of `PENDING` (the
//! pattern of `tests/mcp.rs`). A crash fails the test either way. A case
//! delivered by several phases is split per tool (`24-add`, `24-fmt`, …).

mod common;

use common::{Mcp, Out};
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Case ids not yet delivered. M6 is done when this is empty.
const PENDING: &[&str] = &[
    // Phase 3: add and delete.
    "10",
    "11",
    "11a",
    "12",
    "13",
    "14",
    "15",
    "16",
    "17",
    "18",
    "18a",
    "19",
    "20",
    "24-add",
    "24-delete",
    "25-add",
    "25-delete",
    "26-add",
    "26-delete",
    "27",
    "28-add",
    "29-delete",
    "30-add",
    "30-delete",
    "32-add",
    "32-delete",
    "33-add",
    "33-delete",
    "34",
    // Phase 4: fmt.
    "21",
    "22",
    "23",
    "23a",
    "23b",
    "23c",
    "23d",
    "23e",
    "23f",
    "24-fmt",
    "25-fmt",
    "26-fmt",
    "28-fmt",
    "30-fmt",
    "31",
    "32-fmt",
];

/// Cases about symlinks, file modes and hard links: elsewhere than on
/// Unix they are not run, pending or delivered, so they can't pass there
/// without checking anything.
const UNIX_ONLY: &[&str] = &["24-add", "24-delete", "24-fmt", "27"];

/// "No hang": a delivered case's commands each finish within this.
const NO_HANG: Duration = Duration::from_secs(120);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(10);

/// The marker in `outside.vx`, beside the root: no output may show it.
const SENTINEL: &str = "SENTINEL_m6";

type Outcome = Result<(), String>;

struct Case {
    id: &'static str,
    run: fn(&Cx) -> Outcome,
}

/// A case's scratch directory: `root/` (the working directory, and the MCP
/// root) holding the fixtures the case copies, `outside.vx` beside it, and
/// `home/alice/` as the home directory.
struct Cx {
    dir: PathBuf,
    limit: Duration,
    crashes: RefCell<Vec<String>>,
    timed_out: Cell<bool>,
}

fn check(cond: bool, msg: impl FnOnce() -> String) -> Outcome {
    if cond {
        Ok(())
    } else {
        Err(msg())
    }
}

impl Out {
    fn exit(&self, code: i32) -> Result<&Self, String> {
        if self.timed_out || self.code != Some(code) {
            return Err(format!("expected exit {code}, got {}", self.describe()));
        }
        Ok(self)
    }

    fn stdout_is(&self, text: &str) -> Result<&Self, String> {
        check(self.stdout == text, || {
            format!("expected stdout {text:?}: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stderr_is(&self, text: &str) -> Result<&Self, String> {
        check(self.stderr == text, || {
            format!("expected stderr {text:?}: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stderr_has(&self, text: &str) -> Result<&Self, String> {
        check(self.stderr.contains(text), || {
            format!("expected stderr holding {text:?}: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stdout_empty(&self) -> Result<&Self, String> {
        self.stdout_is("")
    }

    fn json(&self) -> Result<Json, String> {
        serde_json::from_str(&self.stdout)
            .map_err(|e| format!("stdout is not JSON ({e}): {}", self.describe()))
    }
}

/// The repository's directory.
fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A fixture's text.
fn fixture(name: &str) -> String {
    std::fs::read_to_string(manifest().join("tests/fixtures").join(name))
        .unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

/// `text` with `line` inserted so that it is line `n` (1-based).
fn insert_line(text: &str, n: usize, line: &str) -> String {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let new = format!("{line}\n");
    lines.insert(n - 1, &new);
    lines.concat()
}

/// `text` without lines `ns` (1-based, of `text`).
fn remove_lines(text: &str, ns: &[usize]) -> String {
    text.split_inclusive('\n')
        .enumerate()
        .filter(|(i, _)| !ns.contains(&(i + 1)))
        .map(|(_, l)| l)
        .collect()
}

/// `text` with line `n` (1-based) replaced by `line`.
fn replace_line(text: &str, n: usize, line: &str) -> String {
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| {
            if i + 1 == n {
                format!("{line}\n")
            } else {
                l.to_string()
            }
        })
        .collect()
}

impl Cx {
    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home").join("alice")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root().join(name)
    }

    /// Copies these fixtures into the root.
    fn copy(&self, names: &[&str]) {
        for n in names {
            std::fs::write(self.path(n), fixture(n)).unwrap();
        }
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        std::fs::write(self.path(name), contents).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    /// The file holds exactly `text`.
    fn file_is(&self, name: &str, text: &str) -> Outcome {
        let now = self.read(name);
        check(now == text, || {
            format!("{name} holds {now:?}, expected {text:?}")
        })
    }

    /// The file is still byte for byte its fixture.
    fn unchanged(&self, name: &str) -> Outcome {
        self.file_is(name, &fixture(name))
    }

    /// Runs the binary with `args` in the root, the scratch home set,
    /// killed after `self.limit`.
    fn vinex(&self, args: &[&str]) -> Out {
        self.run(common::vinex(args), args)
    }

    fn vinex_stdin(&self, args: &[&str], stdin: &str) -> Out {
        self.run(common::vinex(args).stdin(stdin.as_bytes()), args)
    }

    fn vinex_env(&self, args: &[&str], env: &[(&str, &str)]) -> Out {
        let mut v = common::vinex(args);
        for (k, val) in env {
            v = v.env(k, val);
        }
        self.run(v, args)
    }

    fn run(&self, v: common::Vinex, args: &[&str]) -> Out {
        let home = self.home();
        let out = v
            .dir(self.root())
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .limit(self.limit)
            .run();
        self.note(&out, args);
        out
    }

    fn note(&self, out: &Out, args: &[&str]) {
        if out.timed_out {
            self.timed_out.set(true);
        } else if out.crashed() {
            self.crashes
                .borrow_mut()
                .push(format!("vinex {args:?} crashed: {}", out.describe()));
        }
    }

    /// `args` exits `code` printing exactly `stdout` and `stderr`.
    fn expect(&self, args: &[&str], code: i32, stdout: &str, stderr: &str) -> Outcome {
        let out = self.vinex(args);
        out.exit(code)
            .and_then(|o| o.stdout_is(stdout))
            .and_then(|o| o.stderr_is(stderr))
            .map(|_| ())
            .map_err(|e| format!("vinex {args:?}: {e}"))
    }

    /// `vinex mcp --root <root> <args>`, initialized at 2025-11-25.
    fn session(&self, args: &[&str]) -> Result<Mcp, String> {
        self.session_env(args, &[])
    }

    fn session_env(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Result<Mcp, String> {
        let root = self.root();
        let mut all = vec!["--root", root.to_str().unwrap()];
        all.extend(args);
        let mut m = Mcp::start(&self.dir, &all, env);
        let r = m.call(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                       "clientInfo": {"name": "m6", "version": "1"}}}));
        result_of(&r)?;
        m.notify(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        Ok(m)
    }

    /// Ends a server, noting a crash.
    fn close(&self, m: Mcp) -> Out {
        let out = m.close();
        self.note(&out, &["mcp"]);
        out
    }
}

fn tool_call(id: u64, name: &str, arguments: Json) -> Json {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments}})
}

fn result_of(r: &Json) -> Result<&Json, String> {
    r.get("result")
        .ok_or_else(|| format!("expected a result: {r}"))
}

/// A tool call's `structuredContent` and `isError`.
fn tool_result(r: &Json) -> Result<(Json, bool), String> {
    let result = result_of(r)?;
    let structured = result
        .get("structuredContent")
        .cloned()
        .ok_or_else(|| format!("no structuredContent: {r}"))?;
    let is_error = result["isError"]
        .as_bool()
        .ok_or_else(|| format!("no isError: {r}"))?;
    check(is_error == (structured["ok"] == false), || {
        format!("isError isn't `ok` is false: {r}")
    })?;
    Ok((structured, is_error))
}

/// A path as the server shows it: resolved, without Windows' `\\?\`.
fn shown(p: &Path) -> String {
    let resolved = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = resolved.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    s.strip_prefix(r"\\?\").map_or(s.clone(), str::to_string)
}

/// A report whose one error is a request-level error (SPEC §14.3).
fn request_error(code: &str, file: Option<&str>, message: &str, hint: Option<&str>) -> Json {
    json!({"schema": 1, "ok": false, "errors": [{"cause": [], "cause_omitted": 0,
        "code": code, "col": null, "file": file, "hint": hint, "line": null,
        "message": message, "names": [], "severity": "error"}], "warnings": []})
}

/// The CLI's `--json` report as MCP words it: a stale annotation's hint
/// names the tool (SPEC §15.4).
fn mcp_wording(cli: &str, file: &str) -> String {
    let hint = format!("run `vinex calc {file}`");
    let mcp = format!("call vinex_calc with {{\"file\": {}}}", json!(file));
    cli.replace(&json!(hint).to_string(), &json!(mcp).to_string())
}

/// Case 32: the tool's `structuredContent` is, byte for byte, the CLI's
/// `--json` report (`cli`, run on another copy when the call writes).
fn same_as_cli(cx: &Cx, tool: &str, args: Json, cli: &Out, file: &str) -> Outcome {
    let mut m = cx.session(&[])?;
    let (r, raw) = m.call_raw(tool_call(1, tool, args));
    tool_result(&r)?;
    cx.close(m);
    let report = mcp_wording(cli.stdout.trim_end_matches('\n'), file);
    check(
        !report.is_empty() && raw.contains(&format!("\"structuredContent\":{report},")),
        || format!("CLI {report}\nMCP {raw}"),
    )
}

/// Case 30: the tool refuses a file outside the root, reading nothing.
fn outside(cx: &Cx, tool: &str, mut args: Json) -> Outcome {
    let file = "../outside.vx";
    args["file"] = json!(file);
    let mut m = cx.session(&[])?;
    let (r, raw) = m.call_raw(tool_call(1, tool, args));
    let (s, is_error) = tool_result(&r)?;
    let out = cx.close(m);
    let message = format!("`{file}` is outside the root `{}`", shown(&cx.root()));
    let hint = "give a path under the root, relative to it or absolute";
    check(
        is_error && s == request_error("path", Some(file), &message, Some(hint)),
        || format!("expected {message:?}: {r}"),
    )?;
    check(
        !raw.contains(SENTINEL) && !out.all().contains(SENTINEL),
        || format!("{SENTINEL} shown: {raw}"),
    )
}

/// Case 33: a `usage` argument error with this message and hint.
fn argument_error(cx: &Cx, tool: &str, args: Json, message: &str, hint: &str) -> Outcome {
    let mut m = cx.session(&[])?;
    let r = m.call(tool_call(1, tool, args));
    let (s, is_error) = tool_result(&r)?;
    cx.close(m);
    check(
        is_error && s == request_error("usage", None, message, Some(hint)),
        || format!("expected {message:?} / {hint:?}: {r}"),
    )
}

/// The calc --check report lines naming stale lines of `file`: their line
/// numbers.
fn stale_lines(out: &Out, file: &str) -> Vec<usize> {
    let prefix = format!("{file}:");
    out.stderr
        .lines()
        .filter(|l| l.contains(": would change: "))
        .filter_map(|l| l.strip_prefix(&prefix)?.split(':').next()?.parse().ok())
        .collect()
}

/// `| 1 | 1 |` to `| n | n |` under `| id | amount: USD |` (§8.1's
/// `big.vx`).
fn big(n: usize) -> String {
    let mut s = String::from("# vinex 0.1\ntable t\n| id | amount: USD |\n| -- | ----------: |\n");
    for i in 1..=n {
        s.push_str(&format!("| {i} | {i} |\n"));
    }
    s
}

/// The 100,000-row `prev()` + share-of-total table.
fn share(n: usize) -> String {
    let mut s = String::from(
        "# vinex 0.1\ntable t\n| v | run = (prev(run) ?? 0) + v | share = v / SUM(t.v) |\n| - | - | - |\n",
    );
    for i in 0..n {
        s.push_str(&format!("| {} |  |  |\n", i % 97 + 1));
    }
    s
}

/// The diagnostics `check --json` gives for `file`: (code, severity, line).
fn diagnostics(cx: &Cx, file: &str) -> Result<Vec<(String, String, Option<u64>)>, String> {
    let out = cx.vinex(&["check", file, "--json"]);
    let j = out.json()?;
    let mut all = Vec::new();
    for list in ["errors", "warnings"] {
        for d in j[list].as_array().into_iter().flatten() {
            all.push((
                d["code"].as_str().unwrap_or_default().to_string(),
                d["severity"].as_str().unwrap_or_default().to_string(),
                d["line"].as_u64(),
            ));
        }
    }
    Ok(all)
}

/// Case 23b for one copied file: `fmt` changes nothing the second time and
/// keeps every diagnostic, at the line it maps back to.
fn formats_and_keeps_meaning(cx: &Cx, file: &str) -> Outcome {
    let keep = |d: &(String, String, Option<u64>)| d.0 != "pragma" && d.0 != "short-row";
    let original = cx.read(file);
    let mut before: Vec<_> = diagnostics(cx, file)?.into_iter().filter(keep).collect();
    let out = cx.vinex(&["fmt", file, "--json"]);
    out.exit(0).map_err(|e| format!("fmt {file}: {e}"))?;
    let report = out.json()?;
    // Inserted lines, by the line of the file as read they precede.
    let mut inserted: Vec<u64> = report["files"][0]["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["old"].is_null())
        .filter_map(|c| c["line"].as_u64())
        .collect();
    inserted.sort_unstable();
    // Each line of the formatted file: the line it was, `None` if new.
    let mut was: Vec<Option<u64>> = Vec::new();
    let lines = original.lines().count() as u64;
    let mut k = 0;
    for old in 1..=lines + 1 {
        while k < inserted.len() && inserted[k] == old {
            was.push(None);
            k += 1;
        }
        was.push(Some(old));
    }
    let again = cx.vinex(&["fmt", file]);
    again
        .exit(0)
        .and_then(|o| o.stderr_is(&format!("{file}: ok\n")))
        .map_err(|e| format!("fmt {file} again: {e}"))?;
    let mut after: Vec<_> = diagnostics(cx, file)?
        .into_iter()
        .filter(keep)
        .map(|(c, s, l)| {
            let l = l.and_then(|l| was.get(l as usize - 1).copied().flatten());
            (c, s, l)
        })
        .collect();
    before.sort();
    after.sort();
    check(before == after, || {
        format!("{file}: diagnostics before {before:?}, after {after:?}")
    })
}

/// The `inputSchema`s of the five new tools (design §1.6).
fn new_schemas() -> Vec<(&'static str, Json)> {
    let file = json!({"type": "string", "description": "A .vx or Markdown file under the root"});
    vec![
        (
            "vinex_explain",
            json!({"type": "object", "properties": {"file": file,
                "name": {"type": "string", "description": "A value or table cell: \"ltv\", \"customers[2].mrr\""}},
                "required": ["file", "name"], "additionalProperties": false}),
        ),
        (
            "vinex_query",
            json!({"type": "object", "properties": {"file": file,
                "query": {"type": "string", "description": "A table expression: \"customers where seats > 20 sort by mrr desc select plan, mrr\""}},
                "required": ["file", "query"], "additionalProperties": false}),
        ),
        (
            "vinex_add",
            json!({"type": "object", "properties": {"file": file,
                "table": {"type": "string", "description": "A table of the file: \"customers\""},
                "cells": {"type": "object", "additionalProperties": {"type": "string"}, "minProperties": 1,
                          "description": "Column → value, both text: {\"plan\": \"startup\", \"seats\": \"5\"}; a computed column only as an override, \"= 600 USD/month\""},
                "force": {"type": "boolean", "default": false, "description": "Write even if the new row makes a value or cell an error"}},
                "required": ["file", "table", "cells"], "additionalProperties": false}),
        ),
        (
            "vinex_delete",
            json!({"type": "object", "properties": {"file": file,
                "rows": {"type": "string", "description": "A row by number or condition: \"customers[2]\", \"customers[plan == \\\"team\\\"]\""},
                "all": {"type": "boolean", "default": false, "description": "Delete every row the condition matches (otherwise it must match one)"},
                "force": {"type": "boolean", "default": false, "description": "Write even if deleting makes a value or cell an error"}},
                "required": ["file", "rows"], "additionalProperties": false}),
        ),
        (
            "vinex_fmt",
            json!({"type": "object", "properties": {"file": file,
                "check": {"type": "boolean", "default": false, "description": "Write nothing; list the lines that would change"}},
                "required": ["file"], "additionalProperties": false}),
        ),
    ]
}

/// The eleven tools of `tools/list`, in order, with §1.6's annotations and
/// input schemas.
fn eleven_tools(list: &Json) -> Outcome {
    let names: Vec<&str> = list["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str())
        .collect();
    let expected = [
        "vinex_eval",
        "vinex_get",
        "vinex_set",
        "vinex_check",
        "vinex_calc",
        "vinex_inputs",
        "vinex_explain",
        "vinex_query",
        "vinex_add",
        "vinex_delete",
        "vinex_fmt",
    ];
    check(names == expected, || format!("tools: {names:?}"))?;
    let read = json!({"readOnlyHint": true, "openWorldHint": false});
    let writes = |destructive: bool, idempotent: bool| {
        json!({"readOnlyHint": false, "openWorldHint": false,
               "destructiveHint": destructive, "idempotentHint": idempotent})
    };
    let annotations = [
        read.clone(),
        read.clone(),
        writes(true, true),
        read.clone(),
        writes(true, true),
        read.clone(),
        read.clone(),
        read,
        writes(false, false),
        writes(true, false),
        writes(true, true),
    ];
    let tools = list["tools"].as_array().cloned().unwrap_or_default();
    for (t, a) in tools.iter().zip(annotations) {
        check(t["annotations"] == a, || {
            format!("annotations of {}: {}", t["name"], t["annotations"])
        })?;
    }
    for (name, schema) in new_schemas() {
        let t = tools.iter().find(|t| t["name"] == name);
        check(t.is_some_and(|t| t["inputSchema"] == schema), || {
            format!("{name}'s inputSchema: {t:?}")
        })?;
    }
    Ok(())
}

/// The README's first `vinex skip` block (its first look).
fn first_look() -> String {
    let readme = std::fs::read_to_string(manifest().join("README.md")).unwrap();
    let mut body = String::new();
    let mut inside = false;
    for line in readme.lines() {
        if inside {
            if line.starts_with("```") {
                break;
            }
            body.push_str(line);
            body.push('\n');
        } else if line == "```vinex skip" {
            inside = true;
        }
    }
    body
}

/// Runs vinex on `name` (holding its fixture) with a pause before it
/// writes, during which another program writes `x = 1` to the file; up to 3
/// times, until vinex reads the file before the other write (a launch can
/// be slow).
fn write_during_the_pause(cx: &Cx, name: &str, args: &[&str]) -> Out {
    let mut last = None;
    for _ in 0..3 {
        cx.copy(&[name]);
        let other = {
            let file = cx.path(name);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(400));
                std::fs::write(file, "x = 1\n").unwrap();
            })
        };
        let out = cx.vinex_env(args, &[("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", "1000")]);
        other.join().unwrap();
        if out.stderr.contains("changed since vinex read it") {
            return out;
        }
        last = Some(out);
    }
    last.unwrap_or_default()
}

/// Case 26 for one command.
fn changed_since_read(cx: &Cx, args: &[&str]) -> Outcome {
    let out = write_during_the_pause(cx, "pricing.vx", args);
    out.exit(2)?.stderr_has(
        "error[path]: `pricing.vx` changed since vinex read it; nothing was written\n",
    )?;
    cx.file_is("pricing.vx", "x = 1\n")
}

/// Case 24 for one command (Unix: symlinks).
fn through_symlink(cx: &Cx, args: &[&str]) -> Outcome {
    if !cfg!(unix) {
        return Ok(());
    }
    cx.copy(&["pricing.vx"]);
    #[cfg(unix)]
    std::os::unix::fs::symlink("pricing.vx", cx.path("link.vx")).unwrap();
    let out = cx.vinex(args);
    out.exit(2)?.stderr_is(
        "error[path]: refusing to write through the symlink `link.vx`; run vinex on its target\n",
    )?;
    cx.unchanged("pricing.vx")
}

/// Case 25 for one command: a read-only copy.
fn read_only(cx: &Cx, args: &[&str]) -> Outcome {
    cx.copy(&["pricing.vx"]);
    let p = cx.path("pricing.vx");
    let mut perms = std::fs::metadata(&p).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o444);
    }
    #[cfg(not(unix))]
    perms.set_readonly(true);
    std::fs::set_permissions(&p, perms).unwrap();
    let out = cx.vinex(args);
    let result = out
        .exit(2)
        .and_then(|o| o.stderr_has("`pricing.vx` is read-only"))
        .map(|_| ())
        .and_then(|_| cx.unchanged("pricing.vx"));
    let mut perms = std::fs::metadata(&p).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)] // the case dir is removed next
    perms.set_readonly(false);
    std::fs::set_permissions(&p, perms).unwrap();
    result
}

/// Case 27 (Unix): `add` keeps a file's mode, and writes through a hard
/// link.
#[cfg(unix)]
fn modes_and_links(cx: &Cx) -> Outcome {
    use std::os::unix::fs::PermissionsExt;
    cx.copy(&["pricing.vx"]);
    let p = cx.path("pricing.vx");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    cx.vinex(&[
        "add",
        "pricing.vx",
        "customers",
        "plan=x",
        "seats=1",
        "seat_price=1",
    ])
    .exit(0)?;
    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
    check(mode == 0o600, || format!("mode {mode:o}"))?;
    cx.copy(&["team.vx"]);
    std::fs::hard_link(cx.path("team.vx"), cx.path("other.vx")).unwrap();
    cx.vinex(&["add", "team.vx", "staff", "name=cy", "rate=1", "hours=1"])
        .exit(0)?;
    let (a, b) = (cx.read("team.vx"), cx.read("other.vx"));
    check(a == b && a.contains("| cy "), || format!("{a:?} / {b:?}"))
}

#[cfg(not(unix))]
fn modes_and_links(_: &Cx) -> Outcome {
    Ok(())
}

/// `explain`'s refusals in case 5: (arguments, stderr).
const REFUSALS: &[(&[&str], &str)] = &[
    (
        &["explain", "pricing.vx", "prise"],
        "error[usage]: `prise` is not a value or a table cell in pricing.vx\n  hint: did you mean `price`?\n",
    ),
    (
        &["explain", "pricing.vx", "customers"],
        "error[usage]: `customers` is a table; explain one of its cells, such as `customers[1].mrr`\n",
    ),
    (
        &["explain", "pricing.vx", "customers[2]"],
        "error[usage]: `customers[2]` is a row; explain one of its cells, such as `customers[2].mrr`\n",
    ),
    (
        &["explain", "pricing.vx", "customers.mrr"],
        "error[usage]: `customers.mrr` is a column; explain one of its cells, such as `customers[1].mrr`\n",
    ),
    (
        &["explain", "pricing.vx", "ltv * 2"],
        "error[usage]: explain takes a value or a table cell, not an expression\n  hint: for an expression, use `vinex eval -f pricing.vx \"ltv * 2\"`\n",
    ),
    (
        &["explain", "pricing.vx", "customers[seats > 20].mrr"],
        "error[usage]: customers[seats > 20].mrr: 2 rows match; select one row\n",
    ),
    (
        &["explain", "pricing.vx", "customers[plan == \"x\"].mrr"],
        "error[usage]: customers[plan == \"x\"].mrr: no row matches\n",
    ),
    (
        &["explain", "pricing.vx", "customers[9].mrr"],
        "error[usage]: customers[9].mrr: row 9 is out of range (1 to 3)\n",
    ),
    (
        &["explain", "tb.vx", "t[since > d].k"],
        "error[usage]: t[since > d].k: comparison with a blank value\n",
    ),
];

/// Case 2's report.
const LTV_JSON: &str = concat!(
    r#"{"schema":1,"ok":true,"errors":[],"warnings":[],"#,
    r#""explain":{"col":1,"description":"Lifetime value of one customer","file":"pricing.vx","#,
    r#""formula":"price / churn","kind":"formula","line":14,"name":"ltv","#,
    r#""reads":[{"col":1,"display":"29 USD/month","file":"pricing.vx","line":6,"name":"price","text":"price"},"#,
    r#"{"col":1,"display":"4%/month","file":"pricing.vx","line":8,"name":"churn","text":"churn"}],"#,
    r#""section":"Unit economics","substituted":"29 USD/month / 4%/month","#,
    r#""value":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}}"#,
    "\n"
);

/// Case 8's report.
const QUERY_JSON: &str = concat!(
    r#"{"schema":1,"ok":true,"errors":[],"warnings":[],"#,
    r#""source":{"rows":[2,3],"table":"customers"},"#,
    r#""value":{"columns":["plan","mrr"],"display":"table (2 rows)","rows":["#,
    r#"[{"display":"\"team\"","type":"text","value":"team"},"#,
    r#"{"display":"928 USD/month","display_hint":null,"exact":true,"fraction":"928/1","type":"number","unit":"USD/month","value":"928"}],"#,
    r#"[{"display":"\"ent\"","type":"text","value":"ent"},"#,
    r#"{"display":"3,000 USD/month","display_hint":null,"exact":true,"fraction":"3000/1","type":"number","unit":"USD/month","value":"3000"}]],"#,
    r#""truncated":false,"type":"table"}}"#,
    "\n"
);

const SAVED_PRICING: &str = "saved pricing.vx; run `vinex calc pricing.vx` to update annotations\n";

/// Case 10's new row.
const STARTUP: &str = "| startup |     5 |                    29 |            145 USD/month |";

/// Case 13's diagnostic, at `line` of team.vx.
fn ambiguous_at(line: usize) -> String {
    format!(
        "team.vx:{line}:12: error[ambiguous]: 2 rows match `name == \"ana\"`\n {line} | ana_cost = staff[name == \"ana\"].cost  # => 500 USD\n   |            ^^^^^^^^^^^^^^^^^^^^\n  hint: use `where` to get all of them as a table\n  affects: ana_cost\n"
    )
}

/// `messy.vx` formatted (case 21).
const MESSY_FORMATTED: &str = "# vinex 0.1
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

/// `fmt --check messy.vx`'s report (case 21).
const MESSY_CHECK: &str = "messy.vx:1: would insert: `# vinex 0.1`
messy.vx:1: would change: `price=29 USD/month   ` → `price     = 29 USD/month`
messy.vx:2: would change: `discount = 10%` → `discount  = 10%`
messy.vx:3: would change: `net_price = price*(1-discount)  # => 26.10 USD/month` → `net_price = price*(1-discount)                            # => 26.10 USD/month`
messy.vx:4: would change: `label = if(net_price <> price, \"discounted\", \"full\")  # => \"discounted\"` → `label     = IF(net_price != price, \"discounted\", \"full\")  # => \"discounted\"`
messy.vx:7: would change: `| name | seats | total = seats*net_price` → `| name | seats | total = seats*net_price |`
messy.vx:8: would insert: `| ---- | ----- | ----------------------- |`
messy.vx:8: would change: `| pro | 12 | 313.20 USD/month` → `| pro  | 12    | 313.20 USD/month        |`
messy.vx:9: would change: `| team | 40 |` → `| team | 40    |                         |`
messy.vx:10: would change: `big = rows(plans where seats > 20)  # => 1` → `big = ROWS(plans where seats > 20)  # => 1`
messy.vx: failed, 10 line(s) not formatted
";

fn cases() -> Vec<Case> {
    vec![
        // ---- Phase 1: explain ----
        Case {
            id: "1",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let blocks: [(&str, &str); 6] = [
                    (
                        "ltv",
                        "## Unit economics\n# Lifetime value of one customer\nltv = price / churn\n    = 29 USD/month / 4%/month\n    = 725 USD\n",
                    ),
                    (
                        "total_mrr",
                        "## Customers\ntotal_mrr = SUM(customers.mrr)\n          = SUM([348 USD/month, 928 USD/month, 3,000 USD/month])\n          = 4,276 USD/month\n",
                    ),
                    (
                        "customers[2].mrr",
                        "## Customers\ncustomers[2].mrr = seats * seat_price\n                 = 40 * 23.20 USD/month\n                 = 928 USD/month\n",
                    ),
                    (
                        "customers[plan == \"ent\"].mrr",
                        "## Customers\ncustomers[3].mrr = 3000 USD/month\n                 = 3,000 USD/month\n  note: a per-row override; the column's formula, seats * seat_price, gives 3,600 USD/month\n",
                    ),
                    (
                        "customers[2].seat_price",
                        "## Customers\ncustomers[2].seat_price = 23.2\n                        = 23.20 USD/month\n",
                    ),
                    (
                        "churn",
                        "## Assumptions\n# Share of customers lost each month\nchurn = 4%/month\n",
                    ),
                ];
                for (name, text) in blocks {
                    cx.expect(&["explain", "pricing.vx", name], 0, text, "")?;
                }
                Ok(())
            },
        },
        Case {
            id: "2",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(&["explain", "pricing.vx", "ltv", "--json"], 0, LTV_JSON, "")
            },
        },
        Case {
            id: "3",
            run: |cx| {
                cx.copy(&["c.vx"]);
                cx.expect(
                    &["explain", "c.vx", "total"],
                    1,
                    "total = ltv * 2\n      = !div-zero * 2\n      = !div-zero\n",
                    "c.vx:4:7: error[div-zero]: division by zero\n 4 | ltv = price / churn\n   |       ^^^^^^^^^^^^^\n  affects: total (through ltv)\n",
                )
            },
        },
        Case {
            id: "4",
            run: |cx| {
                cx.copy(&["cash.vx", "if.vx"]);
                cx.expect(
                    &["explain", "cash.vx", "cash[2].balance"],
                    0,
                    "cash[2].balance = prev(balance) ?? opening + flow\n                = 5,000 USD ?? opening + 1,200 USD\n                = 6,200 USD\n",
                    "",
                )?;
                cx.expect(
                    &["explain", "cash.vx", "cash[1].balance"],
                    0,
                    "cash[1].balance = prev(balance) ?? opening + flow\n                = blank ?? 10,000 USD + (-5,000 USD)\n                = 5,000 USD\n",
                    "",
                )?;
                cx.expect(
                    &["explain", "if.vx", "x"],
                    0,
                    "x = IF(a > 0, b, 0)\n  = IF((-5) > 0, b, 0)\n  = 0\n",
                    "",
                )?;
                let out = cx.vinex(&["explain", "if.vx", "x", "--json"]);
                let j = out.exit(0)?.json()?;
                let a = json!([{"col": 1, "display": "-5", "file": "if.vx", "line": 3,
                                "name": "a", "text": "a"}]);
                check(j["explain"]["reads"] == a, || {
                    format!("reads of x: {}", j["explain"]["reads"])
                })?;
                let out = cx.vinex(&["explain", "cash.vx", "cash[1].balance", "--json"]);
                let j = out.exit(0)?.json()?;
                let reads = &j["explain"]["reads"];
                let texts: Vec<&str> = reads
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r["text"].as_str())
                    .collect();
                check(texts == ["prev(balance)", "opening", "flow"], || {
                    format!("reads of cash[1].balance: {reads}")
                })?;
                let prev = json!({"col": null, "display": "blank", "file": null, "line": null,
                                  "name": null, "text": "prev(balance)"});
                check(reads[0] == prev, || format!("prev(balance): {}", reads[0]))?;
                check(reads[2]["name"] == "cash[1].flow", || {
                    format!("flow: {}", reads[2])
                })
            },
        },
        Case {
            id: "4a",
            run: |cx| {
                cx.copy(&["active.vx"]);
                cx.expect(
                    &["explain", "active.vx", "active"],
                    0,
                    "active = (customers where ROWS(orders where customer == id) > 0).id\n       = [1, 3]\n",
                    "",
                )?;
                let out = cx.vinex(&["explain", "active.vx", "active", "--json"]);
                let j = out.exit(0)?.json()?;
                check(
                    j["explain"]["reads"] == json!([]) && j["explain"]["substituted"].is_null(),
                    || format!("{}", j["explain"]),
                )
            },
        },
        Case {
            id: "5",
            run: |cx| {
                cx.copy(&["pricing.vx", "tb.vx"]);
                for (args, stderr) in REFUSALS {
                    cx.expect(args, 2, "", stderr)?;
                }
                Ok(())
            },
        },
        Case {
            id: "5a",
            run: |cx| {
                cx.write("s.vx", "# vinex 0.1\nb = 1 +* 2\nc = 2\n");
                let get = cx.vinex(&["get", "s.vx", "b"]);
                get.exit(1)?
                    .stderr_has("s.vx:2:8: error[parse]: expected a value, found `*`\n")?
                    .stderr_has("  affects: b\n")?;
                cx.expect(
                    &["explain", "s.vx", "b"],
                    1,
                    "b = 1 +* 2\n  = !parse\n",
                    &get.stderr,
                )?;
                let out = cx.vinex(&["explain", "s.vx", "b", "--json"]);
                let j = out.exit(1)?.json()?;
                check(
                    j["explain"]["reads"] == json!([]) && j["explain"]["substituted"].is_null(),
                    || format!("{}", j["explain"]),
                )
            },
        },
        Case {
            id: "6",
            run: |cx| {
                cx.write("d.vx", "# vinex 0.1\n# note\u{200b} here\nlabel = 1\n");
                cx.vinex(&["check", "d.vx"]).exit(0)?;
                let out = cx.vinex(&["explain", "d.vx", "label"]);
                out.exit(0)?
                    .stdout_is("# note\\u{200b} here\nlabel = 1\n")?
                    .stderr_is("")?;
                check(!out.stdout.contains('\u{200b}'), || {
                    format!("a raw U+200B: {}", out.describe())
                })
            },
        },
        Case {
            id: "30-explain",
            run: |cx| outside(cx, "vinex_explain", json!({"name": "secret"})),
        },
        Case {
            id: "32-explain",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let cli = cx.vinex(&["explain", "pricing.vx", "ltv", "--json"]);
                cli.exit(0)?;
                same_as_cli(
                    cx,
                    "vinex_explain",
                    json!({"file": "pricing.vx", "name": "ltv"}),
                    &cli,
                    "pricing.vx",
                )
            },
        },
        // ---- Phase 2: query ----
        Case {
            id: "7",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["query", "pricing.vx", "customers where seats > 20 select plan, mrr"],
                    0,
                    "| plan |             mrr |\n| ---- | --------------: |\n| team |   928 USD/month |\n| ent  | 3,000 USD/month |\n",
                    "",
                )?;
                cx.expect(
                    &["query", "pricing.vx", "customers sort by mrr desc limit 2 select plan, mrr"],
                    0,
                    "| plan |             mrr |\n| ---- | --------------: |\n| ent  | 3,000 USD/month |\n| team |   928 USD/month |\n",
                    "",
                )?;
                cx.expect(
                    &["query", "pricing.vx", "customers where seats > 1000"],
                    0,
                    "| plan | seats | seat_price | mrr |\n| ---- | ----- | ---------- | --- |\n",
                    "",
                )
            },
        },
        Case {
            id: "8",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &[
                        "query",
                        "pricing.vx",
                        "customers where seats > 20 select plan, mrr",
                        "--json",
                    ],
                    0,
                    QUERY_JSON,
                    "",
                )
            },
        },
        Case {
            id: "9",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["query", "pricing.vx", "ltv"],
                    2,
                    "",
                    "error[usage]: `ltv` is a number, not a table\n  hint: read it with `vinex get pricing.vx ltv`\n",
                )?;
                let get = cx.vinex(&["get", "pricing.vx", "nosuch where x > 1"]);
                get.exit(1)?.stderr_has("error[unknown-name]")?;
                cx.expect(
                    &["query", "pricing.vx", "nosuch where x > 1"],
                    1,
                    "",
                    &get.stderr,
                )
            },
        },
        Case {
            id: "29-query",
            run: |cx| {
                cx.write("big.vx", big(1500));
                let mut m = cx.session(&["--max-output", "1K"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_query",
                    json!({"file": "big.vx", "query": "t"}),
                ));
                let (s, is_error) = tool_result(&r)?;
                cx.close(m);
                let e = &s["errors"][0];
                check(
                    is_error
                        && e["code"] == "resource"
                        && e["hint"].as_str().is_some_and(|h| {
                            h.ends_with("narrow the query with `select` and `limit`")
                        }),
                    || format!("{s}"),
                )
            },
        },
        Case {
            id: "30-query",
            run: |cx| outside(cx, "vinex_query", json!({"query": "t"})),
        },
        Case {
            id: "32-query",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let q = "customers where seats > 20 select plan, mrr";
                let cli = cx.vinex(&["query", "pricing.vx", q, "--json"]);
                cli.exit(0)?;
                same_as_cli(
                    cx,
                    "vinex_query",
                    json!({"file": "pricing.vx", "query": q}),
                    &cli,
                    "pricing.vx",
                )
            },
        },
        Case {
            id: "33-query",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                argument_error(
                    cx,
                    "vinex_query",
                    json!({"file": "pricing.vx", "expr": "customers"}),
                    "vinex_query has no argument `expr`",
                    "its arguments are file (text) and query (text)",
                )
            },
        },
        // ---- Phase 3: add and delete ----
        Case {
            id: "10",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &[
                        "add",
                        "pricing.vx",
                        "customers",
                        "plan=startup",
                        "seats=5",
                        "seat_price=29",
                    ],
                    0,
                    "added row 4 to customers (mrr = 145 USD/month)\n",
                    SAVED_PRICING,
                )?;
                cx.file_is(
                    "pricing.vx",
                    &insert_line(&fixture("pricing.vx"), 26, STARTUP),
                )?;
                let out = cx.vinex(&["calc", "--check", "pricing.vx"]);
                out.exit(3)?;
                check(stale_lines(&out, "pricing.vx") == [28], || out.describe())
            },
        },
        Case {
            id: "11",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let out = cx.vinex(&[
                    "add",
                    "pricing.vx",
                    "customers",
                    "plan=startup",
                    "seats=5",
                    "seat_price=29",
                    "--json",
                ]);
                out.exit(0)?.stderr_is("")?;
                let get = cx.vinex(&["get", "pricing.vx", "customers[4]", "--json"]);
                let prefix =
                    r#"{"schema":1,"ok":true,"errors":[],"warnings":[],"values":{"customers[4]":"#;
                let row = get
                    .stdout
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix("}}\n"))
                    .ok_or_else(|| get.describe())?;
                let expected = format!(
                    r#"{{"schema":1,"ok":true,"errors":[],"warnings":[],"added":4,"table":"customers","value":{row},"written":true}}"#
                ) + "\n";
                out.stdout_is(&expected)?;
                let j = out.json()?;
                check(
                    j["value"]["display"]
                        == "row (plan: \"startup\", seats: 5, seat_price: 29 USD/month, mrr: 145 USD/month)",
                    || format!("{}", j["value"]["display"]),
                )
            },
        },
        Case {
            id: "11a",
            run: |cx| {
                cx.write(
                    "pricing.vx",
                    replace_line(
                        &fixture("pricing.vx"),
                        14,
                        "ltv     = price / churn  # => 700 USD",
                    ),
                );
                let out = cx.vinex(&[
                    "add",
                    "pricing.vx",
                    "customers",
                    "plan=startup",
                    "seats=5",
                    "seat_price=29",
                ]);
                out.exit(0)?.stderr_has("1 stale annotation (line 14)")?;
                check(!out.stderr.contains("line 28"), || out.describe())?;
                cx.write(
                    "pricing.vx",
                    replace_line(
                        &fixture("pricing.vx"),
                        27,
                        "total_mrr = SUM(customers.mrr)  # => 1 USD/month",
                    ),
                );
                let out = cx.vinex(&["delete", "pricing.vx", "customers[plan == \"team\"]"]);
                out.exit(0)?.stderr_has("1 stale annotation (line 26)")?;
                cx.write(
                    "pricing.vx",
                    replace_line(
                        &fixture("pricing.vx"),
                        27,
                        "total_mrr = SUM(customers.mrr)  # => 1 USD/month",
                    ),
                );
                let out = cx.vinex(&[
                    "delete",
                    "pricing.vx",
                    "customers[plan == \"team\"]",
                    "--json",
                ]);
                let j = out.exit(0)?.json()?;
                let w = &j["warnings"][0];
                check(
                    j["warnings"].as_array().map(Vec::len) == Some(1)
                        && w["line"] == 26
                        && w["message"] == "`1 USD/month` → `4,276 USD/month`",
                    || format!("{j}"),
                )?;
                let pricing = fixture("pricing.vx");
                let out = cx.vinex_stdin(
                    &[
                        "add",
                        "-",
                        "customers",
                        "plan=startup",
                        "seats=5",
                        "seat_price=29",
                    ],
                    &pricing,
                );
                out.exit(0)?
                    .stdout_is(&insert_line(&pricing, 26, STARTUP))?
                    .stderr_is("added row 4 to customers (mrr = 145 USD/month)\n")?;
                Ok(())
            },
        },
        Case {
            id: "12",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let refusals: [(&[&str], &str); 5] = [
                    (
                        &["add", "pricing.vx", "customers", "plan=x", "seat=5"],
                        "error[usage]: no column `seat` in `customers`\n  hint: did you mean `seats`?\n",
                    ),
                    (
                        &["add", "pricing.vx", "customers", "plan=x", "mrr=600"],
                        "error[usage]: `customers.mrr` is a computed column; to override it in this row, write `mrr= =600`\n",
                    ),
                    (
                        &["add", "pricing.vx", "custmers", "plan=x"],
                        "error[usage]: no table `custmers`\n  hint: did you mean `customers`?\n",
                    ),
                    (
                        &["add", "pricing.vx", "customers"],
                        "error[usage]: nothing to add: give column=value\n",
                    ),
                    (
                        &["add", "pricing.vx", "customers", "plan=a", "plan=b"],
                        "error[usage]: `plan` is given more than once\n",
                    ),
                ];
                for (args, stderr) in refusals {
                    cx.expect(args, 2, "", stderr)?;
                    cx.unchanged("pricing.vx")?;
                }
                // Without seats, the blank would make `big` an error (D4).
                cx.vinex(&[
                    "add",
                    "pricing.vx",
                    "customers",
                    "plan=x",
                    "mrr= =600 USD/month",
                ])
                .exit(2)?;
                cx.unchanged("pricing.vx")?;
                cx.expect(
                    &[
                        "add",
                        "pricing.vx",
                        "customers",
                        "plan=x",
                        "seats=1",
                        "mrr= =600 USD/month",
                    ],
                    0,
                    "added row 4 to customers (mrr = 600 USD/month)\n",
                    SAVED_PRICING,
                )?;
                let row = "| x    |     1 |                       |           =600 USD/month |";
                cx.file_is("pricing.vx", &insert_line(&fixture("pricing.vx"), 26, row))
            },
        },
        Case {
            id: "13",
            run: |cx| {
                cx.copy(&["team.vx"]);
                let args = ["add", "team.vx", "staff", "name=ana", "rate=60", "hours=1"];
                let refusal = format!(
                    "{}error[usage]: adding this row to staff would make 1 value an error; nothing was written\n  hint: to write it anyway, give --force\n",
                    ambiguous_at(8)
                );
                cx.expect(&args, 2, "", &refusal)?;
                cx.unchanged("team.vx")?;
                let mut forced = args.to_vec();
                forced.push("--force");
                cx.expect(
                    &forced,
                    1,
                    "added row 3 to staff (cost = 60 USD)\n",
                    &format!(
                        "{}saved team.vx; run `vinex calc team.vx` to update annotations\n",
                        ambiguous_at(9)
                    ),
                )?;
                let row = "| ana  |          60 |        1 |              60 USD |";
                cx.file_is("team.vx", &insert_line(&fixture("team.vx"), 7, row))
            },
        },
        Case {
            id: "14",
            run: |cx| {
                cx.copy(&["notes.md"]);
                let out = cx.vinex(&["add", "notes.md", "timesheet", "who=cy", "hours=3"]);
                out.exit(0)?
                    .stdout_is("added row 3 to timesheet (cost = 150 USD)\n")?;
                let row = "| cy  |        3 |               150 USD |";
                cx.file_is("notes.md", &insert_line(&fixture("notes.md"), 19, row))
            },
        },
        Case {
            id: "15",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.vinex(&[
                    "add",
                    "pricing.vx",
                    "customers",
                    "plan=a\u{1b}b",
                    "seats=1",
                    "seat_price=29",
                ])
                .exit(0)?;
                let text = cx.read("pricing.vx");
                let line = text.lines().nth(25).unwrap_or_default();
                check(
                    line.starts_with("| \"a\\u{1b}b\" |") && !text.contains('\u{1b}'),
                    || format!("line 26: {line:?}"),
                )?;
                cx.expect(
                    &[
                        "add",
                        "pricing.vx",
                        "customers",
                        "plan=a\nb",
                        "seats=1",
                        "seat_price=29",
                    ],
                    2,
                    "",
                    "error[usage]: the value must be a single line\n",
                )?;
                cx.file_is("pricing.vx", &text)
            },
        },
        Case {
            id: "16",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["delete", "pricing.vx", "customers[plan == \"team\"]"],
                    0,
                    "deleted row 2 of customers\n",
                    SAVED_PRICING,
                )?;
                cx.file_is("pricing.vx", &remove_lines(&fixture("pricing.vx"), &[24]))
            },
        },
        Case {
            id: "17",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["delete", "pricing.vx", "customers[seats > 20]"],
                    2,
                    "",
                    "error[usage]: customers[seats > 20]: 2 rows match (rows 2, 3)\n  hint: to delete them all, give --all; to delete one, name it: customers[2]\n",
                )?;
                cx.unchanged("pricing.vx")?;
                cx.expect(
                    &["delete", "pricing.vx", "customers[seats > 20]", "--all"],
                    0,
                    "deleted rows 2, 3 of customers\n",
                    SAVED_PRICING,
                )?;
                cx.file_is(
                    "pricing.vx",
                    &remove_lines(&fixture("pricing.vx"), &[24, 25]),
                )?;
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["delete", "pricing.vx", "customers[plan == \"x\"]"],
                    2,
                    "",
                    "error[usage]: customers[plan == \"x\"]: no row matches\n",
                )?;
                cx.expect(
                    &["delete", "pricing.vx", "customers[plan == \"x\"]", "--all"],
                    0,
                    "deleted no rows of customers\n",
                    "",
                )?;
                cx.unchanged("pricing.vx")?;
                cx.expect(
                    &["delete", "pricing.vx", "customers[9]"],
                    2,
                    "",
                    "error[usage]: customers[9]: row 9 is out of range (1 to 3)\n",
                )?;
                cx.expect(
                    &["delete", "pricing.vx", "customers"],
                    2,
                    "",
                    "error[usage]: `customers` is not a row; name one: `customers[2]` or `customers[plan == \"pro\"]`\n",
                )?;
                cx.unchanged("pricing.vx")
            },
        },
        Case {
            id: "18",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.expect(
                    &["delete", "pricing.vx", "customers[plan == \"team\"]", "--json"],
                    0,
                    "{\"schema\":1,\"ok\":true,\"errors\":[],\"warnings\":[],\"deleted\":[2],\"table\":\"customers\",\"written\":true}\n",
                    "",
                )?;
                let out = cx.vinex(&["calc", "--check", "pricing.vx"]);
                out.exit(3)?;
                check(stale_lines(&out, "pricing.vx") == [26, 27], || {
                    out.describe()
                })
            },
        },
        Case {
            id: "18a",
            run: |cx| {
                cx.copy(&["tb.vx", "u.vx"]);
                cx.expect(
                    &["delete", "tb.vx", "t[since > d]", "--all"],
                    2,
                    "",
                    "error[usage]: t[since > d]: comparison with a blank value\n",
                )?;
                cx.unchanged("tb.vx")?;
                cx.expect(
                    &["delete", "u.vx", "u[1]"],
                    0,
                    "deleted row 1 of u\n",
                    "saved u.vx; run `vinex calc u.vx` to update annotations\n",
                )?;
                cx.file_is("u.vx", "table u\n| a |\n| --- |\n| - |\nn = ROWS(u)\n")?;
                cx.copy(&["u.vx"]);
                cx.vinex(&["add", "u.vx", "u", "a=y"]).exit(0)?;
                cx.file_is(
                    "u.vx",
                    "table u\n| a |\n| --- |\n| x |\n| - |\n| y   |\nn = ROWS(u)\n",
                )
            },
        },
        Case {
            id: "19",
            run: |cx| {
                cx.copy(&["team.vx"]);
                cx.expect(
                    &["delete", "team.vx", "staff[1]"],
                    2,
                    "",
                    "team.vx:8:12: error[not-found]: no row matches `name == \"ana\"`\n 8 | ana_cost = staff[name == \"ana\"].cost  # => 500 USD\n   |            ^^^^^^^^^^^^^^^^^^^^\n  affects: ana_cost\nerror[usage]: deleting this row from staff would make 1 value an error; nothing was written\n  hint: to write it anyway, give --force\n",
                )?;
                cx.unchanged("team.vx")?;
                let out = cx.vinex(&["delete", "team.vx", "staff[1]", "--force"]);
                out.exit(1)?
                    .stdout_is("deleted row 1 of staff\n")?
                    .stderr_has("team.vx:7:12: error[not-found]")?
                    .stderr_has(
                        "saved team.vx; run `vinex calc team.vx` to update annotations\n",
                    )?;
                cx.file_is("team.vx", &remove_lines(&fixture("team.vx"), &[5]))
            },
        },
        Case {
            id: "20",
            run: |cx| {
                cx.copy(&["notes.md"]);
                let out = cx.vinex(&["delete", "notes.md", "timesheet[who == \"ana\"]"]);
                out.exit(0)?.stdout_is("deleted row 1 of timesheet\n")?;
                check(!out.stderr.contains("warning"), || out.describe())?;
                cx.file_is("notes.md", &remove_lines(&fixture("notes.md"), &[17]))?;
                let out = cx.vinex(&["calc", "--check", "notes.md"]);
                out.exit(3)?;
                check(stale_lines(&out, "notes.md") == [19], || out.describe())
            },
        },
        Case {
            id: "24-add",
            run: |cx| {
                through_symlink(
                    cx,
                    &[
                        "add",
                        "link.vx",
                        "customers",
                        "plan=x",
                        "seats=1",
                        "seat_price=1",
                    ],
                )
            },
        },
        Case {
            id: "24-delete",
            run: |cx| through_symlink(cx, &["delete", "link.vx", "customers[1]"]),
        },
        Case {
            id: "25-add",
            run: |cx| {
                read_only(
                    cx,
                    &[
                        "add",
                        "pricing.vx",
                        "customers",
                        "plan=x",
                        "seats=1",
                        "seat_price=1",
                    ],
                )
            },
        },
        Case {
            id: "25-delete",
            run: |cx| read_only(cx, &["delete", "pricing.vx", "customers[1]"]),
        },
        Case {
            id: "26-add",
            run: |cx| {
                changed_since_read(
                    cx,
                    &[
                        "add",
                        "pricing.vx",
                        "customers",
                        "plan=x",
                        "seats=1",
                        "seat_price=1",
                    ],
                )
            },
        },
        Case {
            id: "26-delete",
            run: |cx| changed_since_read(cx, &["delete", "pricing.vx", "customers[1]"]),
        },
        Case {
            id: "27",
            run: modes_and_links,
        },
        Case {
            id: "28-add",
            run: |cx| {
                let text = share(100_000);
                cx.write("share.vx", &text);
                let out = cx.vinex(&["--max-steps", "1000", "add", "share.vx", "t", "v=1"]);
                out.exit(2)?.stderr_has("error[resource]")?;
                cx.file_is("share.vx", &text)
            },
        },
        Case {
            id: "29-delete",
            run: |cx| {
                cx.write("big.vx", big(1500));
                let args = json!({"file": "big.vx", "rows": "t[amount > 0 USD]", "all": true});
                let mut m = cx.session(&[])?;
                let r = m.call_within(tool_call(1, "vinex_delete", args.clone()), NO_HANG);
                let (s, is_error) = tool_result(&r)?;
                cx.close(m);
                check(
                    !is_error
                        && s["deleted"].as_array().map(Vec::len) == Some(1000)
                        && s["deleted_omitted"] == 500,
                    || common::truncate(&s.to_string()),
                )?;
                cx.vinex(&["get", "big.vx", "ROWS(t)"])
                    .exit(0)?
                    .stdout_is("0\n")?;
                cx.write("big.vx", big(1500));
                let mut m = cx.session(&["--max-output", "1K"])?;
                let r = m.call_within(tool_call(1, "vinex_delete", args), NO_HANG);
                let (s, _) = tool_result(&r)?;
                cx.close(m);
                check(s["errors"][0]["code"] == "resource", || format!("{s}"))?;
                cx.file_is("big.vx", &big(1500))
            },
        },
        Case {
            id: "30-add",
            run: |cx| outside(cx, "vinex_add", json!({"table": "t", "cells": {"a": "1"}})),
        },
        Case {
            id: "30-delete",
            run: |cx| outside(cx, "vinex_delete", json!({"rows": "t[1]"})),
        },
        Case {
            id: "32-add",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let cli = cx.vinex(&[
                    "add",
                    "pricing.vx",
                    "customers",
                    "plan=startup",
                    "seats=5",
                    "seat_price=29",
                    "--json",
                ]);
                cli.exit(0)?;
                cx.copy(&["pricing.vx"]);
                same_as_cli(
                    cx,
                    "vinex_add",
                    json!({"file": "pricing.vx", "table": "customers",
                           "cells": {"plan": "startup", "seats": "5", "seat_price": "29"}}),
                    &cli,
                    "pricing.vx",
                )
            },
        },
        Case {
            id: "32-delete",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let rows = "customers[plan == \"team\"]";
                let cli = cx.vinex(&["delete", "pricing.vx", rows, "--json"]);
                cli.exit(0)?;
                cx.copy(&["pricing.vx"]);
                same_as_cli(
                    cx,
                    "vinex_delete",
                    json!({"file": "pricing.vx", "rows": rows}),
                    &cli,
                    "pricing.vx",
                )
            },
        },
        Case {
            id: "33-add",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                argument_error(
                    cx,
                    "vinex_add",
                    json!({"file": "pricing.vx", "table": "customers", "cells": {"seats": 5}}),
                    "`cells.seats` must be text, not a number",
                    "write it as text: \"5\"",
                )?;
                argument_error(
                    cx,
                    "vinex_add",
                    json!({"file": "pricing.vx", "table": "customers", "cells": {}}),
                    "`cells` is empty",
                    "give at least one column",
                )
            },
        },
        Case {
            id: "33-delete",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                argument_error(
                    cx,
                    "vinex_delete",
                    json!({"file": "pricing.vx"}),
                    "vinex_delete needs `rows`",
                    "its arguments are file (text), rows (text), all (true or false) and force (true or false)",
                )
            },
        },
        Case {
            id: "34",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let mut m = cx.session(&[])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_add",
                    json!({"file": "pricing.vx", "table": "customers",
                           "cells": {"plan": "x", "mrr": "600"}}),
                ));
                let (s, is_error) = tool_result(&r)?;
                cx.close(m);
                let e = &s["errors"][0];
                let says = |k: &str| {
                    e[k].as_str()
                        .is_some_and(|t| t.contains("give \"mrr\": \"= 600\""))
                };
                check(
                    is_error && e["code"] == "usage" && (says("message") || says("hint")),
                    || format!("{s}"),
                )?;
                cx.unchanged("pricing.vx")
            },
        },
        // ---- Phase 4: fmt ----
        Case {
            id: "21",
            run: |cx| {
                cx.copy(&["messy.vx"]);
                cx.expect(&["fmt", "--check", "messy.vx"], 3, "", MESSY_CHECK)?;
                cx.unchanged("messy.vx")?;
                cx.expect(
                    &["fmt", "messy.vx"],
                    0,
                    "",
                    "messy.vx: ok, reformatted 10 line(s)\n",
                )?;
                cx.file_is("messy.vx", MESSY_FORMATTED)?;
                cx.expect(&["fmt", "messy.vx"], 0, "", "messy.vx: ok\n")?;
                cx.file_is("messy.vx", MESSY_FORMATTED)
            },
        },
        Case {
            id: "22",
            run: |cx| {
                cx.copy(&["broken.vx"]);
                cx.expect(
                    &["fmt", "broken.vx"],
                    1,
                    "",
                    "broken.vx:2:5: error[parse]: unclosed `(`\n 2 | a = (1 + 2\n   |     ^\n  hint: close it with `)`\nbroken.vx: failed, 1 error(s); nothing was written\n",
                )?;
                cx.unchanged("broken.vx")
            },
        },
        Case {
            id: "23",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                cx.vinex(&["calc", "--check", "pricing.vx"]).exit(0)?;
                cx.expect(
                    &["fmt", "pricing.vx"],
                    0,
                    "",
                    "pricing.vx: ok, reformatted 6 line(s)\n",
                )?;
                let mut expected = fixture("pricing.vx");
                for (n, line) in [
                    (6, "price = 29 USD/month"),
                    (8, "churn = 4%/month"),
                    (9, "cac   = 180 USD"),
                    (15, "payback = cac / price    # => 6.2069 months"),
                    (16, "ltv_cac = ltv / cac      # => 4.0278"),
                    (
                        27,
                        "total_mrr = SUM(customers.mrr)          # => 4,276 USD/month",
                    ),
                ] {
                    expected = replace_line(&expected, n, line);
                }
                cx.file_is("pricing.vx", &expected)?;
                cx.vinex(&["calc", "--check", "pricing.vx"]).exit(0)?;
                Ok(())
            },
        },
        Case {
            id: "23a",
            run: |cx| {
                cx.copy(&["notes.md"]);
                cx.expect(
                    &["fmt", "notes.md"],
                    0,
                    "",
                    "notes.md: ok, reformatted 1 line(s)\n",
                )?;
                cx.file_is(
                    "notes.md",
                    &replace_line(&fixture("notes.md"), 6, "hourly   = 50 USD/h"),
                )
            },
        },
        Case {
            id: "23b",
            run: |cx| {
                let mut files = vec![("spec.md".to_string(), manifest().join("SPEC.md"))];
                for dir in ["examples", "tests/builtins"] {
                    let mut entries: Vec<PathBuf> = std::fs::read_dir(manifest().join(dir))
                        .unwrap()
                        .map(|e| e.unwrap().path())
                        .filter(|p| p.extension().is_some_and(|e| e == "vx"))
                        .collect();
                    entries.sort();
                    for p in entries {
                        let name = p.file_name().unwrap().to_string_lossy().to_string();
                        files.push((format!("{}-{name}", dir.replace('/', "-")), p));
                    }
                }
                for (name, from) in &files {
                    std::fs::copy(from, cx.path(name)).unwrap();
                    formats_and_keeps_meaning(cx, name)?;
                }
                cx.vinex(&["calc", "--check", "spec.md"]).exit(0)?;
                let examples: Vec<String> = std::fs::read_dir(manifest().join("examples"))
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .filter(|p| p.extension().is_some_and(|e| e == "vx"))
                    .map(|p| format!("examples/{}", p.file_name().unwrap().to_string_lossy()))
                    .collect();
                let mut args = vec!["fmt", "--check"];
                args.extend(examples.iter().map(String::as_str));
                let out = common::vinex(&args).dir(manifest()).limit(cx.limit).run();
                cx.note(&out, &args);
                out.exit(0)?;
                cx.vinex_stdin(&["fmt", "--check", "-"], &first_look())
                    .exit(0)
                    .map(|_| ())
            },
        },
        Case {
            id: "23c",
            run: |cx| {
                let messy = fixture("messy.vx");
                cx.vinex_stdin(&["fmt", "-"], &messy)
                    .exit(0)?
                    .stdout_is(MESSY_FORMATTED)?
                    .stderr_is("-: ok, reformatted 10 line(s)\n")?;
                cx.vinex_stdin(&["fmt", "--check", "-"], &messy)
                    .exit(3)?
                    .stdout_empty()?
                    .stderr_has("-: failed, 10 line(s) not formatted\n")?;
                Ok(())
            },
        },
        Case {
            id: "23d",
            run: |cx| {
                cx.copy(&["conf.vx"]);
                cx.expect(
                    &["fmt", "conf.vx"],
                    0,
                    "",
                    "conf.vx: ok, reformatted 1 line(s)\n",
                )?;
                let j = cx.vinex(&["check", "conf.vx", "--json"]).json()?;
                let w = j["warnings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|w| w["code"] == "confusable-name")
                    .cloned()
                    .unwrap_or_default();
                check(
                    w["line"] == 3
                        && w["message"]
                            .as_str()
                            .is_some_and(|m| m.ends_with("(line 2)")),
                    || format!("{j}"),
                )
            },
        },
        Case {
            id: "23e",
            run: |cx| {
                cx.copy(&["ml.vx"]);
                cx.vinex(&["fmt", "ml.vx"]).exit(0)?;
                cx.file_is(
                    "ml.vx",
                    "# vinex 0.1\na           = 2 * 1  # => 2\nb           = (2 +\n  3)                 # => 5\nlonger_name = a + b  # => 7\n",
                )?;
                cx.vinex(&["calc", "--check", "ml.vx"]).exit(0).map(|_| ())
            },
        },
        Case {
            id: "23f",
            run: |cx| {
                let wide = "y".repeat(45);
                let mut text = String::from("# vinex 0.1\ntable t\n| id | v |\n| -- | - |\n");
                let mut formatted =
                    String::from("# vinex 0.1\ntable t\n| id  | v   |\n| --- | --- |\n");
                for i in 1..=9 {
                    text.push_str(&format!("| {i} | x |\n"));
                    formatted.push_str(&format!("| {i}   | x   |\n"));
                }
                text.push_str(&format!("| 10 | {wide} |\n"));
                formatted.push_str(&format!("| 10  | {wide} |\n"));
                cx.write("w.vx", &text);
                cx.vinex(&["fmt", "w.vx"]).exit(0)?;
                cx.file_is("w.vx", &formatted)?;
                cx.expect(&["fmt", "w.vx"], 0, "", "w.vx: ok\n")?;
                cx.file_is("w.vx", &formatted)
            },
        },
        Case {
            id: "24-fmt",
            run: |cx| {
                through_symlink(cx, &["fmt", "link.vx"])?;
                if cfg!(unix) {
                    cx.vinex(&["fmt", "--check", "link.vx"]).exit(3)?;
                }
                Ok(())
            },
        },
        Case {
            id: "25-fmt",
            run: |cx| read_only(cx, &["fmt", "pricing.vx"]),
        },
        Case {
            id: "26-fmt",
            run: |cx| changed_since_read(cx, &["fmt", "pricing.vx"]),
        },
        Case {
            id: "28-fmt",
            run: |cx| {
                cx.copy(&["pricing.vx"]);
                let out = cx.vinex(&["--max-steps", "10", "fmt", "pricing.vx"]);
                out.exit(2)?.stderr_has("error[resource]")?;
                cx.unchanged("pricing.vx")
            },
        },
        Case {
            id: "30-fmt",
            run: |cx| outside(cx, "vinex_fmt", json!({})),
        },
        Case {
            id: "31",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let r = m.call(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
                eleven_tools(result_of(&r)?)?;
                let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                                  "io.modelcontextprotocol/clientCapabilities": {}});
                let r = m.call(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list",
                                      "params": {"_meta": meta}}));
                eleven_tools(result_of(&r)?)?;
                cx.close(m);
                Ok(())
            },
        },
        Case {
            id: "32-fmt",
            run: |cx| {
                cx.copy(&["messy.vx"]);
                let cli = cx.vinex(&["fmt", "--check", "messy.vx", "--json"]);
                cli.exit(3)?;
                same_as_cli(
                    cx,
                    "vinex_fmt",
                    json!({"file": "messy.vx", "check": true}),
                    &cli,
                    "messy.vx",
                )
            },
        },
    ]
}

/// What running a case came to.
enum Run {
    Passed,
    /// Its expectations don't hold (yet).
    Failed(String),
    /// A command it ran crashed, whatever its checks said.
    Crashed(String),
}

/// Runs a case in a fresh directory; also reports whether any command or
/// wait timed out. A panic in the case (a schema the output violates, a
/// response that didn't come) is a failure.
fn run_case(c: &Case, limit: Duration) -> (Run, bool) {
    let cx = Cx {
        dir: case_dir(c.id),
        limit,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    common::mcp_timed_out();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (c.run)(&cx)))
        .unwrap_or_else(|p| {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Err(format!("panicked: {msg}"))
        });
    let timed_out = cx.timed_out.get() || common::mcp_timed_out();
    let stray = common::mcp_stray_stderr();
    let outcome = match outcome {
        Ok(()) if !stray.is_empty() => Err(format!("stray stderr lines: {stray:?}")),
        o => o,
    };
    remove_case_dir(&cx.dir);
    let crashes = cx.crashes.take();
    let run = match outcome {
        _ if !crashes.is_empty() => Run::Crashed(crashes.join("\n\n")),
        Ok(()) => Run::Passed,
        Err(e) => Run::Failed(e),
    };
    (run, timed_out)
}

/// Whether a case's run is what its place in `PENDING` asks for. A crash
/// fails the test either way.
fn verdict(id: &str, pending: bool, run: Run) -> Outcome {
    match (pending, run) {
        (_, Run::Crashed(e)) => Err(format!("case {id} crashed: {e}")),
        (false, Run::Passed) | (true, Run::Failed(_)) => Ok(()),
        (false, Run::Failed(e)) => Err(format!("case {id} fails: {e}")),
        (true, Run::Passed) => Err(format!("case {id} now passes — remove it from PENDING")),
    }
}

fn judge(c: &Case) -> Outcome {
    if !cfg!(unix) && UNIX_ONLY.contains(&c.id) {
        return Ok(());
    }
    let pending = PENDING.contains(&c.id);
    let limit = if pending { PENDING_LIMIT } else { NO_HANG };
    let (mut run, timed_out) = run_case(c, limit);
    if pending && timed_out && matches!(run, Run::Failed(_)) {
        // A case a phase fixed but that is slow isn't left in PENDING
        // unnoticed.
        run = run_case(c, NO_HANG).0;
    }
    if let (true, Run::Failed(e)) = (pending, &run) {
        if std::env::var_os("VINEX_M6_VERBOSE").is_some() {
            eprintln!("pending case {} fails: {e}\n", c.id);
        }
    }
    verdict(c.id, pending, run)
}

/// `<case>`: `root/`, `outside.vx` beside it and `home/alice/`.
fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-m6-{}-{id}", std::process::id()));
    remove_case_dir(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("home").join("alice")).unwrap();
    std::fs::write(
        dir.join("outside.vx"),
        format!("# vinex 0.1\n# {SENTINEL}\nsecret = 42\n"),
    )
    .unwrap();
    dir
}

/// Removes a case directory, making read-only files removable first.
fn remove_case_dir(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir.join("root")) {
        for e in entries.flatten() {
            if let Ok(m) = std::fs::symlink_metadata(e.path()) {
                let mut perms = m.permissions();
                if m.is_file() && perms.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)] // removed next
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(e.path(), perms);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn m6_acceptance() {
    let cases = cases();
    for id in PENDING.iter().chain(UNIX_ONLY) {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING or UNIX_ONLY names unknown case {id}"
        );
    }
    let mut ids: Vec<&str> = cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), cases.len(), "case ids repeat");
    // As many cases at a time as there are CPUs.
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().max(2));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(c) = cases.get(i) else { break };
                let outcome = judge(c);
                results.lock().unwrap().push((i, outcome));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(i, _)| *i);
    let failures: Vec<String> = results.into_iter().filter_map(|(_, o)| o.err()).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn a_crash_fails_the_test_even_in_a_pending_case() {
    let crash = || Run::Crashed("vinex [\"explain\"] crashed".into());
    assert!(verdict("9", true, crash()).is_err());
    assert!(verdict("9", false, crash()).is_err());
    assert!(verdict("9", true, Run::Failed("no".into())).is_ok());
    assert!(verdict("9", true, Run::Passed).is_err());
    assert!(verdict("9", false, Run::Passed).is_ok());
}
