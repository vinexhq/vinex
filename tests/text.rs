//! M2 acceptance test ("text safety"): every case from `plans/m2-text-safety.md`
//! §6, driven through the real binary.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that every
//! delivered case passes and that every pending case **still fails**, so a phase
//! that makes a case pass must move it out of `PENDING` (the pattern of
//! `tests/safety.rs`). Cases that already hold before M2 (no warning on
//! ordinary names, the timing bound) are guards: delivered from the start.

use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Case ids not yet delivered. M2 is done when this is empty.
const PENDING: &[&str] = &[
    "6", "7", "8", "9", "10", "11", "12", "13", "15b", "15c", "15d", "16", "17", "19", "20",
];

/// "No hang": a delivered case's commands each finish within this.
const NO_HANG: Duration = Duration::from_secs(30);
/// Pending cases are only run to see them fail; don't wait long.
const PENDING_LIMIT: Duration = Duration::from_secs(5);

/// Case 22's relative bound. `check` on 100,000 distinct names, divided by
/// `check` on a 100,000-row table (the reference: no names), took this much
/// before M2: 1.63 s / 0.55 s with the debug binary, at 7469f3f on an Apple M1
/// Pro (release: 0.23 s / 0.07 s). A ratio, so it holds on any machine; M2
/// may make it at most 1.5 times larger.
const PRE_M2_RATIO: f64 = 2.96;

type Outcome = Result<(), String>;

/// Cases that measure time: run one at a time, after the others.
const ALONE: &[&str] = &["22"];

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

struct Out {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    timed_out: bool,
    elapsed: Duration,
}

impl Out {
    /// A panic, a stack overflow, or an exit that isn't one of vinex's codes.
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

    fn all_lacks(&self, needle: &str) -> Result<&Self, String> {
        if self.all().contains(needle) {
            return Err(format!("output contains `{needle:?}`: {}", self.describe()));
        }
        Ok(self)
    }

    /// Exactly `n` diagnostics `label` (e.g. `warning[case-name]`) on stderr.
    fn count(&self, label: &str, n: usize) -> Result<&Self, String> {
        let found = self.stderr.matches(&format!(" {label}:")).count();
        check(found == n, || {
            format!("expected {n} `{label}`, got {found}: {}", self.describe())
        })?;
        Ok(self)
    }

    /// Exactly `shown` on stdout (trailing newline aside).
    fn stdout_is(&self, shown: &str) -> Result<&Self, String> {
        check(self.stdout.trim_end() == shown, || {
            format!("expected `{shown}`: {}", self.describe())
        })?;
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

/// `s` in UTF-16, little-endian.
fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn utf16be(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

impl Cx {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        std::fs::write(self.path(name), contents).unwrap();
    }

    /// The file `name` holds exactly `expected`.
    fn holds(&self, name: &str, expected: impl AsRef<[u8]>) -> Outcome {
        let now = std::fs::read(self.path(name)).unwrap_or_default();
        let expected = expected.as_ref();
        check(now == expected, || {
            format!(
                "{name} is not as expected:\n--- expected\n{:?}\n--- actual\n{:?}",
                String::from_utf8_lossy(expected),
                String::from_utf8_lossy(&now)
            )
        })
    }

    fn vinex(&self, args: &[&str]) -> Out {
        self.vinex_stdin(args, None)
    }

    /// Runs the binary in the case directory, killing it after `self.limit`.
    fn vinex_stdin(&self, args: &[&str], stdin: Option<Vec<u8>>) -> Out {
        let start = Instant::now();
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
            std::thread::sleep(Duration::from_millis(5));
        };
        let elapsed = start.elapsed();
        if let Some(w) = writer {
            let _ = w.join();
        }
        let out = Out {
            code: status.and_then(|s| s.code()),
            stdout: out.join().unwrap(),
            stderr: err.join().unwrap(),
            timed_out,
            elapsed,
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

    /// `check name` exits 1 and its first error is `file:line:col: error[code]`
    /// with a message containing `says`.
    fn error_at(&self, name: &str, at: &str, code: &str, says: &str) -> Outcome {
        let out = self.vinex(&["check", name]);
        out.exit(1)?
            .stderr_has(&format!("{name}:{at}: error[{code}]: "))?
            .stderr_has(says)?;
        let first = out.stderr.lines().find(|l| l.contains(": error["));
        check(
            first.is_some_and(|l| l.starts_with(&format!("{name}:{at}:"))),
            || format!("the first error is not at {at}: {}", out.describe()),
        )
    }

    /// `check name` exits 0 with no diagnostic at all.
    fn clean(&self, name: &str) -> Outcome {
        self.vinex(&["check", name])
            .exit(0)?
            .all_lacks("warning")?
            .all_lacks("error")?;
        Ok(())
    }
}

/// An encoding error is reported without any text of the file, and the file
/// is never written.
fn unreadable(cx: &Cx, name: &str, at: &str, says: &str, secret: &str) -> Outcome {
    let before = std::fs::read(cx.path(name)).unwrap();
    let out = cx.vinex(&["check", name]);
    out.exit(1)?
        .stderr_has(&format!("{name}:{at}: error[parse]: {says}"))?
        .all_lacks(secret)?
        .all_lacks("\0")?
        .all_lacks("\\u{0}")?;
    check(out.stderr.lines().all(|l| !l.contains(" | ")), || {
        format!("a source line is printed: {}", out.describe())
    })?;
    let j = cx.vinex(&["check", name, "--json"]).json()?;
    let e = &j["files"][0]["errors"][0];
    let (line, col) = at.split_once(':').unwrap();
    check(
        e["code"] == "parse"
            && e["line"] == line.parse::<u64>().unwrap()
            && e["col"] == col.parse::<u64>().unwrap()
            && j["files"][0]["errors"].as_array().map(Vec::len) == Some(1),
        || format!("JSON: {j}"),
    )?;
    cx.vinex(&["calc", name]).exit(1)?.all_lacks(secret)?;
    cx.holds(name, &before)?;
    cx.vinex(&["set", name, "x=2", "--write"])
        .exit(1)?
        .all_lacks(secret)?;
    cx.holds(name, &before)
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            run: |cx| {
                // A BOM is accepted, kept, and the version line goes after it.
                cx.write("a.vx", [BOM, b"x = 1\n"].concat());
                cx.vinex(&["calc", "a.vx"]).exit(0)?;
                cx.holds("a.vx", [BOM, b"# vinex 0.1\nx = 1\n"].concat())?;
                cx.clean("a.vx")?;
                // Columns on the first line don't count the BOM.
                cx.write("c.vx", [BOM, b"x = )\n"].concat());
                cx.vinex(&["check", "c.vx"])
                    .exit(1)?
                    .stderr_has("c.vx:1:5: error[parse]")?;
                // Markdown keeps its BOM too.
                cx.write(
                    "a.md",
                    [BOM, b"```vinex\nx = 1 + 1  # => 0\n```\n"].concat(),
                );
                cx.vinex(&["calc", "a.md"]).exit(0)?;
                cx.holds(
                    "a.md",
                    [BOM, b"```vinex\nx = 1 + 1  # => 2\n```\n"].concat(),
                )?;
                // `calc -` prints the document with its BOM, the version line after it.
                let out = cx.vinex_stdin(&["calc", "-"], Some([BOM, b"x = 1\n"].concat()));
                out.exit(0)?
                    .stdout_is("\u{feff}# vinex 0.1\nx = 1")
                    .map(|_| ())
            },
        },
        Case {
            id: "2",
            run: |cx| {
                let text = [b"\xFF\xFE".as_slice(), &utf16le("x = 1\nsecret = 2\n")].concat();
                cx.write("a.vx", &text);
                unreadable(
                    cx,
                    "a.vx",
                    "1:1",
                    "this file is UTF-16 or UTF-32; vinex reads UTF-8",
                    "secret",
                )?;
                cx.vinex(&["check", "a.vx"])
                    .stderr_has("hint: save it as UTF-8")?;
                // Big-endian, and Markdown.
                let text = [b"\xFE\xFF".as_slice(), &utf16be("x = 1\nsecret = 2\n")].concat();
                cx.write("b.md", &text);
                unreadable(
                    cx,
                    "b.md",
                    "1:1",
                    "this file is UTF-16 or UTF-32; vinex reads UTF-8",
                    "secret",
                )
            },
        },
        Case {
            id: "3",
            run: |cx| {
                cx.write("a.vx", b"x = 1\ny = \xFF\n");
                unreadable(cx, "a.vx", "2:5", "invalid UTF-8: byte 0xFF", "x = 1")?;
                // In Markdown prose, after a BOM, columns in characters.
                cx.write(
                    "b.md",
                    [BOM, "Prose é ".as_bytes(), b"\xC3(\n```vinex\nx = 1\n```\n"].concat(),
                );
                unreadable(cx, "b.md", "1:9", "invalid UTF-8: byte 0xC3", "Prose")?;
                // On stdin.
                cx.vinex_stdin(&["get", "-", "x"], Some(b"x = 1\n\xFF".to_vec()))
                    .exit(1)?
                    .stderr_has("-:2:1: error[parse]: invalid UTF-8: byte 0xFF")?;
                Ok(())
            },
        },
        Case {
            id: "4",
            run: |cx| {
                cx.write("a.vx", utf16le("x = 1\nsecret = 2\n"));
                unreadable(
                    cx,
                    "a.vx",
                    "1:1",
                    "this file is UTF-16 or UTF-32; vinex reads UTF-8",
                    "secret",
                )?;
                let wide = "this file is UTF-16 or UTF-32; vinex reads UTF-8";
                cx.write("b.vx", utf16be("x = 1\nsecret = 2\n"));
                unreadable(cx, "b.vx", "1:1", wide, "secret")?;
                // UTF-32, both byte orders.
                let utf32 = |be: bool| -> Vec<u8> {
                    "x = 1\nsecret = 2\n"
                        .chars()
                        .flat_map(|c| {
                            let n = c as u32;
                            if be {
                                n.to_be_bytes()
                            } else {
                                n.to_le_bytes()
                            }
                        })
                        .collect()
                };
                cx.write("c.vx", utf32(false));
                unreadable(cx, "c.vx", "1:1", wide, "secret")?;
                cx.write("d.vx", utf32(true));
                unreadable(cx, "d.vx", "1:1", wide, "secret")?;
                // A NUL further on is located.
                cx.write("e.vx", "secret = 1\ny = \0\n");
                unreadable(cx, "e.vx", "2:5", "a NUL byte (U+0000)", "secret")
            },
        },
        Case {
            id: "5",
            run: |cx| {
                cx.vinex_stdin(&["get", "-", "x"], Some([BOM, b"x = 2\n"].concat()))
                    .exit(0)?
                    .stdout_is("2")?;
                Ok(())
            },
        },
        Case {
            id: "6",
            run: |cx| {
                // Precomposed and decomposed `café` are one name.
                cx.write("a.vx", "café = 1\nx = cafe\u{301} + 1\n");
                cx.vinex(&["get", "a.vx", "x"]).exit(0)?.stdout_is("2")?;
                Ok(())
            },
        },
        Case {
            id: "7",
            run: |cx| {
                cx.write("a.vx", "ｐｒｉｃｅ = 1\ny = price + 1\n");
                cx.vinex(&["get", "a.vx", "y"]).exit(0)?.stdout_is("2")?;
                Ok(())
            },
        },
        Case {
            id: "8",
            run: |cx| {
                cx.write("a.vx", "\u{2126} = 1\n\u{3a9} = 2\n");
                cx.error_at("a.vx", "2:1", "duplicate-name", "")
            },
        },
        Case {
            id: "9",
            run: |cx| {
                cx.write("a.vx", "a\u{200c}b = 1\n");
                cx.error_at("a.vx", "1:2", "parse", "U+200C")
            },
        },
        Case {
            id: "10",
            run: |cx| {
                cx.write("a.vx", "price\u{3164} = 1\n");
                cx.error_at("a.vx", "1:6", "parse", "U+3164")
            },
        },
        Case {
            id: "11",
            run: |cx| {
                cx.write("a.vx", "a\u{b7}b = 1\n");
                cx.error_at("a.vx", "1:2", "parse", "U+00B7")
            },
        },
        Case {
            id: "12",
            run: |cx| {
                cx.write("a.vx", "# vinex 0.1\n# note \u{202e} here\nx = 1\n");
                cx.error_at("a.vx", "2:8", "parse", "U+202E")?;
                cx.write("b.vx", "# vinex 0.1\n# a\u{2028}b\nx = 1\n");
                cx.error_at("b.vx", "2:4", "parse", "U+2028")
            },
        },
        Case {
            id: "13",
            run: |cx| {
                cx.write("a.vx", "s = \"ab\u{202e}cd\"\n");
                cx.error_at("a.vx", "1:8", "parse", "U+202E")?;
                cx.vinex(&["check", "a.vx"]).stderr_has("\\u{202e}")?;
                Ok(())
            },
        },
        Case {
            id: "14",
            run: |cx| {
                cx.write("a.vx", "# vinex 0.1\ns = \"ab\\u{202e}cd\"\n");
                cx.clean("a.vx")?;
                cx.vinex(&["get", "a.vx", "s"])
                    .exit(0)?
                    .stdout_is("\"ab\\u{202e}cd\"")?;
                Ok(())
            },
        },
        Case {
            id: "15",
            run: |cx| {
                // RLM in Hebrew, ZWNJ in Persian: real prose.
                cx.write(
                    "a.vx",
                    "# vinex 0.1\n# שלום\u{200f} and می\u{200c}خواهم\nx = 1\n",
                );
                cx.clean("a.vx")
            },
        },
        Case {
            id: "15b",
            run: |cx| {
                cx.write(
                    "a.vx",
                    "# vinex 0.1\ns = \"admin\u{200b}\"\nt = \"👨\u{200d}👩\u{200d}👧 ❤\u{fe0f}\"\n",
                );
                let out = cx.vinex(&["check", "a.vx"]);
                out.exit(0)?
                    .count("warning[invisible-text]", 1)?
                    .stderr_has("a.vx:2:")?
                    .all_lacks("a.vx:3:")?;
                cx.vinex(&["get", "a.vx", "s"])
                    .exit(0)?
                    .stdout_is("\"admin\\u{200b}\"")?;
                Ok(())
            },
        },
        Case {
            id: "15c",
            run: |cx| {
                cx.write("a.vx", "s = \"a\u{2028}b\"\n");
                cx.error_at("a.vx", "1:7", "parse", "U+2028")?;
                cx.write("b.vx", "# a\u{e0041}b\nx = 1\n");
                cx.error_at("b.vx", "1:4", "parse", "U+E0041")?;
                // U+FEFF after the start is invisible, not a byte order mark:
                // a second one at the start, and one in a name, are named and
                // shown escaped.
                for (text, at) in [
                    ("\u{feff}\u{feff}x = 1\n", "1:1"),
                    ("x = 1\ny\u{feff} = 2\n", "2:2"),
                ] {
                    cx.write("c.vx", text);
                    cx.error_at("c.vx", at, "parse", "U+FEFF")?;
                    cx.vinex(&["check", "c.vx"])
                        .stderr_has("\\u{feff}")?
                        .all_lacks("\u{feff}")?;
                }
                Ok(())
            },
        },
        Case {
            id: "15d",
            run: |cx| {
                cx.write("a.vx", "x² = 1\ny = x2 + 1\n");
                cx.vinex(&["get", "a.vx", "y"]).exit(0)?.stdout_is("2")?;
                cx.write("b.vx", "𝐭𝐫𝐮𝐞 = 1\n");
                cx.error_at("b.vx", "1:1", "parse", "looks like the keyword `true`")
            },
        },
        Case {
            id: "16",
            run: |cx| {
                cx.write("a.vx", "price = 1\npr\u{456}ce = 2\n");
                let out = cx.vinex(&["check", "a.vx"]);
                out.exit(0)?
                    .count("warning[confusable-name]", 1)?
                    .stderr_has("a.vx:2:1: warning[confusable-name]: ")?
                    .stderr_has("(line 1)")?;
                Ok(())
            },
        },
        Case {
            id: "17",
            run: |cx| {
                // Cyrillic `АВЅ`, then Cyrillic `а` + Latin `bs`: each looks
                // like the built-in `ABS`.
                cx.write("a.vx", "fn \u{410}\u{412}\u{405}(x) = x\n");
                cx.write("b.vx", "fn \u{430}bs(x) = x\n");
                for f in ["a.vx", "b.vx"] {
                    let out = cx.vinex(&["check", f]);
                    out.exit(0)?.count("warning[confusable-name]", 1)?;
                    let w = out.stderr.lines().find(|l| l.contains("confusable-name"));
                    check(w.is_some_and(|w| w.contains("`ABS`")), || {
                        format!("{f}: the warning doesn't name `ABS`: {}", out.describe())
                    })?;
                }
                Ok(())
            },
        },
        Case {
            id: "18",
            run: |cx| {
                cx.write("a.vx", "# vinex 0.1\nrn = 1\nm = 2\nI = 3\nl = 4\n");
                cx.clean("a.vx")
            },
        },
        Case {
            id: "19",
            run: |cx| {
                // `aoepcx` with each letter Latin or Cyrillic: 64 look-alikes.
                let pairs = [
                    ('a', '\u{430}'),
                    ('o', '\u{43e}'),
                    ('e', '\u{435}'),
                    ('p', '\u{440}'),
                    ('c', '\u{441}'),
                    ('x', '\u{445}'),
                ];
                let mut src = String::from("# vinex 0.1\n");
                for n in 0..50 {
                    for (i, (latin, cyrillic)) in pairs.iter().enumerate() {
                        src.push(if n >> i & 1 == 0 { *latin } else { *cyrillic });
                    }
                    src.push_str(&format!(" = {n}\n"));
                }
                cx.write("a.vx", src);
                cx.vinex(&["check", "a.vx"])
                    .exit(0)?
                    .count("warning[confusable-name]", 1)?;
                Ok(())
            },
        },
        Case {
            id: "20",
            run: |cx| {
                cx.write(
                    "a.vx",
                    "# vinex 0.1\nPrice = 1\nprice = 2\n\ntable t\n| Total | total |\n| - | - |\n| 1 | 2 |\n",
                );
                cx.vinex(&["check", "a.vx"])
                    .exit(0)?
                    .count("warning[case-name]", 2)?;
                // A column and a top-level name are different scopes.
                cx.write(
                    "b.vx",
                    "# vinex 0.1\ntotal = 1\n\ntable t\n| Total |\n| - |\n| 1 |\n",
                );
                cx.clean("b.vx")
            },
        },
        Case {
            id: "21",
            run: |cx| {
                cx.write(
                    "a.vx",
                    "# vinex 0.1\nΔprice = 1\nσ_daily = 2\n税金 = 3\npreço = 4\nkΩ = 5\n",
                );
                cx.clean("a.vx")
            },
        },
        Case {
            id: "22",
            run: |cx| {
                // 100,000 distinct names, half of them non-ASCII (no two alike),
                // against a 100,000-row table of numbers. Best of three each.
                let mut names = String::from("# vinex 0.1\n");
                let mut rows = String::from("# vinex 0.1\ntable t\n| a |\n| - |\n");
                for i in 0..100_000 {
                    let name = if i % 2 == 0 { "v" } else { "α" };
                    names.push_str(&format!("{name}{i} = {i}\n"));
                    rows.push_str(&format!("| {i} |\n"));
                }
                cx.write("names.vx", names);
                cx.write("rows.vx", rows);
                let (mut t_names, mut t_rows) = (Duration::MAX, Duration::MAX);
                for _ in 0..3 {
                    let out = cx.vinex(&["check", "names.vx"]);
                    out.exit(0)?.all_lacks("warning")?;
                    t_names = t_names.min(out.elapsed);
                    let out = cx.vinex(&["check", "rows.vx"]);
                    out.exit(0)?;
                    t_rows = t_rows.min(out.elapsed);
                }
                let ratio = t_names.as_secs_f64() / t_rows.as_secs_f64();
                // Always shown, even when the test passes (`writeln!` to the
                // handle isn't captured), so CI records each OS's ratio.
                let _ = writeln!(
                    std::io::stderr(),
                    "case 22: {ratio:.2} ({t_names:?} / {t_rows:?}; {} {}; before M2 {PRE_M2_RATIO})",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                );
                check(ratio <= 1.5 * PRE_M2_RATIO, || {
                    format!(
                        "100,000 names took {t_names:?}, {ratio:.2}× the reference \
                         ({t_rows:?}); before M2: {PRE_M2_RATIO}×, the bound is 1.5 times that"
                    )
                })
            },
        },
        Case {
            id: "23",
            run: |cx| {
                let root = Path::new(env!("CARGO_MANIFEST_DIR"));
                let mut files = vec![root.join("SPEC.md"), root.join("README.md")];
                let mut examples: Vec<PathBuf> = std::fs::read_dir(root.join("examples"))
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .collect();
                examples.sort();
                files.extend(examples);
                let mut args = vec!["check".to_string(), "--json".to_string()];
                args.extend(files.iter().map(|p| p.display().to_string()));
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let out = cx.vinex(&args);
                out.exit(0)?;
                let j = out.json()?;
                for f in j["files"].as_array().into_iter().flatten() {
                    check(
                        f["errors"] == Json::Array(vec![]) && f["warnings"] == Json::Array(vec![]),
                        || format!("{}: {f}", f["file"]),
                    )?;
                }
                check(
                    j["files"].as_array().map(Vec::len) == Some(files.len()),
                    || format!("not every file checked: {j}"),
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
/// timed out.
fn run_case(c: &Case, limit: Duration) -> (Run, bool) {
    let cx = Cx {
        dir: case_dir(c.id),
        limit,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let outcome = (c.run)(&cx);
    let _ = std::fs::remove_dir_all(&cx.dir);
    let crashes = cx.crashes.take();
    let run = match outcome {
        _ if !crashes.is_empty() => Run::Crashed(crashes.join("\n\n")),
        Ok(()) => Run::Passed,
        Err(e) => Run::Failed(e),
    };
    (run, cx.timed_out.get())
}

/// Whether a case's run is what its place in `PENDING` asks for. A crash is
/// never the failure a pending case is waiting for (M2 adds checks, not
/// crash fixes): it fails the test either way.
fn verdict(id: &str, pending: bool, run: Run) -> Outcome {
    match (pending, run) {
        (_, Run::Crashed(e)) => Err(format!("case {id} crashed: {e}")),
        (false, Run::Passed) | (true, Run::Failed(_)) => Ok(()),
        (false, Run::Failed(e)) => Err(format!("case {id} fails: {e}")),
        (true, Run::Passed) => Err(format!("case {id} now passes — remove it from PENDING")),
    }
}

/// Runs a case with its time limit and gives its verdict.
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
        if std::env::var_os("VINEX_TEXT_VERBOSE").is_some() {
            eprintln!("pending case {} fails: {e}\n", c.id);
        }
    }
    verdict(c.id, pending, run)
}

fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-text-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn m2_acceptance() {
    let cases = cases();
    for id in PENDING {
        assert!(
            cases.iter().any(|c| c.id == *id),
            "PENDING names unknown case {id}"
        );
    }
    // Timed cases run alone, after the others, so they aren't measured
    // while every other case runs at once.
    let (alone, together): (Vec<&Case>, Vec<&Case>) =
        cases.iter().partition(|c| ALONE.contains(&c.id));
    let mut results: Vec<Outcome> = std::thread::scope(|s| {
        let handles: Vec<_> = together
            .into_iter()
            .map(|c| s.spawn(move || judge(c)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    results.extend(alone.into_iter().map(judge));
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn a_crash_fails_the_test_even_in_a_pending_case() {
    let crash = || Run::Crashed("vinex [\"check\"] crashed".into());
    assert!(verdict("9", true, crash()).is_err());
    assert!(verdict("9", false, crash()).is_err());
    // An ordinary failure is what a pending case is expected to give.
    assert!(verdict("9", true, Run::Failed("no".into())).is_ok());
    assert!(verdict("9", true, Run::Passed).is_err());
    assert!(verdict("9", false, Run::Passed).is_ok());
}
