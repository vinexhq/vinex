//! M1a acceptance test ("safe files and no crashes"): every case from
//! `plans/m1a-safe-files.md` §6, driven through the real binary.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that every
//! delivered case passes and that every pending case **still fails**, so the red
//! state stays visible and a phase that makes a case pass must move it out of
//! `PENDING`. Pending cases that could harm the machine today (hangs, `/dev/zero`)
//! are `unsafe_while_pending` and are not run until delivered.

use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Case ids not yet delivered. M1a is done when this is empty.
const PENDING: &[&str] = &[
    "26", "27", "28", "28b", "28c", "29", "30", "31", "32", "33", "34", "35", "36", "37", "38",
    "39",
];

/// "No hang": a delivered case's commands each finish within this.
const NO_HANG: Duration = Duration::from_secs(10);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(2);

/// What a case reports when its expectations hold.
enum Done {
    Passed,
    /// The case doesn't apply here (e.g. symlinks on Windows, permissions
    /// when running as root).
    NotApplicable,
}

type Outcome = Result<Done, String>;

struct Case {
    id: &'static str,
    unsafe_while_pending: bool,
    run: fn(&Cx) -> Outcome,
}

/// Per-case context: a private temp directory, the time limit per command, and
/// what went wrong in any command the case ran (crashes fail every case).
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
    /// (§14.4: 0–3) — e.g. killed by a signal, or a Windows exception status
    /// (a Windows stack overflow prints nothing). Only the runtime's own
    /// `thread '…'` lines count, not source lines vinex echoes in an error.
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

    /// Finished in time with this exit code.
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
            return Err(format!("output contains `{needle:?}`: {}", self.describe()));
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

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let p = self.path(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, contents).unwrap();
        p
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_else(|e| format!("<unreadable: {e}>"))
    }

    /// The file `name` holds exactly `before` (unchanged, or as expected).
    fn unchanged(&self, name: &str, before: &str) -> Result<(), String> {
        let now = self.read(name);
        check(now == before, || {
            format!("{name} is not as expected:\n--- expected\n{before}\n--- actual\n{now}")
        })
    }

    fn vinex(&self, args: &[&str]) -> Out {
        self.vinex_stdin(args, None)
    }

    /// Runs the binary in the case directory, killing it after `self.limit`.
    fn vinex_stdin(&self, args: &[&str], stdin: Option<Vec<u8>>) -> Out {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vinex"))
            .args(args)
            .current_dir(&self.dir)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn vinex");
        let writer = stdin.map(|bytes| {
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
        if let Some(w) = writer {
            let _ = w.join();
        }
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

    fn eval(&self, expr: &str) -> Out {
        self.vinex(&["eval", expr])
    }

    /// `vinex eval expr` exits 1 with `error[code]`.
    fn eval_err(&self, expr: &str, code: &str) -> Result<(), String> {
        self.eval(expr)
            .exit(1)?
            .stderr_has(&format!("error[{code}]"))
            .map_err(|e| format!("{expr}: {e}"))?;
        Ok(())
    }

    /// `vinex eval expr` exits 0 printing exactly `shown`.
    fn eval_is(&self, expr: &str, shown: &str) -> Result<(), String> {
        let out = self.eval(expr);
        out.exit(0).map_err(|e| format!("{expr}: {e}"))?;
        check(out.stdout.trim_end() == shown, || {
            format!("{expr}: expected `{shown}`, {}", out.describe())
        })
    }

    /// `vinex eval expr --json`'s value object.
    fn eval_json(&self, expr: &str) -> Result<Json, String> {
        let out = self.vinex(&["eval", expr, "--json"]);
        out.exit(0).map_err(|e| format!("{expr}: {e}"))?;
        Ok(out.json()?["value"].clone())
    }

    /// `vinex get file name --json`'s value object for one name.
    fn get_json(&self, file: &str, name: &str) -> Result<Json, String> {
        let out = self.vinex(&["get", file, name, "--json"]);
        out.exit(0).map_err(|e| format!("get {name}: {e}"))?;
        Ok(out.json()?["values"][name].clone())
    }
}

fn starts_with(v: &Json, field: &str, prefix: &str) -> Result<(), String> {
    let s = v[field].as_str().unwrap_or_default();
    check(s.starts_with(prefix), || {
        format!("`{field}` should start with {prefix}: {v}")
    })
}

fn field_is(v: &Json, field: &str, expected: Json) -> Result<(), String> {
    check(v[field] == expected, || {
        format!("`{field}` should be {expected}: {v}")
    })
}

/// The trimmed cells of a table row, split on unescaped pipes.
fn cells(row: &str) -> Vec<String> {
    let b = row.as_bytes();
    let mut out = Vec::new();
    let mut start = None;
    for i in 0..b.len() {
        if b[i] == b'|' && (i == 0 || b[i - 1] != b'\\') {
            if let Some(s) = start {
                out.push(row[s..i].trim().to_string());
            }
            start = Some(i + 1);
        }
    }
    out
}

fn line(text: &str, n: usize) -> String {
    text.lines().nth(n - 1).unwrap_or_default().to_string()
}

/// The `errors` (or `warnings`) of the first file in a `check --json` report.
fn diags(report: &Json, kind: &str) -> Vec<Json> {
    report["files"][0][kind]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn big_input(marker: &str) -> Vec<u8> {
    // 51 MB: a parse error naming the marker, then comment padding.
    let mut s = format!("{marker} = 1 +\n").into_bytes();
    let pad = format!("# {}\n", "x".repeat(1022));
    while s.len() < 51 * 1024 * 1024 {
        s.extend_from_slice(pad.as_bytes());
    }
    s
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            unsafe_while_pending: true,
            run: |cx| {
                cx.eval_err("1e999999", "limit")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "2",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_err("1.5e-9223372036854775808", "limit")?;
                cx.eval_err("10^4294967296", "limit")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "3",
            unsafe_while_pending: true,
            run: |cx| {
                cx.eval_is("ROUND(1.5, 100000000)", "1.5")?;
                cx.eval_is("ROUND(1.5, 4294967296)", "1.5")?;
                cx.eval_is("ROUND(1234, -9223372036854775808)", "0")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "4",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_is("PMT(4.5%/12, 360, 200000 USD)", "-1,013.37 USD")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "5",
            unsafe_while_pending: false,
            run: |cx| {
                let v = cx.eval_json("2^5000")?;
                starts_with(&v, "value", "1412467032139426")?;
                field_is(&v, "exact", Json::Bool(false))?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "6",
            unsafe_while_pending: true,
            run: |cx| {
                let mut src = String::from("# vinex 0.1\na0 = 1e1000\n");
                for i in 1..=7 {
                    src += &format!("a{i} = a{} * a{}\n", i - 1, i - 1);
                }
                cx.write("sq.vx", &src);
                cx.vinex(&["check", "sq.vx"]).exit(1)?;
                field_is(&cx.get_err_json("sq.vx", "a3")?, "type", "number".into())?;
                for i in 4..=7 {
                    let v = cx.get_err_json("sq.vx", &format!("a{i}"))?;
                    field_is(&v, "code", "limit".into())?;
                }
                Ok(Done::Passed)
            },
        },
        Case {
            id: "7",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_err("PMT(5%, 1000000, 100)", "limit")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "7b",
            unsafe_while_pending: false,
            run: |cx| {
                let v = cx.eval_json("(1 + 1e-33)^(10^33)")?;
                starts_with(&v, "value", "2.7182818284590452353602874")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "8",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "u.vx",
                    "# vinex 0.1\nunit z = 0 m\nrate EUR = 0 USD\nrate GBP = -2 USD\n\
                     a = 5 z to m\nb = 10 EUR to USD\nc = 10 USD to EUR\n\
                     d = 10 GBP to USD\ne = 10 USD to GBP\n",
                );
                let out = cx.vinex(&["check", "u.vx", "--json"]);
                out.exit(1)?;
                let errors = diags(&out.json()?, "errors");
                for l in 2..=4 {
                    check(
                        errors
                            .iter()
                            .any(|e| e["code"] == "domain" && e["line"] == l),
                        || format!("no domain error at line {l}: {}", out.describe()),
                    )?;
                }
                Ok(Done::Passed)
            },
        },
        Case {
            id: "9",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_err("PMT(0, 0, 100)", "domain")?;
                cx.eval_err("PMT(-1, 2, 100, 0, 1)", "div-zero")?;
                cx.eval_err("PV(-1, 2, 100)", "div-zero")?;
                cx.eval_err("NPV(-1, 100)", "div-zero")?;
                cx.eval_is("FV(5%, 0, -100, -1000)", "1,000")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "10",
            unsafe_while_pending: false,
            run: |cx| {
                let v = cx.eval_json("SQRT(2 * 10^400)")?;
                starts_with(&v, "value", "1414213562373")?;
                field_is(&v, "exact", Json::Bool(false))?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "11",
            unsafe_while_pending: false,
            run: |cx| {
                for expr in [
                    "2026-02-29",
                    "0000-01-01",
                    "2026-1-5",
                    "20260-01-01",
                    "2026-01-011",
                ] {
                    let out = cx.eval(expr);
                    out.exit(1)?.stderr_has("error[parse]")?;
                    // The caret under the source line starts at column 1.
                    check(out.stderr.lines().any(|l| l.starts_with("  | ^")), || {
                        format!("{expr}: error not at column 1: {}", out.describe())
                    })?;
                }
                Ok(Done::Passed)
            },
        },
        Case {
            id: "11b",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_is("100-20-5", "75")?;
                cx.eval_is("2026-01-01-7 days", "2025-12-25")?;
                cx.write(
                    "p.vx",
                    "# vinex 0.1\ntable t\n| phone |\n| ----- |\n| 555-123-4567 |\n",
                );
                let v = cx.get_json("p.vx", "t[1].phone")?;
                field_is(&v, "type", "text".into())?;
                field_is(&v, "value", "555-123-4567".into())?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "12",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_err("DATE(1000000000000000000, 1, 1)", "domain")?;
                cx.eval_err("EDATE(2026-01-01, 9223372036854775000)", "domain")?;
                cx.eval_err("2026-01-01 + 9223372036854775000 days", "domain")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "13",
            unsafe_while_pending: false,
            run: |cx| {
                cx.eval_err("((1 m)^100000)^100000", "limit")?;
                cx.eval_err("1 m^2147483647 * 1 m", "limit")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "14",
            unsafe_while_pending: false,
            run: |cx| {
                let expr = format!("{}1{}", "(".repeat(300), ")".repeat(300));
                cx.eval_err(&expr, "limit")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "15",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "# vinex 0.1\nrate EUR = 1.1 USD\nx = 10 EUR to USD\n";
                cx.write("model.vx", src);
                cx.vinex(&["set", "model.vx", "--rate", "EUR=0 USD"])
                    .exit(2)?
                    .stderr_has("error[domain]")?;
                cx.unchanged("model.vx", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "16",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("secrets.env", "SECRET=hunter2\n");
                cx.vinex(&["check", "secrets.env"])
                    .exit(2)?
                    .stderr_has("error[path]")?
                    .all_lacks("hunter2")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "16b",
            unsafe_while_pending: false,
            run: |cx| {
                let marker = "leak_marker_16b";
                let big = big_input(marker);
                std::fs::write(cx.path("big.vx"), &big).unwrap();
                cx.vinex(&["check", "big.vx"])
                    .exit(1)?
                    .stderr_has("error[limit]")?
                    .all_lacks(marker)?;
                cx.vinex_stdin(&["check", "-"], Some(big))
                    .exit(1)?
                    .stderr_has("error[limit]")?
                    .all_lacks(marker)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "17",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "x = 1\n";
                cx.write("script.py", src);
                cx.vinex(&["calc", "script.py"])
                    .exit(2)?
                    .stderr_has("error")?;
                cx.unchanged("script.py", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "18",
            unsafe_while_pending: true,
            run: |cx| {
                #[cfg(unix)]
                {
                    let creds = cx.write("home/credentials", "SECRET=hunter2\n");
                    symlink(&creds, &cx.path("notes.vx"));
                    symlink(Path::new("/dev/zero"), &cx.path("zero.vx"));
                    cx.vinex(&["check", "notes.vx"])
                        .exit(2)?
                        .stderr_has("error[path]")?
                        .all_lacks("hunter2")?;
                    cx.vinex(&["check", "zero.vx"])
                        .exit(2)?
                        .stderr_has("error[path]")?
                        .all_lacks("\0")?;
                    Ok(Done::Passed)
                }
                #[cfg(not(unix))]
                {
                    let _ = cx;
                    Ok(Done::NotApplicable)
                }
            },
        },
        Case {
            id: "19",
            unsafe_while_pending: false,
            run: |cx| {
                let out = cx.vinex_stdin(&["get", "-", "x"], Some(b"x = 2 * 3\n".to_vec()));
                out.exit(0)?;
                check(out.stdout.trim_end() == "6", || {
                    format!("expected 6: {}", out.describe())
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "20",
            unsafe_while_pending: false,
            run: |cx| {
                let out = cx.vinex_stdin(&["calc", "-"], Some(b"x = 1\n".to_vec()));
                out.exit(0)?;
                check(out.stdout == "# vinex 0.1\nx = 1\n", || {
                    format!("stdout should be the document: {}", out.describe())
                })?;
                check(!cx.path("-").exists(), || {
                    "a file named `-` was written".into()
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "21",
            unsafe_while_pending: false,
            run: |cx| {
                #[cfg(unix)]
                {
                    let src = "x = 1\n";
                    let real = cx.write("real.vx", src);
                    symlink(&real, &cx.path("link.vx"));
                    cx.vinex(&["calc", "link.vx"])
                        .exit(2)?
                        .stderr_has("error[path]")?;
                    cx.unchanged("real.vx", src)?;
                    Ok(Done::Passed)
                }
                #[cfg(not(unix))]
                {
                    let _ = cx;
                    Ok(Done::NotApplicable)
                }
            },
        },
        Case {
            id: "22",
            unsafe_while_pending: false,
            run: |cx| {
                // Root may write any file, so "read-only" can't be tested as root.
                #[cfg(unix)]
                // SAFETY: geteuid has no preconditions and can't fail.
                if unsafe { libc::geteuid() } == 0 {
                    return Ok(Done::NotApplicable);
                }
                let src = "x = 1\n";
                let p = cx.write("locked.vx", src);
                let mut perm = std::fs::metadata(&p).unwrap().permissions();
                perm.set_readonly(true);
                std::fs::set_permissions(&p, perm).unwrap();
                cx.vinex(&["calc", "locked.vx"])
                    .exit(2)?
                    .stderr_has("error[path]")?;
                cx.unchanged("locked.vx", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "23",
            unsafe_while_pending: false,
            run: |cx| {
                #[cfg(unix)]
                {
                    cx.write("real/m.vx", "x = 1\n");
                    symlink(&cx.path("real"), &cx.path("link"));
                    cx.vinex(&["calc", "link/m.vx"]).exit(0)?;
                    cx.unchanged("real/m.vx", "# vinex 0.1\nx = 1\n")?;
                    Ok(Done::Passed)
                }
                #[cfg(not(unix))]
                {
                    let _ = cx;
                    Ok(Done::NotApplicable)
                }
            },
        },
        Case {
            id: "24",
            unsafe_while_pending: false,
            run: |cx| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let p = cx.write("private.vx", "x = 1\n");
                    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
                    cx.vinex(&["calc", "private.vx"]).exit(0)?;
                    cx.unchanged("private.vx", "# vinex 0.1\nx = 1\n")?;
                    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
                    check(mode == 0o600, || format!("mode is {mode:o}, not 600"))?;
                    Ok(Done::Passed)
                }
                #[cfg(not(unix))]
                {
                    let _ = cx;
                    Ok(Done::NotApplicable)
                }
            },
        },
        Case {
            id: "25",
            unsafe_while_pending: false,
            run: |cx| {
                let a = cx.write("a.vx", "x = 1\n");
                std::fs::hard_link(&a, cx.path("b.vx")).unwrap();
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                cx.unchanged("a.vx", "# vinex 0.1\nx = 1\n")?;
                cx.unchanged("b.vx", "# vinex 0.1\nx = 1\n")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "26",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "t.vx",
                    "# vinex 0.1\ntable t\n\
                     | a | b = a * 2 | c = a * 3 |\n\
                     | - | --------- | --------- |\n\
                     | 1 |\n\
                     | 2 |  # note | see appendix\n\
                     | 3 | 6\n",
                );
                let after = "# vinex 0.1\ntable t\n\
                             | a | b = a * 2 | c = a * 3 |\n\
                             | - | --------- | --------- |\n\
                             | 1 | 2 | 3 |\n\
                             | 2 | 4 | 6 |  # note | see appendix\n\
                             | 3 | 6 | 9 |\n";
                cx.vinex(&["calc", "t.vx"]).exit(0)?;
                cx.unchanged("t.vx", after)?;
                cx.vinex(&["calc", "t.vx"]).exit(0)?;
                cx.unchanged("t.vx", after)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "27",
            unsafe_while_pending: false,
            run: |cx| {
                // §1.7's header writes the pipe inside the string as `\|`, the
                // string escape that keeps it out of the cell split.
                cx.write(
                    "s.vx",
                    "# vinex 0.1\ntable t\n\
                     | k | s = k & \"\\n\\|x\" | eq = \"=\" & k |\n\
                     | - | --------------- | ------------ |\n\
                     | 1 |  |  |\n",
                );
                cx.vinex(&["calc", "s.vx"]).exit(0)?;
                let after = cx.read("s.vx");
                check(after.lines().count() == 5, || {
                    format!("the row was split across lines:\n{after}")
                })?;
                let row = cells(&line(&after, 5));
                check(
                    row.len() == 3 && row[1] == r#""1\n\|x""# && row[2] == r#""=1""#,
                    || format!("unexpected cells {row:?} in:\n{after}"),
                )?;
                let v = cx.get_json("s.vx", "t[1].s")?;
                field_is(&v, "value", "1\n|x".into())?;
                cx.vinex(&["calc", "s.vx"]).exit(0)?;
                cx.unchanged("s.vx", &after)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "28",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "f.vx",
                    "# vinex 0.1\ntable t\n| name | n |\n| ---- | - |\n| x    | 1 |\n",
                );
                cx.vinex(&["set", "f.vx", "t[1].name=a|b", "--write"])
                    .exit(0)?;
                let after = cx.read("f.vx");
                let row = cells(&line(&after, 5));
                check(row == [r"a\|b", "1"], || {
                    format!("unexpected cells {row:?} in:\n{after}")
                })?;
                cx.vinex(&["check", "f.vx"]).exit(0)?;
                field_is(&cx.get_json("f.vx", "t[1].name")?, "value", "a|b".into())?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "28b",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "sp.vx",
                    "# vinex 0.1\ntable t\n| item | price: USD |\n| ---- | ---------- |\n\
                     | x    | 10         |\n",
                );
                cx.vinex(&["set", "sp.vx", "t[1].price=29.999", "--write"])
                    .exit(0)?;
                let row = cells(&line(&cx.read("sp.vx"), 5));
                check(row.get(1).map(String::as_str) == Some("29.999"), || {
                    format!("unexpected cells {row:?}")
                })?;
                let v = cx.get_json("sp.vx", "t[1].price")?;
                field_is(&v, "fraction", "29999/1000".into())?;
                cx.vinex(&["set", "sp.vx", "t[1].price=1/3", "--write"])
                    .exit(0)?;
                let row = cells(&line(&cx.read("sp.vx"), 5));
                check(row.get(1).map(String::as_str) == Some("= 1/3"), || {
                    format!("unexpected cells {row:?}")
                })?;
                let v = cx.get_json("sp.vx", "t[1].price")?;
                field_is(&v, "fraction", "1/3".into())?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "28c",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "c.vx",
                    "# vinex 0.1\ntable colors\n| hex | name |\n| --- | ---- |\n\
                     | #ff0000 | red |\n\n\
                     table t\n| a | b = a * 2 | c = a * 3 |\n| - | --------- | --------- |\n\
                     | 2 |  #todo\n",
                );
                field_is(
                    &cx.get_json("c.vx", "colors[1].hex")?,
                    "value",
                    "#ff0000".into(),
                )?;
                field_is(
                    &cx.get_json("c.vx", "colors[1].name")?,
                    "value",
                    "red".into(),
                )?;
                field_is(&cx.get_json("c.vx", "t[1].a")?, "value", "2".into())?;
                cx.vinex(&["calc", "c.vx"]).exit(0)?;
                let row = line(&cx.read("c.vx"), 10);
                check(row.starts_with("| 2 |") && row.ends_with("#todo"), || {
                    format!("calc lost the comment: {row}")
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "28d",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "f.vx",
                    "# vinex 0.1\ntable t\n| plan | qty |\n| ---- | --- |\n| pro  | 1   |\n",
                );
                cx.vinex(&["set", "f.vx", "t[1].plan=startup", "t[1].qty=-7", "--write"])
                    .exit(0)?;
                let row = cells(&line(&cx.read("f.vx"), 5));
                check(row == ["startup", "-7"], || {
                    format!("unexpected cells {row:?}")
                })?;
                let plan = cx.get_json("f.vx", "t[1].plan")?;
                field_is(&plan, "type", "text".into())?;
                field_is(&plan, "value", "startup".into())?;
                let qty = cx.get_json("f.vx", "t[1].qty")?;
                field_is(&qty, "type", "number".into())?;
                field_is(&qty, "value", "-7".into())?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "29",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "f.vx",
                    "# vinex 0.1\ntable t\n| a | b | c |\n| - | - | - |\n| 1 |\n",
                );
                cx.vinex(&["set", "f.vx", "t[1].c=9", "--write"]).exit(0)?;
                let row = line(&cx.read("f.vx"), 5);
                check(row == "| 1 |  | 9 |", || format!("row is `{row}`"))?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "30",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "# vinex 0.1\nx = \"hi\"\n";
                cx.write("p.vx", src);
                cx.vinex(&["set", "p.vx", "x=\"a\ny = 5 # \"", "--write"])
                    .exit(2)?
                    .stderr_has("error")?;
                cx.unchanged("p.vx", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "31",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "# vinex 0.1\nchurn = 4%/month\n";
                cx.write("p.vx", src);
                cx.vinex(&["set", "p.vx", "churn=5%/month", "churn=3%/month", "--write"])
                    .exit(2)?
                    .stderr_has("error")?;
                cx.unchanged("p.vx", src)?;
                let src = "# vinex 0.1\ntable customers\n| name | plan | seats |\n\
                           | ---- | ---- | ----- |\n| acme | pro  | 3     |\n\
                           | beta | free | 1     |\n";
                cx.write("c.vx", src);
                cx.vinex(&[
                    "set",
                    "c.vx",
                    "customers[1].seats=5",
                    "customers[plan == \"pro\"].seats=6",
                    "--write",
                ])
                .exit(2)?
                .stderr_has("error")?;
                cx.unchanged("c.vx", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "32",
            unsafe_while_pending: false,
            run: |cx| {
                // The prose's second line starts with `rate EUR`, so editing the first
                // line that does would change prose.
                let src = "# Rates\n\nIn 2025 we used\nrate EUR = 1.05 USD in our plan.\n\n\
                           ```vinex skip\nrate EUR = 1.06 USD\n```\n\n\
                           ```vinex\nrate EUR = 1.08 USD\nprice = 10 EUR to USD\n```\n";
                cx.write("m.md", src);
                cx.vinex(&["set", "m.md", "--rate", "EUR=1.1 USD", "--write"])
                    .exit(0)?;
                let after = cx.read("m.md");
                let (a, b): (Vec<_>, Vec<_>) = (src.lines().collect(), after.lines().collect());
                check(a.len() == b.len(), || {
                    format!("line count changed:\n{after}")
                })?;
                for (i, (x, y)) in a.iter().zip(&b).enumerate() {
                    let ok = if i == 10 {
                        y.starts_with("rate EUR = 1.1 USD")
                    } else {
                        x == y
                    };
                    check(ok, || format!("line {} is wrong:\n{after}", i + 1))?;
                }
                Ok(Done::Passed)
            },
        },
        Case {
            id: "32b",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "# vinex 0.1\nrate USD = 0.92 EUR\nx = 10 EUR to USD\n";
                cx.write("r.vx", src);
                cx.vinex(&["set", "r.vx", "--rate", "EUR=1.10 USD", "--write"])
                    .exit(2)?
                    .stderr_has("error")?;
                cx.unchanged("r.vx", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "33",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("e.vx", "# vinex 0.1\na = 1 + 0  # => 9\nb = 2\r\nc = 3\n");
                cx.vinex(&["calc", "e.vx"]).exit(0)?;
                cx.unchanged("e.vx", "# vinex 0.1\na = 1 + 0  # => 1\nb = 2\r\nc = 3\n")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "34",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("empty.vx", "");
                cx.vinex(&["calc", "empty.vx"])
                    .exit(0)?
                    .all_has("added the version line")?;
                cx.unchanged("empty.vx", "# vinex 0.1\n")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "35",
            unsafe_while_pending: false,
            run: |cx| {
                // Documentation showing a vinex block: nothing inside the four-backtick
                // block is evaluated or written.
                let src = "# Doc\n\n````markdown\n```\n```vinex\nexample = 1 / 0\n```\n````\n";
                cx.write("d.md", src);
                cx.vinex(&["calc", "d.md"]).exit(0)?;
                cx.unchanged("d.md", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "36",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "d.md",
                    "```vinex``` blocks are evaluated by the tool.\n\n```vinex\na = 1 / 0\n```\n\n\
                     ```vinex\nb = 1 / 0\n```\n",
                );
                let out = cx.vinex(&["check", "d.md", "--json"]);
                out.exit(1)?;
                let n = diags(&out.json()?, "errors")
                    .iter()
                    .filter(|e| e["code"] == "div-zero")
                    .count();
                check(n == 2, || {
                    format!("{n} div-zero errors: {}", out.describe())
                })?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "37",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("d.md", "```vinex isolate\nx = 1\n```\n");
                cx.vinex(&["check", "d.md"])
                    .exit(1)?
                    .stderr_has("error[fence-attribute]")?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "38",
            unsafe_while_pending: false,
            run: |cx| {
                let src = "- item\n\n  ```vinex\n  x = 1 / 0  # => 5\n  ```\n";
                cx.write("d.md", src);
                let out = cx.vinex(&["check", "d.md", "--json"]);
                check(!out.timed_out, || out.describe())?;
                let report = out.json()?;
                check(
                    diags(&report, "warnings")
                        .iter()
                        .any(|w| w["code"] == "fence-container"),
                    || format!("no fence-container warning: {}", out.describe()),
                )?;
                check(diags(&report, "errors").is_empty(), || {
                    format!("the block was evaluated: {}", out.describe())
                })?;
                cx.vinex(&["calc", "d.md"]);
                cx.unchanged("d.md", src)?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "39",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write(
                    "d.md",
                    "```vinex\na = SUM(1,\n```\n\ntext\n\n```vinex\n2)\n```\n",
                );
                let out = cx.vinex(&["check", "d.md", "--json"]);
                out.exit(1)?;
                // The block's last line: its last content line or its closing fence.
                check(
                    diags(&out.json()?, "errors")
                        .iter()
                        .any(|e| e["code"] == "parse" && (e["line"] == 2 || e["line"] == 3)),
                    || {
                        format!(
                            "no parse error at the first block's end: {}",
                            out.describe()
                        )
                    },
                )?;
                Ok(Done::Passed)
            },
        },
        Case {
            id: "40",
            unsafe_while_pending: false,
            run: |cx| {
                cx.write("esc.vx", "# vinex 0.1\nx = \"a\u{1b}[31mb\" * 2\n");
                cx.vinex(&["check", "esc.vx"])
                    .exit(1)?
                    .stderr_has("\\u{1b}")?
                    .all_lacks("\u{1b}")?;
                Ok(Done::Passed)
            },
        },
    ]
}

impl Cx {
    /// Like `get_json`, but `get` exits 1 when the value is an error.
    fn get_err_json(&self, file: &str, name: &str) -> Result<Json, String> {
        let out = self.vinex(&["get", file, name, "--json"]);
        check(!out.timed_out, || format!("get {name}: {}", out.describe()))?;
        Ok(out.json()?["values"][name].clone())
    }
}

/// Runs a case in a fresh directory. A crash in any of its commands fails it,
/// whatever its checks said. Also reports whether any command timed out.
fn run_case(c: &Case, limit: Duration) -> (Outcome, bool) {
    let cx = Cx {
        dir: case_dir(c.id),
        limit,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let mut outcome = (c.run)(&cx);
    remove_dir(&cx.dir);
    let crashes = cx.crashes.take();
    if !crashes.is_empty() {
        outcome = Err(crashes.join("\n\n"));
    }
    (outcome, cx.timed_out.get())
}

fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-safety-{}-{id}", std::process::id()));
    remove_dir(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Best-effort cleanup that never follows symlinks and clears read-only flags
/// (Windows can't delete read-only files).
fn remove_dir(dir: &Path) {
    fn writable(p: &Path) {
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            return;
        };
        if meta.file_type().is_symlink() {
            return;
        }
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(p) {
                for e in entries.flatten() {
                    writable(&e.path());
                }
            }
        } else if meta.permissions().readonly() {
            let mut perm = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)] // only on our own temp files
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(p, perm);
        }
    }
    writable(dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// Case 25's companion on Windows: a file another program holds open without
/// sharing deletion can't be replaced; `calc` fails and keeps it.
#[cfg(windows)]
#[test]
fn calc_keeps_a_locked_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = case_dir("windows-locked");
    let p = dir.join("a.vx");
    std::fs::write(&p, "x = 1\n").unwrap();
    // FILE_SHARE_READ | FILE_SHARE_WRITE, not FILE_SHARE_DELETE.
    let hold = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&p)
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vinex"))
        .args(["calc", "a.vx"])
        .current_dir(&dir)
        .output()
        .unwrap();
    drop(hold);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "x = 1\n");
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["a.vx"], "the temporary file is removed");
    remove_dir(&dir);
}

#[test]
fn m1a_acceptance() {
    let cases = cases();
    for id in PENDING {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING names unknown case {id}"
        );
    }
    let results: Vec<(&str, Result<(), String>)> = std::thread::scope(|s| {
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
                        // It timed out: give it the full no-hang limit, so a case a
                        // phase fixed but that is slow isn't left in PENDING unnoticed.
                        outcome = run_case(c, NO_HANG).0;
                    }
                    if let (true, Err(e)) = (pending, &outcome) {
                        if std::env::var_os("VINEX_SAFETY_VERBOSE").is_some() {
                            eprintln!("pending case {} fails: {e}\n", c.id);
                        }
                    }
                    let verdict = match (pending, outcome) {
                        (_, Ok(Done::NotApplicable)) => Ok(()),
                        (false, Ok(Done::Passed)) => Ok(()),
                        (false, Err(e)) => Err(format!("case {} fails: {e}", c.id)),
                        (true, Ok(Done::Passed)) => Err(format!(
                            "case {} now passes{} — remove it from PENDING",
                            c.id,
                            if rerun {
                                " (within the 10 s no-hang limit, not within 2 s)"
                            } else {
                                ""
                            }
                        )),
                        (true, Err(_)) => Ok(()),
                    };
                    (c.id, verdict)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let failures: Vec<String> = results.into_iter().filter_map(|(_, r)| r.err()).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn an_error_quoting_crash_words_is_not_a_crash() {
    let out = |code, stderr: &str| Out {
        code,
        stdout: String::new(),
        stderr: stderr.to_string(),
        timed_out: false,
    };
    // vinex echoes the source line, which may contain any text.
    let echoed = "f.vx:2:5: error[type]: cannot multiply text and number\n \
                  2 | x = \"stack overflow\" * 2\n";
    assert!(!out(Some(1), echoed).crashed());
    assert!(out(
        Some(2),
        "thread 'main' panicked at src/main.rs:1:1:\nboom\n"
    )
    .crashed());
    // Recent Rust prints the thread id too.
    let with_id = "thread '<unnamed>' (1234) panicked at src/main.rs:1:1:\nboom\n";
    assert!(out(Some(2), with_id).crashed());
    assert!(out(Some(2), "\nthread '<unnamed>' has overflowed its stack\n").crashed());
    assert!(out(None, "").crashed());
    assert!(out(Some(-1073741571), "").crashed());
}
