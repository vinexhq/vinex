//! M3a acceptance test ("correct language core and JSON contract"): every
//! case of `plans/m3a-language-core.md` §7, driven through the real binary.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that every
//! delivered case passes and that every pending case **still fails**, so a phase
//! that makes a case pass must move it out of `PENDING` (the pattern of
//! `tests/text.rs`). A crash fails the test either way. No case asserts a time:
//! timings go to the phase reports and `scripts/perf.py`.

mod common;

use common::Out;
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Case ids not yet delivered. M3a is done when this is empty.
const PENDING: &[&str] = &[
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32",
    "33", "34", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49",
    "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63",
];

/// "No hang": a delivered case's commands each finish within this.
const NO_HANG: Duration = Duration::from_secs(60);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(10);

type Outcome = Result<(), String>;

struct Case {
    id: &'static str,
    run: fn(&Cx) -> Outcome,
}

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

    fn stdout_is(&self, shown: &str) -> Result<&Self, String> {
        check(self.stdout.trim_end() == shown, || {
            format!("expected stdout `{shown}`: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stdout_has(&self, needle: &str) -> Result<&Self, String> {
        check(self.stdout.contains(needle), || {
            format!("stdout lacks `{needle}`: {}", self.describe())
        })?;
        Ok(self)
    }

    fn stderr_has(&self, needle: &str) -> Result<&Self, String> {
        check(self.stderr.contains(needle), || {
            format!("stderr lacks `{needle}`: {}", self.describe())
        })?;
        Ok(self)
    }

    fn all_has(&self, needle: &str) -> Result<&Self, String> {
        check(self.all().contains(needle), || {
            format!("output lacks `{needle}`: {}", self.describe())
        })?;
        Ok(self)
    }

    fn all_lacks(&self, needle: &str) -> Result<&Self, String> {
        check(!self.all().contains(needle), || {
            format!("output contains `{needle}`: {}", self.describe())
        })?;
        Ok(self)
    }

    fn json(&self) -> Result<Json, String> {
        serde_json::from_str(&self.stdout)
            .map_err(|e| format!("stdout is not JSON ({e}): {}", self.describe()))
    }
}

/// The diagnostics of `kind` (`errors` or `warnings`) with this code.
fn diags(j: &Json, kind: &str, code: &str) -> Vec<Json> {
    j[kind]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["code"] == code)
        .cloned()
        .collect()
}

/// Exactly one diagnostic of `kind` with this code, returned.
fn one(j: &Json, kind: &str, code: &str) -> Result<Json, String> {
    let found = diags(j, kind, code);
    check(found.len() == 1, || {
        format!("expected one {kind} `{code}`, got {}: {j}", found.len())
    })?;
    Ok(found[0].clone())
}

/// A diagnostic of `kind` with `code` at `line`:`col`.
fn diag_at(j: &Json, kind: &str, code: &str, line: u64, col: u64) -> Result<Json, String> {
    diags(j, kind, code)
        .into_iter()
        .find(|d| d["line"] == line && d["col"] == col)
        .ok_or_else(|| format!("no {kind} `{code}` at {line}:{col}: {j}"))
}

fn has(d: &Json, field: &str, needle: &str) -> Outcome {
    check(
        d[field].as_str().is_some_and(|s| s.contains(needle)),
        || format!("{field} lacks `{needle}`: {d}"),
    )
}

/// `"# vinex 0.1\n"` then `body`.
fn vx(body: &str) -> String {
    format!("# vinex 0.1\n{body}")
}

/// The c.vx of design §1.1.
const C_VX: &str = "churn = 0%/month\nprice = 29 USD/month\nltv = price / churn\ntotal = ltv * 2\n";

impl Cx {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        std::fs::write(self.path(name), contents).unwrap();
    }

    /// Writes a `.vx` file: the version line, then `body`.
    fn vx(&self, name: &str, body: &str) {
        self.write(name, vx(body));
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn vinex(&self, args: &[&str]) -> Out {
        self.vinex_stdin(args, None)
    }

    /// Runs the binary in the case directory, killing it after `self.limit`.
    fn vinex_stdin(&self, args: &[&str], stdin: Option<Vec<u8>>) -> Out {
        let mut run = common::vinex(args).dir(&self.dir).limit(self.limit);
        if let Some(bytes) = stdin {
            run = run.stdin(bytes);
        }
        let out = run.run();
        if out.timed_out {
            self.timed_out.set(true);
        } else if out.crashed() {
            self.crashes
                .borrow_mut()
                .push(format!("vinex {args:?} crashed: {}", out.describe()));
        }
        out
    }

    /// `--json` output of a command that exits with `code`.
    fn json(&self, args: &[&str], code: i32) -> Result<Json, String> {
        let mut all = args.to_vec();
        all.push("--json");
        self.vinex(&all).exit(code)?.json()
    }

    /// `eval expr` exits 0 printing exactly `shown`.
    fn eval_is(&self, expr: &str, shown: &str) -> Outcome {
        self.vinex(&["eval", expr])
            .exit(0)
            .and_then(|o| o.stdout_is(shown))
            .map(|_| ())
            .map_err(|e| format!("{expr}: {e}"))
    }

    /// `get file name` exits 0 printing exactly `shown`.
    fn get_is(&self, file: &str, name: &str, shown: &str) -> Outcome {
        self.vinex(&["get", file, name])
            .exit(0)
            .and_then(|o| o.stdout_is(shown))
            .map(|_| ())
            .map_err(|e| format!("get {name}: {e}"))
    }

    /// `eval expr --json` exits 1 with a value that is the error `code`;
    /// returns the envelope.
    fn eval_err(&self, expr: &str, file: Option<&str>, code: &str) -> Result<Json, String> {
        let mut args = vec!["eval", expr];
        if let Some(f) = file {
            args.extend(["-f", f]);
        }
        let j = self.json(&args, 1).map_err(|e| format!("{expr}: {e}"))?;
        check(j["value"]["error"]["code"] == code, || {
            format!("{expr}: expected `{code}`: {j}")
        })?;
        Ok(j)
    }

    /// `check name --json`, exiting `code`.
    fn check_json(&self, name: &str, code: i32) -> Result<Json, String> {
        self.json(&["check", name], code)
    }

    /// `check name` passes with no diagnostic at all.
    fn clean(&self, name: &str) -> Outcome {
        let j = self.check_json(name, 0)?;
        check(
            j["errors"] == json!([]) && j["warnings"] == json!([]),
            || format!("{name} is not clean: {j}"),
        )
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            run: |cx| {
                for c in ["eval", "get", "set", "check", "calc", "inputs"] {
                    check(common::VALIDATED.contains(&c), || {
                        format!("`{c} --json` is not validated")
                    })?;
                }
                // One run of each shape, each validated by tests/common.
                cx.vx("c.vx", C_VX);
                cx.vinex(&["eval", "1 + 1", "--json"]).exit(0)?;
                cx.vinex(&["get", "c.vx", "total", "--json"]).exit(1)?;
                cx.vinex(&["set", "c.vx", "churn=1%/month", "--json"])
                    .exit(0)?;
                cx.vinex(&["check", "c.vx", "--json"]).exit(1)?;
                cx.vinex(&["calc", "c.vx", "--check", "--json"]).exit(1)?;
                cx.vinex_stdin(&["calc", "-", "--json"], Some(b"x = 1\n".to_vec()))
                    .exit(0)?;
                cx.vinex(&["inputs", "c.vx", "--json"]).exit(0)?;
                cx.vinex(&["get", "nosuch.vx", "x", "--json"]).exit(2)?;
                // The published schema is open; the tests' overlay is closed.
                let mut j = cx.json(&["eval", "1 + 1"], 0)?;
                j["extra"] = json!(1);
                j["value"]["extra"] = json!(1);
                let schema = common::schema::published()?;
                common::schema::validate(&schema, "eval", &j)
                    .map_err(|e| format!("the published schema refuses an extra field: {e}"))?;
                let closed = common::schema::overlay(&schema);
                check(
                    common::schema::validate(&closed, "eval", &j).is_err(),
                    || "the overlay accepts an extra field".into(),
                )?;
                // A malformed known value fails both.
                let mut j = cx.json(&["eval", "1 + 1"], 0)?;
                j["value"].as_object_mut().unwrap().remove("fraction");
                check(
                    common::schema::validate(&schema, "eval", &j).is_err(),
                    || "the published schema accepts a number without `fraction`".into(),
                )?;
                check(
                    common::schema::validate(&closed, "eval", &j).is_err(),
                    || "the overlay accepts a number without `fraction`".into(),
                )
            },
        },
        Case {
            id: "1a",
            run: |_| {
                // No test runs the binary except through tests/common.
                let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
                let needle = ["CARGO_BIN_EXE", "_vinex"].concat();
                let mut found = Vec::new();
                let mut stack = vec![dir.clone()];
                while let Some(d) = stack.pop() {
                    for e in std::fs::read_dir(&d).unwrap().flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if std::fs::read_to_string(&p).is_ok_and(|s| s.contains(&needle)) {
                            found.push(p.strip_prefix(&dir).unwrap().display().to_string());
                        }
                    }
                }
                found.sort();
                let common = Path::new("common").join("mod.rs").display().to_string();
                check(found == [common], || {
                    format!("{needle} is used outside tests/common: {found:?}")
                })
            },
        },
        Case {
            id: "2",
            run: |cx| {
                let j = cx.json(&["eval", "1 + 1"], 0)?;
                let expected = json!({"schema":1,"ok":true,"errors":[],"warnings":[],
                    "value":{"type":"number","value":"2","fraction":"2/1","unit":null,
                             "display_hint":null,"exact":true,"display":"2"}});
                check(j == expected, || format!("got {j}"))
            },
        },
        Case {
            id: "3",
            run: |cx| {
                cx.vx("c.vx", C_VX);
                let j = cx.json(&["get", "c.vx", "total"], 1)?;
                check(
                    j["schema"] == 1 && j["ok"] == false && j["warnings"] == json!([]),
                    || format!("envelope: {j}"),
                )?;
                let errors = j["errors"].as_array().cloned().unwrap_or_default();
                check(errors.len() == 1, || format!("one error: {j}"))?;
                let mut e = errors[0].clone();
                if let Some(o) = e.as_object_mut() {
                    o.remove("cause");
                    o.remove("cause_omitted");
                }
                let expected = json!({"severity": "error", "code": "div-zero",
                    "message": "division by zero", "hint": null, "file": "c.vx",
                    "line": 4, "col": 7, "names": ["total"]});
                check(e == expected, || format!("diagnostic: {e}"))?;
                let v = json!({"type": "error", "display": "!div-zero",
                    "error": {"code": "div-zero", "message": "division by zero",
                              "hint": null, "file": "c.vx", "line": 4, "col": 7}});
                check(j["values"] == json!({"total": v}), || {
                    format!("values: {j}")
                })?;
                let j = cx.json(&["get", "c.vx", "ltv", "total"], 1)?;
                let names: Vec<&Json> = j["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| &e["names"])
                    .collect();
                check(names == [&json!(["ltv"]), &json!(["total"])], || {
                    format!("two diagnostics: {j}")
                })
            },
        },
        Case {
            id: "4",
            run: |cx| {
                cx.vx("c.vx", C_VX);
                let j = cx.json(&["check", "c.vx", "nosuch.vx", "missing.vx"], 2)?;
                let paths = diags(&j, "errors", "path");
                let files: Vec<&Json> = paths.iter().map(|d| &d["file"]).collect();
                check(files == [&json!("nosuch.vx"), &json!("missing.vx")], || {
                    format!("path errors: {j}")
                })?;
                check(
                    paths
                        .iter()
                        .all(|d| d["line"].is_null() && d["col"].is_null()),
                    || format!("path errors have no position: {j}"),
                )?;
                let f = &j["files"];
                check(
                    f[0]["file"] == "c.vx" && f[1]["ok"] == false && f[2]["ok"] == false,
                    || format!("files: {j}"),
                )?;
                one(&j, "errors", "div-zero")
                    .and_then(|d| check(d["file"] == "c.vx", || format!("div-zero file: {d}")))
            },
        },
        Case {
            id: "5",
            run: |cx| {
                let v = cx.json(&["eval", "1e5000"], 0)?["value"].clone();
                check(
                    v["fraction"].is_null() && v["exact"] == true && v["value"] == "1e5000",
                    || format!("1e5000: {v}"),
                )?;
                let value = |e: &str| -> Result<Json, String> {
                    Ok(cx.json(&["eval", e], 0)?["value"]["value"].clone())
                };
                for (e, shown) in [
                    ("2^200", "1.606938044258990275541962092341163e60"),
                    ("12.50", "12.5"),
                    ("-0", "0"),
                ] {
                    let v = value(e)?;
                    check(v == shown, || {
                        format!("{e}: `value` is {v}, expected {shown}")
                    })?;
                }
                Ok(())
            },
        },
        Case {
            id: "6",
            run: |cx| {
                cx.vx("c.vx", C_VX);
                cx.vinex(&["get", "c.vx", "total"]).exit(1)?.stderr_has(
                    "c.vx:4:7: error[div-zero]: division by zero\n \
                     4 | ltv = price / churn\n   \
                     |       ^^^^^^^^^^^^^\n",
                )?;
                Ok(())
            },
        },
        Case {
            id: "7",
            run: |cx| {
                cx.vinex(&["eval", "29 USD + 7%"]).exit(1)?.stderr_has(
                    "<expr>:1:1: error[unit-mismatch]: cannot add USD and a dimensionless \
                     percent\n 1 | 29 USD + 7%\n   | ^^^^^^^^^^^\n  hint: ",
                )?;
                let j = cx.json(&["eval", "29 USD + 7%"], 1)?;
                let e = one(&j, "errors", "unit-mismatch")?;
                check(
                    e["file"].is_null() && e["line"] == 1 && e["col"] == 1,
                    || format!("located in the expression: {e}"),
                )?;
                cx.vx("c.vx", C_VX);
                cx.vinex(&["get", "c.vx", "a/0", "b/0"])
                    .exit(1)?
                    .stderr_has("<expr 1>:1:1: error[")?
                    .stderr_has("<expr 2>:1:1: error[")?;
                Ok(())
            },
        },
        Case {
            id: "8",
            run: |cx| {
                cx.vx("p.vx", "x = 1\n");
                let usage = |args: &[&str], code: &str| -> Outcome {
                    let j = cx.json(args, 2)?;
                    let e = one(&j, "errors", code)?;
                    check(j["ok"] == false && e["file"].is_null(), || {
                        format!("{args:?}: {j}")
                    })
                };
                usage(&["set", "p.vx", "nosuch=1"], "usage")?;
                usage(&["check", "--bogus", "p.vx"], "usage")?;
                usage(&["set", "p.vx", "x=1e999999"], "limit")?;
                cx.vinex(&["get", "--help", "--json"])
                    .exit(0)?
                    .stdout_has("Usage:")?;
                Ok(())
            },
        },
        Case {
            id: "9",
            run: |cx| {
                cx.vx("in.vx", "a = 1 / 0\nb = = 2\nc = 3 foo\n");
                cx.vinex(&["inputs", "in.vx"])
                    .exit(1)?
                    .all_has("a = !div-zero")?
                    .all_has("b = !parse")?
                    .all_has("c = !unknown-unit")?;
                let j = cx.json(&["inputs", "in.vx"], 1)?;
                check(
                    j["ok"] == false
                        && j["errors"].as_array().map(Vec::len) == Some(3)
                        && j["inputs"].as_array().map(Vec::len) == Some(3),
                    || format!("inputs: {j}"),
                )
            },
        },
        Case {
            id: "10",
            run: |cx| {
                cx.vx("s.vx", "x = 1 + 1  # => 3\n");
                let j = cx.check_json("s.vx", 0)?;
                let w = &j["warnings"][0];
                check(
                    w["code"] == "stale-annotation" && w["line"] == 2 && w["col"] == 12,
                    || format!("warnings: {j}"),
                )?;
                let changes = &j["files"][0]["changes"];
                check(
                    *changes == json!([{"line": 2, "old": "3", "new": "2"}]),
                    || format!("changes: {j}"),
                )
            },
        },
        Case {
            id: "11",
            run: |cx| {
                cx.write(
                    "st.md",
                    "# Doc\n\n```vinex\na = 1\n```\n\n```vinex isolated\ny = 1 + 1  # => 3\n```\n",
                );
                cx.vinex(&["get", "st.md", "a"])
                    .exit(0)?
                    .stdout_is("1")?
                    .stderr_has("st.md:8:")?
                    .stderr_has("warning[stale-annotation]")?;
                Ok(())
            },
        },
        Case {
            id: "12",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| a | b = 1 / a |\n| - | --------- |\n| 0 |   |\n| 0 |   |\n",
                );
                cx.vinex(&["check", "t.vx"])
                    .exit(1)?
                    .stderr_has("affects: t[1].b, t[2].b")?;
                Ok(())
            },
        },
        Case {
            id: "13",
            run: |cx| {
                let mut s =
                    vx("table t\n| a | run = (prev(run) ?? 0) + 1 / a |\n| - | - |\n| 0 | |\n");
                s.push_str(&"| 1 | |\n".repeat(99_999));
                cx.write("p.vx", s);
                let j = cx.json(&["get", "p.vx", "t[-1].run"], 1)?;
                let e = &j["errors"][0];
                let cause = e["cause"].as_array().cloned().unwrap_or_default();
                check(
                    cause.len() == 20
                        && cause.iter().all(|f| f["kind"] == "cell")
                        && cause[19]["name"] == "t[1].run"
                        && e["cause_omitted"] == 99_979,
                    || format!("cause: {e}"),
                )
            },
        },
        Case {
            id: "14",
            run: |cx| {
                cx.vx("f.vx", "fn f(x) = 1 / x\ny = f(0)\n");
                let j = cx.json(&["get", "f.vx", "y"], 1)?;
                let e = one(&j, "errors", "div-zero")?;
                check(e["line"] == 2 && e["col"] == 11, || {
                    format!("at the body: {e}")
                })?;
                let frame =
                    json!({"kind": "call", "name": "f", "file": "f.vx", "line": 3, "col": 5});
                check(e["cause"] == json!([frame]), || format!("cause: {e}"))?;
                cx.vx("c.vx", C_VX);
                cx.vinex(&["get", "c.vx", "total"])
                    .exit(1)?
                    .stderr_has("  affects: total (through ltv)")?;
                Ok(())
            },
        },
        Case {
            id: "15",
            run: |cx| {
                cx.eval_is("5 / 1 s", "5 s^-1")?;
                let v = cx.json(&["eval", "4%/month"], 0)?["value"].clone();
                check(
                    v["unit"] == "month^-1"
                        && v["display_hint"] == "percent"
                        && v["display"] == "4%/month",
                    || format!("4%/month: {v}"),
                )?;
                cx.vx("r.vx", "table t\n| r |\n| - |\n| 5 s^-1 |\n");
                cx.get_is("r.vx", "t[1].r", "5 s^-1")
            },
        },
        Case {
            id: "16",
            run: |cx| {
                cx.vx("d.vx", "x = 2026-02-29\n");
                cx.vinex(&["check", "d.vx"]).exit(1)?.stderr_has(
                    "d.vx:2:5: error[parse]: 2026-02-29 is not a valid date \
                     (February 2026 has 28 days)",
                )?;
                Ok(())
            },
        },
        Case {
            id: "17",
            run: |cx| {
                cx.vx(
                    "a.vx",
                    "table t\n| a | b |\n| - | - |\n| 3 | 1 |\nn = 2\n\
                     y = ROWS(t sort by a desc, n)\nz = IF(true, t select a, b)\n",
                );
                let j = cx.json(&["get", "a.vx", "y"], 1)?;
                let e = diag_at(&j, "errors", "arg", 7, 5)?;
                has(&e, "message", "ROWS takes 1 argument(s), got 2")?;
                let j = cx.json(&["get", "a.vx", "z"], 0)?;
                check(j["values"]["z"]["columns"] == json!(["a"]), || {
                    format!("z: {j}")
                })
            },
        },
        Case {
            id: "18",
            run: |cx| {
                cx.vx("a.vx", "a = SUM(1, 2\n\nb = 10\nc = b * 2\n");
                let j = cx.check_json("a.vx", 1)?;
                check(j["errors"].as_array().map(Vec::len) == Some(1), || {
                    format!("exactly one error: {j}")
                })?;
                has(
                    &diag_at(&j, "errors", "parse", 2, 8)?,
                    "message",
                    "unclosed `(`",
                )?;
                cx.get_is("a.vx", "c", "20")
            },
        },
        Case {
            id: "19",
            run: |cx| {
                cx.vx("l.vx", "l = [\n  1,\n\n  2\n]\n");
                cx.get_is("l.vx", "l", "[1, 2]")?;
                cx.vx("g.vx", "g =\n    1\n\n    + 2\n");
                cx.get_is("g.vx", "g", "3")?;
                cx.clean("g.vx")?;
                cx.vx("x.vx", "x = (1 +\n# note\n2\n)\n");
                cx.get_is("x.vx", "x", "3")?;
                cx.clean("x.vx")
            },
        },
        Case {
            id: "20",
            run: |cx| {
                for (e, col) in [("$5", 1), ("5 $", 3), ("¥5", 1)] {
                    let j = cx.json(&["eval", e], 1)?;
                    let d = diag_at(&j, "errors", "parse", 1, col)?;
                    has(
                        &d,
                        "message",
                        "currency symbols are not supported; use ISO codes such as USD",
                    )?;
                }
                Ok(())
            },
        },
        Case {
            id: "21",
            run: |cx| {
                let j = cx.json(&["eval", "\"a\\qb\""], 1)?;
                has(
                    &diag_at(&j, "errors", "parse", 1, 3)?,
                    "message",
                    "unknown escape",
                )?;
                for e in ["1__2", "1_", "1._5"] {
                    let j = cx.json(&["eval", e], 1)?;
                    has(&one(&j, "errors", "parse")?, "message", "invalid number")?;
                }
                Ok(())
            },
        },
        Case {
            id: "22",
            run: |cx| {
                for (body, line, col) in [
                    ("unit table\n", 2, 6),
                    ("table t\n| and |\n| --- |\n| 1 |\n", 3, 3),
                    ("fn h(true) = 1\n", 2, 6),
                    ("fn g(x y) = x\n", 2, 8),
                ] {
                    cx.vx("w.vx", body);
                    diag_at(&cx.check_json("w.vx", 1)?, "errors", "parse", line, col)
                        .map_err(|e| format!("{body}: {e}"))?;
                }
                Ok(())
            },
        },
        Case {
            id: "23",
            run: |cx| {
                for (name, text, line) in [
                    ("a.vx", "# vinex 0.2\nx = 1\n", 1),
                    ("b.vx", "# My model\n# vinex 0.2\nx = 1\n", 2),
                ] {
                    cx.write(name, text);
                    diag_at(&cx.check_json(name, 1)?, "errors", "parse", line, 1)?;
                    cx.vinex(&["calc", name]);
                    check(cx.read(name) == text, || format!("calc changed {name}"))?;
                }
                Ok(())
            },
        },
        Case {
            id: "24",
            run: |cx| {
                cx.write("a.vx", "# My model\n# vinex 0.1\nx = 1\n");
                diag_at(&cx.check_json("a.vx", 0)?, "warnings", "pragma", 2, 1)?;
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                check(cx.read("a.vx").matches("# vinex").count() == 1, || {
                    format!("calc inserted a version line: {}", cx.read("a.vx"))
                })?;
                cx.write("b.vx", "\n\n# vinex 0.1\nx = 1\n");
                cx.clean("b.vx")?;
                cx.write("c.md", "Prose.\n\n```vinex\n# vinex 0.2\nx = 1 / 0\n```\n");
                let j = cx.check_json("c.md", 1)?;
                diag_at(&j, "errors", "parse", 4, 1)?;
                check(diags(&j, "errors", "div-zero").is_empty(), || {
                    format!("the block was evaluated: {j}")
                })
            },
        },
        Case {
            id: "25",
            run: |cx| {
                cx.vx("t.vx", "table sales-2026\n| a |\n| 1 |\n");
                diag_at(&cx.check_json("t.vx", 1)?, "errors", "parse", 2, 7).map(|_| ())
            },
        },
        Case {
            id: "26",
            run: |cx| {
                cx.vx("u.vx", "unit dozen = 12\nunit dozen = 13\n");
                let d = diag_at(&cx.check_json("u.vx", 1)?, "errors", "duplicate-name", 3, 6)?;
                has(&d, "hint", "line 2")?;
                cx.vx("r.vx", "rate EUR = 1.08 USD\nrate EUR = 1.10 USD\n");
                let j = cx.check_json("r.vx", 1)?;
                has(&one(&j, "errors", "duplicate-name")?, "message", "1.08 USD")?;
                cx.vx("s.vx", "rate EUR = 1.08 USD\nrate EUR = 1.08 USD\n");
                cx.clean("s.vx")
            },
        },
        Case {
            id: "27",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| plan |\n| ---- |\n| a |\nx = t select plan, plan\n",
                );
                diag_at(
                    &cx.check_json("t.vx", 1)?,
                    "errors",
                    "duplicate-name",
                    6,
                    20,
                )
                .map(|_| ())
            },
        },
        Case {
            id: "28",
            run: |cx| {
                cx.vx(
                    "i.vx",
                    "table items\n| name | qty |\n| ---- | --- |\n| x    | 1   |\n\
                     a = IF(false, SUM(items.qtty), 1)\n\
                     a2 = IF(false, ROWS(items sort by qtty), 1)\n\
                     a3 = IF(false, ROWS((items select qtty)), 1)\n\
                     b = IFERROR(SUM(items.qtty), 0)\n",
                );
                let j = cx.check_json("i.vx", 1)?;
                has(&diag_at(&j, "errors", "ref", 6, 25)?, "hint", "qty")?;
                for line in [7, 8, 9] {
                    check(
                        diags(&j, "errors", "ref").iter().any(|d| d["line"] == line),
                        || format!("no static `ref` on line {line}: {j}"),
                    )?;
                }
                cx.get_is("i.vx", "a", "1")?;
                cx.vinex(&["get", "i.vx", "b"])
                    .exit(1)?
                    .stderr_has("error[ref]")?;
                Ok(())
            },
        },
        Case {
            id: "29",
            run: |cx| {
                let pricing = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pricing.vx");
                cx.write("p.vx", std::fs::read(pricing).unwrap());
                cx.vinex(&["set", "p.vx", "--get", "ltv", "churn=3%/month"])
                    .exit(0)?
                    .stdout_is("ltv = 966.67 USD    (was 725 USD)")?;
                cx.vinex(&["set", "p.vx", "churn=3%/month", "--get", "ltv * 2"])
                    .exit(0)?
                    .stdout_is("ltv * 2 = 1,933.33 USD    (was 1,450 USD)")?;
                cx.vx(
                    "f.vx",
                    "table t\n| k | v | b |\n| - | - | - |\n| a=b | 1 | 2 |\n",
                );
                cx.vinex(&["set", "f.vx", "t[k == \"a=b\"].v=5", "--write"])
                    .exit(0)?;
                check(cx.read("f.vx").contains("| a=b | 5 | 2 |"), || {
                    format!("the cell is not set: {}", cx.read("f.vx"))
                })?;
                let j = cx.json(&["set", "f.vx", "t[1].b==5"], 2)?;
                has(&one(&j, "errors", "usage")?, "hint", "t[1].b= =5")
            },
        },
        Case {
            id: "30",
            run: |cx| {
                cx.vx("f.vx", "fn f(a a) = a\nr = f(1, 2)\n");
                cx.vinex(&["get", "f.vx", "r"])
                    .exit(1)?
                    .stderr_has("error[duplicate-name]")?
                    .all_lacks("unknown function")?;
                Ok(())
            },
        },
        Case {
            id: "31",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "unit dozen = 12\ntable t\n| qty: dozen | spread: bp | r: %  |\n\
                     | ---------- | ---------- | ----- |\n| 2 dozen    | 25 bp      | 25 bp |\n",
                );
                cx.get_is("t.vx", "t[1].qty", "24")?;
                cx.get_is("t.vx", "t[1].spread", "0.0025")?;
                cx.get_is("t.vx", "t[1].r", "0.25%")?;
                cx.clean("t.vx")
            },
        },
        Case {
            id: "32",
            run: |cx| {
                cx.vx("t.vx", "table t\n| pm: ‰ |\n| ----- |\n| 5     |\n");
                cx.get_is("t.vx", "t[1].pm", "5‰")?;
                cx.get_is("t.vx", "t[1].pm == 0.005", "true")?;
                let v = cx.json(&["eval", "0.005 to ‰"], 0)?["value"].clone();
                check(
                    v["display_hint"] == "permille" && v["display"] == "5‰",
                    || format!("0.005 to ‰: {v}"),
                )
            },
        },
        Case {
            id: "33",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| zip: text |\n| --------- |\n| 02134 |\n| true |\n|  |\n| \"\" |\n",
                );
                let j = cx.json(
                    &[
                        "get", "t.vx", "t[1].zip", "t[2].zip", "t[3].zip", "t[4].zip",
                    ],
                    0,
                )?;
                let v = &j["values"];
                check(
                    v["t[1].zip"]["value"] == "02134"
                        && v["t[2].zip"]["value"] == "true"
                        && v["t[2].zip"]["type"] == "text"
                        && v["t[3].zip"]["type"] == "blank"
                        && v["t[4].zip"]["type"] == "text"
                        && v["t[4].zip"]["value"] == "",
                    || format!("cells: {j}"),
                )?;
                cx.eval_err("LEN(t[3].zip)", Some("t.vx"), "blank")?;
                cx.vinex(&["eval", "LEN(t[4].zip)", "-f", "t.vx"])
                    .exit(0)?
                    .stdout_is("0")?;
                Ok(())
            },
        },
        Case {
            id: "34",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| amt: USD | u |\n| -------- | - |\n| (500) | (500) |\n",
                );
                let j = cx.check_json("t.vx", 1)?;
                has(&diag_at(&j, "errors", "type", 5, 3)?, "hint", "-500")?;
                let j = cx.json(&["get", "t.vx", "t[1].u"], 0)?;
                check(j["values"]["t[1].u"]["value"] == "(500)", || {
                    format!("u: {j}")
                })
            },
        },
        Case {
            id: "35",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| price: USD | since: date |\n| ---------- | ----------- |\n\
                     | 5 EUR      | soon        |\n",
                );
                let j = cx.check_json("t.vx", 1)?;
                diag_at(&j, "errors", "type", 5, 3)?;
                diag_at(&j, "errors", "type", 5, 16)?;
                check(diags(&j, "errors", "type").len() == 2, || {
                    format!("two errors: {j}")
                })
            },
        },
        Case {
            id: "36",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| churn: %/month |\n| -------------- |\n| 4% |\n| 5 EUR |\n",
                );
                cx.get_is("t.vx", "t[1].churn", "4%/month")?;
                let j = cx.check_json("t.vx", 1)?;
                has(
                    &one(&j, "errors", "type")?,
                    "message",
                    "column `churn` holds %/month values, found EUR",
                )
            },
        },
        Case {
            id: "37",
            run: |cx| {
                cx.vx("u.vx", "table u\n| a | b\n| 1 | 2\n");
                let j = cx.json(&["get", "u.vx", "u"], 0)?;
                check(j["values"]["u"]["columns"] == json!(["a", "b"]), || {
                    format!("u: {j}")
                })?;
                cx.get_is("u.vx", "u[1].b", "2")
            },
        },
        Case {
            id: "38",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| a |\n| - |\n| 1,000.123,456 |\n| 0,001 |\n",
                );
                let j = cx.json(&["get", "t.vx", "t[1].a", "t[2].a"], 0)?;
                let v = &j["values"];
                check(
                    v["t[1].a"]["value"] == "1,000.123,456" && v["t[2].a"]["value"] == "0,001",
                    || format!("text both: {j}"),
                )
            },
        },
        Case {
            id: "39",
            run: |cx| {
                cx.vx("a.vx", "table t\n| p: percent |\n| - |\n| 5 |\n");
                let j = cx.check_json("a.vx", 1)?;
                has(&one(&j, "errors", "unknown-unit")?, "hint", "%")?;
                cx.vx("b.vx", "table t\n| a |\n| - |\n  | 1 |\n");
                let j = cx.check_json("b.vx", 1)?;
                has(
                    &one(&j, "errors", "parse")?,
                    "message",
                    "unexpected indentation",
                )?;
                cx.vx("c.vx", "table t\n|\n| 1 |\n");
                let j = cx.check_json("c.vx", 1)?;
                has(
                    &one(&j, "errors", "parse")?,
                    "message",
                    "a table needs at least one column",
                )?;
                cx.vx("d.vx", "table t\n| a |  # note\n| - |\n| 1 |\n");
                cx.clean("d.vx")
            },
        },
        Case {
            id: "40",
            run: |cx| {
                let text = vx("lst = [1, 2]\n");
                cx.write("l.vx", &text);
                cx.vinex(&["calc", "l.vx"]).exit(0)?;
                check(cx.read("l.vx") == text, || {
                    format!("calc: {}", cx.read("l.vx"))
                })
            },
        },
        Case {
            id: "41",
            run: |cx| {
                cx.vx("a.vx", "x = 1 +  # => 99\n    2\nlit = 5  # => 4\n");
                let j = cx.check_json("a.vx", 0)?;
                let lines: Vec<Json> = diags(&j, "warnings", "stale-annotation")
                    .iter()
                    .map(|d| d["line"].clone())
                    .collect();
                check(lines == [json!(2), json!(4)], || format!("stale: {j}"))?;
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                let want = vx("x = 1 +\n    2  # => 3\nlit = 5\n");
                check(cx.read("a.vx") == want, || {
                    format!("calc: {:?}", cx.read("a.vx"))
                })?;
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                cx.vinex(&["calc", "--check", "a.vx"]).exit(0)?;
                check(cx.read("a.vx") == want, || {
                    "a second calc changed it".into()
                })
            },
        },
        Case {
            id: "42",
            run: |cx| {
                // Computed values (not literal inputs, which aren't annotated:
                // case 41), so the case is only about which `# =>` is the marker.
                cx.vx(
                    "a.vx",
                    "x = 1 + 1  # TODO: syntax is \"# => value\" here\n\
                     y = 1 + 0  # tip: write # => to see results\n\
                     z = 1 + 1  # main KPI  # => 9\n",
                );
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                let want = vx("x = 1 + 1  # TODO: syntax is \"# => value\" here  # => 2\n\
                     y = 1 + 0  # tip: write # => to see results  # => 1\n\
                     z = 1 + 1  # main KPI  # => 2\n");
                check(cx.read("a.vx") == want, || {
                    format!("calc: {:?}", cx.read("a.vx"))
                })
            },
        },
        Case {
            id: "43",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| a | b = a * 2 |\n| - | --------- |\n| 1 | = 5 |\n",
                );
                cx.vinex(&["check", "t.vx", "--overrides"])
                    .exit(0)?
                    .all_has("override: t[1].b = 5 (the column formula gives 2)")?;
                let j = cx.json(&["check", "t.vx", "--overrides"], 0)?;
                let o = &j["overrides"];
                check(
                    o.as_array().map(Vec::len) == Some(1)
                        && o[0]["name"] == "t[1].b"
                        && o[0]["formula"] == "5"
                        && o[0]["column_value"]["display"] == "2",
                    || format!("overrides: {j}"),
                )
            },
        },
        Case {
            id: "44",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| plan | since: date |\n| ---- | ----------- |\n\
                     | a | 2026-01-01 |\n| b | 2026-02-01 |\n| c |  |\nn = 2\n",
                );
                cx.get_is("t.vx", "t[ISBLANK(since)].plan", "\"c\"")?;
                cx.get_is("t.vx", "t[n].plan", "\"b\"")
            },
        },
        Case {
            id: "45",
            run: |cx| {
                cx.vx(
                    "g.vx",
                    "grid g\n  A1: 1\n  A2: 2\n  B1: 3\n  C1: = SUM(A:A)\n  C2: = SUM(1:1)\n",
                );
                cx.get_is("g.vx", "g.C1", "3")?;
                cx.get_is("g.vx", "g.C2", "7")?;
                cx.vx("h.vx", "grid h\n  A1:B1: 7\n");
                let j = cx.check_json("h.vx", 1)?;
                has(
                    &one(&j, "errors", "parse")?,
                    "message",
                    "a grid line is `REF: value`",
                )?;
                cx.vx("k.vx", "grid k\n  XFE1: 5\n");
                let j = cx.check_json("k.vx", 1)?;
                has(&one(&j, "errors", "parse")?, "message", "past column XFD")
            },
        },
        Case {
            id: "46",
            run: |cx| {
                let rates = [
                    "rate EUR = 1.08 USD",
                    "rate USD = 5 BRL",
                    "rate EUR = 0.85 GBP",
                    "rate GBP = 150 JPY",
                    "rate JPY = 0.1 BRL",
                ];
                let rest =
                    "a = 1 EUR to BRL\nb = 1 EUR to USD\nrate CHF = 11 SEK\nc = 1 CHF to SEK\n";
                for reversed in [false, true] {
                    let mut lines = rates.to_vec();
                    if reversed {
                        lines.reverse();
                    }
                    cx.vx("r4.vx", &format!("{}\n{rest}", lines.join("\n")));
                    let j = cx.check_json("r4.vx", 1)?;
                    let e = one(&j, "errors", "rate-conflict")?;
                    if !reversed {
                        check(e["line"] == 6, || format!("at line 6: {e}"))?;
                    }
                    has(&e, "message", "GBP")?;
                    has(&e, "message", "JPY")?;
                    let v = cx.json(&["get", "r4.vx", "a", "b", "c"], 1)?["values"].clone();
                    check(
                        v["a"]["error"]["code"] == "rate-conflict"
                            && v["b"]["error"]["code"] == "rate-conflict"
                            && v["c"]["display"] == "11 SEK",
                        || format!("values (reversed: {reversed}): {v}"),
                    )?;
                }
                Ok(())
            },
        },
        Case {
            id: "47",
            run: |cx| {
                cx.vx("a.vx", "rate EUR = 1.08 USD\nrate USD = 0.5 EUR\n");
                diag_at(&cx.check_json("a.vx", 1)?, "errors", "duplicate-name", 3, 6)?;
                cx.vx("b.vx", "rate EUR = 1.08 EUR\n");
                one(&cx.check_json("b.vx", 1)?, "errors", "parse").map(|_| ())
            },
        },
        Case {
            id: "48",
            run: |cx| {
                cx.vx("a.vx", "users = 50\nper_user = 100 USD/users\n");
                let j = cx.check_json("a.vx", 1)?;
                has(
                    &diag_at(&j, "errors", "unknown-unit", 3, 20)?,
                    "hint",
                    "write `100 USD / users`",
                )
            },
        },
        Case {
            id: "49",
            run: |cx| {
                cx.vx("a.vx", "unit hour\n");
                let j = cx.check_json("a.vx", 1)?;
                has(
                    &one(&j, "errors", "duplicate-name")?,
                    "message",
                    "`hour` is a built-in unit (`h`)",
                )?;
                cx.vx("b.vx", "unit Hour\n");
                cx.check_json("b.vx", 0)?;
                cx.vx("c.vx", "unit box\nunit boxes\n");
                one(&cx.check_json("c.vx", 1)?, "errors", "duplicate-name").map(|_| ())
            },
        },
        Case {
            id: "50",
            run: |cx| {
                cx.eval_is("1 km*m", "0.001 km^2")?;
                cx.eval_is("SQRT(4 km*m)", "0.0632456 km")
            },
        },
        Case {
            id: "51",
            run: |cx| {
                cx.eval_is("1 VED", "1 VED")?;
                let j = cx.eval_err("1 ZWL", None, "unknown-unit")?;
                has(&j["value"]["error"], "hint", "ZWG")?;
                cx.eval_is("1.23456 CLF", "1.2346 CLF")?;
                cx.eval_is("2 XAU", "2 XAU")
            },
        },
        Case {
            id: "52",
            run: |cx| {
                for (decl, expr, shown) in [
                    ("unit box", "3 box * 1", "3 boxes"),
                    ("unit key", "3 key * 1", "3 keys"),
                    ("unit person (people)", "2 person * 1", "2 people"),
                ] {
                    cx.vx("u.vx", &format!("{decl}\nx = {expr}\n"));
                    cx.get_is("u.vx", "x", shown)?;
                }
                Ok(())
            },
        },
        Case {
            id: "53",
            run: |cx| {
                cx.eval_is("2 centimetres to m", "0.02 m")?;
                cx.eval_is("2 hrs to min", "120 min")?;
                cx.eval_is("1 kilobyte to B", "1,000 B")
            },
        },
        Case {
            id: "54",
            run: |cx| {
                let j = cx.eval_err("3 foo", None, "unknown-unit")?;
                has(&j["value"]["error"], "hint", "did you mean `foot`?")?;
                let j = cx.eval_err("3 usd", None, "unknown-unit")?;
                let hint = j["value"]["error"]["hint"].as_str().unwrap_or_default();
                check(hint.contains("USD") && !hint.contains(','), || {
                    format!("hint `USD` only: {j}")
                })
            },
        },
        Case {
            id: "55",
            run: |cx| {
                let j = cx
                    .eval_err("1 EUR to JPY", None, "unit-mismatch")
                    .or_else(|_| cx.eval_err("1 EUR to JPY", None, "rate-conflict"))?;
                has(
                    &j["value"]["error"],
                    "hint",
                    "declare how many JPY one EUR is worth: `rate EUR = n JPY`",
                )
            },
        },
        Case {
            id: "56",
            run: |cx| {
                cx.eval_is("2026-01-01 + 24 h", "2026-01-02")?;
                let j = cx.eval_err("2026-01-01 + 36 h", None, "type")?;
                has(&j["value"]["error"], "message", "dates move by whole days")
            },
        },
        Case {
            id: "57",
            run: |cx| {
                let j = cx.json(&["eval", "3 months to days"], 0)?;
                diag_at(&j, "warnings", "convention", 1, 10)?;
                check(j["value"]["display"] == "91.3106 days", || {
                    format!("value: {j}")
                })?;
                let quiet = |args: &[&str]| -> Outcome {
                    cx.vinex(args).exit(0)?.all_lacks("convention")?;
                    Ok(())
                };
                quiet(&["eval", "1 year to months"])?;
                quiet(&["eval", "PMT(6%/year to %/month, 30 years, 300000 USD)"])?;
                let mut t = vx("table t\n| m: months | d = m to days |\n| - | - |\n");
                t.push_str(&"| 1 | |\n".repeat(1000));
                cx.write("a.vx", t);
                one(&cx.check_json("a.vx", 0)?, "warnings", "convention")?;
                cx.vx("b.vx", "table t\n| d: days |\n| - |\n| 1 month |\n| 2 |\n");
                diag_at(&cx.check_json("b.vx", 0)?, "warnings", "convention", 5, 3)?;
                cx.vx(
                    "c.vx",
                    "table t\n| d: days |\n| - |\n| 40 |\nx = t where d > 1 month\n",
                );
                diag_at(&cx.check_json("c.vx", 0)?, "warnings", "convention", 6, 13).map(|_| ())
            },
        },
        Case {
            id: "58",
            run: |cx| {
                for (e, shown) in [
                    ("0.0004 USD/kWh", "0.0004 USD/kWh"),
                    ("0.015 USD", "0.015 USD"),
                    ("0.001%", "0.001%"),
                    ("0.000137 to %", "0.0137%"),
                    ("12.345 USD", "12.35 USD"),
                    ("5.001 USD", "5 USD"),
                    ("0.125 USD", "0.13 USD"),
                    ("1/3 to %", "33.33%"),
                ] {
                    cx.eval_is(e, shown)?;
                }
                Ok(())
            },
        },
        Case {
            id: "59",
            run: |cx| {
                for (e, shown) in [
                    ("1e30", "1e30"),
                    ("2^200", "1.60694e60"),
                    ("1e-30", "1e-30"),
                    ("3.3e15 IDR", "3,300,000,000,000,000 IDR"),
                    ("1e21 USD", "1e21 USD"),
                    ("1e-7", "1e-7"),
                    ("1e-6", "0.000001"),
                ] {
                    cx.eval_is(e, shown)?;
                }
                Ok(())
            },
        },
        Case {
            id: "60",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| a | b = 1 / a |\n| - | --------- |\n| 1 |   |\n| 0 |   |\n",
                );
                for (e, code) in [
                    ("XLOOKUP(1/0, [1,2], [3,4])", "div-zero"),
                    ("SWITCH(1, 1/0, \"x\", \"y\")", "div-zero"),
                    ("TEXT(1/0, \"0.00\")", "div-zero"),
                    ("\"a\" & [1, 1/0]", "div-zero"),
                    ("\"a\" & t", "type"),
                    ("XLOOKUP(5, [1 USD, 5 USD], [3, 4])", "unit-mismatch"),
                ] {
                    cx.eval_err(e, Some("t.vx"), code)?;
                }
                let j = cx.eval_err("t sort by b", Some("t.vx"), "div-zero")?;
                let at = &j["value"]["error"];
                check(at["line"] == 6, || format!("located at row 2's cell: {j}"))
            },
        },
        Case {
            id: "61",
            run: |cx| {
                cx.vx(
                    "b.vx",
                    "x = blank\ntable t\n| a | b |\n| - | - |\n| 1 | 2 |\n",
                );
                for e in [
                    "CONCAT(\"a\", x)",
                    "LEN(x)",
                    "x to km",
                    "SWITCH(x, 1, \"a\", \"b\")",
                    "XLOOKUP(x, t.a, t.b)",
                    "YEAR(x)",
                ] {
                    cx.eval_err(e, Some("b.vx"), "blank")?;
                }
                let j = cx.eval_err("x == blank", Some("b.vx"), "blank")?;
                has(&j["value"]["error"], "hint", "ISBLANK(x)")
            },
        },
        Case {
            id: "62",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t\n| r |\n| - |\n| EU |\n|  |\n| US |\neu = t where r == \"EU\"\n",
                );
                let j = cx.json(&["get", "t.vx", "eu"], 1)?;
                let e = &j["values"]["eu"]["error"];
                check(e["code"] == "blank", || format!("eu: {j}"))?;
                has(e, "message", "row 2")?;
                has(e, "hint", "not ISBLANK(r) and")?;
                has(e, "hint", "(r ?? \"\") ==")
            },
        },
        Case {
            id: "63",
            run: |cx| {
                cx.vx("l.vx", "x = [1, 1/0]\nl = [1, [2, 1/0]]\n");
                let j = cx.check_json("l.vx", 1)?;
                let names: Vec<Json> = diags(&j, "errors", "div-zero")
                    .iter()
                    .map(|d| d["names"].clone())
                    .collect();
                check(names == [json!(["x[2]"]), json!(["l[2][2]"])], || {
                    format!("names: {j}")
                })?;
                let j = cx.json(&["get", "l.vx", "IFERROR(x, 0)"], 1)?;
                check(j["values"]["IFERROR(x, 0)"]["type"] == "list", || {
                    format!("IFERROR(x, 0): {j}")
                })
            },
        },
        Case {
            id: "64",
            run: |cx| {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"));
                let mut files = vec![root.join("SPEC.md"), root.join("README.md")];
                for e in std::fs::read_dir(root.join("examples")).unwrap().flatten() {
                    files.push(e.path());
                }
                let files: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
                let mut args: Vec<&str> = vec!["calc", "--check"];
                args.extend(files.iter().map(String::as_str));
                cx.vinex(&args).exit(0)?;
                args[0] = "check";
                args.remove(1);
                let j = cx.json(&args, 0)?;
                check(
                    j["errors"] == json!([]) && j["warnings"] == json!([]),
                    || format!("diagnostics: {j}"),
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

/// Runs a case in a fresh directory; also reports whether any command
/// timed out. A panic in the case (a schema violation tests/common found)
/// is a failure.
fn run_case(c: &Case, limit: Duration) -> (Run, bool) {
    let cx = Cx {
        dir: case_dir(c.id),
        limit,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (c.run)(&cx)))
        .unwrap_or_else(|p| {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Err(format!("panicked: {msg}"))
        });
    let _ = std::fs::remove_dir_all(&cx.dir);
    let crashes = cx.crashes.take();
    let run = match outcome {
        _ if !crashes.is_empty() => Run::Crashed(crashes.join("\n\n")),
        Ok(()) => Run::Passed,
        Err(e) => Run::Failed(e),
    };
    (run, cx.timed_out.get())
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
        if std::env::var_os("VINEX_CONTRACT_VERBOSE").is_some() {
            eprintln!("pending case {} fails: {e}\n", c.id);
        }
    }
    verdict(c.id, pending, run)
}

fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-contract-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn m3a_acceptance() {
    let cases = cases();
    for id in PENDING {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING names unknown case {id}"
        );
    }
    let results: Vec<Outcome> = std::thread::scope(|s| {
        let handles: Vec<_> = cases.iter().map(|c| s.spawn(move || judge(c))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn a_crash_fails_the_test_even_in_a_pending_case() {
    let crash = || Run::Crashed("vinex [\"check\"] crashed".into());
    assert!(verdict("9", true, crash()).is_err());
    assert!(verdict("9", false, crash()).is_err());
    assert!(verdict("9", true, Run::Failed("no".into())).is_ok());
    assert!(verdict("9", true, Run::Passed).is_err());
    assert!(verdict("9", false, Run::Passed).is_ok());
}

#[test]
fn tests_common_measures_peak_memory_and_keeps_stderr_clean() {
    let out = common::vinex(["eval", "1 +"]).peak_memory().run();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stderr.starts_with("<expr>:1:4: error[parse]"),
        "{}",
        out.describe()
    );
    assert!(!out.stderr.contains(" real "), "{}", out.describe());
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert!(out.peak_mb.is_some(), "{out:?}");
    }
    if cfg!(target_os = "macos") {
        assert!(out.peak_mb.is_some_and(|mb| mb > 0), "{out:?}");
    }
}

/// Case 1's parts on outputs written here: the published schema is open,
/// the tests' overlay closed, and a malformed known value fails both.
#[test]
fn the_published_schema_is_open_and_the_overlay_closed() {
    use common::schema::{overlay, published, validate};
    let open = published().unwrap();
    let closed = overlay(&open);
    let eval = |value: Json| json!({"schema": 1, "ok": true, "errors": [], "warnings": [], "value": value});
    let two = json!({"type": "number", "value": "2", "fraction": "2/1", "unit": null,
                     "display_hint": null, "exact": true, "display": "2"});
    let both = |j: &Json| (validate(&open, "eval", j), validate(&closed, "eval", j));
    let (o, c) = both(&eval(two.clone()));
    assert!(o.is_ok() && c.is_ok(), "{o:?} {c:?}");
    // Fields and values a later vinex may add.
    let mut extra = eval(two.clone());
    extra["extra"] = json!(1);
    extra["value"]["extra"] = json!(1);
    let money = eval(json!({"type": "money", "display": "5"}));
    let mut code = eval(two.clone());
    code["warnings"] = json!([{"severity": "warning", "code": "new-code", "message": "m",
        "hint": null, "file": null, "line": null, "col": null, "names": [], "cause": [],
        "cause_omitted": 0}]);
    for j in [&extra, &money, &code] {
        let (o, c) = both(j);
        assert!(o.is_ok(), "the published schema refuses {j}: {o:?}");
        assert!(c.is_err(), "the overlay accepts {j}");
    }
    // A malformed known value.
    let mut no_fraction = two.clone();
    no_fraction.as_object_mut().unwrap().remove("fraction");
    let bad_value = json!({"type": "number", "value": "12.50", "fraction": "25/2",
        "unit": null, "display_hint": null, "exact": true, "display": "12.5"});
    let short = json!({"type": "list", "display": "[1]", "truncated": false});
    for v in [no_fraction, bad_value, short] {
        let (o, c) = both(&eval(v.clone()));
        assert!(o.is_err() && c.is_err(), "{v} is accepted: {o:?} {c:?}");
    }
    // Only canonical numbers.
    let number = |value: &str, fraction: &str| {
        let mut n = two.clone();
        n["value"] = json!(value);
        n["fraction"] = json!(fraction);
        eval(n)
    };
    for value in [
        "0",
        "-1.5",
        "0.000001",
        "1234567890123456789012345678901234",
        "1e34",
        "-1.5e-7",
        "1e-30",
    ] {
        assert!(
            validate(&open, "eval", &number(value, "1/1")).is_ok(),
            "{value}"
        );
    }
    for value in [
        "-0",
        "1e5",
        "1.5e0",
        "0.0000001",
        "12345678901234567890123456789012345",
        "1e-6",
        "01",
        "1.0",
    ] {
        assert!(
            validate(&open, "eval", &number(value, "1/1")).is_err(),
            "{value}"
        );
    }
    assert!(validate(&open, "eval", &number("0", "0/1")).is_ok());
    for fraction in ["-0/1", "0/2", "1/0", "01/2"] {
        assert!(
            validate(&open, "eval", &number("0", fraction)).is_err(),
            "{fraction}"
        );
    }
}

/// The schema's known codes are exactly those SPEC §12.1 lists.
#[test]
fn schema_codes_are_the_codes_spec_lists() {
    let spec =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("SPEC.md")).unwrap();
    let start = spec.find("### 12.1 Codes").unwrap();
    let end = start + spec[start..].find("### 12.2").unwrap();
    let mut listed: Vec<String> = spec[start..end]
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split_once('`').map(|(c, _)| c.to_string()))
        .collect();
    let schema = common::schema::published().unwrap();
    let mut known: Vec<String> = schema["$defs"]["Code"]["anyOf"][0]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    // `limit` is in both tables: static, and request-level for a CLI value.
    listed.sort();
    listed.dedup();
    known.sort();
    assert_eq!(known, listed);
}

#[test]
fn tests_common_finds_the_subcommand_after_global_options() {
    let sub = |args: &[&str]| {
        let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        common::subcommand(&args).map(str::to_string)
    };
    assert_eq!(
        sub(&["--max-steps", "1", "check", "f.vx", "--json"]).as_deref(),
        Some("check")
    );
    assert_eq!(
        sub(&[
            "--timeout",
            "5s",
            "--max-memory",
            "1G",
            "get",
            "--json",
            "f.vx",
            "x"
        ])
        .as_deref(),
        Some("get")
    );
    assert_eq!(
        sub(&["--max-steps=1", "eval", "1"]).as_deref(),
        Some("eval")
    );
    // A `--json` run of no command vinex has can't skip validation.
    let out = common::Out {
        code: Some(0),
        stdout: "{}".into(),
        ..Default::default()
    };
    let args: Vec<std::ffi::OsString> = ["--max-steps", "1", "--json"]
        .iter()
        .map(Into::into)
        .collect();
    assert!(common::validate(&args, &out).is_err());
}

#[test]
fn an_output_without_its_command_fields_passes_only_as_a_request_error() {
    let diag = |code: &str, names: Json| {
        json!({"severity": "error", "code": code, "message": "m", "hint": null,
               "file": "f.vx", "line": null, "col": null, "names": names, "cause": [],
               "cause_omitted": 0})
    };
    let bare =
        |e: Json| json!({"schema": 1, "ok": false, "errors": [e], "warnings": []}).to_string();
    let check = common::schema::check_output;
    // A file that can't be read stops get, eval, set and inputs.
    for code in ["path", "resource", "limit", "parse"] {
        assert!(check("get", &bare(diag(code, json!([])))).is_ok(), "{code}");
    }
    // A value's error doesn't: `values` must be there.
    assert!(check("get", &bare(diag("div-zero", json!(["total"])))).is_err());
    assert!(check("eval", &bare(diag("div-zero", json!([])))).is_err());
    // check and calc always give each file its entry.
    assert!(check("check", &bare(diag("path", json!([])))).is_err());
    assert!(check("calc", &bare(diag("path", json!([])))).is_err());
}

/// Under `/usr/bin/time` (macOS) a time limit would kill `time`, not vinex.
#[test]
#[should_panic(expected = "peak_memory() can't be combined with limit()")]
fn tests_common_refuses_a_time_limit_with_peak_memory() {
    common::vinex(["eval", "1"])
        .peak_memory()
        .limit(Duration::from_secs(5))
        .run();
}
