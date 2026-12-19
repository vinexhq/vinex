//! M5 acceptance test ("agents (MCP)"): every case of
//! `plans/m5-agents-mcp.md` §11, driven through the real binary.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that
//! every delivered case passes and that every pending case **still fails**,
//! so a phase that makes a case pass must move it out of `PENDING` (the
//! pattern of `tests/contract.rs`). A crash fails the test either way. No
//! case asserts a time beyond "within N seconds"; timings go to the phase
//! reports.

mod common;

use common::{Mcp, Out};
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Case ids not yet delivered. M5 is done when this is empty.
const PENDING: &[&str] = &[];

/// "No hang": a delivered case's commands each finish within this.
const NO_HANG: Duration = Duration::from_secs(120);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(10);

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The marker in `outside.vx`, beside the root: no output may show it.
const SENTINEL: &str = "SENTINEL_6b1f";

/// The 2026-07-28 revision's request `_meta`.
const MODERN: &str = "2026-07-28";

/// The agent instructions every `initialize` and `server/discover` gives
/// (SPEC §15.7).
const INSTRUCTIONS: &str = vinex::tools::INSTRUCTIONS;

type Outcome = Result<(), String>;

struct Case {
    id: &'static str,
    run: fn(&Cx) -> Outcome,
}

/// A case's scratch directory `<case>`: `root/` holding `pricing.vx` (a
/// copy of `examples/pricing.vx`), `outside.vx` beside it, and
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

    fn stderr_is(&self, text: &str) -> Result<&Self, String> {
        check(self.stderr == text, || {
            format!("expected stderr {text:?}: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stdout_empty(&self) -> Result<&Self, String> {
        check(self.stdout.is_empty(), || {
            format!("expected an empty stdout: {}", self.describe())
        })?;
        Ok(self)
    }

    /// stdout's lines, each JSON.
    fn lines(&self) -> Result<Vec<Json>, String> {
        self.stdout
            .lines()
            .map(|l| serde_json::from_str(l).map_err(|e| format!("not JSON ({e}): {l}")))
            .collect()
    }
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

/// `<home>/path/to/project`, as a hint shows it.
fn project_under(home: &Path) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    format!(
        "vinex mcp --root {}{sep}path{sep}to{sep}project",
        shown(home)
    )
}

/// The server's line on stderr once it serves `root`.
fn serving(root: &Path) -> String {
    format!("vinex mcp: serving {} (vinex {VERSION})\n", shown(root))
}

/// A refusal of a root, as text on stderr.
fn refusal(path: &Path, what: &str, hint: &str) -> String {
    format!(
        "error[path]: refusing to serve `{}`: the root must be a project's directory, not {what}\n  hint: {hint}\n",
        shown(path)
    )
}

const USAGE: &str = "error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write\n  hint: vinex mcp --root /path/to/project\n";

fn request(id: impl Into<Json>, method: &str, params: Option<Json>) -> Json {
    let mut r = json!({"jsonrpc": "2.0", "id": id.into(), "method": method});
    if let Some(p) = params {
        r["params"] = p;
    }
    r
}

/// The 2026-07-28 request `_meta`.
fn meta() -> Json {
    json!({"io.modelcontextprotocol/protocolVersion": MODERN,
           "io.modelcontextprotocol/clientCapabilities": {}})
}

fn initialize_request(id: impl Into<Json>, version: &str) -> Json {
    request(
        id,
        "initialize",
        Some(json!({"protocolVersion": version, "capabilities": {},
                    "clientInfo": {"name": "e2e", "version": "1"}})),
    )
}

/// `tools/call` without `_meta` (served by the negotiated 2025 revision).
fn tool_call(id: impl Into<Json>, name: &str, arguments: Json) -> Json {
    request(
        id,
        "tools/call",
        Some(json!({"name": name, "arguments": arguments})),
    )
}

/// `tools/call` with 2026-07-28 `_meta`.
fn tool_call_modern(id: impl Into<Json>, name: &str, arguments: Json) -> Json {
    request(
        id,
        "tools/call",
        Some(json!({"name": name, "arguments": arguments, "_meta": meta()})),
    )
}

/// `initialize` at `version`, then `notifications/initialized`.
fn initialize(m: &mut Mcp, version: &str) -> Result<Json, String> {
    let r = m.call(initialize_request(0, version));
    let result = result_of(&r)?.clone();
    m.notify(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    Ok(result)
}

fn result_of(r: &Json) -> Result<&Json, String> {
    r.get("result")
        .ok_or_else(|| format!("expected a result: {r}"))
}

/// The error of `r`, which must have `code`.
fn error_of(r: &Json, code: i64) -> Result<&Json, String> {
    let e = r
        .get("error")
        .ok_or_else(|| format!("expected an error: {r}"))?;
    check(e["code"] == code, || format!("expected error {code}: {r}"))?;
    Ok(e)
}

/// An error response with `code` and no `id` member.
fn error_without_id(r: &Json, code: i64) -> Outcome {
    error_of(r, code)?;
    check(r.get("id").is_none(), || {
        format!("expected no `id` member: {r}")
    })
}

/// A tool result: its `structuredContent`, and `isError`; `content[0].text`
/// must parse to the same JSON.
fn tool_result(r: &Json) -> Result<(Json, bool), String> {
    let result = result_of(r)?;
    let structured = result
        .get("structuredContent")
        .cloned()
        .ok_or_else(|| format!("no structuredContent: {r}"))?;
    let text = result["content"][0]["text"]
        .as_str()
        .ok_or_else(|| format!("no content[0].text: {r}"))?;
    let parsed: Json = serde_json::from_str(text).map_err(|e| format!("content text: {e}"))?;
    check(parsed == structured, || {
        format!("content differs from structuredContent: {r}")
    })?;
    check(result["content"][0]["type"] == "text", || {
        format!("content type: {r}")
    })?;
    let is_error = result["isError"]
        .as_bool()
        .ok_or_else(|| format!("no isError: {r}"))?;
    check(is_error == (structured["ok"] == false), || {
        format!("isError isn't `ok` is false: {r}")
    })?;
    Ok((structured, is_error))
}

/// A tool result that is an error with this code; its diagnostic.
fn tool_error(r: &Json, code: &str) -> Result<Json, String> {
    let (s, is_error) = tool_result(r)?;
    check(is_error, || format!("expected isError: {r}"))?;
    s["errors"]
        .as_array()
        .and_then(|es| es.iter().find(|e| e["code"] == code))
        .cloned()
        .ok_or_else(|| format!("no `{code}` error: {r}"))
}

/// The `inputSchema` of `vinex_eval` (SPEC §15.3).
fn eval_input_schema() -> Json {
    json!({
        "type": "object",
        "properties": {
            "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
            "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
        },
        "required": ["expr"],
        "additionalProperties": false
    })
}

/// The tool named `name` in a `tools/list` result.
fn listed<'a>(list: &'a Json, name: &str) -> Result<&'a Json, String> {
    list["tools"]
        .as_array()
        .and_then(|ts| ts.iter().find(|t| t["name"] == name))
        .ok_or_else(|| format!("`{name}` not listed: {list}"))
}

/// The tools' names, in order.
fn tool_names(list: &Json) -> Vec<String> {
    list["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect()
}

/// The tools `tools/list` lists, in order: the tool table's.
fn tool_order() -> Vec<&'static str> {
    vinex::tools::TOOLS.iter().map(|t| t.name).collect()
}

/// `tools/list` lists exactly the tool table's tools, in order, with
/// §15.3's annotations.
fn all_tools(list: &Json) -> Outcome {
    let names = tool_names(list);
    check(names == tool_order(), || format!("tools: {list}"))?;
    // M6's writing tools follow its reading ones (SPEC §15.3).
    let at = |n: &str| names.iter().position(|m| m == n);
    let query = at("vinex_query");
    check(
        query.is_some()
            && at("vinex_add") == query.map(|q| q + 1)
            && at("vinex_delete") == query.map(|q| q + 2)
            && at("vinex_fmt") == query.map(|q| q + 3),
        || format!("tools: {names:?}"),
    )?;
    for t in list["tools"].as_array().into_iter().flatten() {
        let a = &t["annotations"];
        // The writing tools' (destructiveHint, idempotentHint); the rest
        // only read.
        let writes = match t["name"].as_str() {
            Some("vinex_set" | "vinex_calc" | "vinex_fmt") => Some((true, true)),
            Some("vinex_add") => Some((false, false)),
            Some("vinex_delete") => Some((true, false)),
            _ => None,
        };
        let ok = a["openWorldHint"] == false
            && match writes {
                Some((destructive, idempotent)) => {
                    a["readOnlyHint"] == false
                        && a["destructiveHint"] == destructive
                        && a["idempotentHint"] == idempotent
                }
                None => a["readOnlyHint"] == true,
            };
        check(ok, || format!("annotations of {}: {a}", t["name"]))?;
    }
    Ok(())
}

/// A `.vx` file: the version line, then `body`.
fn vx(body: &str) -> String {
    format!("# vinex 0.1\n{body}")
}

/// A table of `rows` rows whose computed column is a running balance.
fn running_balance(rows: usize) -> String {
    let mut s =
        vx("table t\n| value | balance = (prev(balance) ?? 0) + value |\n| ----- | ---- |\n");
    for i in 0..rows {
        s.push_str(&format!("| {} |  |\n", i % 97 + 1));
    }
    s
}

/// `pricing.vx` with a stale annotation (`ltv`'s `# => 725 USD` becomes
/// `# => 1 USD`).
fn stale_pricing() -> String {
    let p = std::fs::read_to_string(manifest().join("examples/pricing.vx")).unwrap();
    p.replace("# => 725 USD", "# => 1 USD")
}

fn manifest() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

impl Cx {
    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    fn home(&self) -> PathBuf {
        self.dir.join("home").join("alice")
    }

    /// A file under the root.
    fn path(&self, name: &str) -> PathBuf {
        self.root().join(name)
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        let p = self.path(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(p, contents).unwrap();
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path(name)).unwrap_or_default()
    }

    /// Runs the binary with `args` in the root, the scratch home set,
    /// killed after `self.limit`.
    fn vinex(&self, args: &[&str]) -> Out {
        self.vinex_in(&self.root(), args)
    }

    fn vinex_in(&self, dir: &Path, args: &[&str]) -> Out {
        let home = self.home();
        let out = common::vinex(args)
            .dir(dir)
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

    /// `vinex mcp --root <root> <args>`.
    fn start(&self, args: &[&str]) -> Mcp {
        self.start_env(args, &[])
    }

    fn start_env(&self, args: &[&str], env: &[(&str, &OsStr)]) -> Mcp {
        let root = self.root();
        let mut all = vec!["--root", root.to_str().unwrap()];
        all.extend(args);
        Mcp::start(&self.dir, &all, env)
    }

    /// Ends a server, noting a crash.
    fn close(&self, m: Mcp) -> Out {
        let out = m.close();
        self.note(&out, &["mcp"]);
        out
    }

    /// A server initialized at 2025-11-25.
    fn session(&self, args: &[&str]) -> Result<Mcp, String> {
        let mut m = self.start(args);
        initialize(&mut m, "2025-11-25")?;
        Ok(m)
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            run: |cx| {
                let out = cx.vinex_in(Path::new("/"), &["mcp"]);
                out.exit(2)?.stdout_empty()?.stderr_is(USAGE)?;
                Ok(())
            },
        },
        Case {
            id: "2",
            run: |cx| {
                let root_of_all = Path::new(if cfg!(windows) { r"C:\" } else { "/" });
                let generic = "vinex mcp --root /path/to/project";
                let fs_root = |p: &Path| refusal(p, "a filesystem root", generic);
                let out = cx.vinex(&["mcp", "--root", root_of_all.to_str().unwrap()]);
                out.exit(2)?
                    .stdout_empty()?
                    .stderr_is(&fs_root(root_of_all))?;
                let home = cx.home();
                let held = |p: &Path| {
                    refusal(
                        p,
                        "the home directory or one that holds it",
                        &project_under(&home),
                    )
                };
                for p in [home.clone(), cx.dir.join("home")] {
                    let out = cx.vinex(&["mcp", "--root", p.to_str().unwrap()]);
                    out.exit(2)?.stdout_empty()?.stderr_is(&held(&p))?;
                }
                #[cfg(unix)]
                {
                    let alias = cx.dir.join("alias");
                    std::os::unix::fs::symlink(cx.dir.join("home"), &alias).unwrap();
                    let out = cx.vinex(&["mcp", "--root", alias.to_str().unwrap()]);
                    out.exit(2)?
                        .stdout_empty()?
                        .stderr_is(&held(&cx.dir.join("home")))?;
                }
                let nosuch = cx.dir.join("nosuch");
                let out = cx.vinex(&["mcp", "--root", nosuch.to_str().unwrap()]);
                out.exit(2)?.stdout_empty()?;
                let start = format!("error[path]: cannot serve `{}`: ", nosuch.display());
                check(
                    out.stderr.starts_with(&start) && out.stderr.lines().count() == 1,
                    || format!("expected `{start}…`: {}", out.describe()),
                )?;
                let file = cx.path("pricing.vx");
                let out = cx.vinex(&["mcp", "--root", file.to_str().unwrap()]);
                out.exit(2)?.stdout_empty()?.stderr_is(&format!(
                    "error[path]: cannot serve `{}`: not a directory\n",
                    file.display()
                ))?;
                let repo = cx.dir.join("workspaces").join("repo");
                std::fs::create_dir_all(&repo).unwrap();
                let out = cx.vinex(&["mcp", "--root", repo.to_str().unwrap()]);
                out.exit(0)?.stdout_empty()?.stderr_is(&serving(&repo))?;
                Ok(())
            },
        },
        Case {
            id: "3",
            run: |cx| {
                let out = cx.vinex(&["mcp", "--json"]);
                out.exit(2)?.stdout_empty()?.stderr_is(USAGE)?;
                let top = if cfg!(windows) { r"C:\" } else { "/" };
                let out = cx.vinex(&["mcp", "--json", "--root", top]);
                out.exit(2)?.stdout_empty()?.stderr_is(&refusal(
                    Path::new(top),
                    "a filesystem root",
                    "vinex mcp --root /path/to/project",
                ))?;
                let root = cx.root();
                for args in [
                    vec!["mcp", "--bogus", "--json"],
                    vec!["--json", "mcp", "--bogus"],
                    vec![
                        "mcp",
                        "--markdown",
                        "--json",
                        "--root",
                        root.to_str().unwrap(),
                    ],
                ] {
                    let out = cx.vinex(&args);
                    out.exit(2)?.stdout_empty()?;
                    check(out.stderr.starts_with("error[usage]: "), || {
                        format!("{args:?}: expected a text usage error: {}", out.describe())
                    })?;
                }
                Ok(())
            },
        },
        Case {
            id: "4",
            run: |cx| {
                let m = cx.start(&[]);
                let out = cx.close(m);
                out.exit(0)?
                    .stdout_empty()?
                    .stderr_is(&serving(&cx.root()))?;
                Ok(())
            },
        },
        Case {
            id: "4a",
            run: |cx| {
                let mut m = cx.start(&[]);
                let both = format!(
                    "{}\n{}\n",
                    initialize_request(1, "2025-11-25"),
                    tool_call(2, "vinex_eval", json!({"expr": "1 + 1"}))
                );
                m.send_raw(both.as_bytes());
                let out = cx.close(m);
                out.exit(0)?;
                let lines = out.lines()?;
                check(lines.len() == 2, || {
                    format!("two responses: {}", out.describe())
                })?;
                check(
                    lines[0]["id"] == 1 && lines[0]["result"]["protocolVersion"].is_string(),
                    || format!("first, the initialize result: {}", lines[0]),
                )?;
                check(lines[1]["id"] == 2, || {
                    format!("then the call: {}", lines[1])
                })?;
                let (s, _) = tool_result(&lines[1])?;
                check(s["value"]["display"] == "2", || format!("1 + 1: {s}"))
            },
        },
        Case {
            id: "4b",
            run: |cx| {
                let root = cx.root();
                let mut m = Mcp::start_unread(&cx.dir, &["--root", root.to_str().unwrap()], &[]);
                check(
                    m.wait_stderr("vinex mcp: serving", Duration::from_secs(5)),
                    || format!("no serving line: {:?}", m.stderr_lines()),
                )?;
                m.close_stdout();
                // It exits on its own, stdin still open, at its first answer
                // that can't be written. A process the test spawns for
                // another case at the same moment can briefly hold the
                // pipe's read end, and the first answers then go through
                // (macOS, about one run in fifteen): it is pinged until it
                // exits.
                let mut exited = false;
                for id in 1..=50 {
                    let ping = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}\n");
                    m.send_raw(ping.as_bytes());
                    if m.exited_within(Duration::from_millis(100)) {
                        exited = true;
                        break;
                    }
                }
                let out = cx.close(m);
                check(exited, || format!("still running: {}", out.describe()))?;
                out.exit(0)?.stderr_is(&serving(&cx.root()))?;
                Ok(())
            },
        },
        Case {
            id: "4a-write",
            run: |cx| {
                // A write received before the end of the input runs, and is
                // answered, though the client has gone.
                let mut m = cx.start(&[]);
                let both = format!(
                    "{}\n{}\n",
                    initialize_request(1, "2025-11-25"),
                    tool_call(
                        2,
                        "vinex_set",
                        json!({"file": "pricing.vx", "assignments": {"churn": "3%/month"},
                               "write": true})
                    )
                );
                m.send_raw(both.as_bytes());
                let out = cx.close(m);
                out.exit(0)?;
                let lines = out.lines()?;
                check(lines.len() == 2 && lines[1]["id"] == 2, || {
                    format!("two responses: {}", out.describe())
                })?;
                let (s, _) = tool_result(&lines[1])?;
                check(s["written"] == true, || format!("set: {s}"))?;
                let text = String::from_utf8(cx.read("pricing.vx")).unwrap_or_default();
                check(text.contains("churn   = 3%/month"), || {
                    format!("not written: {text}")
                })
            },
        },
        Case {
            id: "4b-call-running",
            run: |cx| {
                // stdout closed while a call runs: the server exits when it
                // can't write, cleanly.
                cx.write("m.vx", running_balance(100_000));
                let root = cx.root();
                let mut m = Mcp::start_unread(&cx.dir, &["--root", root.to_str().unwrap()], &[]);
                check(
                    m.wait_stderr("vinex mcp: serving", Duration::from_secs(5)),
                    || format!("no serving line: {:?}", m.stderr_lines()),
                )?;
                m.close_stdout();
                let init = format!("{}\n", initialize_request(1, "2025-11-25"));
                m.send_raw(init.as_bytes());
                let call = tool_call(2, "vinex_calc", json!({"file": "m.vx", "check": true}));
                m.send_raw(format!("{call}\n").as_bytes());
                let mut exited = false;
                for id in 3..=200 {
                    let ping = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}\n");
                    m.send_raw(ping.as_bytes());
                    if m.exited_within(Duration::from_millis(100)) {
                        exited = true;
                        break;
                    }
                }
                let out = cx.close(m);
                check(exited, || format!("still running: {}", out.describe()))?;
                out.exit(0)?.stderr_is(&serving(&cx.root()))?;
                Ok(())
            },
        },
        Case {
            id: "exit-waits-for-a-write",
            run: |cx| {
                // The input ends while a call writes; the server's one
                // --timeout runs out during the write: it exits only once
                // the write is complete.
                cx.write("pricing.vx", stale_pricing());
                let pause = [("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", OsStr::new("2000"))];
                let mut m = cx.start_env(&["--timeout", "1s"], &pause);
                initialize(&mut m, "2025-11-25")?;
                m.notify(tool_call(1, "vinex_calc", json!({"file": "pricing.vx"})));
                let out = cx.close(m);
                out.exit(0)?;
                check(out.elapsed >= Duration::from_millis(1500), || {
                    format!("exited after {:?}, before the write", out.elapsed)
                })?;
                cx.vinex(&["calc", "--check", "pricing.vx"]).exit(0)?;
                Ok(())
            },
        },
        Case {
            id: "fifo",
            run: |cx| {
                if !cfg!(unix) {
                    return Ok(());
                }
                // A FIFO no one writes to is refused, not waited on: the
                // server answers and exits promptly at the end of the input.
                let made = std::process::Command::new("mkfifo")
                    .arg(cx.path("fifo.vx"))
                    .status()
                    .map_err(|e| format!("mkfifo: {e}"))?;
                check(made.success(), || "mkfifo failed".into())?;
                let mut m = cx.session(&["--timeout", "1s"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "fifo.vx", "names": ["x"]}),
                ));
                let e = tool_error(&r, "path")?;
                // Not a regular file (SPEC §14.6).
                check(
                    e["message"] == "vinex reads .vx and Markdown files; refusing `fifo.vx`",
                    || format!("fifo: {r}"),
                )?;
                let out = cx.close(m);
                out.exit(0)?;
                check(out.elapsed < Duration::from_millis(2500), || {
                    format!("took {:?}", out.elapsed)
                })
            },
        },
        Case {
            id: "5a",
            run: |cx| {
                let mut m = cx.start(&[]);
                let r = m.call(initialize_request(1, "2025-11-25"));
                let expected = json!({"jsonrpc": "2.0", "id": 1, "result": {
                    "protocolVersion": "2025-11-25",
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "vinex", "version": VERSION},
                    "instructions": INSTRUCTIONS}});
                check(r == expected, || format!("initialize: {r}"))?;
                m.notify(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
                m.silent_for(300);
                let r = m.call(request(2, "tools/list", None));
                let list = result_of(&r)?;
                let eval = listed(list, "vinex_eval")?;
                check(eval["inputSchema"] == eval_input_schema(), || {
                    format!("inputSchema: {eval}")
                })?;
                let a = &eval["annotations"];
                check(
                    a["readOnlyHint"] == true && a["openWorldHint"] == false,
                    || format!("annotations: {eval}"),
                )?;
                check(
                    eval["outputSchema"]["required"]
                        == json!(["schema", "ok", "errors", "warnings"]),
                    || format!("outputSchema: {eval}"),
                )
            },
        },
        Case {
            id: "5b",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let r = m.call(request(2, "tools/list", None));
                all_tools(result_of(&r)?)
            },
        },
        Case {
            id: "5c",
            run: |cx| {
                let printed = cx.vinex(&["agent-instructions"]);
                printed.exit(0)?;
                let mut m = cx.start(&[]);
                let r = m.call(initialize_request(1, "2025-11-25"));
                m.notify(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
                check(
                    result_of(&r)?["instructions"].as_str() == printed.stdout.strip_suffix('\n'),
                    || format!("instructions differ from `vinex agent-instructions`: {r}"),
                )?;
                let r = m.call(request(2, "tools/list", None));
                let list = result_of(&r)?;
                let spec = spec_input_schemas()?;
                check(spec.len() == tool_order().len(), || {
                    format!("SPEC §15.3 schemas: {spec:?}")
                })?;
                for (name, schema) in spec {
                    let tool = listed(list, &name)?;
                    check(tool["inputSchema"] == schema, || {
                        format!("{name}: SPEC §15.3 says {schema}, tools/list {tool}")
                    })?;
                }
                Ok(())
            },
        },
        Case {
            id: "6a",
            run: |cx| {
                let mut m = cx.start(&[]);
                let server = json!({"io.modelcontextprotocol/serverInfo":
                                    {"name": "vinex", "version": VERSION}});
                let (r, raw) = m.call_raw(request(
                    1,
                    "server/discover",
                    Some(json!({"_meta": meta()})),
                ));
                let expected = json!({"jsonrpc": "2.0", "id": 1, "result": {
                    "resultType": "complete", "supportedVersions": [MODERN],
                    "capabilities": {"tools": {}}, "instructions": INSTRUCTIONS,
                    "ttlMs": 3600000, "cacheScope": "public", "_meta": server}});
                check(r == expected, || format!("server/discover: {r}"))?;
                let modern_framing = |raw: &str| {
                    let last = format!(
                        "\"_meta\":{{\"io.modelcontextprotocol/serverInfo\":{{\"name\":\"vinex\",\"version\":\"{VERSION}\"}}}}}}}}"
                    );
                    check(
                        raw.contains("\"result\":{\"resultType\":\"complete\",")
                            && raw.trim_end().ends_with(&last),
                        || format!("resultType first and _meta last: {raw}"),
                    )
                };
                modern_framing(&raw)?;
                let (r, raw) = m.call_raw(request(2, "tools/list", Some(json!({"_meta": meta()}))));
                let list = result_of(&r)?;
                check(
                    list["ttlMs"] == 3600000
                        && list["cacheScope"] == "public"
                        && list["_meta"] == server,
                    || format!("tools/list: {r}"),
                )?;
                listed(list, "vinex_eval")?;
                modern_framing(&raw)?;
                let (r, raw) =
                    m.call_raw(tool_call_modern(3, "vinex_eval", json!({"expr": "1 + 1"})));
                let (s, is_error) = tool_result(&r)?;
                check(!is_error && s["value"]["display"] == "2", || {
                    format!("1 + 1: {r}")
                })?;
                check(r["result"]["_meta"] == server, || {
                    format!("serverInfo: {r}")
                })?;
                modern_framing(&raw)
            },
        },
        Case {
            id: "6b",
            run: |cx| {
                let mut m = cx.start(&[]);
                let r = m.call(request(1, "tools/list", Some(json!({"_meta": meta()}))));
                all_tools(result_of(&r)?)
            },
        },
        Case {
            id: "6c",
            run: |cx| {
                let printed = cx.vinex(&["agent-instructions"]);
                printed.exit(0)?;
                let mut m = cx.start(&[]);
                let r = m.call(request(
                    1,
                    "server/discover",
                    Some(json!({"_meta": meta()})),
                ));
                check(
                    result_of(&r)?["instructions"].as_str() == printed.stdout.strip_suffix('\n'),
                    || format!("instructions differ from `vinex agent-instructions`: {r}"),
                )
            },
        },
        Case {
            id: "7",
            run: |cx| {
                for (asked, got) in [
                    ("2024-11-05", "2025-11-25"),
                    ("2025-03-26", "2025-11-25"),
                    ("2025-06-18", "2025-06-18"),
                ] {
                    let mut m = cx.start(&[]);
                    let r = m.call(initialize_request(1, asked));
                    check(result_of(&r)?["protocolVersion"] == got, || {
                        format!("{asked}: expected {got}: {r}")
                    })?;
                    cx.close(m).exit(0)?;
                }
                Ok(())
            },
        },
        Case {
            id: "7a",
            run: |cx| {
                let mut m = cx.start(&[]);
                let one = json!({"expr": "1 + 1"});
                let r = m.call(tool_call(1, "vinex_eval", one.clone()));
                error_of(&r, -32602)?;
                let r = m.call(request(2, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))?;
                initialize(&mut m, "2025-11-25")?;
                let r = m.call(tool_call_modern(3, "vinex_eval", one.clone()));
                check(r["result"]["resultType"] == "complete", || {
                    format!("a 2026 call: {r}")
                })?;
                let r = m.call(tool_call(4, "vinex_eval", one));
                check(
                    result_of(&r)?.get("resultType").is_none()
                        && result_of(&r)?.get("_meta").is_none(),
                    || format!("a 2025 call: {r}"),
                )?;
                tool_result(&r)?;
                let r = m.call(request(5, "ping", Some(json!({"_meta": meta()}))));
                error_of(&r, -32601)?;
                let numeric = json!({"io.modelcontextprotocol/protocolVersion": 20260728,
                                     "io.modelcontextprotocol/clientCapabilities": {}});
                let r = m.call(request(6, "tools/list", Some(json!({"_meta": numeric}))));
                error_of(&r, -32602)?;
                let r = m.call(request(7, "server/discover", None));
                error_of(&r, -32602)?;
                let mut init = initialize_request(8, "2025-11-25");
                init["params"]["_meta"] = meta();
                let r = m.call(init);
                error_of(&r, -32601)?;
                Ok(())
            },
        },
        Case {
            id: "8",
            run: |cx| {
                let cli = cx.vinex(&["eval", "29 USD + 7%", "--json"]);
                cli.exit(1)?;
                let report = cli
                    .stdout
                    .strip_suffix('\n')
                    .ok_or_else(|| format!("no final line break: {}", cli.describe()))?;
                let mut m = cx.session(&[])?;
                let (r, raw) =
                    m.call_raw(tool_call(1, "vinex_eval", json!({"expr": "29 USD + 7%"})));
                let (s, is_error) = tool_result(&r)?;
                check(is_error, || format!("expected isError: {r}"))?;
                check(r["result"]["content"][0]["text"] == report, || {
                    format!("content[0].text isn't the CLI's report {report}: {r}")
                })?;
                let parsed: Json = serde_json::from_str(report).unwrap();
                check(s == parsed, || format!("structuredContent: {r}"))?;
                check(
                    raw.contains(&format!("\"structuredContent\":{report}")),
                    || format!("the report isn't spliced in unchanged: {raw}"),
                )?;
                let e = &s["errors"][0];
                check(
                    e["code"] == "unit-mismatch"
                        && e["hint"] == "to increase by 7%, write  29 USD * (1 + 7%)",
                    || format!("error: {e}"),
                )
            },
        },
        Case {
            id: "9",
            run: |cx| {
                let before = cx.read("pricing.vx");
                let mut m = cx.session(&[])?;
                let (r, raw) = m.call_raw(tool_call(
                    1,
                    "vinex_set",
                    json!({"file": "pricing.vx", "assignments": {"churn": "3%/month"},
                           "get": ["ltv"]}),
                ));
                let (s, is_error) = tool_result(&r)?;
                check(!is_error, || format!("expected no error: {r}"))?;
                let expected = r#"{"schema":1,"ok":true,"errors":[],"warnings":[],"values":{"ltv":{"value":{"display":"966.67 USD","display_hint":null,"exact":true,"fraction":"2900/3","type":"number","unit":"USD","value":"966.6666666666666666666666666666667"},"was":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}},"written":false}"#;
                check(
                    raw.contains(&format!("\"structuredContent\":{expected},")),
                    || format!("set: {s}"),
                )?;
                check(cx.read("pricing.vx") == before, || {
                    "pricing.vx changed".into()
                })
            },
        },
        Case {
            id: "10",
            run: |cx| {
                let missing = cx.dir.join("missing.vx");
                let outside = cx.dir.join("outside.vx");
                let locked = cx.dir.join("locked.vx");
                std::fs::write(&locked, vx(&format!("# {SENTINEL}\nx = 1\n"))).unwrap();
                let files: Vec<String> = [
                    "../outside.vx".to_string(),
                    outside.display().to_string(),
                    "../missing.vx".to_string(),
                    missing.display().to_string(),
                ]
                .into_iter()
                .chain(lock(&locked).then(|| "../locked.vx".to_string()))
                .collect();
                let mut m = cx.session(&[])?;
                let root = shown(&cx.root());
                let mut all = String::new();
                for (k, file) in files.iter().enumerate() {
                    let (r, raw) = m.call_raw(tool_call(
                        k as u64 + 1,
                        "vinex_get",
                        json!({"file": file, "names": ["x"]}),
                    ));
                    all.push_str(&raw);
                    let (s, is_error) = tool_result(&r)?;
                    let message = format!("`{file}` is outside the root `{root}`");
                    check(is_error && s == path_refusal(file, &message), || {
                        format!("expected {message:?}: {r}")
                    })?;
                }
                let out = cx.close(m);
                all.push_str(&out.all());
                check(!all.contains(SENTINEL), || {
                    format!("{SENTINEL} shown: {all}")
                })
            },
        },
        Case {
            id: "11",
            run: |cx| {
                // Symlinks: Unix only, like 12b.
                if !cfg!(unix) {
                    return Ok(());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::symlink;
                    std::fs::create_dir_all(cx.path("in")).unwrap();
                    symlink("../../outside.vx", cx.path("in/link.vx")).unwrap();
                    symlink(&cx.dir, cx.path("dirlink")).unwrap();
                    std::fs::write(cx.dir.join("x.vx"), vx(&format!("# {SENTINEL}\nx = 1\n")))
                        .unwrap();
                    std::fs::create_dir_all(cx.dir.join("away")).unwrap();
                    symlink(cx.dir.join("away"), cx.path("outdir")).unwrap();
                }
                let mut m = cx.session(&[])?;
                let root = shown(&cx.root());
                let mut all = String::new();
                for (k, file) in [
                    "in/link.vx",
                    "dirlink/x.vx",
                    "dirlink/missing.vx",
                    "outdir/../outside.vx",
                    "outdir/../missing.vx",
                ]
                .iter()
                .enumerate()
                {
                    let (r, raw) = m.call_raw(tool_call(
                        k as u64 + 1,
                        "vinex_get",
                        json!({"file": file, "names": ["x"]}),
                    ));
                    all.push_str(&raw);
                    let e = tool_error(&r, "path")?;
                    let expected = format!("`{file}` resolves outside the root `{root}`");
                    check(e["message"] == expected.as_str(), || {
                        format!("expected {expected:?}: {r}")
                    })?;
                }
                let out = cx.close(m);
                all.push_str(&out.all());
                check(!all.contains(SENTINEL), || {
                    format!("{SENTINEL} shown: {all}")
                })?;
                check(!all.contains(&shown(&cx.dir.join("outside.vx"))), || {
                    format!("a link's target is named: {all}")
                })
            },
        },
        Case {
            id: "no-existence-oracle",
            run: |cx| {
                // A spelling that leaves the root is refused before anything
                // outside is looked at: an existing and a missing outside
                // name get the same answer, byte for byte.
                std::fs::create_dir_all(cx.dir.join("secretdir")).unwrap();
                std::fs::write(cx.dir.join("secretfile.txt"), SENTINEL).unwrap();
                let locked = cx.dir.join("locked.vx");
                std::fs::write(&locked, SENTINEL).unwrap();
                let locked = lock(&locked);
                let root = shown(&cx.root());
                let up = cx.root().join("..").display().to_string();
                let up_shown = format!("{root}{}..", std::path::MAIN_SEPARATOR);
                let mut pairs = vec![
                    (
                        "../secretdir/../root/pricing.vx",
                        "../nosuchdir/../root/pricing.vx",
                    ),
                    (
                        "../secretfile.txt/../root/pricing.vx",
                        "../nosuch.txt/../root/pricing.vx",
                    ),
                    (
                        "../secretdir/../root/missing.vx",
                        "../nosuchdir/../root/missing.vx",
                    ),
                ]
                .into_iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<Vec<_>>();
                if locked {
                    pairs.push((
                        "../locked.vx/../root/pricing.vx".into(),
                        "../unlocked.vx/../root/pricing.vx".into(),
                    ));
                }
                for base in [up, up_shown] {
                    let sep = std::path::MAIN_SEPARATOR;
                    let p = |d: &str| format!("{base}{sep}{d}{sep}..{sep}root{sep}pricing.vx");
                    pairs.push((p("secretdir"), p("nosuchdir")));
                }
                let mut m = cx.session(&[])?;
                let mut all = String::new();
                let mut id = 0;
                for (exists, missing) in &pairs {
                    for file in [exists, missing] {
                        id += 1;
                        let (r, raw) = m.call_raw(tool_call(
                            id,
                            "vinex_get",
                            json!({"file": file, "names": ["ltv"]}),
                        ));
                        all.push_str(&raw);
                        let (s, _) = tool_result(&r)?;
                        let message = format!("`{file}` is outside the root `{root}`");
                        check(s == path_refusal(file, &message), || {
                            format!("expected {message:?}: {r}")
                        })?;
                    }
                }
                // A link loop through a directory outside: the same answer
                // whether the outside link exists or not.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::symlink;
                    std::fs::create_dir_all(cx.dir.join("ext")).unwrap();
                    symlink("../ext/b.vx", cx.path("ping.vx")).unwrap();
                    symlink("../root/ping.vx", cx.dir.join("ext/b.vx")).unwrap();
                    symlink("../ext/nob.vx", cx.path("pong.vx")).unwrap();
                    for file in ["ping.vx", "pong.vx"] {
                        id += 1;
                        let (r, raw) = m.call_raw(tool_call(
                            id,
                            "vinex_get",
                            json!({"file": file, "names": ["ltv"]}),
                        ));
                        all.push_str(&raw);
                        let (s, _) = tool_result(&r)?;
                        let message = format!("`{file}` resolves outside the root `{root}`");
                        check(s == path_refusal(file, &message), || {
                            format!("expected {message:?}: {r}")
                        })?;
                    }
                }
                // A regular file is not a directory, as on the CLI. Windows
                // folds `..` before looking, and serves the first.
                let mut files = vec!["pricing.vx/../pricing.vx"];
                if cfg!(unix) {
                    files.extend(["pricing.vx/", "pricing.vx/.", "sub/.."]);
                    std::fs::create_dir_all(cx.path("sub")).unwrap();
                }
                for file in files {
                    id += 1;
                    let (r, raw) = m.call_raw(tool_call(
                        id,
                        "vinex_get",
                        json!({"file": file, "names": ["ltv"]}),
                    ));
                    if cfg!(unix) {
                        tool_error(&r, "path")?;
                    }
                    same_report(&raw, &cx.vinex(&["get", file, "ltv", "--json"]))?;
                }
                let out = cx.close(m);
                all.push_str(&out.all());
                check(!all.contains(SENTINEL), || {
                    format!("{SENTINEL} shown: {all}")
                })
            },
        },
        Case {
            id: "swap-race",
            run: |cx| {
                // `root/sub` swapped with a link to a directory outside,
                // atomically and again and again, while a file in it is
                // read: never the outside file.
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    cx.write("sub/a.vx", vx("ltv = 1\n"));
                    std::fs::create_dir_all(cx.dir.join("ext")).unwrap();
                    std::fs::write(
                        cx.dir.join("ext/a.vx"),
                        vx(&format!("ltv = 999  # {SENTINEL}\n")),
                    )
                    .unwrap();
                    std::os::unix::fs::symlink(cx.dir.join("ext"), cx.path("alt")).unwrap();
                    let stop = AtomicBool::new(false);
                    let (sub, alt) = (cx.path("sub"), cx.path("alt"));
                    let mut m = cx.session(&[])?;
                    // One call checked against the schemas; then 5,000 not.
                    let r = m.call(tool_call(
                        0,
                        "vinex_get",
                        json!({"file": "sub/a.vx", "names": ["ltv"]}),
                    ));
                    let (s, _) = tool_result(&r)?;
                    check(s["values"]["ltv"]["display"] == "1", || r.to_string())?;
                    let (mut served, mut refused) = (0, 0);
                    let mut leaked = None;
                    std::thread::scope(|s| {
                        s.spawn(|| {
                            while !stop.load(Ordering::Relaxed) {
                                swap(&sub, &alt);
                            }
                        });
                        for id in 1..=5000u64 {
                            let args = json!({"file": "sub/a.vx", "names": ["ltv"]});
                            let raw = m.call_unchecked(tool_call(id, "vinex_get", args));
                            let r: Json = serde_json::from_str(&raw).unwrap();
                            let shown = tool_result(&r)
                                .ok()
                                .map(|(s, _)| s["values"]["ltv"]["display"].clone());
                            if raw.contains(SENTINEL) || shown == Some(json!("999")) {
                                leaked = Some(raw);
                                break;
                            }
                            match shown {
                                Some(d) if d == "1" => served += 1,
                                _ => refused += 1,
                            }
                        }
                        stop.store(true, Ordering::Relaxed);
                    });
                    if let Some(raw) = leaked {
                        return Err(format!(
                            "the outside file was read after {served} served, {refused} refused: {raw}"
                        ));
                    }
                    check(served > 0, || format!("none served ({refused} refused)"))?;
                }
                // No atomic swap of two names here.
                #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                let _ = cx;
                Ok(())
            },
        },
        Case {
            id: "12",
            run: |cx| {
                cx.write("pricing.vx", stale_pricing());
                std::fs::create_dir_all(cx.path("sub")).unwrap();
                let mut files = vec!["sub/../pricing.vx"];
                if cfg!(any(target_os = "macos", windows)) {
                    files.push("PRICING.VX");
                }
                if cfg!(target_os = "macos") {
                    std::fs::create_dir_all(cx.path("in")).unwrap();
                    std::fs::hard_link(cx.path("pricing.vx"), cx.path("in/hard.vx")).unwrap();
                    cx.read("pricing.vx");
                    files.push("in/hard.vx");
                }
                let mut m = cx.session(&[])?;
                let get = |m: &mut Mcp, id: u64, file: &str| {
                    let r = m.call(tool_call(
                        id,
                        "vinex_get",
                        json!({"file": file, "names": ["ltv", "nosuch"]}),
                    ));
                    tool_result(&r).map(|(s, _)| s)
                };
                let plain = get(&mut m, 1, "pricing.vx")?;
                for (k, file) in files.iter().enumerate() {
                    let s = get(&mut m, k as u64 + 2, file)?;
                    check(s["values"]["ltv"] == plain["values"]["ltv"], || {
                        format!("{file}: {s}")
                    })?;
                    // An unknown name is located in the request, not the
                    // file (as on the CLI): the file is named by the
                    // file's own diagnostics.
                    check(s["errors"][0]["code"] == "unknown-name", || {
                        format!("{file}: {s}")
                    })?;
                    let stale = s["warnings"]
                        .as_array()
                        .and_then(|w| w.iter().find(|w| w["code"] == "stale-annotation"))
                        .ok_or_else(|| format!("{file}: no stale-annotation warning: {s}"))?;
                    check(stale["file"] == *file, || format!("`file` as given: {s}"))?;
                }
                Ok(())
            },
        },
        Case {
            id: "13",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let missing = cx.path("missing.vx");
                let not_found = std::fs::metadata(&missing).unwrap_err().to_string();
                let mut rows = vec![(
                    "-".to_string(),
                    "`-` is stdin, which carries the protocol; give a file under the root"
                        .to_string(),
                )];
                if cfg!(windows) {
                    let device = |f: &str| {
                        format!("`{f}` is a network or device path; vinex mcp reads only files under the root")
                    };
                    for f in [r"\\localhost\c$\x.vx", r"\\.\c:\x.vx", r"\\?\c:\x.vx"] {
                        rows.push((f.to_string(), device(f)));
                    }
                    for f in ["C:x.vx", r"\x.vx"] {
                        rows.push((f.to_string(), format!("`{f}` is relative to a drive or to its root; give a path relative to the root, or a full path")));
                    }
                    rows.push((
                        "pricing.vx:s.vx".into(),
                        "`pricing.vx:s.vx` names an alternate data stream (`:`)".into(),
                    ));
                    let f = shown(&cx.root()) + r"\missing.vx";
                    rows.push((f.clone(), format!("cannot read `{f}`: {not_found}")));
                }
                let odd = "a\u{202e}b.vx";
                rows.push((
                    odd.to_string(),
                    format!("cannot read `a\\u{{202e}}b.vx`: {not_found}"),
                ));
                for (k, (file, message)) in rows.iter().enumerate() {
                    let (r, raw) = m.call_raw(tool_call(
                        k as u64 + 1,
                        "vinex_get",
                        json!({"file": file, "names": ["x"]}),
                    ));
                    let e = tool_error(&r, "path")?;
                    check(
                        e["message"] == message.as_str() && e["file"] == file.as_str(),
                        || format!("expected {message:?}: {r}"),
                    )?;
                    // vinex shows no `\\?\` path but one given to it.
                    check(
                        file.starts_with(r"\\?\") || !raw.contains(r"\\\\?\\"),
                        || format!("a \\\\?\\ path: {raw}"),
                    )?;
                }
                Ok(())
            },
        },
        Case {
            id: "14",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_set",
                    json!({"file": "pricing.vx", "assignments": {"churn": "3%/month"},
                           "write": true}),
                ));
                let (s, _) = tool_result(&r)?;
                check(s["written"] == true, || format!("set: {r}"))?;
                let r = m.call(tool_call(2, "vinex_calc", json!({"file": "pricing.vx"})));
                let (s, is_error) = tool_result(&r)?;
                let changes = s["files"][0]["changes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                check(!is_error && changes.len() == 2, || format!("calc: {r}"))?;
                let r = m.call(tool_call(3, "vinex_calc", json!({"file": "pricing.vx"})));
                let (s, _) = tool_result(&r)?;
                check(s["files"][0]["changes"] == json!([]), || {
                    format!("again: {r}")
                })?;
                let r = m.call(tool_call(4, "vinex_check", json!({"file": "pricing.vx"})));
                let (s, _) = tool_result(&r)?;
                check(s["ok"] == true, || format!("check: {r}"))
            },
        },
        Case {
            id: "15",
            run: |cx| {
                cx.write("stale.vx", vx("x = 1 + 1  # => 3\n"));
                let before = cx.read("stale.vx");
                let mut m = cx.session(&[])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_calc",
                    json!({"file": "stale.vx", "check": true}),
                ));
                let (s, is_error) = tool_result(&r)?;
                let changes = s["files"][0]["changes"].as_array().map_or(0, Vec::len);
                check(!is_error && changes > 0, || format!("calc check: {r}"))?;
                check(cx.read("stale.vx") == before, || "stale.vx changed".into())?;
                if !cfg!(unix) {
                    return Ok(());
                }
                #[cfg(unix)]
                {
                    std::fs::create_dir_all(cx.path("in")).unwrap();
                    std::os::unix::fs::symlink("../stale.vx", cx.path("in/link-in.vx")).unwrap();
                }
                let r = m.call(tool_call(2, "vinex_calc", json!({"file": "in/link-in.vx"})));
                let e = tool_error(&r, "path")?;
                check(
                    e["message"]
                        .as_str()
                        .is_some_and(|m| m.contains("refusing to write through the symlink")),
                    || format!("symlink: {r}"),
                )?;
                check(cx.read("stale.vx") == before, || {
                    "written through a link".into()
                })
            },
        },
        Case {
            id: "16",
            run: |cx| {
                let items: Vec<String> = (1..=300).map(|i| i.to_string()).collect();
                let expr = format!("SUM([{}])", items.join(", "));
                let mut m = cx.session(&["--max-steps", "100"])?;
                let r = m.call(tool_call(1, "vinex_eval", json!({"expr": expr})));
                let e = tool_error(&r, "resource")?;
                let expected = "the expression needs more than 100 evaluation steps; restart vinex mcp with a higher --max-steps";
                check(e["message"] == expected, || format!("message: {r}"))
            },
        },
        Case {
            id: "17",
            run: |cx| {
                // Not vacuous: the CLI's report is larger than the limit.
                let cli = cx.vinex(&["get", "pricing.vx", "big", "--json"]);
                check(cli.stdout.trim_end().len() > 1024, || {
                    format!("the CLI's report fits in 1K: {}", cli.stdout)
                })?;
                let mut m = cx.session(&["--max-output", "1K"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "pricing.vx", "names": ["big"]}),
                ));
                let (s, is_error) = tool_result(&r)?;
                let too_large = "the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output";
                let expected = request_error("resource", Some("pricing.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })?;
                // Without a file, `file` is null.
                let r = m.call(tool_call(2, "vinex_eval", json!({"expr": "1 + 1"})));
                let (s, _) = tool_result(&r)?;
                check(s["ok"] == true, || format!("a small result: {r}"))?;
                let long = format!("\"{}\"", "x".repeat(2000));
                let r = m.call(tool_call(3, "vinex_eval", json!({"expr": long})));
                let (s, is_error) = tool_result(&r)?;
                let expected = request_error("resource", None, too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })
            },
        },
        Case {
            id: "max-output-before-memory",
            run: |cx| {
                // Evaluating the 50,000 rows needs about 56M (vinex's own
                // count); writing them all out needed about 80M more. Past
                // `--max-output` nothing more is written, so 64M answers
                // "ask for less", not "raise --max-memory".
                let mut rows = String::from("table t\n| v | w = v * 2 |\n|---|---|\n");
                for i in 1..=50_000 {
                    rows.push_str(&format!("| {i} | |\n"));
                }
                cx.write("big.vx", vx(&rows));
                let mut m = cx.session(&["--max-output", "1K", "--max-memory", "64M"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "big.vx", "names": ["sum(t.w)"]}),
                ));
                let (s, _) = tool_result(&r)?;
                check(s["ok"] == true, || format!("evaluation fits: {r}"))?;
                let r = m.call(tool_call(
                    2,
                    "vinex_get",
                    json!({"file": "big.vx", "names": ["t"]}),
                ));
                let (s, is_error) = tool_result(&r)?;
                let too_large = "the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output";
                let expected = request_error("resource", Some("big.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })?;
                // The same for `vinex_inputs`: a 100,000-item list needs
                // about 32M; listing it needed about 96M.
                let items: Vec<String> = (1..=100_000).map(|i| i.to_string()).collect();
                cx.write("list.vx", vx(&format!("xs = [{}]\n", items.join(", "))));
                let mut m = cx.session(&["--max-output", "1K", "--max-memory", "40M"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "list.vx", "names": ["count(xs)"]}),
                ));
                let (s, _) = tool_result(&r)?;
                check(s["ok"] == true, || format!("evaluation fits: {r}"))?;
                let r = m.call(tool_call(2, "vinex_inputs", json!({"file": "list.vx"})));
                let (s, is_error) = tool_result(&r)?;
                let expected = request_error("resource", Some("list.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })
            },
        },
        Case {
            id: "calc-result-first",
            run: |cx| {
                // `vinex_calc` builds its result before writing: one too
                // large for `--max-output` is `resource`, and nothing is
                // written.
                let mut rows = String::from("table t\n| v | w = v * 2 |\n|---|---|\n");
                for i in 1..=200 {
                    rows.push_str(&format!("| {i} | |\n"));
                }
                cx.write("big.vx", vx(&rows));
                let before = cx.read("big.vx");
                let mut m = cx.session(&["--max-output", "1K"])?;
                let r = m.call(tool_call(1, "vinex_calc", json!({"file": "big.vx"})));
                let (s, is_error) = tool_result(&r)?;
                let too_large = "the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output";
                let expected = request_error("resource", Some("big.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })?;
                check(cx.read("big.vx") == before, || "big.vx was written".into())
            },
        },
        Case {
            id: "set-result-first",
            run: |cx| {
                // `vinex_set` with `write` builds its result before writing:
                // one too large for `--max-output` writes nothing.
                let mut rows = String::from("k = 1\ntable t\n| v | w = v * k |\n|---|---|\n");
                for i in 1..=200 {
                    rows.push_str(&format!("| {i} | {i} |\n"));
                }
                cx.write("big.vx", vx(&rows));
                let before = cx.read("big.vx");
                let mut m = cx.session(&["--max-output", "1K"])?;
                let args = json!({"file": "big.vx", "assignments": {"k": "2"}, "get": ["t"],
                                  "write": true});
                let r = m.call(tool_call(1, "vinex_set", args));
                let (s, is_error) = tool_result(&r)?;
                let too_large = "the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output";
                let expected = request_error("resource", Some("big.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })?;
                check(cx.read("big.vx") == before, || "big.vx was written".into())
            },
        },
        Case {
            id: "max-output-usage",
            run: |cx| {
                let root = cx.root();
                let root = root.to_str().unwrap();
                for size in ["0", "1Q"] {
                    let out = cx.vinex(&["mcp", "--root", root, "--max-output", size]);
                    out.exit(2)?.stdout_empty()?;
                    let want =
                        format!("error[usage]: invalid value '{size}' for '--max-output <SIZE>'");
                    check(out.stderr.starts_with(&want), || {
                        format!("expected {want:?}: {}", out.describe())
                    })?;
                }
                // `vinex mcp`'s alone.
                let out = cx.vinex(&["get", "--max-output", "1K", "pricing.vx", "ltv"]);
                out.exit(2)?.stdout_empty()?;
                let want = "error[usage]: unexpected argument '--max-output' found";
                check(out.stderr.starts_with(want), || {
                    format!("expected {want:?}: {}", out.describe())
                })
            },
        },
        Case {
            id: "caps",
            run: |cx| {
                // The CLI has no time limit: neither does this comparison, on
                // a loaded runner (the default is 30s).
                let mut m = cx.session(&["--timeout", "10m"])?;
                // N errors: the first 1,000 kept, the CLI's, then the count.
                let mut f = vx("");
                for i in 0..100_000 {
                    f.push_str(&format!("x{i} = 1 / 0\n"));
                }
                cx.write("errors.vx", f);
                let (s, raw) = capped(&mut m, cx, "errors.vx")?;
                check(s["errors_omitted"] == 99_000, || "errors_omitted".into())?;
                check(
                    raw.contains(r#"],"errors_omitted":99000,"warnings":"#),
                    || "errors_omitted follows errors".into(),
                )?;
                // One error for N cells: its names capped.
                let mut f = vx("table t\n| v | e = v / 0 |\n| - | - |\n");
                for i in 0..100_000 {
                    f.push_str(&format!("| {i} |  |\n"));
                }
                cx.write("names.vx", f);
                let (s, raw) = capped(&mut m, cx, "names.vx")?;
                let e = &s["errors"][0];
                check(
                    s["errors"].as_array().map(Vec::len) == Some(1)
                        && e["names"].as_array().map(Vec::len) == Some(1000)
                        && e["names_omitted"] == 99_000,
                    || format!("names: {}", common::truncate(&raw)),
                )?;
                check(
                    raw.contains(r#""],"names_omitted":99000,"severity":"#),
                    || "names_omitted follows names".into(),
                )?;
                // N stale annotations: N warnings and N changes, capped.
                let mut f = vx("table t\n| v | w = v * 2 |\n| - | - |\n");
                for i in 0..100_000 {
                    f.push_str(&format!("| {i} | {} |\n", 2 * i + 1));
                }
                cx.write("stale.vx", f);
                let (s, raw) = capped(&mut m, cx, "stale.vx")?;
                let changes = &s["files"][0]["changes"];
                check(
                    s["ok"] == true
                        && s["warnings"].as_array().map(Vec::len) == Some(1000)
                        && s["warnings_omitted"] == 99_000
                        && changes.as_array().map(Vec::len) == Some(1000)
                        && s["files"][0]["changes_omitted"] == 99_000,
                    || format!("stale: {}", common::truncate(&raw)),
                )?;
                check(
                    raw.contains(r#"],"warnings_omitted":99000,"files":"#),
                    || "warnings_omitted follows warnings".into(),
                )?;
                check(
                    raw.contains(r#"}],"changes_omitted":99000,"file":"#),
                    || "changes_omitted follows changes".into(),
                )?;
                // A file that runs out reports that one error: its own
                // errors, kept or counted, are dropped.
                let mut f = vx("");
                for i in 0..2000 {
                    f.push_str(&format!("x{i} = nosuch + 1\ny{i} = {i} * 2\n"));
                }
                cx.write("out.vx", f);
                let mut m = cx.session(&["--max-steps", "100"])?;
                let r = m.call(tool_call(1, "vinex_check", json!({"file": "out.vx"})));
                let (s, _) = tool_result(&r)?;
                let codes: Vec<&Json> = s["errors"].as_array().into_iter().flatten().collect();
                check(
                    codes.len() == 1
                        && codes[0]["code"] == "resource"
                        && s.get("errors_omitted").is_none(),
                    || format!("out of steps: {}", common::truncate(&r.to_string())),
                )
            },
        },
        Case {
            id: "inputs-are-never-capped",
            run: |cx| {
                let inputs = |n: usize| {
                    let mut f = vx("");
                    for i in 0..n {
                        f.push_str(&format!("a{i} = {i} USD\n"));
                    }
                    f
                };
                cx.write("in.vx", inputs(1500));
                let mut m = cx.session(&[])?;
                let (r, raw) = m.call_raw(tool_call(1, "vinex_inputs", json!({"file": "in.vx"})));
                tool_result(&r)?;
                same_report(&raw, &cx.vinex(&["inputs", "in.vx", "--json"]))?;
                // Too large for 4M: refused whole, never cut.
                cx.write("big.vx", inputs(20_000));
                let cli = cx.vinex(&["inputs", "big.vx", "--json"]);
                check(cli.stdout.trim_end().len() > 4 << 20, || {
                    format!("the CLI's report fits in 4M: {} bytes", cli.stdout.len())
                })?;
                let call = tool_call(2, "vinex_inputs", json!({"file": "big.vx"}));
                let (r, _) = m.call_raw_within(call, Duration::from_secs(120));
                let (s, is_error) = tool_result(&r)?;
                let too_large = "the result is larger than 4M; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output";
                let expected = request_error("resource", Some("big.vx"), too_large, None);
                check(is_error && s == expected, || {
                    format!("expected {expected}: {r}")
                })
            },
        },
        Case {
            id: "17a",
            run: |cx| {
                let mut s = vx("k = 1\ntable t\n| v | w = v * k |\n| - | - |\n");
                for i in 1..=100_000 {
                    s.push_str(&format!("| {i} |  |\n"));
                }
                cx.write("big.vx", s);
                cx.vinex(&["calc", "big.vx"]).exit(0)?;
                let mut m = cx.session(&[])?;
                let r = m.call_within(
                    tool_call(
                        1,
                        "vinex_set",
                        json!({"file": "big.vx", "assignments": {"k": "2"}, "write": true}),
                    ),
                    Duration::from_secs(120),
                );
                let (s, _) = tool_result(&r)?;
                check(s["written"] == true, || format!("set: {r}"))?;
                let (r, raw) = m.call_raw_within(
                    tool_call(2, "vinex_calc", json!({"file": "big.vx"})),
                    Duration::from_secs(120),
                );
                let (s, is_error) = tool_result(&r)?;
                let f = &s["files"][0];
                check(
                    !is_error
                        && f["changes"].as_array().map_or(0, Vec::len) == 1000
                        && f["changes_omitted"] == 99000,
                    || format!("calc: {}", common::truncate(&raw)),
                )?;
                // 1,000 entries, twice (`content`'s text and
                // `structuredContent`): about 86 KB, never the 4.5 MB of all.
                check(raw.len() < 128 * 1024, || format!("{} bytes", raw.len()))?;
                cx.vinex(&["calc", "--check", "big.vx"]).exit(0)?;
                Ok(())
            },
        },
        Case {
            id: "18",
            run: |cx| {
                cx.write("m.vx", running_balance(200_000));
                let before = cx.read("m.vx");
                // The fastest of three calls, out of time at once (`1ms`:
                // the file read and parsed up to its first check) and after
                // 200 ms. A loaded debug runner takes 2 s for the first alone,
                // so the second is bounded by it: 200 ms more, give or take.
                let fastest = |timeout: &str| -> Result<Duration, String> {
                    let mut m = cx.session(&["--timeout", timeout])?;
                    let mut fastest = Duration::MAX;
                    for id in 1..=3 {
                        let started = Instant::now();
                        let r = m.call(tool_call(id, "vinex_calc", json!({"file": "m.vx"})));
                        fastest = fastest.min(started.elapsed());
                        let e = tool_error(&r, "resource")?;
                        let msg = format!(
                            "`m.vx` took longer than {timeout}; restart vinex mcp with a higher --timeout"
                        );
                        check(e["message"] == msg, || format!("the error: {e}"))?;
                    }
                    Ok(fastest)
                };
                let read = fastest("1ms")?;
                let stopped = fastest("200ms")?;
                check(stopped < read + Duration::from_secs(1), || {
                    format!("took {stopped:?} at best; {read:?} out of time at once")
                })?;
                check(cx.read("m.vx") == before, || "m.vx changed".into())
            },
        },
        // Review S2: a set out of time is `resource`, never a usage error
        // about its target (the file was read in part).
        Case {
            id: "set-out-of-time",
            run: |cx| {
                cx.write("m.vx", running_balance(50_000));
                let before = cx.read("m.vx");
                let mut m = cx.session(&["--timeout", "1ms"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_set",
                    json!({"file": "m.vx", "assignments": {"t[1].value": "5"}, "write": true}),
                ));
                let e = tool_error(&r, "resource")?;
                check(
                    e["file"] == "m.vx"
                        && e["message"]
                            == "`m.vx` took longer than 1ms; restart vinex mcp with a higher --timeout",
                    || format!("the error: {e}"),
                )?;
                check(cx.read("m.vx") == before, || "m.vx changed".into())
            },
        },
        Case {
            id: "19",
            run: |cx| {
                cx.write("m.vx", running_balance(50_000));
                let mut m = cx.session(&["--timeout", "60s"])?;
                let mut batch = String::new();
                for id in 1..=20 {
                    let req = tool_call(id, "vinex_calc", json!({"file": "m.vx", "check": true}));
                    batch.push_str(&format!("{req}\n"));
                }
                m.send_raw(batch.as_bytes());
                let mut order = Vec::new();
                let mut busy = 0;
                for _ in 0..20 {
                    let r = m
                        .next_line(Duration::from_secs(120))
                        .ok_or("not every call was answered")?;
                    if r["error"]["code"] == -32603 {
                        busy += 1;
                    } else {
                        tool_result(&r)?;
                        order.push(r["id"].as_u64().unwrap_or(0));
                    }
                }
                check(busy == 3 || busy == 4, || format!("{busy} calls refused"))?;
                let mut sorted = order.clone();
                sorted.sort_unstable();
                check(order == sorted, || {
                    format!("answered out of order: {order:?}")
                })
            },
        },
        Case {
            id: "ping-while-a-call-runs",
            run: |cx| {
                cx.write("m.vx", running_balance(200_000));
                let mut m = cx.session(&["--timeout", "60s"])?;
                m.notify(tool_call(
                    1,
                    "vinex_calc",
                    json!({"file": "m.vx", "check": true}),
                ));
                std::thread::sleep(Duration::from_millis(100));
                // The fastest of three tries: a loaded runner can delay any
                // one answer past 200 ms. The pings must all come before
                // call 1's answer, which a server running one thing at a time
                // couldn't do.
                for (first, method) in [(2, "ping"), (5, "tools/list")] {
                    let mut fastest = Duration::MAX;
                    for id in first..first + 3 {
                        let started = Instant::now();
                        let r = m.call(request(id, method, None));
                        fastest = fastest.min(started.elapsed());
                        check(r["id"] == id && r["result"].is_object(), || {
                            format!("{method}: {r}")
                        })?;
                    }
                    check(fastest < Duration::from_millis(200), || {
                        format!("{method} took {fastest:?} at best")
                    })?;
                }
                check(m.unclaimed() == 0, || {
                    "call 1 was answered before the pings".into()
                })?;
                let r = m
                    .next_line(Duration::from_secs(60))
                    .ok_or("call 1 was not answered")?;
                check(r["id"] == 1, || format!("then the call: {r}"))
            },
        },
        Case {
            id: "20",
            run: |cx| {
                cx.write("m.vx", running_balance(200_000));
                let before = cx.read("m.vx");
                let mut m = cx.session(&["--timeout", "60s"])?;
                m.notify(tool_call(2, "vinex_calc", json!({"file": "m.vx"})));
                std::thread::sleep(Duration::from_millis(100));
                m.notify(
                    json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                                "params": {"requestId": 2}}),
                );
                let r = m.call(request(3, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))?;
                let deadline = Instant::now() + Duration::from_secs(5);
                while let Some(r) = m.next_line(deadline.saturating_duration_since(Instant::now()))
                {
                    check(r["id"] != 2, || {
                        format!("the cancelled call was answered: {r}")
                    })?;
                }
                common::mcp_timed_out();
                // Stopped, not merely slow: once the input ends, the server
                // exits without having written.
                let out = cx.close(m);
                out.exit(0)?;
                check(!out.stdout.lines().any(|l| l.contains("\"id\":2")), || {
                    format!("the cancelled call was answered: {}", out.describe())
                })?;
                check(cx.read("m.vx") == before, || "m.vx changed".into())
            },
        },
        Case {
            id: "cancel-a-waiting-call",
            run: |cx| {
                // Two slow calls; the second, still waiting, is cancelled:
                // only the first is answered.
                cx.write("m.vx", running_balance(100_000));
                let mut m = cx.session(&["--timeout", "60s"])?;
                let slow = |id| tool_call(id, "vinex_calc", json!({"file": "m.vx", "check": true}));
                m.notify(slow(1));
                m.notify(slow(2));
                m.notify(
                    json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                           "params": {"requestId": 2}}),
                );
                let r = m
                    .next_line(Duration::from_secs(60))
                    .ok_or("call 1 was not answered")?;
                check(r["id"] == 1, || format!("first: {r}"))?;
                let r = m.call(request(3, "ping", None));
                check(r["id"] == 3, || format!("then the ping, not call 2: {r}"))?;
                // Call 2 is gone, not merely late: the server exits at once
                // when the input ends, without answering it.
                let out = cx.close(m);
                out.exit(0)?;
                check(!out.stdout.lines().any(|l| l.contains("\"id\":2")), || {
                    format!("the cancelled call was answered: {}", out.describe())
                })
            },
        },
        Case {
            id: "cancel-names-the-id-with-its-type",
            run: |cx| {
                // `"1"` is not `1`: the call is answered.
                cx.write("m.vx", running_balance(50_000));
                let mut m = cx.session(&["--timeout", "60s"])?;
                m.notify(tool_call(
                    1,
                    "vinex_calc",
                    json!({"file": "m.vx", "check": true}),
                ));
                std::thread::sleep(Duration::from_millis(100));
                m.notify(
                    json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                           "params": {"requestId": "1"}}),
                );
                let r = m
                    .next_line(Duration::from_secs(60))
                    .ok_or("call 1 was not answered")?;
                check(r["id"] == 1, || format!("call 1: {r}"))?;
                tool_result(&r).map(|_| ())
            },
        },
        Case {
            id: "20b",
            run: |cx| {
                cx.write("m.vx", running_balance(200_000));
                let before = cx.read("m.vx");
                let mut m = cx.session(&["--timeout", "3s"])?;
                m.notify(tool_call(1, "vinex_calc", json!({"file": "m.vx"})));
                let out = cx.close(m);
                out.exit(0)?;
                check(out.elapsed < Duration::from_secs(6), || {
                    format!("took {:?}", out.elapsed)
                })?;
                let lines = out.lines()?;
                check(lines.len() <= 1, || {
                    format!("responses: {}", out.describe())
                })?;
                if let Some(r) = lines.first() {
                    tool_error(r, "resource")?;
                }
                if cx.read("m.vx") != before {
                    cx.vinex(&["calc", "--check", "m.vx"]).exit(0)?;
                }
                Ok(())
            },
        },
        Case {
            id: "20c",
            run: |cx| {
                cx.write("pricing.vx", stale_pricing());
                let pause = OsStr::new("500");
                let mut m = cx.start_env(&[], &[("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", pause)]);
                initialize(&mut m, "2025-11-25")?;
                m.notify(tool_call(1, "vinex_calc", json!({"file": "pricing.vx"})));
                std::thread::sleep(Duration::from_millis(250));
                m.notify(
                    json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                                "params": {"requestId": 1}}),
                );
                let r = m.call(request(2, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))?;
                m.silent_for(1500);
                cx.vinex(&["calc", "--check", "pricing.vx"]).exit(0)?;
                Ok(())
            },
        },
        Case {
            id: "21",
            run: |cx| {
                let mut m = cx.start(&[]);
                let wait = Duration::from_secs(10);
                m.send_raw(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\n");
                let r = m.next_line(wait).ok_or("no response to a truncated line")?;
                error_without_id(&r, -32700)?;
                m.send_raw(b"\xff\xfe\n");
                let r = m
                    .next_line(wait)
                    .ok_or("no response to bytes that aren't UTF-8")?;
                error_without_id(&r, -32700)?;
                let r = m.call(request(2, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))
            },
        },
        Case {
            id: "22",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let wait = Duration::from_secs(10);
                let pad = "x".repeat(2 << 20);
                let lines: Vec<(String, Option<i64>)> = vec![
                    (r#"[{"jsonrpc":"2.0","id":7,"method":"ping"}]"#.into(), None),
                    (r#"{"jsonrpc":"1.0","id":2,"method":"ping"}"#.into(), Some(2)),
                    (r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#.into(), None),
                    (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#.into(), None),
                    (r#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#.into(), None),
                    (
                        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_set","arguments":{"write":false,"write":true}}}"#.into(),
                        Some(3),
                    ),
                    (r#"{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}"#.into(), None),
                    (
                        format!(r#"{{"jsonrpc":"2.0","id":4,"method":"ping","params":{{"pad":"{pad}"}}}}"#),
                        None,
                    ),
                ];
                for (k, (line, id)) in lines.iter().enumerate() {
                    m.send_raw(format!("{line}\n").as_bytes());
                    let r = m
                        .next_line(wait)
                        .ok_or_else(|| format!("no response to {}", common::truncate(line)))?;
                    let e = error_of(&r, -32600)
                        .map_err(|e| format!("{}: {e}", common::truncate(line)))?;
                    match id {
                        Some(id) => check(r["id"] == *id, || format!("expected id {id}: {r}"))?,
                        None => check(r.get("id").is_none(), || format!("expected no id: {r}"))?,
                    }
                    if k == 0 {
                        check(
                            e["message"] == "batches are not supported; send one message per line",
                            || format!("batch: {r}"),
                        )?;
                    }
                }
                let r = m.call(request(5, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))
            },
        },
        Case {
            id: "23",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let r = m.call(request(1, "resources/list", None));
                error_of(&r, -32601)?;
                let r = m.call(tool_call(2, "vinex_nosuch", json!({})));
                let e = error_of(&r, -32602)?;
                check(
                    e["message"].as_str().is_some_and(|m| {
                        m.starts_with("unknown tool `vinex_nosuch`; the tools are vinex_eval")
                    }),
                    || format!("message: {r}"),
                )?;
                let r = m.call(tool_call(3, "vinex_eval", json!([])));
                error_of(&r, -32602)?;
                let partial = json!({"io.modelcontextprotocol/protocolVersion": MODERN});
                let r = m.call(request(4, "tools/list", Some(json!({"_meta": partial}))));
                error_of(&r, -32602)?;
                let future = json!({"io.modelcontextprotocol/protocolVersion": "2099-01-01",
                                    "io.modelcontextprotocol/clientCapabilities": {}});
                let r = m.call(request(5, "tools/list", Some(json!({"_meta": future}))));
                let e = error_of(&r, -32022)?;
                check(
                    e["data"] == json!({"supported": [MODERN], "requested": "2099-01-01"}),
                    || format!("data: {r}"),
                )
            },
        },
        Case {
            id: "23a",
            run: |cx| {
                cx.write("pricing.vx", stale_pricing());
                let before = cx.read("pricing.vx");
                let mut m = cx.session(&[])?;
                // Neither a tool that writes nor one that only reads runs.
                for (tool, args) in [
                    ("vinex_calc", json!({"file": "pricing.vx"})),
                    ("vinex_eval", json!({"expr": "1+1"})),
                ] {
                    let mut call = tool_call(0, tool, args);
                    call.as_object_mut().unwrap().remove("id");
                    m.notify(call);
                }
                m.silent_for(500);
                check(cx.read("pricing.vx") == before, || {
                    "a tools/call notification ran".into()
                })?;
                let logged = m.stderr_lines().len();
                m.send_raw(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"result\":{}}\n");
                m.silent_for(300);
                check(m.stderr_lines().len() == logged + 1, || {
                    format!("one stderr line for a response: {:?}", m.stderr_lines())
                })?;
                m.send_raw(
                    br#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"\ud800"}}}"#,
                );
                m.send_raw(b"\n");
                let r = m
                    .next_line(Duration::from_secs(10))
                    .ok_or("no response to a lone surrogate")?;
                error_without_id(&r, -32700)?;
                m.send_raw(b"{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"ping\"}");
                let out = cx.close(m);
                out.exit(0)?;
                let lines = out.lines()?;
                check(lines.len() == 1 && lines[0]["id"] == 11, || {
                    format!("the last ping: {}", out.describe())
                })?;
                let mut m = cx.start(&[]);
                initialize(&mut m, "2025-06-18")?;
                // The serving line can still be in the pipe after initialize.
                check(
                    m.wait_stderr("vinex mcp: serving", Duration::from_secs(10)),
                    || "no serving line".into(),
                )?;
                let logged = m.stderr_lines().len();
                m.send_raw(b"\xff\xfe\n");
                let r = m.call(request(12, "ping", None));
                check(r["result"] == json!({}), || format!("ping: {r}"))?;
                m.silent_for(200);
                check(m.stderr_lines().len() == logged + 1, || {
                    format!("one stderr line for ff fe: {:?}", m.stderr_lines())
                })
            },
        },
        Case {
            id: "23b",
            run: |cx| {
                cx.write("m.vx", running_balance(100_000));
                let mut m = cx.session(&["--timeout", "60s"])?;
                m.notify(tool_call(
                    1,
                    "vinex_calc",
                    json!({"file": "m.vx", "check": true}),
                ));
                std::thread::sleep(Duration::from_millis(100));
                m.notify(
                    json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                                "params": {"requestId": "1"}}),
                );
                let logged = m.stderr_lines().len();
                m.notify(tool_call(1, "vinex_eval", json!({"expr": "1 + 1"})));
                // A duplicate that fails a check is ignored all the same: an
                // error with id 1 would read as the calculation's answer.
                m.notify(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                "params": {"name": "nope"}}));
                m.notify(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                "params": {"name": "vinex_eval", "arguments": [1]}}));
                // The first response with id 1 must be the calculation's.
                let first = loop {
                    let r = m
                        .next_line(Duration::from_secs(60))
                        .ok_or("call 1 was not answered")?;
                    if r["id"] == 1 {
                        break r;
                    }
                };
                let (s, _) = tool_result(&first)?;
                check(s["files"].is_array(), || {
                    format!("not the calculation: {first}")
                })?;
                // And no other.
                m.silent_for(1000);
                check(m.stderr_lines().len() == logged + 3, || {
                    format!("one stderr line per duplicate: {:?}", m.stderr_lines())
                })
            },
        },
        Case {
            id: "24",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let set_args = "its arguments are file (text), assignments (an object), \
                                rates (an object), get (a list of text), write (true or false) \
                                and force (true or false)";
                let rows = [
                    (
                        "vinex_get",
                        json!({"names": ["x"]}),
                        "vinex_get needs `file`",
                        Some("its arguments are file (text) and names (a list of text)"),
                    ),
                    (
                        "vinex_set",
                        json!({"file": "p.vx", "assignments": {"churn": "3%"}, "wrte": true}),
                        "vinex_set has no argument `wrte`",
                        Some(set_args),
                    ),
                    (
                        "vinex_set",
                        json!({"file": "p.vx", "assignments": {"seats": 14}}),
                        "`assignments.seats` must be text, not a number",
                        Some("write it as text: \"14\""),
                    ),
                    (
                        "vinex_get",
                        json!({"file": "p.vx", "names": []}),
                        "`names` is empty",
                        Some("give at least one name or expression"),
                    ),
                    (
                        "vinex_set",
                        json!({"file": "p.vx"}),
                        "nothing to set: give assignments or rates",
                        None,
                    ),
                    (
                        "vinex_set",
                        json!({"file": "p.vx", "assignments": {}}),
                        "nothing to set: give assignments or rates",
                        None,
                    ),
                    (
                        "vinex_calc",
                        json!({"file": "p.vx", "check": "yes"}),
                        "`check` must be true or false, not a text",
                        Some("its arguments are file (text) and check (true or false)"),
                    ),
                ];
                for (k, (tool, args, message, hint)) in rows.into_iter().enumerate() {
                    let r = m.call(tool_call(k as u64 + 1, tool, args));
                    let e = tool_error(&r, "usage")?;
                    check(
                        e["message"] == message && e["file"].is_null() && e["hint"] == json!(hint),
                        || format!("expected {message:?} and {hint:?}: {r}"),
                    )?;
                }
                Ok(())
            },
        },
        Case {
            id: "25",
            run: |cx| {
                let pause = [("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", "1000")];
                let other = vx("x = 2  # changed by another program\n");
                let stale = vx("x = 1 + 1  # => 3\n");
                // Another program writes `other` to `name` 400 ms from now.
                let rewrite = |name: &str| {
                    let (path, other) = (cx.path(name), other.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(400));
                        std::fs::write(path, other).unwrap();
                    })
                };
                // A launch can be slow under load: if vinex read the file
                // only after the other write, it saw nothing change (and had
                // nothing to write); then the run is tried again.
                let late = |said: &str| !said.contains("changed since vinex read it");
                // The command line.
                let mut out = None;
                for _ in 0..3 {
                    cx.write("a.vx", &stale);
                    let rewriter = rewrite("a.vx");
                    let home = cx.home();
                    let o = common::vinex(["calc", "a.vx", "--json"])
                        .dir(cx.root())
                        .env("HOME", &home)
                        .env(pause[0].0, pause[0].1)
                        .limit(cx.limit)
                        .run();
                    cx.note(&o, &["calc"]);
                    rewriter.join().unwrap();
                    let again = late(&o.stdout);
                    out = Some(o);
                    if !again {
                        break;
                    }
                }
                let out = out.unwrap();
                out.exit(2)?;
                check(!late(&out.stdout), || format!("calc: {}", out.describe()))?;
                check(cx.read("a.vx") == other.as_bytes(), || {
                    "the other content was lost".into()
                })?;
                // The server.
                let mut m = cx.start_env(&[], &[(pause[0].0, OsStr::new(pause[0].1))]);
                initialize(&mut m, "2025-11-25")?;
                let mut r = Json::Null;
                for id in 1..=3 {
                    cx.write("b.vx", &stale);
                    let rewriter = rewrite("b.vx");
                    r = m.call(tool_call(id, "vinex_calc", json!({"file": "b.vx"})));
                    rewriter.join().unwrap();
                    if !late(&r.to_string()) {
                        break;
                    }
                }
                let e = tool_error(&r, "path")?;
                check(
                    e["message"] == "`b.vx` changed since vinex read it; nothing was written"
                        && e["hint"] == "run the command again",
                    || format!("vinex_calc: {r}"),
                )?;
                check(cx.read("b.vx") == other.as_bytes(), || {
                    "the other content was lost".into()
                })
            },
        },
        Case {
            id: "moved-while-writing",
            run: |cx| {
                if !cfg!(unix) {
                    return Ok(());
                }
                // During the pause before the write, `sub/` becomes `sub2/`
                // and `sub` a link out of the root: the write is refused,
                // neither the file read nor the one the name now leads to
                // is written.
                let model = vx("x = 1\n");
                std::fs::create_dir_all(cx.path("sub")).unwrap();
                cx.write("sub/c.vx", &model);
                let beside = cx.dir.join("c.vx");
                std::fs::write(&beside, &model).unwrap();
                let pause = [("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", OsStr::new("1000"))];
                let mut m = cx.start_env(&[], &pause);
                initialize(&mut m, "2025-11-25")?;
                let (sub, sub2) = (cx.path("sub"), cx.path("sub2"));
                let mover = std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    std::fs::rename(&sub, &sub2).unwrap();
                    #[cfg(unix)]
                    std::os::unix::fs::symlink("../", &sub).unwrap();
                });
                let args = json!({"file": "sub/c.vx", "assignments": {"x": "2"}, "write": true});
                let r = m.call(tool_call(1, "vinex_set", args));
                mover.join().unwrap();
                let e = tool_error(&r, "path")?;
                check(
                    e["message"] == "`sub/c.vx` was moved or replaced since vinex read it; nothing was written"
                        && e["hint"] == "run the command again",
                    || format!("vinex_set: {r}"),
                )?;
                check(cx.read("sub2/c.vx") == model.as_bytes(), || {
                    "sub2/c.vx was written".into()
                })?;
                check(std::fs::read(&beside).unwrap() == model.as_bytes(), || {
                    "the file beside the root was written".into()
                })
            },
        },
        Case {
            id: "relinked-while-writing",
            run: |cx| {
                if !cfg!(unix) {
                    return Ok(());
                }
                // During the pause, `sub/` becomes `sub2/` and a new `sub/`
                // holds another name (a hard link) for the same file: the
                // path leads to the file read, but not in the directory
                // vinex holds, so the write is refused.
                let model = vx("x = 1\n");
                std::fs::create_dir_all(cx.path("sub")).unwrap();
                cx.write("sub/c.vx", &model);
                let pause = [("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", OsStr::new("1000"))];
                let mut m = cx.start_env(&[], &pause);
                initialize(&mut m, "2025-11-25")?;
                let (sub, sub2) = (cx.path("sub"), cx.path("sub2"));
                let mover = std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    std::fs::rename(&sub, &sub2).unwrap();
                    std::fs::create_dir_all(&sub).unwrap();
                    std::fs::hard_link(sub2.join("c.vx"), sub.join("c.vx")).unwrap();
                });
                let args = json!({"file": "sub/c.vx", "assignments": {"x": "2"}, "write": true});
                let r = m.call(tool_call(1, "vinex_set", args));
                mover.join().unwrap();
                let e = tool_error(&r, "path")?;
                check(
                    e["message"] == "`sub/c.vx` was moved or replaced since vinex read it; nothing was written",
                    || format!("vinex_set: {r}"),
                )?;
                check(
                    cx.read("sub/c.vx") == model.as_bytes()
                        && cx.read("sub2/c.vx") == model.as_bytes(),
                    || "written".into(),
                )
            },
        },
        Case {
            id: "26",
            run: |cx| {
                // Two copies: one the server works on, one the CLI does.
                let cli_dir = cx.dir.join("cli");
                std::fs::create_dir_all(&cli_dir).unwrap();
                std::fs::copy(cx.path("pricing.vx"), cli_dir.join("pricing.vx")).unwrap();
                let mut m = cx.session(&[])?;
                let same = |name: &str, raw: &str, cli: &Out| -> Outcome {
                    let report = cli.stdout.trim_end_matches('\n');
                    check(
                        raw.contains(&format!("\"structuredContent\":{report}")),
                        || format!("{name}: CLI {report}\nMCP {raw}"),
                    )
                };
                let (_, raw) =
                    m.call_raw(tool_call(1, "vinex_eval", json!({"expr": "29 USD + 7%"})));
                same(
                    "eval",
                    &raw,
                    &cx.vinex_in(&cli_dir, &["eval", "29 USD + 7%", "--json"]),
                )?;
                let set = json!({"file": "pricing.vx", "assignments": {"churn": "3%/month"},
                                 "get": ["ltv"]});
                let (_, raw) = m.call_raw(tool_call(2, "vinex_set", set));
                let cli = cx.vinex_in(
                    &cli_dir,
                    &[
                        "set",
                        "pricing.vx",
                        "churn=3%/month",
                        "--get",
                        "ltv",
                        "--json",
                    ],
                );
                same("set", &raw, &cli)?;
                let write = json!({"file": "pricing.vx", "assignments": {"churn": "3%/month"},
                                   "write": true});
                let (_, raw) = m.call_raw(tool_call(3, "vinex_set", write));
                let cli = cx.vinex_in(
                    &cli_dir,
                    &["set", "pricing.vx", "churn=3%/month", "--write", "--json"],
                );
                same("set --write", &raw, &cli)?;
                let (_, raw) =
                    m.call_raw(tool_call(4, "vinex_calc", json!({"file": "pricing.vx"})));
                same(
                    "calc",
                    &raw,
                    &cx.vinex_in(&cli_dir, &["calc", "pricing.vx", "--json"]),
                )
            },
        },
        Case {
            id: "27",
            run: |_| readme_configurations(),
        },
        // Phase 4's further tests (plans/m5-agents-mcp/phase-04-writing-tools.md).
        Case {
            id: "set-wording",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let rows = [
                    (
                        json!({"ltv": "1"}),
                        json!({}),
                        "`ltv` is a formula, not an input; set \"force\": true to override it",
                    ),
                    (
                        json!({"customers[1].mrr": "1 USD/month"}),
                        json!({}),
                        "`customers.mrr` is a computed column; set \"force\": true to write a per-row override",
                    ),
                    (
                        json!({}),
                        json!({"EUR": "1.10"}),
                        "rates expects {\"EUR\": \"1.10 USD\"}, got `{\"EUR\": \"1.10\"}`",
                    ),
                ];
                for (k, (assignments, rates, message)) in rows.into_iter().enumerate() {
                    let args = json!({"file": "pricing.vx", "assignments": assignments,
                                      "rates": rates});
                    let r = m.call(tool_call(k as u64 + 1, "vinex_set", args));
                    let e = tool_error(&r, "usage")?;
                    check(e["message"] == message, || {
                        format!("expected {message:?}: {r}")
                    })?;
                }
                // Applied in the order written (`json!` would sort the keys):
                // the second names the first.
                m.send_raw(
                    br#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_set","arguments":{"file":"pricing.vx","assignments":{"customers[2].seats":"1","customers[-2].seats":"2"}}}}"#,
                );
                m.send_raw(b"\n");
                let r = m.next_line(Duration::from_secs(10)).ok_or("no answer")?;
                let e = tool_error(&r, "usage")?;
                let message = "`customers[-2].seats` and `customers[2].seats` are the same cell";
                check(e["message"] == message, || {
                    format!("expected {message:?}: {r}")
                })
            },
        },
        // Phase 3's further tests (plans/m5-agents-mcp/phase-03-reading-tools.md).
        Case {
            id: "get-is-the-cli",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let (r, raw) = m.call_raw(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "pricing.vx", "names": ["ltv"]}),
                ));
                let (_, is_error) = tool_result(&r)?;
                check(!is_error, || format!("expected no error: {r}"))?;
                same_report(&raw, &cx.vinex(&["get", "pricing.vx", "ltv", "--json"]))
            },
        },
        Case {
            id: "eval-file-is-the-cli",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let (r, raw) = m.call_raw(tool_call(
                    1,
                    "vinex_eval",
                    json!({"expr": "ltv * 2", "file": "pricing.vx"}),
                ));
                let (s, is_error) = tool_result(&r)?;
                check(!is_error && s["value"]["display"] == "1,450 USD", || {
                    format!("ltv * 2: {r}")
                })?;
                let cli = cx.vinex(&["eval", "ltv * 2", "-f", "pricing.vx", "--json"]);
                same_report(&raw, &cli)?;
                let (r, raw) = m.call_raw(tool_call(
                    2,
                    "vinex_get",
                    json!({"file": "pricing.vx", "names": ["nosuch"]}),
                ));
                let e = tool_error(&r, "unknown-name")?;
                check(e["file"].is_null(), || format!("nosuch: {r}"))?;
                same_report(&raw, &cx.vinex(&["get", "pricing.vx", "nosuch", "--json"]))
            },
        },
        Case {
            id: "argument-errors",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let get_types = "its arguments are file (text) and names (a list of text)";
                let rows = [
                    (
                        "vinex_get",
                        json!({"names": ["x"]}),
                        "vinex_get needs `file`",
                        get_types,
                    ),
                    (
                        "vinex_get",
                        json!({"file": "p.vx", "names": []}),
                        "`names` is empty",
                        "give at least one name or expression",
                    ),
                    (
                        "vinex_get",
                        json!({"file": "p.vx", "names": "ltv"}),
                        "`names` must be a list of text, not a text",
                        get_types,
                    ),
                    (
                        "vinex_eval",
                        json!({}),
                        "vinex_eval needs `expr`",
                        "its arguments are expr (text) and file (text)",
                    ),
                    (
                        "vinex_check",
                        json!({"file": "p.vx", "overides": true}),
                        "vinex_check has no argument `overides`",
                        "its arguments are file (text) and overrides (true or false)",
                    ),
                    (
                        "vinex_check",
                        json!({"file": "p.vx", "overrides": "yes"}),
                        "`overrides` must be true or false, not a text",
                        "its arguments are file (text) and overrides (true or false)",
                    ),
                    (
                        "vinex_inputs",
                        json!({"file": 7}),
                        "`file` must be text, not a number",
                        "write it as text: \"7\"",
                    ),
                ];
                for (k, (tool, args, message, hint)) in rows.into_iter().enumerate() {
                    let r = m.call(tool_call(k as u64 + 1, tool, args));
                    let (s, is_error) = tool_result(&r)?;
                    let expected = json!({"schema": 1, "ok": false, "errors": [{"cause": [],
                        "cause_omitted": 0, "code": "usage", "col": null, "file": null,
                        "hint": hint, "line": null, "message": message, "names": [],
                        "severity": "error"}], "warnings": []});
                    check(is_error && s == expected, || {
                        format!("expected {message:?}, {hint:?}: {r}")
                    })?;
                }
                Ok(())
            },
        },
        Case {
            id: "12b",
            run: |cx| {
                if !cfg!(any(target_os = "macos", target_os = "linux")) {
                    return Ok(());
                }
                let out = cx.dir.join("hardout.vx");
                std::fs::write(&out, vx("secret = 1\n")).unwrap();
                std::fs::create_dir_all(cx.path("in")).unwrap();
                std::fs::hard_link(&out, cx.path("in/hard.vx")).unwrap();
                // macOS's `F_GETPATH` gives the name looked up last: the
                // outside one is looked up all along, so some calls see it.
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let looker = {
                    let (stop, out) = (stop.clone(), out.clone());
                    std::thread::spawn(move || {
                        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                            let _ = std::fs::metadata(&out);
                        }
                    })
                };
                let mut m = cx.session(&[])?;
                let mut outcome = Ok(());
                for id in 1..=50 {
                    let r = m.call(tool_call(
                        id,
                        "vinex_get",
                        json!({"file": "in/hard.vx", "names": ["secret"]}),
                    ));
                    let (s, is_error) = tool_result(&r)?;
                    if is_error || s["values"]["secret"]["display"] != "1" {
                        outcome = Err(format!("a hard link, call {id}: {r}"));
                        break;
                    }
                }
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                looker.join().unwrap();
                outcome
            },
        },
        Case {
            id: "root-moved",
            run: |cx| {
                if !cfg!(unix) {
                    return Ok(());
                }
                let (r1, r2) = (cx.dir.join("r1"), cx.dir.join("r2"));
                std::fs::create_dir_all(&r1).unwrap();
                std::fs::copy(cx.path("pricing.vx"), r1.join("pricing.vx")).unwrap();
                let shown_r1 = shown(&r1);
                let mut m = Mcp::start(&cx.dir, &["--root", r1.to_str().unwrap()], &[]);
                initialize(&mut m, "2025-11-25")?;
                std::fs::rename(&r1, &r2).unwrap();
                std::fs::create_dir_all(&r1).unwrap();
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "pricing.vx", "names": ["ltv"]}),
                ));
                let e = tool_error(&r, "path")?;
                let expected =
                    format!("the root `{shown_r1}` was moved or replaced; restart vinex mcp");
                check(e["message"] == expected.as_str(), || {
                    format!("expected {expected:?}: {r}")
                })
            },
        },
        Case {
            id: "root-moved-while-writing",
            run: |cx| {
                if !cfg!(unix) {
                    return Ok(());
                }
                // The root is renamed, and another made in its place, during
                // the pause before the write: nothing is written.
                let (r1, r2) = (cx.dir.join("r1"), cx.dir.join("r2"));
                std::fs::create_dir_all(&r1).unwrap();
                std::fs::write(r1.join("m.vx"), stale_pricing()).unwrap();
                let shown_r1 = shown(&r1);
                let pause = [("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", OsStr::new("1000"))];
                let mut m = Mcp::start(&cx.dir, &["--root", r1.to_str().unwrap()], &pause);
                initialize(&mut m, "2025-11-25")?;
                let mover = {
                    let (r1, r2) = (r1.clone(), r2.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(400));
                        std::fs::rename(&r1, &r2).unwrap();
                        std::fs::create_dir_all(&r1).unwrap();
                    })
                };
                let r = m.call(tool_call(1, "vinex_calc", json!({"file": "m.vx"})));
                mover.join().unwrap();
                let e = tool_error(&r, "path")?;
                let expected =
                    format!("the root `{shown_r1}` was moved or replaced; restart vinex mcp");
                check(e["message"] == expected.as_str(), || {
                    format!("expected {expected:?}: {r}")
                })?;
                check(
                    std::fs::read(r2.join("m.vx")).unwrap() == stale_pricing().as_bytes(),
                    || "the moved root's m.vx was written".into(),
                )
            },
        },
        Case {
            id: "check-inputs-are-the-cli",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let (r, raw) =
                    m.call_raw(tool_call(1, "vinex_check", json!({"file": "pricing.vx"})));
                let (_, is_error) = tool_result(&r)?;
                check(!is_error, || format!("check: {r}"))?;
                same_report(&raw, &cx.vinex(&["check", "pricing.vx", "--json"]))?;
                let (r, raw) =
                    m.call_raw(tool_call(2, "vinex_inputs", json!({"file": "pricing.vx"})));
                tool_result(&r)?;
                same_report(&raw, &cx.vinex(&["inputs", "pricing.vx", "--json"]))?;
                // A stale copy: the hint names the tool, the file JSON-escaped.
                let mut stale = vec!["stale.vx".to_string()];
                if cfg!(unix) {
                    stale.push("it's \"q\".vx".into());
                }
                for (k, f) in stale.iter().enumerate() {
                    cx.write(f, stale_pricing());
                    let r = m.call(tool_call(k as u64 + 3, "vinex_check", json!({"file": f})));
                    let (s, _) = tool_result(&r)?;
                    let hint = format!("call vinex_calc with {{\"file\": {}}}", json!(f));
                    check(s["warnings"][0]["hint"] == hint.as_str(), || {
                        format!("expected {hint:?}: {r}")
                    })?;
                }
                let cli = cx.vinex(&["check", "stale.vx", "--json"]);
                let j: Json = serde_json::from_str(&cli.stdout).map_err(|e| e.to_string())?;
                check(
                    j["warnings"][0]["hint"] == "run `vinex calc stale.vx`",
                    || format!("the CLI's hint: {}", cli.stdout),
                )
            },
        },
        Case {
            id: "pragma-wording",
            run: |cx| {
                cx.write("bare.vx", "x = 1 + 1\n");
                let mut m = cx.session(&[])?;
                let r = m.call(tool_call(1, "vinex_check", json!({"file": "bare.vx"})));
                let (s, _) = tool_result(&r)?;
                let pragma = |s: &Json| {
                    s["warnings"]
                        .as_array()
                        .and_then(|w| w.iter().find(|w| w["code"] == "pragma"))
                        .map(|w| w["message"].as_str().unwrap_or("").to_string())
                        .unwrap_or_default()
                };
                check(pragma(&s).ends_with("; vinex_calc adds it"), || {
                    format!("MCP: {r}")
                })?;
                let cli = cx.vinex(&["check", "bare.vx", "--json"]);
                let j: Json = serde_json::from_str(&cli.stdout).map_err(|e| e.to_string())?;
                check(pragma(&j).ends_with("; `vinex calc` adds it"), || {
                    format!("CLI: {}", cli.stdout)
                })
            },
        },
        Case {
            id: "steps-in-a-file",
            run: |cx| {
                let mut s = vx("table t\n| v |\n| - |\n");
                for i in 1..=300 {
                    s.push_str(&format!("| {i} |\n"));
                }
                s.push_str("total = SUM(t.v)\n");
                cx.write("big.vx", s);
                let mut m = cx.session(&["--max-steps", "100"])?;
                let r = m.call(tool_call(
                    1,
                    "vinex_get",
                    json!({"file": "big.vx", "names": ["total"]}),
                ));
                let e = tool_error(&r, "resource")?;
                let expected = "`big.vx` needs more than 100 evaluation steps; restart vinex mcp with a higher --max-steps";
                check(e["message"] == expected, || {
                    format!("expected {expected:?}: {r}")
                })
            },
        },
        Case {
            id: "overrides-are-never-capped",
            run: |cx| {
                let mut s = vx("table t\n| v | w = v * 2 |\n| - | - |\n");
                for i in 1..=2000 {
                    s.push_str(&format!("| {i} | = 1 |\n"));
                }
                cx.write("p.vx", s);
                let mut m = cx.session(&[])?;
                let (r, raw) = m.call_raw_within(
                    tool_call(1, "vinex_check", json!({"file": "p.vx", "overrides": true})),
                    Duration::from_secs(60),
                );
                let (s, _) = tool_result(&r)?;
                check(
                    s["overrides"].as_array().map_or(0, Vec::len) == 2000
                        && s.get("overrides_omitted").is_none(),
                    || format!("overrides: {}", common::truncate(&raw)),
                )
            },
        },
        Case {
            id: "tools-listed",
            run: |cx| {
                let mut m = cx.session(&[])?;
                let r = m.call(request(1, "tools/list", None));
                read_tools(result_of(&r)?)?;
                let r = m.call(request(2, "tools/list", Some(json!({"_meta": meta()}))));
                read_tools(result_of(&r)?)
            },
        },
    ]
}

/// The reading tools, in order: M5 phase 3's, then M6's.
const READ_TOOLS: [&str; 6] = [
    "vinex_eval",
    "vinex_get",
    "vinex_check",
    "vinex_inputs",
    "vinex_explain",
    "vinex_query",
];

/// `tools/list` lists [`READ_TOOLS`] in order, each with its `inputSchema`
/// (SPEC §15.3), `readOnlyHint` and the envelope `outputSchema`.
fn read_tools(list: &Json) -> Outcome {
    let names = tool_names(list);
    let reading: Vec<&String> = names
        .iter()
        .filter(|n| READ_TOOLS.contains(&n.as_str()))
        .collect();
    check(reading == READ_TOOLS, || format!("tools: {list}"))?;
    let schemas = [
        eval_input_schema(),
        json!({"type": "object",
               "properties": {
                   "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
                   "names": {"type": "array", "items": {"type": "string"}, "minItems": 1,
                             "description": "Values, cells or expressions: \"ltv\", \"customers[2].mrr\", \"ltv * 2\""}},
               "required": ["file", "names"],
               "additionalProperties": false}),
        json!({"type": "object",
               "properties": {
                   "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
                   "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}},
               "required": ["file"],
               "additionalProperties": false}),
        json!({"type": "object",
               "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
               "required": ["file"],
               "additionalProperties": false}),
        json!({"type": "object",
               "properties": {
                   "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
                   "name": {"type": "string", "description": "A value or table cell: \"ltv\", \"customers[2].mrr\""}},
               "required": ["file", "name"],
               "additionalProperties": false}),
        json!({"type": "object",
               "properties": {
                   "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
                   "query": {"type": "string", "description": "A table expression: \"customers where seats > 20 sort by mrr desc select plan, mrr\""}},
               "required": ["file", "query"],
               "additionalProperties": false}),
    ];
    for (name, schema) in READ_TOOLS.iter().zip(schemas) {
        let t = listed(list, name)?;
        check(t["inputSchema"] == schema, || format!("{name}: {t}"))?;
        let a = &t["annotations"];
        check(
            a == &json!({"readOnlyHint": true, "openWorldHint": false}),
            || format!("{name}'s annotations: {t}"),
        )?;
        check(
            t["outputSchema"]["required"] == json!(["schema", "ok", "errors", "warnings"]),
            || format!("{name}'s outputSchema: {t}"),
        )?;
    }
    Ok(())
}

/// The report of a `path` refusal of `file` (SPEC §15.5).
fn path_refusal(file: &str, message: &str) -> Json {
    let hint = "give a path under the root, relative to it or absolute";
    request_error("path", Some(file), message, Some(hint))
}

/// A report whose one error is a request-level error (SPEC §14.3).
fn request_error(code: &str, file: Option<&str>, message: &str, hint: Option<&str>) -> Json {
    json!({"schema": 1, "ok": false, "errors": [{"cause": [], "cause_omitted": 0,
        "code": code, "col": null, "file": file, "hint": hint, "line": null,
        "message": message, "names": [], "severity": "error"}], "warnings": []})
}

/// `vinex_check` on a generated file over MCP: a response under 1 MB
/// whose capped lists keep the CLI's first 1,000 items, the same bytes.
fn capped(m: &mut Mcp, cx: &Cx, file: &str) -> Result<(Json, String), String> {
    let call = tool_call(1, "vinex_check", json!({"file": file}));
    let (r, raw) = m.call_raw_within(call, Duration::from_secs(120));
    let (s, _) = tool_result(&r)?;
    check(raw.len() < 1_000_000, || {
        format!("{} bytes: {}", raw.len(), common::truncate(&raw))
    })?;
    let cli = cx.vinex(&["check", file, "--json"]);
    let j: Json = serde_json::from_str(&cli.stdout).map_err(|e| e.to_string())?;
    // A list's first 1,000 items, each with its own `names` capped.
    let first = |l: &Json| {
        let all = l.as_array().map_or(&[][..], Vec::as_slice);
        let mut kept = all[..all.len().min(1000)].to_vec();
        for d in &mut kept {
            let names = d.get_mut("names").and_then(Json::as_array_mut);
            if let Some(n) = names.filter(|n| n.len() > 1000) {
                let left = n.len() - 1000;
                n.truncate(1000);
                d["names_omitted"] = json!(left);
            }
        }
        Json::from(kept)
    };
    // The MCP wording: a stale annotation's hint names the tool.
    let mcp_hint = format!("call vinex_calc with {{\"file\": {}}}", json!(file));
    for list in ["errors", "warnings"] {
        let mut cli = first(&j[list]);
        for d in cli.as_array_mut().into_iter().flatten() {
            if d["code"] == "stale-annotation" {
                d["hint"] = json!(mcp_hint);
            }
        }
        check(s[list] == cli, || {
            format!(
                "{list} differ from the CLI's: {} / CLI {}",
                common::truncate(&s[list].to_string()),
                common::truncate(&cli.to_string())
            )
        })?;
    }
    check(
        s["files"][0]["changes"] == first(&j["files"][0]["changes"]),
        || "changes differ from the CLI's".into(),
    )?;
    Ok((s, raw))
}

/// A response's `structuredContent` is, byte for byte, the report a CLI
/// run printed.
fn same_report(raw: &str, cli: &Out) -> Outcome {
    let report = cli.stdout.trim_end_matches('\n');
    check(
        !report.is_empty() && raw.contains(&format!("\"structuredContent\":{report},")),
        || format!("CLI {report}\nMCP {raw}"),
    )
}

/// A fenced block of README.md: the closest non-blank line before its
/// fence, its info string (`json`) and its contents.
struct Fenced {
    before: String,
    info: String,
    body: String,
}

/// The fenced code blocks of a Markdown text (indented ones included).
fn fenced_blocks(text: &str) -> Vec<Fenced> {
    let mut out = Vec::new();
    let mut before = String::new();
    let mut block: Option<Fenced> = None;
    for line in text.lines() {
        let fence = line.trim_start().strip_prefix("```");
        match (&mut block, fence) {
            (Some(_), Some(_)) => out.extend(block.take()),
            (Some(b), None) => {
                b.body.push_str(line);
                b.body.push('\n');
            }
            (None, Some(info)) => {
                block = Some(Fenced {
                    before: before.clone(),
                    info: info.trim().to_string(),
                    body: String::new(),
                })
            }
            (None, None) if line.trim().is_empty() => {}
            (None, None) => before = line.to_string(),
        }
    }
    out
}

/// The texts in backticks on a line.
fn backticked(line: &str) -> Vec<&str> {
    line.split('`').skip(1).step_by(2).collect()
}

/// Every string in a JSON value, keys included.
fn strings(j: &Json, out: &mut Vec<String>) {
    match j {
        Json::String(s) => out.push(s.clone()),
        Json::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Json::Object(o) => o.iter().for_each(|(k, v)| {
            out.push(k.clone());
            strings(v, out)
        }),
        _ => {}
    }
}

/// An absolute path: `/…`, `~…` or `C:\…`.
fn absolute(s: &str) -> bool {
    let b = s.as_bytes();
    s.starts_with('/')
        || s.starts_with('~')
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\')
}

/// Drift test 5 (case 27): README.md's client configurations pin the
/// crate's version of @vinexhq/vinex and name a root; a file committed to a project (its
/// name, in backticks on the line before the block, starts with `.`)
/// holds no absolute path.
fn readme_configurations() -> Outcome {
    let readme = std::fs::read_to_string(manifest().join("README.md"))
        .map_err(|e| format!("README.md: {e}"))?;
    for (k, _) in readme.match_indices("vinex@") {
        let v: String = readme[k + 6..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
            .collect();
        let v = v.trim_end_matches('.');
        check(v == VERSION, || format!("vinex@{v} isn't vinex@{VERSION}"))?;
        // The npm package is @vinexhq/vinex: npm refused the unscoped
        // `vinex` (design D8, 2026-12-17).
        check(readme[..k].ends_with("@vinexhq/"), || {
            format!("vinex@{v} isn't @vinexhq/vinex@{VERSION}")
        })?;
    }
    // The tools it names are the tools, all of them.
    for name in tool_like_names(&readme) {
        check(vinex::tools::tool(name).is_some(), || {
            format!("README.md names `{name}`, which isn't a tool")
        })?;
    }
    for t in vinex::tools::TOOLS {
        check(readme.contains(&format!("`{}`", t.name)), || {
            format!("README.md doesn't name `{}`", t.name)
        })?;
    }
    for line in readme.lines().filter(|l| l.contains("claude mcp add")) {
        check(line.contains("--root"), || {
            format!("without --root: {line}")
        })?;
    }
    claude_code_configuration(&readme)?;
    let mut servers = 0;
    for b in fenced_blocks(&readme).iter().filter(|b| b.info == "json") {
        let j: Json = serde_json::from_str(&b.body)
            .map_err(|e| format!("a README json block doesn't parse ({e}):\n{}", b.body))?;
        if let Some(all) = j["mcpServers"].as_object() {
            for (name, server) in all {
                servers += 1;
                let args = server["args"].as_array().cloned().unwrap_or_default();
                check(args.contains(&json!("--root")), || {
                    format!("mcpServers.{name} has no --root in its args:\n{}", b.body)
                })?;
            }
        }
        if backticked(&b.before).iter().any(|p| p.starts_with('.')) {
            let mut all = Vec::new();
            strings(&j, &mut all);
            let found: Vec<&String> = all.iter().filter(|s| absolute(s)).collect();
            check(found.is_empty(), || {
                format!(
                    "an absolute path {found:?} in a project file ({}):\n{}",
                    b.before, b.body
                )
            })?;
        }
    }
    check(servers > 0, || "no mcpServers block in README.md".into())
}

/// README.md's Claude Code section: its one `.mcp.json` block roots the
/// server at plain `.`, the directory Claude Code started in (design §18,
/// 2026-12-17), and its `claude mcp add` runs the same command.
fn claude_code_configuration(readme: &str) -> Outcome {
    let section = readme
        .split_once("\n### Claude Code\n")
        .map(|(_, rest)| rest.split("\n## ").next().unwrap_or(rest))
        .map(|rest| rest.split("\n### ").next().unwrap_or(rest))
        .ok_or_else(|| "README.md has no ### Claude Code".to_string())?;
    let blocks: Vec<Json> = fenced_blocks(section)
        .iter()
        .filter(|b| b.info == "json")
        .map(|b| serde_json::from_str(&b.body).map_err(|e| format!("{e}:\n{}", b.body)))
        .collect::<Result<_, _>>()?;
    check(blocks.len() == 1, || {
        format!("Claude Code has {} json blocks, not 1", blocks.len())
    })?;
    let server = &blocks[0]["mcpServers"]["vinex"];
    let words: Vec<&str> = std::iter::once(&server["command"])
        .chain(server["args"].as_array().into_iter().flatten())
        .map(|w| w.as_str().unwrap_or(""))
        .collect();
    let root = words.windows(2).find(|w| w[0] == "--root").map(|w| w[1]);
    check(root == Some("."), || {
        format!("Claude Code's root is {root:?}, not \".\": {words:?}")
    })?;
    let add: Vec<&str> = section
        .lines()
        .flat_map(backticked)
        .filter(|t| t.starts_with("claude mcp add"))
        .collect();
    check(add.len() == 1, || {
        format!(
            "Claude Code has {} `claude mcp add` lines, not 1",
            add.len()
        )
    })?;
    let runs: Vec<&str> = add[0]
        .split_once(" -- ")
        .map(|(_, run)| run.split_whitespace().collect())
        .unwrap_or_default();
    check(runs == words, || {
        format!("`{}` doesn't run the .mcp.json block's {words:?}", add[0])
    })
}

/// Drift test 5, on its own (case 27 runs it in the acceptance table).
#[test]
fn drift_5_readme_configurations() {
    readme_configurations().unwrap();
}

/// SPEC §15.3's `inputSchema` blocks, in order: each the ```json block
/// that follows (after one blank line) a line `` `vinex_<x>`: ``.
fn spec_input_schemas() -> Result<Vec<(String, Json)>, String> {
    let section = spec_section("### 15.3 Tools")?;
    let lines: Vec<&str> = section.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(name) = line
            .strip_prefix('`')
            .and_then(|l| l.strip_suffix("`:"))
            .filter(|n| n.starts_with("vinex_"))
        else {
            continue;
        };
        if lines.get(i + 1) != Some(&"") || lines.get(i + 2) != Some(&"```json") {
            return Err(format!(
                "SPEC §15.3: `{name}`: is not followed by a ```json block"
            ));
        }
        let body: Vec<&str> = lines[i + 3..]
            .iter()
            .take_while(|l| !l.starts_with("```"))
            .copied()
            .collect();
        let schema = serde_json::from_str(&body.join("\n"))
            .map_err(|e| format!("SPEC §15.3: `{name}`'s block: {e}"))?;
        out.push((name.to_string(), schema));
    }
    let blocks = blocks_fenced(&section, "```json").len();
    if blocks != out.len() {
        return Err(format!(
            "SPEC §15.3 has {blocks} ```json blocks, {} of them after a tool's name",
            out.len()
        ));
    }
    for name in tool_order() {
        let n = out.iter().filter(|(t, _)| t == name).count();
        if n != 1 {
            return Err(format!("SPEC §15.3 has {n} blocks for `{name}`"));
        }
    }
    Ok(out)
}

/// A case directory for a test outside the acceptance table.
fn scratch(id: &'static str) -> Cx {
    Cx {
        dir: case_dir(id),
        limit: NO_HANG,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    }
}

/// Drift test 2: SPEC §15.3's input schemas are `tools/list`'s, for the six
/// tools in order.
#[test]
fn drift_2_spec_schemas_are_tools_lists() {
    let spec = spec_input_schemas().unwrap();
    let names: Vec<&str> = spec.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, tool_order(), "SPEC §15.3's blocks");
    let cx = scratch("drift-2");
    let mut m = cx.session(&[]).unwrap();
    let r = m.call(request(2, "tools/list", None));
    cx.close(m);
    remove_case_dir(&cx.dir);
    let list = result_of(&r).unwrap();
    for (name, schema) in spec {
        let tool = listed(list, &name).unwrap();
        assert_eq!(
            tool["inputSchema"], schema,
            "{name}: SPEC §15.3 against tools/list"
        );
    }
    // The table's "Runs" column is each tool's command.
    let section = spec_section("### 15.3 Tools").unwrap();
    for t in vinex::tools::TOOLS {
        let row = format!("| `{}` | ", t.name);
        let line = section
            .lines()
            .find(|l| l.starts_with(&row))
            .unwrap_or_else(|| panic!("SPEC §15.3's table has no row for `{}`", t.name));
        let runs = backticked(&line[row.len()..]).first().copied();
        assert_eq!(runs, Some(t.cli), "SPEC §15.3's Runs for `{}`", t.name);
    }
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
/// wait timed out. A panic in the case (a line the helper refused, a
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
    // stderr holds only the `serving` line and the `ignored` lines.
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
    let pending = PENDING.contains(&c.id);
    let limit = if pending { PENDING_LIMIT } else { NO_HANG };
    let (mut run, timed_out) = run_case(c, limit);
    if pending && timed_out && matches!(run, Run::Failed(_)) {
        // A case a phase fixed but that is slow isn't left in PENDING
        // unnoticed.
        run = run_case(c, NO_HANG).0;
    }
    if let (true, Run::Failed(e)) = (pending, &run) {
        if std::env::var_os("VINEX_MCP_VERBOSE").is_some() {
            eprintln!("pending case {} fails: {e}\n", c.id);
        }
    }
    verdict(c.id, pending, run)
}

/// `<case>`: `root/pricing.vx`, `outside.vx` and `home/alice/`.
fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-mcp-{}-{id}", std::process::id()));
    remove_case_dir(&dir);
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("home").join("alice")).unwrap();
    std::fs::copy(
        manifest().join("examples/pricing.vx"),
        dir.join("root").join("pricing.vx"),
    )
    .unwrap();
    std::fs::write(
        dir.join("outside.vx"),
        vx(&format!("# {SENTINEL}\nsecret = 42\n")),
    )
    .unwrap();
    dir
}

/// Swaps two directory entries atomically (`renamex_np`, `renameat2`).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn swap(a: &Path, b: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
    let (a, b) = (c(a), c(b));
    // SAFETY: both are valid NUL-terminated paths that outlive the call.
    #[cfg(target_os = "macos")]
    unsafe {
        libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP);
    }
    // SAFETY: as above; AT_FDCWD makes both paths relative to the cwd.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        );
    }
}

/// Makes a file unreadable (mode 000); `false` where that can't be done.
#[cfg(unix)]
fn lock(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    true
}

#[cfg(not(unix))]
fn lock(_: &Path) -> bool {
    false
}

/// Removes a case directory, making locked files removable first.
fn remove_case_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.join("locked.vx");
        if locked.exists() {
            let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600));
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn m5_acceptance() {
    let cases = cases();
    for id in PENDING {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING names unknown case {id}"
        );
    }
    let mut ids: Vec<&str> = cases.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), cases.len(), "case ids repeat");
    // As many cases at a time as there are CPUs: every case at once
    // overloaded CI's runners, and their time bounds failed in turn.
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

/// SPEC.md's section under `heading`, up to the next `## ` or `### `
/// heading outside a fenced block.
fn spec_section(heading: &str) -> Result<String, String> {
    let spec = std::fs::read_to_string(manifest().join("SPEC.md")).map_err(|e| e.to_string())?;
    let mut lines = spec.lines().skip_while(|l| *l != heading);
    lines
        .next()
        .ok_or_else(|| format!("SPEC.md has no `{heading}`"))?;
    let mut out = String::new();
    let mut fenced = false;
    for line in lines {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if !fenced && (line.starts_with("## ") || line.starts_with("### ")) {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    Ok(out)
}

/// The contents of the fenced blocks opened by exactly `fence` in `text`,
/// each its lines joined with `\n` plus a final `\n`.
fn blocks_fenced(text: &str, fence: &str) -> Vec<String> {
    let mut out = Vec::new();
    // `Some(None)`: inside another block; `Some(Some(b))`: inside one kept.
    let mut block: Option<Option<String>> = None;
    for line in text.lines() {
        match &mut block {
            Some(b) if line.starts_with("```") => {
                out.extend(b.take());
                block = None;
            }
            Some(Some(b)) => {
                b.push_str(line);
                b.push('\n');
            }
            Some(None) => {}
            None if line.starts_with("```") => {
                block = Some((line == fence).then(String::new));
            }
            None => {}
        }
    }
    out
}

/// `vinex agent-instructions`' stdout.
fn printed_instructions() -> Result<String, String> {
    let out = common::vinex(["agent-instructions"]).run();
    if out.code != Some(0) {
        return Err(format!("agent-instructions: {}", out.describe()));
    }
    Ok(out.stdout)
}

/// Drift test 1: SPEC §15.7's snippet is what `vinex agent-instructions`
/// prints.
#[test]
fn drift_1_spec_instructions_are_the_commands() {
    let section = spec_section("### 15.7 Agent instructions").unwrap();
    let blocks = blocks_fenced(&section, "```markdown");
    assert_eq!(
        blocks.len(),
        1,
        "SPEC §15.7 needs exactly one ```markdown block, has {}",
        blocks.len()
    );
    assert_eq!(blocks[0], printed_instructions().unwrap());
}

/// Every match of `vinex_[a-z_]+` in `text`.
fn tool_like_names(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (k, _) in text.match_indices("vinex_") {
        let rest = &text[k + 6..];
        let n = rest
            .find(|c: char| !(c.is_ascii_lowercase() || c == '_'))
            .unwrap_or(rest.len());
        if n > 0 {
            out.push(&text[k..k + 6 + n]);
        }
    }
    out
}

/// Drift test 3: the instructions name every tool, and only tools.
#[test]
fn drift_3_instructions_name_the_tools() {
    let text = printed_instructions().unwrap();
    for t in vinex::tools::TOOLS {
        assert!(
            text.contains(&format!("`{}`", t.name)),
            "the instructions don't name `{}`",
            t.name
        );
    }
    for name in tool_like_names(&text) {
        assert!(
            vinex::tools::tool(name).is_some(),
            "the instructions name `{name}`, which isn't a tool"
        );
    }
}

/// Drift test 4: after each tool's first mention (and the tools named with
/// it), before the next tool's, the instructions give its command in
/// parentheses: `` (`vinex <command word>`` or `` (…, `vinex <command word>``.
#[test]
fn drift_4_instructions_give_each_tools_command() {
    let text = printed_instructions().unwrap();
    for t in vinex::tools::TOOLS {
        let word = t.cli.split_whitespace().nth(1).unwrap();
        let at = text
            .find(&format!("`{}`", t.name))
            .unwrap_or_else(|| panic!("the instructions don't name `{}`", t.name));
        let mut after = &text[at + t.name.len() + 2..];
        // Tools named together share one parenthesis:
        // `` `vinex_add` and `vinex_delete` (`vinex add`, `vinex delete`) ``.
        while let Some(rest) = after
            .strip_prefix(" and `vinex_")
            .or_else(|| after.strip_prefix(", `vinex_"))
        {
            after = &rest[rest.find('`').map_or(rest.len(), |i| i + 1)..];
        }
        let span = &after[..after.find("`vinex_").unwrap_or(after.len())];
        let group = span.find("(`vinex ").map_or("", |i| &span[i..]);
        let group = &group[..group.find(')').map_or(group.len(), |i| i + 1)];
        assert!(
            group.contains(&format!("`vinex {word}")),
            "`{}` isn't followed by (`vinex {word}…`) before the next tool: {span:?}",
            t.name
        );
    }
}

/// The validator `Mcp` checks every line with: MCP's own schemas.
#[test]
fn mcp_validator_rejects_a_null_id() {
    use common::mcp_schema::check_response;
    let null_id = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "x"}});
    let no_id = json!({"jsonrpc": "2.0", "error": {"code": -32600, "message": "x"}});
    for revision in ["2025-11-25", MODERN] {
        assert!(
            check_response(revision, None, &null_id).is_err(),
            "{revision}"
        );
        check_response(revision, None, &no_id).unwrap();
    }
    assert!(check_response("2025-06-18", None, &no_id).is_err());
    let mut discover = json!({"jsonrpc": "2.0", "id": 1, "result": {
        "resultType": "complete", "supportedVersions": [MODERN],
        "capabilities": {"tools": {}}, "instructions": "x",
        "ttlMs": 3600000, "cacheScope": "public",
        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "vinex", "version": VERSION}}}});
    check_response(MODERN, Some("server/discover"), &discover).unwrap();
    discover["result"].as_object_mut().unwrap().remove("ttlMs");
    assert!(check_response(MODERN, Some("server/discover"), &discover).is_err());
}

#[test]
fn a_crash_fails_the_test_even_in_a_pending_case() {
    let crash = || Run::Crashed("vinex [\"mcp\"] crashed".into());
    assert!(verdict("9", true, crash()).is_err());
    assert!(verdict("9", false, crash()).is_err());
    assert!(verdict("9", true, Run::Failed("no".into())).is_ok());
    assert!(verdict("9", true, Run::Passed).is_err());
    assert!(verdict("9", false, Run::Passed).is_ok());
}
