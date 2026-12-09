//! M1b acceptance test ("evaluator rewrite"): every case from
//! `plans/m1b-evaluator.md` §8, driven through the real binary.
//!
//! Same pattern as `tests/safety.rs`: cases not yet delivered are listed in
//! `PENDING`, and the test asserts that every delivered case passes and that
//! every pending case **still fails**, so a phase that makes a case pass must
//! move it out of `PENDING`. Pending cases that could exhaust the stack or
//! memory today are `unsafe_while_pending` and are not run until delivered.

use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Case ids not yet delivered. M1b is done when this is empty.
const PENDING: &[&str] = &[];

/// "No hang": a delivered case's commands each finish within this (debug build).
const NO_HANG: Duration = Duration::from_secs(30);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(5);

const PRAGMA: &str = "# vinex 0.1\n";

enum Done {
    Passed,
    /// The case doesn't apply here (e.g. no way to measure memory).
    NotApplicable,
}

type Outcome = Result<Done, String>;

struct Case {
    id: &'static str,
    unsafe_while_pending: bool,
    run: fn(&Cx) -> Outcome,
}

struct Cx {
    dir: PathBuf,
    limit: Duration,
    crashes: RefCell<Vec<String>>,
    timed_out: Cell<bool>,
}

struct Out {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    timed_out: bool,
}

impl Out {
    /// A panic, a stack overflow, or an exit that isn't one of vinex's codes
    /// (§14.4: 0–3), e.g. killed by a signal.
    fn crashed(&self) -> bool {
        !matches!(self.code, Some(0..=3))
            || self.stderr.lines().any(|l| {
                l.starts_with("thread '")
                    && (l.contains(" panicked at ") || l.contains(" has overflowed its stack"))
            })
    }

    fn all(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }

    fn describe(&self) -> String {
        format!(
            "exit {:?}{}\n--- stdout\n{}\n--- stderr\n{}",
            self.code,
            if self.timed_out { " (timed out)" } else { "" },
            truncate(&self.stdout),
            truncate(&self.stderr)
        )
    }

    fn exit(&self, code: i32) -> Result<&Self, String> {
        if self.timed_out || self.code != Some(code) {
            return Err(format!("expected exit {code}, got {}", self.describe()));
        }
        Ok(self)
    }

    fn stderr_has(&self, needle: &str) -> Result<&Self, String> {
        if !self.stderr.contains(needle) {
            return Err(format!("stderr lacks `{needle}`: {}", self.describe()));
        }
        Ok(self)
    }

    fn all_has(&self, needle: &str) -> Result<&Self, String> {
        if !self.all().contains(needle) {
            return Err(format!("output lacks `{needle}`: {}", self.describe()));
        }
        Ok(self)
    }

    fn all_lacks(&self, needle: &str) -> Result<&Self, String> {
        if self.all().contains(needle) {
            return Err(format!("output contains `{needle}`: {}", self.describe()));
        }
        Ok(self)
    }

    fn json(&self) -> Result<Json, String> {
        serde_json::from_str(&self.stdout)
            .map_err(|e| format!("stdout is not JSON ({e}): {}", self.describe()))
    }
}

fn truncate(s: &str) -> String {
    if s.len() <= 2000 {
        return s.to_string();
    }
    let mut end = 2000;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… ({} bytes)", &s[..end], s.len())
}

fn check(cond: bool, msg: impl FnOnce() -> String) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg())
    }
}

impl Cx {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn write(&self, name: &str, contents: &str) {
        std::fs::write(self.path(name), contents).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_else(|e| format!("<unreadable: {e}>"))
    }

    fn unchanged(&self, name: &str, before: &str) -> Result<(), String> {
        let now = self.read(name);
        check(now == before, || {
            format!("{name} changed:\n--- expected\n{before}\n--- actual\n{now}")
        })
    }

    /// Runs the binary in the case directory, killing it after `self.limit`.
    fn vinex(&self, args: &[&str]) -> Out {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vinex"))
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn vinex");
        let drain = |mut r: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = r.read_to_end(&mut buf);
                String::from_utf8_lossy(&buf).into_owned()
            })
        };
        let out = drain(Box::new(child.stdout.take().unwrap()));
        let err = drain(Box::new(child.stderr.take().unwrap()));
        let start = Instant::now();
        let mut timed_out = false;
        let status = loop {
            if let Some(s) = child.try_wait().expect("wait for vinex") {
                break Some(s);
            }
            if start.elapsed() > self.limit {
                let _ = child.kill();
                let _ = child.wait();
                timed_out = true;
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let out = Out {
            code: status.and_then(|s| s.code()),
            stdout: out.join().unwrap(),
            stderr: err.join().unwrap(),
            timed_out,
        };
        if out.timed_out {
            self.timed_out.set(true);
        } else if out.crashed() {
            self.crashes
                .borrow_mut()
                .push(format!("vinex {args:?} crashed: {}", out.describe()));
        }
        out
    }

    /// `vinex get file names… --json`: the value objects, by name.
    fn get(&self, file: &str, names: &[&str]) -> Result<Json, String> {
        let mut args = vec!["get", file];
        args.extend(names);
        args.push("--json");
        let out = self.vinex(&args);
        check(!out.timed_out && matches!(out.code, Some(0 | 1)), || {
            format!("get {names:?}: {}", out.describe())
        })?;
        Ok(out.json()?["values"].clone())
    }

    /// Each of `names` displays as expected, whichever order they're asked in
    /// (`names` in the given order and reversed).
    fn displays(&self, file: &str, expected: &[(&str, &str)]) -> Result<(), String> {
        let mut names: Vec<&str> = expected.iter().map(|(n, _)| *n).collect();
        for _ in 0..2 {
            let values = self.get(file, &names)?;
            for (name, shown) in expected {
                let got = values[*name]["display"].as_str().unwrap_or_default();
                check(got == *shown, || {
                    format!("get {names:?}: `{name}` is `{got}`, expected `{shown}`: {values}")
                })?;
            }
            names.reverse();
        }
        Ok(())
    }

    /// `vinex check file --json`: exit code and the report of the file.
    fn check_json(&self, file: &str) -> Result<(i32, Json), String> {
        let out = self.vinex(&["check", file, "--json"]);
        let code = out
            .code
            .filter(|c| (0..=1).contains(c) && !out.timed_out)
            .ok_or_else(|| format!("check {file}: {}", out.describe()))?;
        Ok((code, out.json()?["files"][0].clone()))
    }

    /// `check` passes with no errors and no warnings.
    fn check_clean(&self, file: &str) -> Result<(), String> {
        let (code, report) = self.check_json(file)?;
        check(
            code == 0
                && diags(&report, "errors").is_empty()
                && diags(&report, "warnings").is_empty(),
            || format!("check {file} is not clean: exit {code}, {report}"),
        )
    }
}

fn diags(report: &Json, kind: &str) -> Vec<Json> {
    report[kind].as_array().cloned().unwrap_or_default()
}

fn with_code(report: &Json, kind: &str, code: &str) -> Vec<Json> {
    diags(report, kind)
        .into_iter()
        .filter(|d| d["code"] == code)
        .collect()
}

/// A diagnostic `code` at `line`:`col`.
fn diag_at(report: &Json, kind: &str, code: &str, line: u64, col: u64) -> Result<(), String> {
    check(
        with_code(report, kind, code)
            .iter()
            .any(|d| d["line"] == line && d["col"] == col),
        || format!("no {kind} `{code}` at {line}:{col}: {report}"),
    )
}

fn is_cycle(v: &Json) -> bool {
    v["type"] == "error" && v["code"] == "cycle"
}

fn table(header: &str, rows: impl IntoIterator<Item = String>) -> String {
    let cols = header.matches('|').count() - 1;
    let mut s = format!("{header}\n|{}\n", " - |".repeat(cols));
    for r in rows {
        s.push_str(&r);
        s.push('\n');
    }
    s
}

/// Runs vinex on `file` while sampling its peak resident memory, in MB.
/// `None` where it can't be measured.
fn peak_rss_mb(cx: &Cx, args: &[&str]) -> Option<(Out, u64)> {
    if cfg!(target_os = "macos") {
        // BSD `time -l` reports the maximum resident set size in bytes.
        let mut full = vec![env!("CARGO_BIN_EXE_vinex")];
        full.extend(args);
        let out = Command::new("/usr/bin/time")
            .arg("-l")
            .args(&full)
            .current_dir(&cx.dir)
            .output()
            .ok()?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let bytes: u64 = stderr
            .lines()
            .find(|l| l.contains("maximum resident set size"))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        let o = Out {
            code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr,
            timed_out: false,
        };
        return Some((o, bytes / 1_000_000));
    }
    if cfg!(target_os = "linux") {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vinex"))
            .args(args)
            .current_dir(&cx.dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let status = format!("/proc/{}/status", child.id());
        let mut peak_kb = 0u64;
        let code = loop {
            if let Ok(s) = std::fs::read_to_string(&status) {
                if let Some(kb) = s
                    .lines()
                    .find(|l| l.starts_with("VmHWM:"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|n| n.parse().ok())
                {
                    peak_kb = peak_kb.max(kb);
                }
            }
            if let Some(s) = child.try_wait().ok()? {
                break s.code();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let o = Out {
            code,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: false,
        };
        return Some((o, peak_kb / 1000));
    }
    None
}

/// The `n`-term chain `1+1+…+1`.
fn chain(n: usize) -> String {
    let mut s = "1+".repeat(n - 1);
    s.push('1');
    s
}

/// `a` evaluates to `!cycle` in `file`, in both orders with `b`.
fn both_cycle(cx: &Cx, file: &str, a: &str, b: &str) -> Result<(), String> {
    for names in [[a, b], [b, a]] {
        let v = cx.get(file, &names)?;
        for n in names {
            check(is_cycle(&v[n]), || {
                format!("{file}: get {names:?}: `{n}` should be !cycle: {v}")
            })?;
        }
    }
    Ok(())
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            // Today: a stack overflow after exhausting a 1 GB stack.
            unsafe_while_pending: true,
            run: |cx| {
                cx.write("chain.vx", &format!("{PRAGMA}x = {}\n", chain(1_000_000)));
                cx.displays("chain.vx", &[("x", "1,000,000")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "2",
            unsafe_while_pending: true,
            run: |cx| {
                let rows = (0..100_000).map(|_| "| 1 | |".to_string());
                let t = table("| a | run = prev(run) ?? 0 + a |", rows);
                cx.write("run.vx", &format!("{PRAGMA}table t\n{t}"));
                cx.displays("run.vx", &[("t[-1].run", "100,000")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "3",
            // Today: a stack overflow after exhausting a 1 GB stack.
            unsafe_while_pending: true,
            run: |cx| {
                let mut s = format!("{PRAGMA}grid g\n  B1: 1\n");
                for n in 2..=100_000 {
                    s.push_str(&format!("  B{n}: = B{} + 1\n", n - 1));
                }
                cx.write("grid.vx", &s);
                cx.displays("grid.vx", &[("g.B100000", "100,000")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "4",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("c.vx", &format!("{PRAGMA}a = IFERROR(b, 0)\nb = a + 1\n"));
                both_cycle(cx, "c.vx", "a", "b")?;
                let (code, report) = cx.check_json("c.vx")?;
                let cycles = with_code(&report, "errors", "cycle");
                check(code == 1 && cycles.len() == 1, || {
                    format!("expected exit 1 and one cycle error: {report}")
                })?;
                diag_at(&report, "errors", "cycle", 2, 5)?;
                let msg = cycles[0]["message"].as_str().unwrap_or_default();
                check(msg.contains("a → b → a"), || {
                    format!("the path should be a → b → a: {msg}")
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "5",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "f.vx",
                    &format!("{PRAGMA}use_b = false\na = IF(use_b, b, 1)\nb = a + 1\n"),
                );
                cx.displays("f.vx", &[("a", "1"), ("b", "2")])?;
                cx.check_clean("f.vx")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "6",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table(
                    "| k | a = IF(row() == 1, t[3].b, 1) | b = IF(row() == 3, 7, a) |",
                    (1..=3).map(|k| format!("| {k} | | |")),
                );
                cx.write(
                    "warm.vx",
                    &format!("{PRAGMA}table t\n{t}x = t[1].a\ny = t[1].b\n"),
                );
                cx.displays("warm.vx", &[("x", "7"), ("y", "7")])?;
                cx.check_clean("warm.vx")?;
                let out = cx.vinex(&["calc", "warm.vx"]);
                out.exit(0)?;
                check(!cx.read("warm.vx").contains("cycle"), || {
                    format!("calc wrote a cycle: {}", cx.read("warm.vx"))
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "7",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "fn.vx",
                    &format!("{PRAGMA}fn f(x) = IF(x > 0, x + a, 0)\nb = f(1)\na = f(0)\n"),
                );
                cx.displays("fn.vx", &[("a", "0"), ("b", "1")])?;
                cx.check_clean("fn.vx")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "7b",
            unsafe_while_pending: false,
            run: |cx| {
                for (i, p) in [
                    "IFERROR((1/0) & q, 7)",
                    "IF(ISNUMBER(q), 1, 2)",
                    "COUNT([q, 1])",
                ]
                .iter()
                .enumerate()
                {
                    let file = format!("p{i}.vx");
                    cx.write(&file, &format!("{PRAGMA}p = {p}\nq = p + 1\n"));
                    both_cycle(cx, &file, "p", "q")?;
                }
                Ok(Done::Passed)
            },
        },
        Case {
            id: "8",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "rec.vx",
                    &format!("{PRAGMA}fn f(n) = f(n - 1) + 1\nx = f(3)\n"),
                );
                let v = cx.get("rec.vx", &["x"])?;
                check(is_cycle(&v["x"]), || format!("x should be !cycle: {v}"))?;
                let msg = v["x"]["message"].as_str().unwrap_or_default();
                check(msg.contains("f → f"), || {
                    format!("the path should be f → f: {msg}")
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "9",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table(
                    "| a | run = prev(run) ?? 0 + a | share = a / SUM(t.a) | top = (t sort by a desc)[1].a |",
                    ["| 1 | | | |".to_string(), "| 2 | | | |".to_string()],
                );
                let s = table(
                    "| v | bigger = ROWS(s where v > 1) |",
                    ["| 1 | |".to_string(), "| 2 | |".to_string()],
                );
                // Readers of the whole table (phase 2 review N6).
                let readers = "y = ROWS(t)\nz = ROWS(t where a > 1)\n";
                cx.write(
                    "ts.vx",
                    &format!("{PRAGMA}{readers}table t\n{t}\ntable s\n{s}"),
                );
                let expected = [
                    ("t.run", "[1, 3]"),
                    ("t.share", "[0.333333, 0.666667]"),
                    ("t.top", "[2, 2]"),
                    ("s.bigger", "[1, 1]"),
                    ("t[2].run", "3"),
                    ("t[1].top", "2"),
                    ("s[2].bigger", "1"),
                    ("y", "2"),
                    ("z", "1"),
                ];
                // Every column first, then cells before columns.
                for first in 0..expected.len() {
                    let mut order = expected.to_vec();
                    order.rotate_left(first);
                    cx.displays("ts.vx", &order)?;
                }
                cx.check_clean("ts.vx")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "9b",
            unsafe_while_pending: false,
            run: |cx| {
                // A column holding its own table: no cell reads itself, so no
                // cycle; one that counts its table's cells does (phase 3
                // review B1: reading cells walked nested tables `rows^256`).
                let t = table("| a | c = t |", ["| 1 | |", "| 2 | |"].map(String::from));
                let u = table("| a | d = COUNT(u) |", ["| 1 | |"].map(String::from));
                cx.write(
                    "self.vx",
                    &format!("{PRAGMA}table t\n{t}\ntable u\n{u}\nx = ROWS(t)\ny = SUM(t.a)\n"),
                );
                let start = Instant::now();
                cx.displays(
                    "self.vx",
                    &[
                        ("x", "2"),
                        ("y", "3"),
                        ("t.c", "[table (2 rows), table (2 rows)]"),
                    ],
                )?;
                let v = cx.get("self.vx", &["u[1].d"])?;
                check(is_cycle(&v["u[1].d"]), || {
                    format!("u[1].d should be !cycle: {v}")
                })?;
                let json = cx.vinex(&["get", "self.vx", "t", "--json"]);
                json.exit(0)?;
                let c = &json.json()?["values"]["t"]["rows"][0][1];
                check(
                    c["truncated"] == true && c["display"] == "table (2 rows)",
                    || format!("a table in a cell is shown short: {c}"),
                )?;
                cx.vinex(&["get", "self.vx", "t"])
                    .exit(0)?
                    .all_has("|   1 | table (2 rows) |")?;
                cx.vinex(&["check", "self.vx"]).exit(1)?;
                check(start.elapsed() < Duration::from_secs(10), || {
                    format!("took {:?}", start.elapsed())
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "9c",
            unsafe_while_pending: false,
            run: |cx| {
                // Lists sharing their items: each is walked once (review B1).
                let mut s = format!("{PRAGMA}v0 = 1\n");
                for i in 1..=40 {
                    s.push_str(&format!("v{i} = [v{}, v{}]\n", i - 1, i - 1));
                }
                cx.write("dag.vx", &s);
                let start = Instant::now();
                for (expr, shown) in [
                    ("COUNT(v40)", "0"),
                    ("ROWS(v40)", "2"),
                    ("XLOOKUP(1, [1], [1, v40])", "1"),
                    ("LEN(\"\" & ROWS(v40))", "1"),
                ] {
                    cx.vinex(&["eval", "-f", "dag.vx", expr])
                        .exit(0)?
                        .all_has(shown)?;
                }
                check(start.elapsed() < Duration::from_secs(10), || {
                    format!("took {:?}", start.elapsed())
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "10",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table(
                    "| k | a = IFERROR(t[3 - row()].a + row(), 0) |",
                    ["| 1 | |".to_string(), "| 2 | |".to_string()],
                );
                cx.write("x.vx", &format!("{PRAGMA}table t\n{t}"));
                both_cycle(cx, "x.vx", "t[1].a", "t[2].a")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "11",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "u.vx",
                    &format!("{PRAGMA}x = IF(false, nosuch, 1)\ny = IFERROR(nosuch, 0)\n"),
                );
                let (code, report) = cx.check_json("u.vx")?;
                check(code == 1, || format!("check should fail: {report}"))?;
                diag_at(&report, "errors", "unknown-name", 2, 15)?;
                diag_at(&report, "errors", "unknown-name", 3, 13)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "12",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table(
                    "| seats |",
                    ["| 10 |", "| 25 |", "| 30 |"].map(String::from),
                );
                cx.write(
                    "big.vx",
                    &format!(
                        "{PRAGMA}n = 1000\nfn big(tab, n) = ROWS(tab where seats > n)\n\
                         table t\n{t}\nx = big(t, 20)\n"
                    ),
                );
                cx.displays("big.vx", &[("x", "2")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "13",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table(
                    "| customer | amount | customer_total = SUM((orders where customer == @customer).amount) |",
                    ["| a | 1 | |", "| a | 2 | |", "| b | 4 | |"].map(String::from),
                );
                cx.write("o.vx", &format!("{PRAGMA}table orders\n{t}"));
                cx.displays("o.vx", &[("orders.customer_total", "[3, 3, 4]")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "14",
            unsafe_while_pending: false,
            run: |cx| {
                let c = table("| id |", ["| 1 |", "| 2 |", "| 3 |"].map(String::from));
                let o = table("| customer |", ["| 1 |", "| 3 |"].map(String::from));
                cx.write(
                    "a.vx",
                    &format!(
                        "{PRAGMA}table customers\n{c}\ntable orders\n{o}\n\
                         active = customers where ROWS(orders where customer == id) > 0\n"
                    ),
                );
                cx.displays("a.vx", &[("active.id", "[1, 3]")])?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "15",
            unsafe_while_pending: false,
            run: |cx| {
                // Also where it is never evaluated: a function body and an
                // untaken branch, and a row condition with no row around it.
                cx.write(
                    "at.vx",
                    &format!(
                        "{PRAGMA}y = 1\nx = @y + 1\nfn f(t) = t where a > @y\n\
                         w = IF(false, @y, 1)\n"
                    ),
                );
                let (code, report) = cx.check_json("at.vx")?;
                check(code == 1, || format!("check should fail: {report}"))?;
                for (line, col) in [(3, 5), (4, 23), (5, 15)] {
                    diag_at(&report, "errors", "parse", line, col)?;
                }
                cx.vinex(&["check", "at.vx"])
                    .exit(1)?
                    .all_has("error[parse]: `@y` has no enclosing row")?
                    .all_has("in a nested `where`; here, write `y`")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "16",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table("| n |", ["| 1 |", "| 4 |", "| 5 |"].map(String::from));
                cx.write(
                    "sh.vx",
                    &format!("{PRAGMA}n = 5\ntable t\n{t}\nx = ROWS(t where n > 3)\n"),
                );
                let (_, report) = cx.check_json("sh.vx")?;
                diag_at(&report, "warnings", "shadowed-name", 10, 18)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "17",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table("| a | c = c + 1 |", (1..=20).map(|k| format!("| {k} | |")));
                cx.write("cc.vx", &format!("{PRAGMA}table t\n{t}"));
                let (code, report) = cx.check_json("cc.vx")?;
                let cycles = with_code(&report, "errors", "cycle");
                check(code == 1 && cycles.len() == 1, || {
                    format!("expected exactly one cycle error: {report}")
                })?;
                cx.vinex(&["check", "cc.vx"])
                    .exit(1)?
                    .all_has("affects 20 cells")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "18",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table("| a |", (0..2000).map(|_| "| 1 |".to_string()));
                let before = format!("{PRAGMA}table t\n{t}\ns = SUM(t.a)\n");
                cx.write("s.vx", &before);
                cx.vinex(&["calc", "s.vx", "--max-steps", "1000"])
                    .exit(2)?
                    .stderr_has("error[resource]")?;
                cx.unchanged("s.vx", &before)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "19",
            unsafe_while_pending: false,
            run: |cx| {
                let t = table("| a |", (0..2000).map(|_| "| 1 |".to_string()));
                let a = format!("{PRAGMA}table t\n{t}\ns = SUM(t.a)\n");
                cx.write("a.vx", &a);
                cx.write("b.vx", &format!("{PRAGMA}x = 1 + 1\n"));
                cx.vinex(&["calc", "a.vx", "b.vx", "--max-steps", "1000"])
                    .exit(2)?
                    .stderr_has("error[resource]")?
                    .stderr_has("a.vx")?;
                cx.unchanged("a.vx", &a)?;
                cx.unchanged("b.vx", &format!("{PRAGMA}x = 1 + 1  # => 2\n"))?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "20",
            // Identical large literals are kept once: the file needs about
            // 21 MB, so 10M is exceeded (design §8 said 50M, for one copy
            // per declaration).
            unsafe_while_pending: true,
            run: |cx| {
                let mut s = PRAGMA.to_string();
                for i in 0..20_000 {
                    s.push_str(&format!("v{i} = 1e10000\n"));
                }
                cx.write("m.vx", &s);
                cx.vinex(&["check", "m.vx", "--max-memory", "10M"])
                    .exit(2)?
                    .stderr_has("error[resource]")?;
                let Some((out, mb)) = peak_rss_mb(cx, &["check", "m.vx"]) else {
                    return Ok(Done::NotApplicable);
                };
                out.exit(0)?;
                check(mb < 100, || format!("check peaked at {mb} MB"))?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "21",
            unsafe_while_pending: false,
            run: |cx| {
                let body = deepest_values();
                cx.write("deep.vx", &deepest_files()[0].0);
                let names: Vec<&str> = body.iter().map(|(n, _, _)| *n).collect();
                let values = cx.get("deep.vx", &names)?;
                for (name, _, shown) in &body {
                    let v = &values[*name];
                    check(v["type"] != "error", || format!("`{name}` failed: {v}"))?;
                    check(v["display"] == *shown, || format!("`{name}`: {v}"))?;
                }
                cx.displays("deep.vx", &[("y", "1"), ("t[1].c", "true")])?;
                cx.write("deep.md", &deepest_files()[3].0);
                cx.displays("deep.md", &[("y", "1"), ("t[1].c", "true")])?;
                // `calc` writes the results; `set` reads the file back.
                cx.vinex(&["calc", "deep.md"]).exit(0)?;
                cx.vinex(&["calc", "--check", "deep.md"]).exit(0)?;
                cx.vinex(&["set", "deep.md", "l1=[2]", "--get", "o"])
                    .exit(1)?;
                cx.vinex(&["set", "deep.md", "t[1].a=1", "--write"])
                    .exit(0)?;
                // Too deep for JSON readers: read the text output.
                cx.write("list.vx", &deepest_files()[1].0);
                cx.vinex(&["get", "list.vx", "l"])
                    .exit(0)?
                    .all_has(&nest("[", "1", "]"))?;
                // Values nested across declarations go deeper than any
                // expression: they show 256 levels (phase 2 review N4).
                cx.write("nest.vx", &deepest_files()[2].0);
                cx.vinex(&["get", "nest.vx", "v49999"])
                    .exit(0)?
                    .all_has(&nest("[", "…", "]"))?;
                let json = cx.vinex(&["get", "nest.vx", "v49999", "--json"]);
                json.exit(0)?
                    .all_has(r#""display":"…","truncated":true,"type":"list""#)?;
                cx.vinex(&["check", "nest.vx"]).exit(0)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "22",
            unsafe_while_pending: false,
            run: |cx| {
                // The unit, CLI and safety suites guard the rest of case 22.
                let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("SPEC.md");
                let spec = spec.to_string_lossy().into_owned();
                cx.vinex(&["calc", "--check", &spec])
                    .exit(0)
                    .map_err(|e| format!("calc --check SPEC.md: {e}"))?
                    .all_lacks("error[")?;
                Ok(Done::Passed)
            },
        },
    ]
}

/// `open` and `close` around `inner`, as deep as an expression may nest.
fn nest(open: &str, inner: &str, close: &str) -> String {
    let n = 256;
    format!("{}{inner}{}", open.repeat(n), close.repeat(n))
}

/// Values nested as deep as allowed, in every way an expression nests, and
/// how they display.
fn deepest_values() -> Vec<(&'static str, String, &'static str)> {
    vec![
        ("p", nest("(", "1", ")"), "1"),
        ("c", nest("ABS(", "1", ")"), "1"),
        ("i", nest("IF(true, ", "1", ", 0)"), "1"),
        ("e", nest("IFERROR(", "1", ", 0)"), "1"),
        ("u", format!("{}1", "-".repeat(256)), "1"),
        ("w", format!("{}1", "1^".repeat(255)), "1"),
        ("x", nest("[1][", "1", "]"), "1"),
        ("r", nest("ROWS(t where ", "true", ") > 0"), "true"),
        ("o", nest("XLOOKUP(", "1", ", l1, l1)"), "1"),
        ("s", nest("(", "t", " sort by a)"), "table (1 row)"),
        ("q", nest("(blank ?? ", "1", ")"), "1"),
        ("k", nest("(\"\" & ", "\"x\"", ")"), "\"x\""),
        ("n", format!("{}true", "not ".repeat(256)), "true"),
    ]
}

/// The deepest files the CLI must handle: [`deepest_values`] with a
/// function and a table whose columns nest parentheses and `where` with
/// `@` 256 deep; a list literal nested 256 deep; 50,000 values each
/// holding the one before; and the first again as a Markdown file.
fn deepest_files() -> [(String, bool); 4] {
    let mut deep = PRAGMA.to_string();
    deep.push_str("l1 = [1]\n");
    for (name, expr, _) in deepest_values() {
        deep.push_str(&format!("{name} = {expr}\n"));
    }
    deep.push_str(&format!("fn f(q) = {}\ny = f(1)\n", nest("(", "q", ")")));
    deep.push_str(&format!(
        "table t\n| a | b = {} | c = {} |\n| - | - | - |\n| 1 | | |\n",
        nest("(", "a", ")"),
        nest("ROWS(t where a == @a and ", "true", ") > 0")
    ));
    let mut values = format!("{PRAGMA}v0 = 1\n");
    for i in 1..50_000 {
        values.push_str(&format!("v{i} = [v{}]\n", i - 1));
    }
    let list = format!("{PRAGMA}l = {}\n", nest("[", "1", "]"));
    let markdown = format!("# Deep\n\n```vinex\n{}```\n", &deep[PRAGMA.len()..]);
    [
        (deep, false),
        (list, false),
        (values, false),
        (markdown, true),
    ]
}

/// What `check`, `get --json`, `calc` (writing its results) and `set`
/// (reading the written file back) do with the deepest files, in this
/// process.
fn deepest_work() {
    for (text, markdown) in deepest_files() {
        let file = vinex::files::from_text(Path::new("deep"), &text, markdown);
        let mut edits = Vec::new();
        let mut before = Vec::new();
        for unit in &file.units {
            let doc = vinex::doc::parse_doc(&unit.lines);
            let ev = vinex::eval::Evaluator::new(&doc);
            let analysis = vinex::report::analyze(&doc, &ev, markdown);
            assert!(analysis.diags.is_empty(), "{:?}", analysis.diags);
            edits.extend(analysis.edits);
            for i in doc.values.len().saturating_sub(10)..doc.values.len() {
                let json = ev.json(&ev.value(i));
                before.push(serde_json::to_string(&json).expect("JSON"));
            }
            for t in 0..doc.tables.len() {
                let json = ev.json(&ev.table(t));
                before.push(serde_json::to_string(&json).expect("JSON"));
            }
        }
        // The written file reads back as the same values.
        let written = vinex::files::apply(&file, &edits).expect("calc's edits apply");
        let file = vinex::files::from_text(Path::new("deep"), &written, markdown);
        let mut after = Vec::new();
        for unit in &file.units {
            let doc = vinex::doc::parse_doc(&unit.lines);
            let ev = vinex::eval::Evaluator::new(&doc);
            for i in doc.values.len().saturating_sub(10)..doc.values.len() {
                after.push(serde_json::to_string(&ev.json(&ev.value(i))).expect("JSON"));
            }
            for t in 0..doc.tables.len() {
                after.push(serde_json::to_string(&ev.json(&ev.table(t))).expect("JSON"));
            }
        }
        assert!(before == after, "the written file reads back differently");
    }
}

/// The CLI's worker thread has a fixed stack (design §3.3): the deepest
/// files must fit in half of it, in a debug build, on every OS CI runs.
/// A child process does the work, so an overflow fails this test instead
/// of aborting the others. `VINEX_TEST_STACK_KB` sets the child's stack
/// (to measure what the work needs: the smallest size that passes).
#[test]
fn the_deepest_files_need_at_most_half_the_cli_stack() {
    if let Some(kb) = std::env::var_os("VINEX_TEST_STACK_KB") {
        let kb: usize = kb.to_str().and_then(|s| s.parse().ok()).expect("a size");
        let worker = std::thread::Builder::new()
            .stack_size(kb << 10)
            .spawn(deepest_work)
            .expect("start the worker");
        worker.join().expect("the deepest work");
        return;
    }
    let half = vinex::STACK_SIZE / 2;
    let out = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "the_deepest_files_need_at_most_half_the_cli_stack",
            "--exact",
            "--nocapture",
        ])
        .env("VINEX_TEST_STACK_KB", (half >> 10).to_string())
        .output()
        .expect("run the child");
    assert!(
        out.status.success(),
        "the deepest files don't fit in half the CLI stack ({} MB): {}",
        half >> 20,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn run_case(c: &Case, limit: Duration) -> (Outcome, bool) {
    let cx = Cx {
        dir: case_dir(c.id),
        limit,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let mut outcome = (c.run)(&cx);
    let _ = std::fs::remove_dir_all(&cx.dir);
    let crashes = cx.crashes.take();
    if !crashes.is_empty() {
        outcome = Err(crashes.join("\n\n"));
    }
    (outcome, cx.timed_out.get())
}

fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-evaluator-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn m1b_acceptance() {
    let cases = cases();
    for id in PENDING {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING names unknown case {id}"
        );
    }
    let results: Vec<Result<(), String>> = std::thread::scope(|s| {
        let handles: Vec<_> = cases
            .iter()
            .filter(|c| !(PENDING.contains(&c.id) && c.unsafe_while_pending))
            .map(|c| {
                s.spawn(move || {
                    let pending = PENDING.contains(&c.id);
                    let limit = if pending { PENDING_LIMIT } else { NO_HANG };
                    let (mut outcome, timed_out) = run_case(c, limit);
                    let rerun = pending && outcome.is_err() && timed_out;
                    if rerun {
                        outcome = run_case(c, NO_HANG).0;
                    }
                    if let (true, Err(e)) = (pending, &outcome) {
                        if std::env::var_os("VINEX_EVALUATOR_VERBOSE").is_some() {
                            eprintln!("pending case {} fails: {e}\n", c.id);
                        }
                    }
                    match (pending, outcome) {
                        (_, Ok(Done::NotApplicable)) => Ok(()),
                        (false, Ok(Done::Passed)) => Ok(()),
                        (false, Err(e)) => Err(format!("case {} fails: {e}", c.id)),
                        (true, Ok(Done::Passed)) => {
                            Err(format!("case {} now passes — remove it from PENDING", c.id))
                        }
                        (true, Err(_)) => Ok(()),
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let failures: Vec<String> = results.into_iter().filter_map(|r| r.err()).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

/// Running out of a resource stops the work on the file (phase 5 review
/// B1): a lower memory limit uses less memory than none, and a step limit
/// takes less time than the whole work.
#[test]
fn running_out_of_a_resource_stops_the_work_at_once() {
    let cx = Cx {
        dir: case_dir("stop"),
        limit: NO_HANG,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let rows = (0..200_000).map(|i| format!("| {} |  |", i % 97 + 1));
    let t = table("| value | balance = (prev(balance) ?? 0) + value |", rows);
    cx.write("b.vx", &format!("{PRAGMA}table t\n{t}"));
    let timed = |args: &[&str]| {
        let start = Instant::now();
        let out = peak_rss_mb(&cx, args);
        (out, start.elapsed())
    };
    let (Some((all, all_mb)), all_time) = timed(&["check", "b.vx"]) else {
        return; // memory can't be measured here
    };
    assert_eq!(all.code, Some(0), "{}", all.stderr);
    let (Some((mem, mem_mb)), _) = timed(&["check", "b.vx", "--max-memory", "48M"]) else {
        return;
    };
    assert_eq!(mem.code, Some(2), "{}", mem.stderr);
    assert!(
        mem_mb * 2 < all_mb,
        "{mem_mb} MB with --max-memory 48M, {all_mb} MB without"
    );
    let (Some((steps, _)), steps_time) = timed(&["check", "b.vx", "--max-steps", "1000"]) else {
        return;
    };
    assert_eq!(steps.code, Some(2), "{}", steps.stderr);
    assert!(
        steps_time * 2 < all_time,
        "{steps_time:?} with --max-steps 1000, {all_time:?} without"
    );
    let _ = std::fs::remove_dir_all(&cx.dir);
}
