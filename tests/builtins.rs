//! M3b acceptance test ("built-in semantics"): every case of
//! `plans/m3b-builtins.md` §7, driven through the real binary.
//!
//! Cases not yet delivered are listed in `PENDING`. The test asserts that every
//! delivered case passes and that every pending case **still fails**, so a phase
//! that makes a case pass must move it out of `PENDING` (the pattern of
//! `tests/contract.rs`). A crash fails the test either way. No case asserts a
//! time: timings go to the phase notes and `scripts/perf.py`.

mod common;

use common::Out;
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{Pow, Signed, Zero};
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Case ids not yet delivered. M3b is done when this is empty.
const PENDING: &[&str] = &["46"];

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

fn exit(out: &Out, code: i32) -> Outcome {
    check(!out.timed_out && out.code == Some(code), || {
        format!("expected exit {code}, got {}", out.describe())
    })
}

fn parse_json(out: &Out) -> Result<Json, String> {
    serde_json::from_str(&out.stdout)
        .map_err(|e| format!("stdout is not JSON ({e}): {}", out.describe()))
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

/// The repository's root.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

impl Cx {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Writes a `.vx` file: the version line, then `body`.
    fn vx(&self, name: &str, body: &str) {
        std::fs::write(self.path(name), vx(body)).unwrap();
    }

    /// Runs the binary in the case directory, killing it after `self.limit`.
    fn vinex(&self, args: &[&str]) -> Out {
        let out = common::vinex(args).dir(&self.dir).limit(self.limit).run();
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
        let out = self.vinex(&all);
        exit(&out, code)?;
        parse_json(&out)
    }

    /// `eval expr` exits 0 printing exactly `shown`, and no warning.
    fn eval_is(&self, expr: &str, shown: &str) -> Outcome {
        let out = self.vinex(&["eval", expr]);
        exit(&out, 0)
            .and_then(|_| {
                check(
                    out.stdout.trim_end() == shown && out.stderr.is_empty(),
                    || format!("expected `{shown}`, no warning: {}", out.describe()),
                )
            })
            .map_err(|e| format!("{expr}: {e}"))
    }

    /// Each `(expr, shown)` as [`Cx::eval_is`].
    fn evals(&self, cases: &[(&str, &str)]) -> Outcome {
        cases.iter().try_for_each(|(e, s)| self.eval_is(e, s))
    }

    /// `eval expr --json` exiting 0; the envelope.
    fn eval_json(&self, expr: &str) -> Result<Json, String> {
        self.json(&["eval", expr], 0)
            .map_err(|e| format!("{expr}: {e}"))
    }

    /// `eval expr --json` exits 1 with a value that is the error `code`;
    /// returns the error (`code`, `message`, `hint`).
    fn eval_err(&self, expr: &str, code: &str) -> Result<Json, String> {
        let j = self
            .json(&["eval", expr], 1)
            .map_err(|e| format!("{expr}: {e}"))?;
        check(j["value"]["error"]["code"] == code, || {
            format!("{expr}: expected `{code}`: {j}")
        })?;
        Ok(j["value"]["error"].clone())
    }

    /// Each expression is the error `code`.
    fn eval_errs(&self, exprs: &[&str], code: &str) -> Outcome {
        exprs
            .iter()
            .try_for_each(|e| self.eval_err(e, code).map(|_| ()))
    }

    /// `get file names… --json` exiting `code`; the envelope.
    fn get_json(&self, file: &str, names: &[&str], code: i32) -> Result<Json, String> {
        let mut args = vec!["get", file];
        args.extend(names);
        self.json(&args, code)
    }

    /// `get file` of every name: each value's display is the one given
    /// (`!code` for an error), whatever the exit code.
    fn get_displays(&self, file: &str, cases: &[(&str, &str)]) -> Outcome {
        let names: Vec<&str> = cases.iter().map(|(n, _)| *n).collect();
        let mut args = vec!["get", file];
        args.extend(&names);
        args.push("--json");
        let out = self.vinex(&args);
        check(matches!(out.code, Some(0 | 1)), || {
            format!("get exits {:?}: {}", out.code, out.describe())
        })?;
        let j = parse_json(&out)?;
        for (name, shown) in cases {
            let display = &j["values"][*name]["display"];
            check(display == shown, || {
                format!(
                    "{name}: expected `{shown}`, got {display}: {}",
                    j["values"][*name]
                )
            })?;
        }
        Ok(())
    }
}

/// A grid `g` with the input cells of cases 42 and 43 (`A9` is left
/// empty) and one formula per row of column B.
fn grid(formulas: &[&str]) -> String {
    let mut s = String::from("grid g\n  A1: 5\n  A3: true\n  A4: \"5\"\n  A5: 2026-01-01\n");
    for (i, f) in formulas.iter().enumerate() {
        s.push_str(&format!("  B{}: = {f}\n", i + 1));
    }
    s
}

/// Each formula of [`grid`] shows as given (`g.B1` first).
fn grid_is(cx: &Cx, cases: &[(&str, &str)]) -> Outcome {
    let formulas: Vec<&str> = cases.iter().map(|(f, _)| *f).collect();
    cx.vx("g.vx", &grid(&formulas));
    let names: Vec<String> = (1..=cases.len()).map(|i| format!("g.B{i}")).collect();
    let expected: Vec<(&str, &str)> = names
        .iter()
        .zip(cases)
        .map(|(n, (_, s))| (n.as_str(), *s))
        .collect();
    cx.get_displays("g.vx", &expected)
}

/// The `x.vx` of case 41.
const X_VX: &str = "grid g
  A1: 5
  A3: true
  A4: \"5\"
  A5: 2026-01-01
  A6: TRUE
  B1: = ABS(A9)
  B2: = MAX(A4, 3)
  B3: = SUM(A1:A5)
  B4: = A5 > 40000
  B5: = IF(\"TRUE\", 1, 2)
  B6: = \"x\" & 1/3
  B7: = DATE(26, 1, 1)
  B8: = TRUE + 1
  B9: = A9 >= \"\"
  B10: = SUM(A3)
  B11: = SUM(TRUE, 1)
  B12: = \"A\" < \"a\"
";

const X_OUT: &str = "g.B1 = 0
g.B2 = 3
g.B3 = 46,028
g.B4 = true
g.B5 = 1
g.B6 = \"x0.333333333333333\"
g.B7 = 1926-01-01
g.B8 = 2
g.B9 = true
g.B10 = 0
g.B11 = 2
g.B12 = false
g.A6 = true";

// ---------------------------------------------------------------------------
// The characterisation harness and the oracle (tasks 2–3).

/// Checks one characterisation file: its annotations are current and its
/// references hold.
fn check_file(path: &Path) -> Outcome {
    let file = path.display().to_string();
    // The exit code can't show staleness: every file has error cases.
    let j = run_json(&["calc", &file, "--check", "--json"])?;
    let stale: Vec<&Json> = j["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["changes"] != json!([]))
        .collect();
    check(stale.is_empty(), || {
        let changes: Vec<String> = stale.iter().map(|f| f["changes"].to_string()).collect();
        format!("{file}: stale annotations, changes {}", changes.join(" "))
    })?;
    // A line that doesn't parse is no case at all.
    let mut failures: Vec<String> = diags(&j, "errors", "parse")
        .iter()
        .map(|d| format!("{file}:{}: parse error: {}", d["line"], d["message"]))
        .collect();
    let text = std::fs::read_to_string(path).map_err(|e| format!("{file}: {e}"))?;
    let refs = references(&text).map_err(|e| format!("{file}:{e}"))?;
    // An excel-doc reference is the page of the function its case calls.
    for r in &refs {
        if let RefKind::ExcelDoc(func, _) = &r.kind {
            let called = formula_of(&text, &r.name).and_then(outermost_call);
            if called.as_deref() != Some(func.as_str()) {
                let called = called.unwrap_or_else(|| "no one function".into());
                failures.push(format!(
                    "{file}:{}: {}: an excel-doc {func} reference on a case that calls {called}",
                    r.line, r.name
                ));
            }
        }
    }
    let cases = annotated(&text);
    let mut names: Vec<&str> = cases.iter().map(|(_, n, _)| n.as_str()).collect();
    names.extend(refs.iter().map(|r| r.name.as_str()));
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        return check(failures.is_empty(), || failures.join("\n"));
    }
    let mut args = vec!["get", file.as_str()];
    args.extend(&names);
    args.push("--json");
    let j = run_json(&args)?;
    // Every annotated case is read: its value shows as annotated.
    failures.extend(cases.iter().filter_map(|(line, name, shown)| {
        let display = j["values"][name]["display"].as_str().unwrap_or("none");
        (display != shown)
            .then(|| format!("{file}:{line}: {name}: annotated {shown}, vinex {display}"))
    }));
    failures.extend(refs.iter().filter_map(|r| {
        r.check(&j["values"][&r.name])
            .err()
            .map(|e| format!("{file}:{}: {}: {e}", r.line, r.name))
    }));
    check(failures.is_empty(), || failures.join("\n"))
}

/// Each line of a characterisation file with the grid it is in, if any: a
/// grid's lines are indented, its references too (`  # ref …`).
fn grid_lines(text: &str) -> Vec<(Option<&str>, &str)> {
    let mut grid = None;
    text.lines()
        .map(|l| {
            if let Some(name) = l.strip_prefix("grid ") {
                grid = Some(name.trim());
                return (None, l);
            }
            if !l.starts_with(char::is_whitespace) && !l.trim().is_empty() {
                grid = None;
            }
            (grid, l)
        })
        .collect()
}

/// A line `REF: …` of grid `grid`: the cell's name (`g.B1`) and the rest.
fn grid_cell<'a>(grid: &str, line: &'a str) -> Option<(String, &'a str)> {
    let (r, rest) = line.trim().split_once(':')?;
    let cell = !r.is_empty() && r.chars().all(|c| c.is_ascii_alphanumeric());
    cell.then(|| (format!("{grid}.{r}"), rest.trim()))
}

/// The declarations with a `# =>` annotation, top-level ones and grid cells
/// (`g.B1`): line, name and annotated display.
fn annotated(text: &str) -> Vec<(usize, String, String)> {
    grid_lines(text)
        .into_iter()
        .enumerate()
        .filter_map(|(i, (grid, line))| {
            if let Some(grid) = grid {
                let (name, rest) = grid_cell(grid, line)?;
                let (_, shown) = rest.rsplit_once("# => ")?;
                return Some((i + 1, name, shown.trim_end().to_string()));
            }
            let (name, rest) = line.split_once(" = ")?;
            let name = name.trim_end();
            let ident = name.chars().all(|c| c.is_alphanumeric() || c == '_')
                && name.chars().next().is_some_and(|c| !c.is_ascii_digit());
            let (_, shown) = rest.rsplit_once("# => ")?;
            ident.then(|| (i + 1, name.to_string(), shown.trim_end().to_string()))
        })
        .collect()
}

/// A reference comment, and the declaration it describes.
struct Ref {
    /// 1-based line of the comment.
    line: usize,
    name: String,
    kind: RefKind,
}

enum RefKind {
    /// `# ref closed-form = <value>`.
    Closed(Stated),
    /// `# ref excel-doc <FUNCTION>: <decimal>`: compared at its printed
    /// precision, whatever the unit; or `"text"`, exactly.
    ExcelDoc(String, Stated),
    /// `# vinex-rule §N: <text>`: a rule SPEC section `N` states.
    Rule(String),
}

/// A stated value: a number, with the unit vinex's JSON must give
/// (`None` for a plain number).
struct Stated {
    text: String,
    number: Number,
    unit: Option<String>,
}

enum Number {
    /// `p/q`, compared exactly.
    Fraction(BigRational),
    /// A decimal with this many places: vinex's exact value rounded half
    /// away from zero to them must equal it.
    Decimal(BigRational, u32),
    /// `~1e-12 = <decimal>`: an irrational value, within a relative
    /// 10^-12 of vinex's.
    Approx(BigRational, u32),
    /// `!code`: vinex's value is this error.
    Error(String),
    /// `"text"`, written as vinex shows text: vinex's value is this text.
    Text(String),
    /// A date (`YYYY-MM-DD`) or a bool (`true`, `false`): vinex's value has
    /// this JSON `type` and `value`.
    Literal(&'static str, Json),
    /// `#NUM!`, an Excel error value: vinex's value is an error with one of
    /// these codes (SPEC §13.4).
    ExcelError(&'static [&'static str]),
}

/// The references of a characterisation file, each with the name of the
/// declaration below it. An error is `<line>: <what>`.
fn references(text: &str) -> Result<Vec<Ref>, String> {
    let mut refs = Vec::new();
    let mut waiting: Vec<(usize, RefKind)> = Vec::new();
    let docs: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("# docs "))
        .filter_map(|l| l.split_once(" https://support.microsoft.com/"))
        .map(|(func, _)| func)
        .collect();
    for (i, (grid, line)) in grid_lines(text).into_iter().enumerate() {
        let n = i + 1;
        // A grid's references are indented with its cells.
        let line = match grid {
            Some(_) if line.trim_start().starts_with('#') => line.trim_start(),
            _ => line,
        };
        check(!malformed_reference(line), || {
            format!("{n}: malformed reference: `{line}` (write `# ref …` or `# vinex-rule §N: …` at the start of the line)")
        })?;
        let rule = line
            .strip_prefix("# vinex-rule §")
            .map(|r| match r.split_once(": ") {
                Some((section, text)) if !text.trim().is_empty() => {
                    Ok(RefKind::Rule(section.into()))
                }
                _ => Err(format!("{n}: a rule is `# vinex-rule §N: <text>`")),
            });
        if let Some(rule) = rule {
            waiting.push((n, rule?));
        } else if let Some(rest) = line.strip_prefix("# ref ") {
            let kind = ref_kind(rest).map_err(|e| format!("{n}: {e}"))?;
            if let RefKind::ExcelDoc(func, _) = &kind {
                check(docs.contains(&func.as_str()), || {
                    format!("{n}: no `# docs {func} <url>` line in the header")
                })?;
            }
            waiting.push((n, kind));
        } else if !waiting.is_empty() {
            let cell = grid.and_then(|g| grid_cell(g, line)).map(|(name, _)| name);
            let name = line
                .split_once(" = ")
                .map(|(name, _)| name.trim())
                .filter(|name| grid.is_none() && !name.starts_with('#'))
                .map(str::to_string)
                .or(cell)
                .ok_or_else(|| {
                    format!(
                        "{}: a reference must be followed by its declaration",
                        waiting[0].0
                    )
                })?;
            refs.extend(waiting.drain(..).map(|(line, kind)| Ref {
                line,
                name: name.clone(),
                kind,
            }));
        }
    }
    match waiting.first() {
        Some((n, _)) => Err(format!(
            "{n}: a reference must be followed by its declaration"
        )),
        None => Ok(refs),
    }
}

/// A line that reads as a reference but isn't one written exactly: indented,
/// `#ref`, or `# vinex-rule` without `§`.
fn malformed_reference(line: &str) -> bool {
    let t = line.trim_start();
    let Some(body) = t.strip_prefix('#') else {
        return false;
    };
    let body = body.trim_start();
    let looks =
        body.starts_with("ref ") || body.starts_with("ref:") || body.starts_with("vinex-rule");
    looks && !(line.starts_with("# ref ") || line.starts_with("# vinex-rule §"))
}

fn ref_kind(rest: &str) -> Result<RefKind, String> {
    if let Some(value) = rest.strip_prefix("closed-form ~1e-12 = ") {
        return parse_stated(value)
            .and_then(|mut v| match v.number {
                Number::Decimal(d, places) => {
                    v.number = Number::Approx(d, places);
                    Some(RefKind::Closed(v))
                }
                _ => None,
            })
            .ok_or_else(|| format!("unreadable closed-form value `{value}`"));
    }
    if let Some(value) = rest.strip_prefix("closed-form = ") {
        return parse_stated(value)
            .map(RefKind::Closed)
            .ok_or_else(|| format!("unreadable closed-form value `{value}`"));
    }
    if let Some((func, value)) = rest
        .strip_prefix("excel-doc ")
        .and_then(|r| r.split_once(": "))
    {
        if value.starts_with('#') {
            return excel_error_codes(value)
                .map(|codes| {
                    let stated = Stated {
                        text: format!("{value} ({})", codes.join(" or ")),
                        number: Number::ExcelError(codes),
                        unit: None,
                    };
                    RefKind::ExcelDoc(func.to_string(), stated)
                })
                .ok_or_else(|| format!("unreadable excel-doc value `{value}`"));
        }
        return parse_stated(value)
            .filter(|v| {
                v.unit.is_none()
                    && matches!(
                        v.number,
                        Number::Decimal(..) | Number::Text(_) | Number::Literal(..)
                    )
            })
            .map(|v| RefKind::ExcelDoc(func.to_string(), v))
            .ok_or_else(|| format!("unreadable excel-doc value `{value}`"));
    }
    Err(format!("unknown reference `# ref {rest}`"))
}

/// The vinex codes of an Excel error value (SPEC §13.4).
fn excel_error_codes(value: &str) -> Option<&'static [&'static str]> {
    Some(match value {
        "#DIV/0!" => &["div-zero"],
        "#N/A" => &["not-found"],
        "#NUM!" => &["domain"],
        "#VALUE!" => &["type", "arg"],
        "#REF!" => &["ref"],
        "#NAME?" => &["unknown-name"],
        _ => return None,
    })
}

/// `<number>` or `<number> <unit>`.
fn parse_stated(s: &str) -> Option<Stated> {
    if s.starts_with('"') {
        return parse_quoted(s).map(|t| Stated {
            text: s.to_string(),
            number: Number::Text(t),
            unit: None,
        });
    }
    if let Some(code) = s.strip_prefix('!') {
        let ok = !code.is_empty() && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
        return ok.then(|| Stated {
            text: s.to_string(),
            number: Number::Error(code.to_string()),
            unit: None,
        });
    }
    let literal = match s {
        "true" | "false" => Some(("bool", json!(s == "true"))),
        _ => is_date(s).then(|| ("date", json!(s))),
    };
    if let Some((ty, value)) = literal {
        return Some(Stated {
            text: s.to_string(),
            number: Number::Literal(ty, value),
            unit: None,
        });
    }
    let (number, unit) = match s.split_once(' ') {
        Some((n, u)) => (n, Some(u.to_string())),
        None => (s, None),
    };
    let number = match parse_fraction(number) {
        Some(f) => Number::Fraction(f),
        None => {
            let (v, places) = parse_decimal(number)?;
            Number::Decimal(v, places)
        }
    };
    Some(Stated {
        text: s.to_string(),
        number,
        unit,
    })
}

/// `YYYY-MM-DD`, as vinex writes a date.
fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

/// The text of `"…"` written as vinex shows text (`\"`, `\\`, `\n`, `\t`),
/// when that is all of `s`.
fn parse_quoted(s: &str) -> Option<String> {
    let mut chars = s.strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return chars.as_str().is_empty().then_some(out),
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                c @ ('"' | '\\') => c,
                _ => return None,
            }),
            c => out.push(c),
        }
    }
    None
}

/// `-?digits(.digits)?`, exactly, with its number of places.
fn parse_decimal(s: &str) -> Option<(BigRational, u32)> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let ok = |d: &str| d.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !ok(int) || !ok(frac) || (digits.contains('.') && frac.is_empty()) {
        return None;
    }
    let places = u32::try_from(frac.len()).ok()?;
    let n: BigInt = format!("{int}{frac}").parse().ok()?;
    let v = BigRational::new(n, BigInt::from(10).pow(places));
    Some((if s.starts_with('-') { -v } else { v }, places))
}

/// A JSON `value` (`-1.5`, `1e34`, `-1.5e-7`), exactly.
fn parse_json_number(s: &str) -> Option<BigRational> {
    let (mantissa, exp) = match s.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (s, 0),
    };
    let (m, _) = parse_decimal(mantissa)?;
    let scale = BigRational::from_integer(BigInt::from(10).pow(exp.unsigned_abs()));
    Some(if exp < 0 { m / scale } else { m * scale })
}

/// `x` rounded half away from zero to `places` decimals.
fn round_half_away(x: &BigRational, places: u32) -> BigRational {
    let scale = BigRational::from_integer(BigInt::from(10).pow(places));
    let half = BigRational::new(1.into(), 2.into());
    let y = x.abs() * &scale;
    let r = (y + half).floor() / scale;
    if x.is_negative() {
        -r
    } else {
        r
    }
}

/// `p/q`, exactly.
fn parse_fraction(s: &str) -> Option<BigRational> {
    let (p, q) = s.split_once('/')?;
    let (p, q): (BigInt, BigInt) = (p.parse().ok()?, q.parse().ok()?);
    (!q.is_zero()).then(|| BigRational::new(p, q))
}

impl Ref {
    /// Whether vinex's JSON value agrees with this reference.
    fn check(&self, value: &Json) -> Outcome {
        match &self.kind {
            RefKind::Closed(stated) => stated.check(value),
            RefKind::ExcelDoc(_, stated) => {
                let mut plain = value.clone();
                plain["unit"] = Json::Null;
                stated.check(&plain)
            }
            RefKind::Rule(section) => check(spec_has_section(section), || {
                format!("SPEC.md has no section §{section}")
            }),
        }
    }
}

impl Stated {
    /// Whether vinex's JSON value is this value.
    fn check(&self, value: &Json) -> Outcome {
        let shown = value["display"].as_str().unwrap_or("none");
        if let Number::Error(code) = &self.number {
            return check(value["error"]["code"] == code.as_str(), || {
                format!("stated {}, vinex {shown}", self.text)
            });
        }
        if let Number::ExcelError(codes) = &self.number {
            let code = value["error"]["code"].as_str().unwrap_or("none");
            return check(codes.contains(&code), || {
                format!("stated {}, vinex {shown}", self.text)
            });
        }
        if let Number::Text(text) = &self.number {
            return check(
                value["type"] == "text" && value["value"] == text.as_str(),
                || format!("stated {}, vinex {shown}", self.text),
            );
        }
        if let Number::Literal(ty, literal) = &self.number {
            return check(value["type"] == *ty && value["value"] == *literal, || {
                format!("stated {}, vinex {shown}", self.text)
            });
        }
        // An inexact value has no `fraction`: its `value` is the decimal.
        let exact = match value["fraction"].as_str() {
            Some(f) => parse_fraction(f),
            None => value["value"].as_str().and_then(parse_json_number),
        };
        let unit = value["unit"].as_str();
        let shown = match (&exact, &self.number) {
            (None, _) => shown.to_string(),
            (Some(x), Number::Fraction(_)) => with_unit(&x.to_string(), unit),
            (Some(x), Number::Decimal(_, places) | Number::Approx(_, places)) => {
                with_unit(&decimal(&round_half_away(x, *places), *places), unit)
            }
            (
                Some(_),
                Number::Error(_) | Number::Text(_) | Number::ExcelError(_) | Number::Literal(..),
            ) => {
                unreachable!("checked above")
            }
        };
        let same = exact.is_some_and(|x| match &self.number {
            Number::Fraction(f) => x == *f,
            Number::Decimal(d, places) => round_half_away(&x, *places) == *d,
            Number::Approx(a, _) => {
                let tolerance = BigRational::new(1.into(), BigInt::from(10).pow(12u32));
                (x - a).abs() <= a.abs() * tolerance
            }
            Number::Error(_) | Number::Text(_) | Number::ExcelError(_) | Number::Literal(..) => {
                false
            }
        }) && unit == self.unit.as_deref();
        check(same, || format!("stated {}, vinex {shown}", self.text))
    }
}

/// Whether SPEC.md has a heading numbered `section` (`13.2`, or `13`).
fn spec_has_section(section: &str) -> bool {
    section_text(section).is_some()
}

/// The text of SPEC section `§section`: its heading line up to the next
/// heading, skipping fenced code (whose `# vinex 0.1` isn't a heading).
fn section_text(section: &str) -> Option<String> {
    static SPEC: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let spec = SPEC.get_or_init(|| std::fs::read_to_string(root().join("SPEC.md")).unwrap());
    let mut fenced = false;
    let mut text: Option<String> = None;
    for l in spec.lines() {
        if l.starts_with("```") {
            fenced = !fenced;
        }
        let title = l.trim_start_matches('#');
        let heading = !fenced && title.len() < l.len() && title.starts_with(' ');
        if heading {
            if text.is_some() {
                break;
            }
            let names = title[1..]
                .strip_prefix(section)
                .is_some_and(|t| t.starts_with(' ') || t.starts_with(". "));
            if names {
                text = Some(String::new());
            }
        }
        if let Some(t) = &mut text {
            t.push_str(l);
            t.push('\n');
        }
    }
    text
}

/// Whether SPEC section `§section` names built-in `call` (`UNITOF(`,
/// `prev(`).
fn section_names(section: &str, call: &str) -> bool {
    let written = match call {
        "PREV" | "ROW" => call.to_lowercase(),
        _ => call.to_string(),
    };
    section_text(section).is_some_and(|t| t.contains(&format!("{written}(")))
}

fn with_unit(number: &str, unit: Option<&str>) -> String {
    match unit {
        Some(u) => format!("{number} {u}"),
        None => number.to_string(),
    }
}

/// `x`, a multiple of 10^-places, written with exactly `places` decimals.
fn decimal(x: &BigRational, places: u32) -> String {
    let scaled = (x.abs() * BigRational::from_integer(BigInt::from(10).pow(places))).to_integer();
    let digits = format!(
        "{:0>width$}",
        scaled.to_string(),
        width = places as usize + 1
    );
    let (int, frac) = digits.split_at(digits.len() - places as usize);
    let sign = if x.is_negative() { "-" } else { "" };
    if places == 0 {
        format!("{sign}{int}")
    } else {
        format!("{sign}{int}.{frac}")
    }
}

/// The `--json` output of a vinex run outside a case that ends normally
/// (0, 1, or 3 for stale annotations).
fn run_json(args: &[&str]) -> Result<Json, String> {
    let out = common::vinex(args).limit(NO_HANG).run();
    check(
        !out.crashed() && matches!(out.code, Some(0 | 1 | 3)),
        || format!("vinex {args:?}: {}", out.describe()),
    )?;
    parse_json(&out)
}

/// Runs `scripts/oracle.py` with these arguments.
fn oracle(args: &[&str]) -> Result<Out, String> {
    let script = root().join("scripts/oracle.py");
    let mut all = vec![script.to_str().unwrap()];
    all.extend(args);
    python(&all)
}

/// The coverage guard over `tests/builtins/*.vx` (phase 5).
fn coverage() -> Outcome {
    coverage_of(&root().join("tests/builtins"))
}

/// vinex's own built-ins: a value case, an error case and a `vinex-rule`
/// citation each. Every other built-in is Excel-named and needs an
/// `excel-doc` or `closed-form` reference.
const VINEX_OWN: &[&str] = &["NUMBER", "UNITOF", "ROWS", "FIRST", "LAST", "PREV", "ROW"];

/// What the characterisation files hold for one built-in.
#[derive(Default)]
struct Coverage {
    values: usize,
    errors: usize,
    /// `excel-doc` or `closed-form` references.
    references: usize,
    rules: usize,
}

/// The coverage guard over the `.vx` files directly in `dir`: every
/// built-in of `functions::BUILTINS` has a value case, an error case and a
/// reference (above). A case is a top-level declaration with a `# =>`
/// annotation, or a table's computed column (its cells are its values), whose
/// formula's outermost call is the built-in. Every failure is listed.
fn coverage_of(dir: &Path) -> Outcome {
    let mut found: std::collections::BTreeMap<&str, Coverage> = vinex::functions::BUILTINS
        .iter()
        .map(|&b| (b, Coverage::default()))
        .collect();
    let mut failures = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "vx"))
        .collect();
    files.sort();
    for path in &files {
        let file = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{file}: {e}"))?;
        let refs = references(&text).map_err(|e| format!("{file}:{e}"))?;
        for r in &refs {
            if let RefKind::Rule(section) = &r.kind {
                if !spec_has_section(section) {
                    failures.push(format!(
                        "{file}:{}: SPEC.md has no section §{section}",
                        r.line
                    ));
                }
            }
        }
        let mut cases = declared_cases(&text);
        cases.extend(column_cases(&text));
        for (name, call, error) in cases {
            let Some(c) = found.get_mut(call.as_str()) else {
                continue;
            };
            if error {
                c.errors += 1;
            } else {
                c.values += 1;
            }
            for r in refs.iter().filter(|r| r.name == name) {
                match &r.kind {
                    // A rule counts for the built-in it is about only when its
                    // section names it: a section can't state a rule about a
                    // function it doesn't mention.
                    RefKind::Rule(section) if section_names(section, &call) => c.rules += 1,
                    RefKind::Rule(_) => {}
                    // A reference to an error (an argument count, say) doesn't
                    // pin what the function computes.
                    RefKind::Closed(_) | RefKind::ExcelDoc(..) if !error => c.references += 1,
                    RefKind::Closed(_) | RefKind::ExcelDoc(..) => {}
                }
            }
        }
    }
    for (name, c) in &found {
        let own = VINEX_OWN.contains(name);
        let shown = match *name {
            "PREV" => "prev",
            "ROW" => "row",
            other => other,
        };
        if c.values == 0 {
            failures.push(format!("{shown}: no value case"));
        }
        if c.errors == 0 {
            failures.push(format!("{shown}: no error case"));
        }
        if own && c.rules == 0 {
            failures.push(format!(
                "{shown}: no vinex-rule citation of a section that names it"
            ));
        }
        if !own && c.references == 0 {
            failures.push(format!("{shown}: no excel-doc or closed-form reference"));
        }
    }
    check(failures.is_empty(), || failures.join("\n"))
}

/// The formula of top-level declaration `name`, without its annotation.
fn formula_of<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    if name.contains('.') {
        return grid_lines(text).into_iter().find_map(|(grid, l)| {
            let (cell, rest) = grid_cell(grid?, l)?;
            let rest = rest.strip_prefix('=')?;
            (cell == name).then(|| rest.split(" # =>").next().unwrap_or(rest).trim())
        });
    }
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('|'))
        .find_map(|l| {
            let (n, rest) = l.split_once(" = ")?;
            (n.trim() == name).then(|| rest.split(" # =>").next().unwrap_or(rest).trim())
        })
}

/// The top-level annotated declarations whose formula is a call: name, the
/// called built-in (upper case) and whether the annotation is an error.
fn declared_cases(text: &str) -> Vec<(String, String, bool)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('|'))
        .filter_map(|line| {
            let (name, rest) = line.split_once(" = ")?;
            let (formula, shown) = rest.rsplit_once("# => ")?;
            let call = outermost_call(formula.trim())?;
            Some((name.trim().to_string(), call, shown.trim().starts_with('!')))
        })
        .collect()
}

/// The computed columns of every table whose formula is a call: the
/// column's name, the built-in, and whether a cell shows an error (a column
/// is a value case when a cell shows a value, an error case when one shows
/// an error).
fn column_cases(text: &str) -> Vec<(String, String, bool)> {
    let cells = |l: &str| -> Vec<String> {
        let inner = l.trim().trim_start_matches('|').trim_end_matches('|');
        inner.split('|').map(|c| c.trim().to_string()).collect()
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.starts_with("table ") {
            continue;
        }
        let Some(header) = lines.get(i + 1).filter(|l| l.starts_with('|')) else {
            continue;
        };
        let rows: Vec<Vec<String>> = lines[i + 1..]
            .iter()
            .take_while(|l| l.starts_with('|'))
            .skip(2)
            .map(|l| cells(l))
            .collect();
        for (k, head) in cells(header).iter().enumerate() {
            let Some((name, formula)) = head.split_once(" = ") else {
                continue;
            };
            let Some(call) = outermost_call(formula.trim()) else {
                continue;
            };
            let shown = rows
                .iter()
                .filter_map(|r| r.get(k))
                .filter(|c| !c.is_empty());
            let (mut value, mut error) = (false, false);
            for c in shown {
                if c.starts_with('!') {
                    error = true;
                } else {
                    value = true;
                }
            }
            if value {
                out.push((name.trim().to_string(), call.clone(), false));
            }
            if error {
                out.push((name.trim().to_string(), call, true));
            }
        }
    }
    out
}

/// The function `formula` calls when the whole formula is one call
/// (`ROUND(x, 2)`, not `ROUND(x, 2) + 1`), in upper case.
fn outermost_call(formula: &str) -> Option<String> {
    let open = formula.find('(')?;
    let name = &formula[..open];
    let ident = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    if !ident {
        return None;
    }
    let mut depth = 0usize;
    let mut chars = formula[open..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => {
                // Skip the text literal, escapes included.
                while let Some((_, t)) = chars.next() {
                    match t {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (open + i + 1 == formula.len()).then(|| name.to_uppercase());
                }
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "1",
            run: |cx| {
                let out = cx.vinex(&["eval", "FV(6%/year, 10 years, -100 USD/month)"]);
                exit(&out, 0)?;
                check(
                    out.stdout.trim_end() == "15,816.95 USD" && out.stderr.is_empty(),
                    || format!("expected `15,816.95 USD`, no warning: {}", out.describe()),
                )?;
                let j = cx.eval_json("FV(6%/year, 10 years, -100 USD/month)")?;
                check(j["warnings"] == json!([]), || format!("warnings: {j}"))
            },
        },
        Case {
            id: "2",
            run: |cx| {
                let finance = root().join("tests/builtins/finance.vx");
                check_file(&finance)?;
                // A copy whose one `closed-form` value is off by 1 in its
                // last digit.
                let text = std::fs::read_to_string(&finance).map_err(|e| e.to_string())?;
                let (copy, name) = off_by_one(&text)?;
                let path = cx.path("finance.vx");
                std::fs::write(&path, copy).unwrap();
                match check_file(&path) {
                    Ok(()) => return Err("the harness accepts a wrong closed-form value".into()),
                    Err(e) => check(e.contains(&name) && e.contains("stated"), || {
                        format!("the harness's failure doesn't name `{name}` and both values: {e}")
                    })?,
                }
                // The oracle derives the periods itself: a 30-day month is
                // caught.
                cx.vx(
                    "w.vx",
                    "# ref closed-form = 430506.4467654 USD\n\
                     w = FV(0.5%/month, 30 years, -100 USD/week)  # => 436,775.70 USD\n",
                );
                let path = cx.path("w.vx");
                let out = oracle(&["--check", path.to_str().unwrap()])?;
                exit(&out, 1)?;
                let needle = "w.vx:2: w: stated 430506.4467654 USD, oracle 436775.6968964 USD";
                check(out.stdout.contains(needle), || {
                    format!("oracle output lacks `{needle}`: {}", out.describe())
                })?;
                // And the oracle agrees with finance.vx.
                let out = oracle(&["--check", finance.to_str().unwrap()])?;
                exit(&out, 0)
            },
        },
        Case {
            id: "3",
            run: |cx| {
                cx.evals(&[
                    ("PV(6%/year, 10 years, -100 USD/month)", "8,832.10 USD"),
                    (
                        "FV(6%/year to %/month, 10 years, -100 USD/month)",
                        "16,387.93 USD",
                    ),
                ])?;
                let j = cx.eval_json("FV(0.5%/month, 30 years, -100 USD/week)")?;
                check(j["value"]["display"] == "436,775.70 USD", || format!("{j}"))?;
                check(diags(&j, "warnings", "convention").len() == 1, || {
                    format!("expected one `convention` warning: {j}")
                })
            },
        },
        Case {
            id: "4",
            run: |cx| {
                cx.evals(&[
                    (
                        "FV(0.5%/month, 30 years, -12000 USD/year)",
                        "977,189.38 USD",
                    ),
                    ("FV(0.5%/month, 1 year, -1200 USD/year)", "1,200 USD"),
                    (
                        "FV(0.5%/month, 30 years, -12000 USD/year, 0, 1)",
                        "1,037,460.28 USD",
                    ),
                    (
                        "PV(0.5%/month, 30 years, -12000 USD/year)",
                        "162,254.41 USD",
                    ),
                    ("FV(0.5%/month, 360, -12000 USD/year)", "977,189.38 USD"),
                ])
            },
        },
        Case {
            id: "4a",
            run: |cx| {
                cx.evals(&[
                    ("FV(0%/month, 30 years, -12000 USD/year)", "360,000 USD"),
                    (
                        "FV(0%/month, 30 years, -12000 USD/year, 0, 1)",
                        "360,000 USD",
                    ),
                    ("PV(0%/month, 30 years, -12000 USD/year)", "360,000 USD"),
                    ("FV(0%, 10, -100)", "1,000"),
                ])
            },
        },
        Case {
            id: "5",
            run: |cx| {
                cx.eval_errs(
                    &[
                        "FV(0.5%/month, 30.5 years, -12000 USD/year)",
                        "FV(1%/week, 1 year, -100 USD/month)",
                    ],
                    "arg",
                )?;
                let e = cx.eval_err("FV(6%/year, 10 years, -100 USD/month, 0, 1)", "arg")?;
                has(&e, "hint", "6%/year to %/month")
            },
        },
        Case {
            id: "6",
            run: |cx| {
                cx.evals(&[
                    ("FV(6%/year, 10 years, -100)", "1,318.0795"),
                    ("FV(0.5%/month, 12 months, -100 USD)", "1,233.56 USD"),
                    ("PMT(0.5%/month, 360, 300000)", "-1,798.6516 month^-1"),
                ])
            },
        },
        Case {
            id: "7",
            run: |cx| {
                cx.eval_is(
                    "PMT(0.5%/month, 360 months, 300000 USD, 0, 1)",
                    "-1,789.70 USD/month",
                )?;
                let j = cx.eval_json("PMT(6%/year to %/month, 30 years, 300000 USD)")?;
                check(
                    j["value"]["display"] == "-1,798.65 USD/month" && j["warnings"] == json!([]),
                    || format!("expected `-1,798.65 USD/month`, no warning: {j}"),
                )
            },
        },
        Case {
            id: "8",
            run: |cx| {
                let e = cx.eval_err("PMT(5%, 30, 100, 0, 2)", "arg")?;
                check(
                    e["message"]
                        == "the payment timing must be 0 (end of period) or 1 (start of period), found 2",
                    || format!("message: {e}"),
                )?;
                cx.eval_is("PMT(5%, 30, 100, 0, 1)", "-6.1954")
            },
        },
        Case {
            id: "9",
            run: |cx| {
                let e = cx.eval_err("PMT(0.5%/month, 360, 300000 USD/month)", "arg")?;
                has(&e, "hint", "300000 USD")?;
                let e = cx.eval_err("FV(5%, 10, -100 USD/month)", "arg")?;
                has(&e, "hint", "5%/month")?;
                cx.vx("seat.vx", "unit seat\nx = PMT(5%, 10, 100 USD/seat)\n");
                cx.get_displays("seat.vx", &[("x", "-12.95 USD/seat")])?;
                cx.eval_is("FV(5%, 10, -100 kg)", "1,257.7893 kg")?;
                cx.eval_errs(&["FV(5%, 10, -100 USD/month^2)"], "arg")
            },
        },
        Case {
            id: "10",
            run: |cx| {
                cx.vx(
                    "f.vx",
                    "rate EUR = 1.1 USD\n\
                     a = PMT(5%, 10, 100 USD, 10 EUR)\n\
                     b = PMT(5%, 10, 100 USD, 10)\n\
                     c = PMT(5%, 10, 100 USD, 0)\n",
                );
                let j = cx.get_json("f.vx", &["a", "b", "c"], 1)?;
                let v = &j["values"];
                for n in ["a", "b"] {
                    check(v[n]["error"]["code"] == "unit-mismatch", || {
                        format!("{n}: expected `unit-mismatch`: {}", v[n])
                    })?;
                }
                has(&v["b"]["error"], "hint", "10 USD")?;
                let out = cx.vinex(&["get", "f.vx", "a", "b", "c"]);
                exit(&out, 1)?;
                check(out.stdout.contains("c = -12.95 USD"), || out.describe())
            },
        },
        Case {
            id: "11",
            run: |cx| {
                cx.eval_is("NPV(5%/month, 100 USD/month)", "95.24 USD")?;
                cx.eval_errs(
                    &["NPV(5%, 100 USD/month)", "NPV(5%/month, 100 USD/year)"],
                    "arg",
                )
            },
        },
        Case {
            id: "12",
            run: |cx| {
                let j = cx.eval_json("FV(0.06/12, 10, -200, -500, 1)")?;
                check(
                    j["value"]["fraction"] == "2643357055037623453414407/1024000000000000000000"
                        && j["value"]["display"] == "2,581.4034",
                    || format!("{j}"),
                )?;
                cx.evals(&[
                    ("NPV(10%, -10000, 3000, 4200, 6800)", "1,188.4434"),
                    ("PV(0.08/12, 240, 500)", "-59,777.1459"),
                    ("PMT(0.08/12, 10, 10000)", "-1,037.0321"),
                ])
            },
        },
        Case {
            id: "13",
            run: |cx| {
                cx.evals(&[
                    ("LEN(1234567)", "7"),
                    ("LEFT(1234.5, 2)", "\"12\""),
                    ("FIND(5, 12345)", "5"),
                    ("SUBSTITUTE(1234, 2, 9)", "\"1934\""),
                    ("UPPER(5)", "\"5\""),
                ])
            },
        },
        Case {
            id: "14",
            run: |cx| {
                cx.evals(&[("LEN(1/3)", "36"), ("LEN(10%)", "3")])?;
                let j = cx.eval_json("VALUE(1/3)")?;
                check(
                    j["value"]["fraction"] == "1/3" && j["value"]["exact"] == true,
                    || format!("{j}"),
                )?;
                cx.eval_is("VALUE(1/3) * 3", "1")
            },
        },
        Case {
            id: "15",
            run: |cx| {
                let e = cx.eval_err("LEN(5 USD)", "type")?;
                has(&e, "hint", "NUMBER(x, \"USD\")")?;
                cx.eval_errs(&["LEN(true)"], "type")?;
                let e = cx.eval_err("LEN(2026-01-05)", "type")?;
                has(&e, "hint", "yyyy-mm-dd")?;
                cx.evals(&[
                    ("\"a\" & 1234567", "\"a1,234,567\""),
                    ("LEN(\"\" & 1234567)", "9"),
                ])
            },
        },
        Case {
            id: "16",
            run: |cx| {
                cx.eval_is(
                    "PROPER(\"hello-world o'neil 2-way\")",
                    "\"Hello-World O'Neil 2-Way\"",
                )?;
                let j = cx.eval_json("TRIM(\"  a \t b  \")")?;
                check(j["value"]["value"] == "a \t b", || format!("{j}"))?;
                cx.evals(&[
                    ("SUBSTITUTE(\"abc\", \"\", \"x\")", "\"abc\""),
                    ("FIND(\"\", \"abc\")", "1"),
                ])
            },
        },
        Case {
            id: "17",
            run: |cx| {
                cx.eval_errs(
                    &[
                        "LEFT(\"abc\", -1)",
                        "MID(\"abcdef\", 0, 2)",
                        "MID(\"abcdef\", 2, -1)",
                        "FIND(\"b\", \"abc\", 5)",
                        "SUBSTITUTE(\"a-b\", \"-\", \"+\", 0)",
                    ],
                    "arg",
                )
            },
        },
        Case {
            id: "18",
            run: |cx| {
                cx.evals(&[
                    ("FIND(\"b\", \"abcb\", 3)", "4"),
                    ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 2)", "\"a-b+c\""),
                ])?;
                cx.eval_errs(&["FIND(\"a\", \"b\")"], "not-found")
            },
        },
        Case {
            id: "19",
            run: |cx| {
                cx.evals(&[
                    ("TEXT(5, \"00\")", "\"05\""),
                    ("TEXT(5, \"000.0\")", "\"005.0\""),
                    ("TEXT(5, \"0.0#\")", "\"5.0\""),
                    ("TEXT(0, \"#\")", "\"\""),
                    ("TEXT(5, \"0.\")", "\"5.\""),
                    ("TEXT(5, \"0.##\")", "\"5.\""),
                    ("TEXT(1234.567, \"#,##0.00\")", "\"1,234.57\""),
                    ("TEXT(1234567, \"0,000\")", "\"1,234,567\""),
                    ("TEXT(-2.5, \"0\")", "\"-3\""),
                    ("TEXT(-0.4, \"0\")", "\"0\""),
                    ("TEXT(0.125, \"0.0%\")", "\"12.5%\""),
                    ("TEXT(5 USD, \"0.00\")", "\"5.00\""),
                ])
            },
        },
        Case {
            id: "20",
            run: |cx| {
                cx.evals(&[
                    (
                        "TEXT(2026-03-05, \"dddd d mmmm yyyy\")",
                        "\"Thursday 5 March 2026\"",
                    ),
                    ("TEXT(2026-03-05, \"dd/mm/yy\")", "\"05/03/26\""),
                    ("TEXT(2026-03-05, \"YYYY-MM-DD\")", "\"2026-03-05\""),
                    ("TEXT(2026-03-05, \"mmm yyyy\")", "\"Mar 2026\""),
                ])
            },
        },
        Case {
            id: "21",
            run: |cx| {
                cx.eval_errs(&["TEXT(5, \"0.0 USD\")", "TEXT(1234, \"#,##0,\")"], "arg")?;
                cx.eval_errs(
                    &[
                        "TEXT(\"abc\", \"0\")",
                        "TEXT(true, \"0\")",
                        "TEXT(5, \"yyyy-mm-dd\")",
                        "TEXT(2026-03-05, \"0\")",
                    ],
                    "type",
                )
            },
        },
        Case {
            id: "22",
            run: |cx| {
                cx.eval_errs(&["VALUE(\"(5)\")"], "type")?;
                cx.eval_is("VALUE(\"1,234.5\")", "1,234.5")?;
                cx.eval_errs(&["VALUE(true)"], "type")
            },
        },
        Case {
            id: "23",
            run: |cx| {
                cx.eval_is("LEN(\"👍🏽\")", "2")?;
                let e = cx.eval_err("CONCAT()", "arg")?;
                check(
                    e["message"] == "CONCAT takes at least 1 argument(s), got 0",
                    || format!("message: {e}"),
                )
            },
        },
        Case {
            id: "24",
            run: |cx| {
                cx.evals(&[
                    ("MOD(10 USD, 3)", "1 USD"),
                    ("MOD(-3, 2)", "1"),
                    ("MOD(3, -2)", "-1"),
                    ("MOD(25%, 10%)", "5%"),
                    ("MOD(1 h, 25 min)", "0.166667 h"),
                ])
            },
        },
        Case {
            id: "25",
            run: |cx| {
                cx.eval_errs(&["MOD(10, 3 USD)"], "unit-mismatch")?;
                cx.vx("f.vx", "rate EUR = 1.1 USD\nx = MOD(10 USD, 3 EUR)\n");
                cx.get_displays("f.vx", &[("x", "!unit-mismatch")])?;
                cx.eval_errs(&["MOD(5, 0)"], "div-zero")
            },
        },
        Case {
            id: "26",
            run: |cx| {
                cx.evals(&[
                    ("FLOOR(3.7, 2)", "2"),
                    ("FLOOR(-2.5, -2)", "-2"),
                    ("FLOOR(-2.5, 2)", "-4"),
                    ("FLOOR(1.58, 0.1)", "1.5"),
                    ("FLOOR(0.234, 0.01)", "0.23"),
                    ("CEILING(2.5, 1)", "3"),
                    ("CEILING(-2.5, -2)", "-4"),
                    ("CEILING(-2.5, 2)", "-2"),
                    ("CEILING(1.5, 0.1)", "1.5"),
                    ("CEILING(0.234, 0.01)", "0.24"),
                ])
            },
        },
        Case {
            id: "27",
            run: |cx| {
                cx.eval_errs(&["FLOOR(2.5, -2)", "CEILING(2.5, -2)"], "domain")?;
                cx.eval_errs(&["FLOOR(5, 0)"], "div-zero")?;
                cx.evals(&[
                    ("CEILING(5, 0)", "0"),
                    ("FLOOR(12.34 USD, 0.05)", "12.30 USD"),
                    ("CEILING(12.34 USD, 0.05 USD)", "12.35 USD"),
                    ("FLOOR(12.5%, 1%)", "12%"),
                ])?;
                cx.eval_errs(&["FLOOR(5 USD, 1 m)"], "unit-mismatch")?;
                cx.eval_errs(&["FLOOR(5)"], "arg")
            },
        },
        Case {
            id: "28",
            run: |cx| {
                cx.vx("f.vx", "fn floor(x, s) = x - MOD(x, s)\ny = floor(7, 2)\n");
                let j = cx.json(&["check", "f.vx"], 1)?;
                check(
                    diags(&j, "errors", "duplicate-name")
                        .iter()
                        .any(|d| d["line"] == 2 && d["col"] == 4),
                    || format!("no `duplicate-name` at 2:4: {j}"),
                )
            },
        },
        Case {
            id: "29",
            run: |cx| {
                cx.evals(&[("0^0", "1"), ("POWER(0, 0)", "1")])?;
                cx.eval_errs(&["POWER(0, -1)"], "div-zero")
            },
        },
        Case {
            id: "30",
            run: |cx| {
                for expr in [
                    "LEFT(\"abc\", 1.9)",
                    "ROUND(1.5, 1.5)",
                    "EDATE(2026-01-31, 1.5)",
                    "DATE(2026, 1.5, 1)",
                ] {
                    let e = cx.eval_err(expr, "arg")?;
                    has(&e, "message", "must be a whole number, found")
                        .and_then(|_| has(&e, "hint", "ROUNDDOWN"))
                        .map_err(|m| format!("{expr}: {m}"))?;
                }
                Ok(())
            },
        },
        Case {
            id: "31",
            run: |cx| {
                let e = cx.eval_err("XLOOKUP(1, [1, 2], [3])", "arg")?;
                has(&e, "message", "2")?;
                has(&e, "message", "1")?;
                cx.eval_is("XLOOKUP(2, [1, 2], [3, 4])", "4")
            },
        },
        Case {
            id: "32",
            run: |cx| {
                cx.evals(&[
                    ("COUNT([2026-01-01, 1])", "2"),
                    ("COUNT([\"a\", true, 1, 2 USD])", "2"),
                    ("COUNTA([1, 1/0])", "2"),
                    ("COUNTBLANK([\"\", blank])", "1"),
                ])
            },
        },
        Case {
            id: "33",
            run: |cx| {
                cx.eval_errs(&["MEDIAN([])"], "domain")?;
                cx.eval_errs(&["LOG(8, 1)", "AVERAGE([])"], "div-zero")?;
                cx.evals(&[
                    ("MIN([])", "0"),
                    ("AND([])", "true"),
                    ("OR([])", "false"),
                    ("XOR([])", "false"),
                ])
            },
        },
        Case {
            id: "34",
            run: |cx| {
                cx.evals(&[
                    ("INT(15.5%)", "0%"),
                    ("ROUND(15%, 1)", "20%"),
                    ("CEILING(12.5%, 1%)", "13%"),
                    ("AVERAGE(5%, 10%)", "7.5%"),
                    ("MEDIAN(1, 5%, 10%)", "0.1"),
                    ("PRODUCT(10%, 20%)", "0.02"),
                    ("SQRT(4%)", "0.2"),
                    ("FIRST([5%, 1])", "5%"),
                ])
            },
        },
        Case {
            id: "35",
            run: |cx| {
                let e = cx.eval_err("4%/month + 1%", "unit-mismatch")?;
                has(&e, "message", "%/month")?;
                has(&e, "hint", "4%/month + 1%/month")?;
                let e = cx.eval_err("6%/year to %", "unit-mismatch")?;
                has(&e, "message", "%/year")?;
                has(&e, "hint", "to %/month")?;
                cx.evals(&[
                    ("UNITOF(6%/year)", "\"%/year\""),
                    ("NUMBER(6%/year, UNITOF(6%/year))", "6"),
                ])?;
                let j = cx.json(&["eval", "25 EUR > 1 USD"], 1)?;
                let hints: Vec<&Json> = j["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .chain(std::iter::once(&j["value"]["error"]))
                    .map(|d| &d["hint"])
                    .collect();
                check(
                    hints
                        .iter()
                        .any(|h| h.as_str().is_some_and(|h| h.contains("to EUR"))),
                    || format!("no hint with `to EUR`: {j}"),
                )
            },
        },
        Case {
            id: "36",
            run: |cx| {
                // Each built-in's argument counts, written here from SPEC §13
                // and Excel's signatures, not read from `functions::arity_of`:
                // a count one below the least and one above the most is an
                // `arg` error naming the counts; the least and the most (a
                // few more past the least for "any") are not.
                const ANY: usize = usize::MAX;
                #[rustfmt::skip]
                const ARITY: &[(&str, usize, usize)] = &[
                    ("ROW", 0, 0), ("PI", 0, 0),
                    ("ISERROR", 1, 1), ("ISBLANK", 1, 1), ("ISNUMBER", 1, 1), ("ISTEXT", 1, 1),
                    ("NOT", 1, 1), ("ABS", 1, 1), ("SIGN", 1, 1), ("INT", 1, 1), ("SQRT", 1, 1),
                    ("EXP", 1, 1), ("LN", 1, 1), ("LOG10", 1, 1), ("LEN", 1, 1),
                    ("UPPER", 1, 1), ("LOWER", 1, 1), ("TRIM", 1, 1), ("PROPER", 1, 1),
                    ("VALUE", 1, 1), ("YEAR", 1, 1), ("MONTH", 1, 1), ("DAY", 1, 1),
                    ("ROWS", 1, 1), ("FIRST", 1, 1), ("LAST", 1, 1), ("UNITOF", 1, 1),
                    ("ROUND", 1, 2), ("ROUNDUP", 1, 2), ("ROUNDDOWN", 1, 2), ("ROUNDBANK", 1, 2),
                    ("LOG", 1, 2), ("LEFT", 1, 2), ("RIGHT", 1, 2), ("PREV", 1, 2),
                    ("WEEKDAY", 1, 2),
                    ("MOD", 2, 2), ("FLOOR", 2, 2), ("CEILING", 2, 2), ("POWER", 2, 2),
                    ("TEXT", 2, 2), ("EDATE", 2, 2), ("EOMONTH", 2, 2), ("DAYS", 2, 2),
                    ("NUMBER", 2, 2), ("IFERROR", 2, 2), ("IFNA", 2, 2),
                    ("IF", 2, 3), ("FIND", 2, 3),
                    ("MID", 3, 3), ("DATE", 3, 3),
                    ("XLOOKUP", 3, 4), ("SUBSTITUTE", 3, 4),
                    ("PMT", 3, 5), ("PV", 3, 5), ("FV", 3, 5),
                    ("AND", 1, ANY), ("OR", 1, ANY), ("XOR", 1, ANY), ("SUM", 1, ANY),
                    ("PRODUCT", 1, ANY), ("AVERAGE", 1, ANY), ("MEDIAN", 1, ANY),
                    ("MIN", 1, ANY), ("MAX", 1, ANY), ("COUNT", 1, ANY), ("COUNTA", 1, ANY),
                    ("COUNTBLANK", 1, ANY), ("CONCAT", 1, ANY),
                    ("NPV", 2, ANY), ("IFS", 2, ANY), ("SWITCH", 3, ANY), ("TEXTJOIN", 3, ANY),
                ];
                let mut written: Vec<&str> = ARITY.iter().map(|a| a.0).collect();
                let mut builtins = vinex::functions::BUILTINS.to_vec();
                written.sort_unstable();
                builtins.sort_unstable();
                check(written == builtins, || {
                    format!("the table here and functions::BUILTINS differ: {written:?}")
                })?;
                // (call, whether it is an argument-count error)
                let mut calls: Vec<(String, bool)> = Vec::new();
                for &(name, min, max) in ARITY {
                    let call = |n: usize| format!("{name}({})", vec!["1"; n].join(", "));
                    if min > 0 {
                        calls.push((call(min - 1), true));
                    }
                    calls.push((call(min), false));
                    if max == ANY {
                        // An even number more: `IFS` takes pairs.
                        calls.push((call(min + 4), false));
                    } else {
                        calls.push((call(max), false));
                        calls.push((call(max + 1), true));
                    }
                }
                let body: String = calls
                    .iter()
                    .enumerate()
                    .map(|(i, (call, _))| format!("c{i} = {call}\n"))
                    .collect();
                cx.vx("arity.vx", &format!("# vinex 0.1\n{body}"));
                let names: Vec<String> = (0..calls.len()).map(|i| format!("c{i}")).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let j = cx.get_json("arity.vx", &names, 1)?;
                for (i, (call, counts)) in calls.iter().enumerate() {
                    let msg = j["values"][format!("c{i}")]["error"]["message"]
                        .as_str()
                        .unwrap_or("");
                    let is_count = msg.contains(" takes ")
                        && (msg.contains(", got ") || msg.contains("condition, value pairs"));
                    check(is_count == *counts, || match counts {
                        true => format!("{call}: not an argument-count error: {msg:?}"),
                        false => format!("{call}: an argument-count error: {msg}"),
                    })?;
                }
                for call in ["IFS(true)", "IFS(true, 1, false)"] {
                    let e = cx.eval_err(call, "arg")?;
                    has(&e, "message", "IFS takes condition, value pairs")
                        .map_err(|m| format!("{call}: {m}"))?;
                }
                Ok(())
            },
        },
        Case {
            id: "37",
            run: |cx| {
                cx.evals(&[
                    ("DATE(26, 1, 1)", "0026-01-01"),
                    ("DATE(0, 13, 1)", "0001-01-01"),
                    ("DATE(2026, 13, 1)", "2027-01-01"),
                    ("DATE(2026, 2, 29)", "2026-03-01"),
                    ("DATE(2026, 0, 0)", "2025-11-30"),
                ])?;
                cx.eval_errs(&["DATE(10000, 1, 1)", "DATE(0, 1, 1)"], "domain")
            },
        },
        Case {
            id: "38",
            run: |cx| {
                cx.evals(&[
                    ("WEEKDAY(2026-12-10)", "5"),
                    ("WEEKDAY(2026-12-10, 2)", "4"),
                    ("WEEKDAY(2026-12-10, 3)", "3"),
                    ("WEEKDAY(2026-12-10, 16)", "6"),
                ])?;
                cx.eval_errs(&["WEEKDAY(2026-12-10, 4)"], "domain")
            },
        },
        Case {
            id: "39",
            run: |cx| {
                cx.evals(&[
                    ("\"a\" < \"B\"", "false"),
                    ("\"Zebra\" < \"apple\"", "true"),
                ])?;
                cx.vx(
                    "n.vx",
                    "table n\n| name |\n| ---- |\n| apple |\n| Zebra |\n| banana |\n",
                );
                let out = cx.vinex(&["get", "n.vx", "(n sort by name).name"]);
                exit(&out, 0)?;
                check(
                    out.stdout.trim_end() == "[\"Zebra\", \"apple\", \"banana\"]",
                    || out.describe(),
                )
            },
        },
        Case {
            id: "40",
            run: |_| coverage(),
        },
        Case {
            id: "41",
            run: |cx| {
                cx.vx("x.vx", X_VX);
                let mut args = vec!["get", "x.vx"];
                let names: Vec<String> = (1..=12).map(|i| format!("g.B{i}")).collect();
                args.extend(names.iter().map(String::as_str));
                args.push("g.A6");
                let out = cx.vinex(&args);
                exit(&out, 0)?;
                check(out.stdout.trim_end() == X_OUT, || {
                    format!("expected\n{X_OUT}\n{}", out.describe())
                })
            },
        },
        Case {
            id: "42",
            run: |cx| {
                grid_is(
                    cx,
                    &[
                        ("ROUND(A9, 0)", "0"),
                        ("MOD(A9, 2)", "0"),
                        ("LEN(A9)", "0"),
                        ("UPPER(A9)", "\"\""),
                        ("A5 * 1", "46,023"),
                        ("YEAR(45000)", "2,023"),
                        ("COUNT(A1:A5)", "2"),
                        ("MAX(A3, 0)", "0"),
                        ("YEAR(A9)", "1,900"),
                        ("AND(A3)", "true"),
                        ("OR(A1:A4)", "true"),
                        ("AND(A3, A4, A9)", "true"),
                    ],
                )
            },
        },
        Case {
            id: "43",
            run: |cx| {
                grid_is(
                    cx,
                    &[
                        ("LEFT(\"abc\", 1.9)", "\"a\""),
                        ("EDATE(A5, 1.5)", "2026-02-01"),
                        ("0^0", "!domain"),
                        ("POWER(A9, 0)", "!domain"),
                        ("PMT(5%, 30, 100, 0, 2)", "-6.1954"),
                        ("IF(\"yes\", 1, 2)", "!type"),
                        ("LEN(1/3)", "17"),
                        ("\"x\" & 1234567", "\"x1234567\""),
                        ("TEXT(A5, \"0\")", "\"46023\""),
                    ],
                )
            },
        },
        Case {
            id: "44",
            run: |cx| {
                cx.vx(
                    "f.vx",
                    "y = TRUE\n\
                     z = ISNUMBER(2026-01-01)\n\
                     grid g\n  A5: 2026-01-01\n  B1: = ISNUMBER(A5)\n  B2: = \"a\" == \"A\"\n",
                );
                let j = cx.get_json("f.vx", &["y", "z", "g.B1", "g.B2"], 1)?;
                let v = &j["values"];
                check(v["y"]["error"]["code"] == "unknown-name", || {
                    format!("y: {}", v["y"])
                })?;
                has(&v["y"]["error"], "hint", "did you mean `true`?")?;
                for (n, shown) in [("z", "false"), ("g.B1", "true"), ("g.B2", "true")] {
                    check(v[n]["display"] == shown, || format!("{n}: {}", v[n]))?;
                }
                Ok(())
            },
        },
        Case {
            id: "45",
            run: |cx| {
                cx.vx(
                    "t.vx",
                    "table t excel\n\
                     | a | c = a + 1 | s = SUM(a) | ok = AND(a) |\n\
                     | - | --------- | ---------- | ----------- |\n\
                     | TRUE | | | |\n\
                     | \"5\" | | | |\n\
                     | | | | |\n",
                );
                cx.get_displays(
                    "t.vx",
                    &[
                        ("t[1].c", "2"),
                        ("t[2].c", "6"),
                        ("t[3].c", "1"),
                        ("t[1].s", "0"),
                        ("t[1].ok", "true"),
                    ],
                )
            },
        },
        Case {
            id: "46",
            run: |_| {
                let read = |p: &str| {
                    std::fs::read_to_string(root().join(p)).map_err(|e| format!("{p}: {e}"))
                };
                let config = read(".cargo/mutants.toml")?;
                for needle in [
                    "src/functions.rs",
                    "src/ops.rs",
                    "src/units.rs",
                    "src/num.rs",
                    "test_tool = \"nextest\"",
                ] {
                    check(config.contains(needle), || {
                        format!(".cargo/mutants.toml lacks `{needle}`")
                    })?;
                }
                let workflow = read(".github/workflows/mutants.yml")?;
                for needle in ["schedule", "cargo mutants", "--shard"] {
                    check(workflow.contains(needle), || {
                        format!("mutants.yml lacks `{needle}`")
                    })?;
                }
                let known = read("mutants/KNOWN.md")?;
                check(
                    !known
                        .lines()
                        .any(|l| l.starts_with('|') && l.contains("src/functions.rs")),
                    || "mutants/KNOWN.md has a row in src/functions.rs".into(),
                )?;
                // The fixture (phase 7) has one recorded survivor reported
                // 7 lines lower, and one new one: only the new one fails.
                let fixture = root().join("tests/mutants");
                let script = root().join("scripts/mutants.py");
                let out = python(&[
                    script.to_str().unwrap(),
                    "--known",
                    fixture.join("KNOWN.md").to_str().unwrap(),
                    "--root",
                    fixture.to_str().unwrap(),
                    fixture.join("run").to_str().unwrap(),
                ])?;
                exit(&out, 1)?;
                check(
                    out.stdout.contains("replace / with % in half")
                        && !out.stdout.contains("replace > with >= in clamp"),
                    || format!("names the wrong survivors: {}", out.describe()),
                )
            },
        },
        Case {
            id: "47",
            run: |cx| {
                let mut files = vec![root().join("SPEC.md"), root().join("README.md")];
                let examples = std::fs::read_dir(root().join("examples")).unwrap();
                let mut examples: Vec<PathBuf> =
                    examples.filter_map(|e| e.ok().map(|e| e.path())).collect();
                examples.sort();
                check(!examples.is_empty(), || "examples/ is empty".into())?;
                files.extend(examples);
                for f in &files {
                    let out = cx.vinex(&["calc", f.to_str().unwrap(), "--check"]);
                    exit(&out, 0).map_err(|e| format!("{}: {e}", f.display()))?;
                }
                Ok(())
            },
        },
    ]
}

/// `text` with its first `closed-form` value off by one in its last digit,
/// and the name of the declaration that reference is for.
fn off_by_one(text: &str) -> Result<(String, String), String> {
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("# ref closed-form = "))
        .ok_or("no closed-form reference")?;
    let line = lines[at];
    let last = line
        .rfind(|c: char| c.is_ascii_digit())
        .ok_or("no digit in the reference")?;
    let digit = line.as_bytes()[last] - b'0';
    let bumped = format!("{}{}{}", &line[..last], (digit + 1) % 10, &line[last + 1..]);
    let name = lines[at + 1..]
        .iter()
        .find_map(|l| l.split_once(" = ").map(|(n, _)| n.trim().to_string()))
        .filter(|n| !n.starts_with('#'))
        .ok_or("no declaration after the reference")?;
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    out[at] = bumped;
    Ok((out.join("\n") + "\n", name))
}

/// Runs a Python 3 script: `python3`, or `python` where only that exists
/// (Windows). Isolated mode (`-I`): no user site, no script directory on
/// the path. No interpreter is a failure, not a skip.
fn python(args: &[&str]) -> Result<Out, String> {
    use std::process::Command;
    static PYTHON: std::sync::OnceLock<Option<&str>> = std::sync::OnceLock::new();
    let python = PYTHON.get_or_init(|| {
        // A `python3` that isn't Python 3 (the Windows Store alias) fails
        // this and is passed over.
        ["python3", "python"].into_iter().find(|p| {
            Command::new(p)
                .args([
                    "-I",
                    "-c",
                    "import sys; sys.exit(sys.version_info < (3, 8))",
                ])
                .output()
                .is_ok_and(|o| o.status.success())
        })
    });
    let python = python.ok_or("no Python 3 interpreter (python3 or python) on PATH")?;
    let out = Command::new(python)
        .arg("-I")
        .args(args)
        .output()
        .map_err(|e| format!("{python}: {e}"))?;
    Ok(Out {
        code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        ..Out::default()
    })
}

// ---------------------------------------------------------------------------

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
        if std::env::var_os("VINEX_BUILTINS_VERBOSE").is_some() {
            eprintln!("pending case {} fails: {e}\n", c.id);
        }
    }
    verdict(c.id, pending, run)
}

fn case_dir(id: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-builtins-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn m3b_acceptance() {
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
    assert_eq!(ids.len(), cases.len(), "a case id is repeated");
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

/// Every characterisation file's annotations are current and its
/// references hold.
#[test]
fn characterisation() {
    let dir = root().join("tests/builtins");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "vx"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .vx file in {}", dir.display());
    let failures: Vec<String> = files.iter().filter_map(|f| check_file(f).err()).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// A file in a fresh directory of its own, for the harness's tests.
fn fixture(test: &str, name: &str, contents: &str) -> PathBuf {
    let dir = case_dir(&format!("fixture-{test}"));
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

/// `tests/builtins/finance.vx` with `from` replaced by `to`.
fn finance_with(from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(root().join("tests/builtins/finance.vx")).unwrap();
    assert!(text.contains(from), "finance.vx lacks `{from}`");
    text.replacen(from, to, 1)
}

#[test]
fn the_harness_fails_on_a_stale_annotation() {
    let f = fixture(
        "stale",
        "finance.vx",
        &finance_with("# => 2,581.4034", "# => 2,581.4035"),
    );
    let e = check_file(&f).unwrap_err();
    assert!(
        e.contains("changes") && e.contains("2,581.4035") && e.contains("2,581.4034"),
        "{e}"
    );
}

#[test]
fn the_harness_reads_a_grid_cell_as_a_case() {
    let f = fixture(
        "grid",
        "grid.vx",
        "# vinex 0.1\ngrid g\n  A1: 5\n  # ref closed-form = 7\n  B1: = A1 + 1  # => 6\n\
         \x20 # vinex-rule §99.9: no such section\n  B2: = A1  # => 5\n",
    );
    let e = check_file(&f).unwrap_err();
    assert!(e.contains("grid.vx:4: g.B1: stated 7, vinex 6"), "{e}");
    assert!(
        e.contains("grid.vx:6: g.B2: SPEC.md has no section §99.9"),
        "{e}"
    );
}

#[test]
fn the_harness_fails_on_a_wrong_closed_form_fraction() {
    let f = fixture(
        "fraction",
        "finance.vx",
        &finance_with("= 17400000/14641", "= 17400001/14641"),
    );
    let e = check_file(&f).unwrap_err();
    assert!(
        e.contains("finance.vx:33: npv_doc: stated 17400001/14641, vinex 17400000/14641"),
        "{e}"
    );
}

#[test]
fn the_harness_fails_on_a_rule_citing_a_missing_section() {
    let f = fixture(
        "rule",
        "finance.vx",
        &finance_with("# vinex-rule §13.2:", "# vinex-rule §99.9:"),
    );
    let e = check_file(&f).unwrap_err();
    assert!(
        e.contains("finance.vx:36: zero_periods: SPEC.md has no section §99.9"),
        "{e}"
    );
}

#[test]
fn the_harness_names_each_wrong_reference() {
    let cases = [
        (
            "= 82846.2463718995",
            "= 82846.2463718996",
            "finance.vx:17: fv_start: stated 82846.2463718996, vinex 82846.2463718995",
        ),
        (
            "= 82846.2463718995",
            "= 82846.2463718995 USD",
            "stated 82846.2463718995 USD, vinex 82846.2463718995",
        ),
        (
            "# ref excel-doc PV: -59777.15",
            "# ref excel-doc PV: -59777.16",
            "finance.vx:28: pv_doc: stated -59777.16, vinex -59777.15",
        ),
        (
            "# docs NPV https",
            "# docs NVP https",
            "finance.vx:32: no `# docs NPV <url>` line in the header",
        ),
        (
            "# ref excel-doc NPV:",
            "# ref excel NPV:",
            "finance.vx:32: unknown reference `# ref excel NPV: 1188.44`",
        ),
        (
            "# ref closed-form = 17400000/14641\n",
            "# ref closed-form = 17400000/14641\n\n",
            "finance.vx:32: a reference must be followed by its declaration",
        ),
    ];
    for (i, (from, to, needle)) in cases.iter().enumerate() {
        let f = fixture(&format!("wrong-{i}"), "finance.vx", &finance_with(from, to));
        let e = check_file(&f).expect_err(to);
        assert!(e.contains(needle), "{to}: expected `{needle}` in {e}");
    }
}

#[test]
fn the_harness_fails_on_a_reference_at_the_end_of_the_file() {
    let f = fixture(
        "dangling",
        "a.vx",
        "# vinex 0.1\nx = 1\n# ref closed-form = 1\n",
    );
    let e = check_file(&f).unwrap_err();
    assert!(
        e.contains("a.vx:3: a reference must be followed by its declaration"),
        "{e}"
    );
}

#[test]
fn the_harness_compares_an_error_code() {
    let rule = "# vinex-rule §13.2: PMT with zero periods";
    let right = fixture(
        "code-right",
        "finance.vx",
        &finance_with(rule, &format!("# ref closed-form = !domain\n{rule}")),
    );
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture(
        "code-wrong",
        "finance.vx",
        &finance_with(rule, &format!("# ref closed-form = !arg\n{rule}")),
    );
    let e = check_file(&wrong).unwrap_err();
    assert!(
        e.contains("finance.vx:36: zero_periods: stated !arg, vinex !domain"),
        "{e}"
    );
}

#[test]
fn the_harness_compares_an_irrational_value_within_1e_12() {
    let file = |stated: &str| {
        format!("# vinex 0.1\n# ref closed-form ~1e-12 = {stated}\nr = SQRT(2)  # => 1.4142\n")
    };
    let near = fixture("approx-near", "a.vx", &file("1.41421356237410"));
    assert_eq!(check_file(&near), Ok(()));
    let far = fixture("approx-far", "a.vx", &file("1.41421356237510"));
    let e = check_file(&far).unwrap_err();
    assert!(
        e.contains("a.vx:2: r: stated 1.41421356237510, vinex 1.41421356237310"),
        "{e}"
    );
}

#[test]
fn the_oracle_computes_excel_fv_exactly() {
    let out = oracle(&["FV(0.06/12, 10, -200, -500, 1)"]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
    assert!(
        out.stdout
            .lines()
            .any(|l| l == "2643357055037623453414407/1024000000000000000000"),
        "{}",
        out.describe()
    );
}

/// The oracle's decimal line of `expr`: number and unit.
fn oracle_decimal(expr: &str) -> (BigRational, String) {
    let out = oracle(&[expr]).unwrap();
    assert_eq!(out.code, Some(0), "{expr}: {}", out.describe());
    let last = out.stdout.lines().last().unwrap_or_default().to_string();
    let (number, unit) = last.split_once(' ').unwrap_or((&last, ""));
    let (v, _) = parse_decimal(number).unwrap_or_else(|| panic!("{expr}: {last}"));
    (v, unit.to_string())
}

#[test]
fn the_oracle_converts_a_payment_per_a_shorter_period() {
    let (v, unit) = oracle_decimal("FV(6%/year, 10 years, -100 USD/month)");
    assert_eq!(
        (decimal(&round_half_away(&v, 2), 2), unit.as_str()),
        ("15816.95".to_string(), "USD")
    );
    // A week is 7 days, a month 365.2425 / 12: -434.8125 USD per month.
    let (v, unit) = oracle_decimal("FV(0.5%/month, 30 years, -100 USD/week)");
    assert_eq!(
        (decimal(&round_half_away(&v, 7), 7), unit.as_str()),
        ("436775.6968964".to_string(), "USD")
    );
}

/// Each yearly payment earns from the end of its own year (§13.2): the
/// sum of 12000 · 1.005^(360 − 12j), j = 1…30.
#[test]
fn the_oracle_computes_a_payment_per_a_longer_period() {
    let (v, unit) = oracle_decimal("FV(0.5%/month, 30 years, -12000 USD/year)");
    let r = BigRational::new(201.into(), 200.into());
    let sum = (1..=30).fold(BigRational::zero(), |acc, j| {
        acc + BigRational::from_integer(12000.into()) * r.clone().pow(360 - 12 * j)
    });
    assert_eq!(
        (decimal(&v, 13), unit.as_str()),
        (decimal(&round_half_away(&sum, 13), 13), "USD")
    );
}

/// With no growth per payment period each of the N payments is added.
#[test]
fn the_oracle_adds_each_payment_when_nothing_grows() {
    for expr in [
        "FV(0%/month, 30 years, -12000 USD/year)",
        "FV(0%/month, 30 years, -12000 USD/year, 0, 1)",
        "PV(0%/month, 30 years, -12000 USD/year)",
    ] {
        let out = oracle(&[expr]).unwrap();
        assert_eq!(
            out.stdout,
            "360000/1 USD\n360000.0000000000000 USD\n",
            "{expr}: {}",
            out.describe()
        );
    }
}

/// k = Q/P and N = n/k must be whole.
#[test]
fn the_oracle_refuses_partial_payments() {
    for expr in [
        "FV(0.5%/month, 30.5 years, -12000 USD/year)",
        "FV(1%/week, 52, -100 USD/month)",
    ] {
        let out = oracle(&[expr]).unwrap();
        assert_eq!(out.stdout, "!arg\n", "{expr}: {}", out.describe());
    }
}

/// Exponents (`month^2`) and a file's base units (`unit seat`).
#[test]
fn the_oracle_reads_exponents_and_declared_units() {
    for (expr, shown) in [
        ("FV(5%, 10, -100 USD/month^2)", "!arg\n"),
        (
            "FV(0.5%/month, 10, -100 month^-1, 1000 USD)",
            "!unit-mismatch\n",
        ),
    ] {
        let out = oracle(&[expr]).unwrap();
        assert_eq!(out.stdout, shown, "{expr}: {}", out.describe());
    }
    let f = fixture(
        "oracle-seat",
        "s.vx",
        "# vinex 0.1\nunit seat\n\
         # ref closed-form = -83399404891005/6439880978201 USD/seat\n\
         x = PMT(5%, 10, 100 USD/seat)  # => -12.95 USD/seat\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
}

#[test]
fn the_oracle_reads_declared_time_units_by_size() {
    let f = fixture(
        "oracle-quarter",
        "q.vx",
        "# vinex 0.1\nunit qtr = 3 months\nunit quarter = 3 months\n\
         # ref closed-form = 83685272684360901/100000000000000 USD\n\
         x = FV(1%/qtr, 8, -100 USD/quarter, 0, 1)  # => 836.85 USD\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
}

#[test]
fn the_oracle_agrees_with_every_closed_form_reference() {
    let dir = root().join("tests/builtins");
    let out = oracle(&["--check", dir.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
}

#[test]
fn the_oracle_catches_a_30_day_month() {
    let f = fixture(
        "oracle-month",
        "w.vx",
        "# vinex 0.1\n# ref closed-form = 430506.4467654 USD\n\
         w = FV(0.5%/month, 30 years, -100 USD/week)  # => 436,775.70 USD\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .contains("w.vx:2: w: stated 430506.4467654 USD, oracle 436775.6968964 USD"),
        "{}",
        out.describe()
    );
}

#[test]
fn the_oracle_refuses_an_expression_outside_its_subset() {
    let f = fixture(
        "oracle-unsupported",
        "u.vx",
        "# vinex 0.1\n# ref closed-form = 2\nx = ROWS([1, 2])  # => 2\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .contains("u.vx:2: x: unsupported expression `ROWS([1, 2])`"),
        "{}",
        out.describe()
    );
}

/// (1 + r)^n is built exactly: a huge `n` is refused, not computed for hours.
#[test]
fn the_oracle_refuses_a_huge_number_of_periods() {
    let out = oracle(&["FV(5%, 100000000, -1)"]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stderr.contains("unsupported expression"),
        "{}",
        out.describe()
    );
}

/// A case that doesn't parse is no case: the harness fails rather than
/// skip it (review F1).
#[test]
fn the_harness_fails_on_an_unparsable_case() {
    let text = finance_with("", "")
        + "\nb = FV(5%, 10, -1  # => 12.5779\nc = FV(5%, 10, -1) +* 2  # => 99\n";
    let b = text.lines().count() - 1;
    let f = fixture("unparsable", "finance.vx", &text);
    let e = check_file(&f).unwrap_err();
    for needle in [
        format!("finance.vx:{b}: parse error"),
        format!("finance.vx:{b}: b: annotated 12.5779, vinex !parse"),
        format!("finance.vx:{}: c: annotated 99, vinex !parse", b + 1),
    ] {
        assert!(e.contains(&needle), "{needle}: {e}");
    }
}

/// Under §13.2 a payment made during a period earns from its end, so
/// `type` 1 with a shorter payment period would be silently ignored: it is
/// `arg` (review F2).
#[test]
fn a_start_of_period_payment_per_a_shorter_period_is_arg() {
    for f in ["FV", "PV"] {
        let expr = format!("{f}(6%/year, 10 years, -100 USD/month, 0 USD, 1)");
        let j = run_json(&["eval", &expr, "--json"]).unwrap();
        let e = &j["value"]["error"];
        assert_eq!(e["code"], "arg", "{expr}: {j}");
        assert_eq!(
            e["message"], "payments at the start of each month need a monthly rate",
            "{expr}: {j}"
        );
        assert_eq!(
            e["hint"], "give the rate the payment's period: `6%/year to %/month`",
            "{expr}: {j}"
        );
    }
}

/// Compatible units convert (design §1.1), which the oracle can't do: it
/// says so rather than state a `unit-mismatch` vinex might share (review F3).
/// Currencies never convert.
#[test]
fn the_oracle_mixes_no_units_it_cannot_convert() {
    let out = oracle(&["FV(5%, 10, -100 km, -1000 m)"]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stderr.contains("unsupported expression"),
        "{}",
        out.describe()
    );
    let out = oracle(&["PMT(5%, 10, 100 USD, 10 EUR)"]).unwrap();
    assert_eq!(out.stdout.trim(), "!unit-mismatch", "{}", out.describe());
}

/// A huge exact result is shown, never a Python traceback (review F4).
#[test]
fn the_oracle_shows_a_huge_exact_result() {
    let out = oracle(&["FV(6%/year, 99999 years, -1)"]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
    assert!(!out.stderr.contains("Traceback"), "{}", out.describe());
    let f = fixture(
        "oracle-huge",
        "h.vx",
        "# vinex 0.1\n# ref closed-form = 1/2\nx = FV(5%, 5000, -1)  # => 1\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout.contains("h.vx:2: x: stated 1/2, oracle "),
        "{}",
        out.describe()
    );
}

/// Tokens outside the oracle's subset are refused, not read as units
/// (review F5).
#[test]
fn the_oracle_refuses_unknown_units_and_exponents() {
    for expr in ["FV(5%, 1e5, -1)", "FV(5%, 10, -1 foo)"] {
        let out = oracle(&[expr]).unwrap();
        assert_eq!(out.code, Some(1), "{expr}: {}", out.describe());
        assert!(
            out.stderr.contains("unsupported expression"),
            "{expr}: {}",
            out.describe()
        );
    }
}

/// A reference that isn't written exactly is an error, not a comment
/// (review F6).
#[test]
fn malformed_references_fail_both_checkers() {
    let cases = [
        (
            "# ref excel-doc NPV: 1188.44",
            "  # ref excel-doc NPV: 9999.99",
        ),
        ("# vinex-rule §13.2:", "# vinex-rule 99.9:"),
        ("# ref closed-form = 17400000/14641", "#ref closed-form = 1"),
    ];
    for (i, (from, to)) in cases.iter().enumerate() {
        let f = fixture(
            &format!("malformed-{i}"),
            "finance.vx",
            &finance_with(from, to),
        );
        let e = check_file(&f).expect_err(to);
        assert!(e.contains("malformed reference"), "{to}: {e}");
        let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
        assert_eq!(out.code, Some(1), "{to}: {}", out.describe());
        assert!(
            out.stdout.contains("malformed reference"),
            "{to}: {}",
            out.describe()
        );
    }
}

/// Both checkers read the `.vx` files directly in a directory, not below.
#[test]
fn the_oracle_reads_a_directory_as_the_harness_does() {
    let f = fixture(
        "oracle-dir",
        "a.vx",
        "# vinex 0.1\n# ref closed-form = 2\nx = 1 + 1  # => 2\n",
    );
    let dir = f.parent().unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/b.vx"), "# ref closed-form = 3\nx = 1 + 1\n").unwrap();
    let out = oracle(&["--check", dir.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
}

/// A grid's references are indented with its cells, and name the cell.
#[test]
fn the_oracle_checks_a_reference_in_a_grid() {
    let f = fixture(
        "oracle-grid",
        "g.vx",
        "# vinex 0.1\ngrid g\n  # ref closed-form = 3\n  B1: = 1 + 1  # => 2\n\
         \x20 # vinex-rule §10.2: a rule\n  B2: = 1  # => 1\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .trim_end()
            .ends_with("g.vx:3: g.B1: stated 3, oracle 2")
            && out.stdout.lines().count() == 1,
        "{}",
        out.describe()
    );
}

/// In a grid the oracle reads its literal cells, and dates as serials
/// (SPEC §10.2).
#[test]
fn the_oracle_computes_excel_mode_serials() {
    let f = fixture(
        "oracle-serials",
        "g.vx",
        "# vinex 0.1\ngrid g\n  A3: TRUE\n  A4: \"5\"\n  A5: 2026-01-01\n\
         \x20 # ref closed-form = 46023\n  B1: = A5 * 1\n\
         \x20 # ref closed-form = 2023\n  B2: = YEAR(45000)\n\
         \x20 # ref closed-form = 1900\n  B3: = YEAR(A9)\n\
         \x20 # ref closed-form = true\n  B4: = A5 > 40000\n\
         \x20 # ref closed-form = 2026-01-06\n  B5: = A5 + A4\n\
         \x20 # ref closed-form = 7\n  B6: = A3 + A4\n\
         \x20 # ref closed-form = 0\n  B7: = DAY(A9)\n\
         \x20 # ref closed-form = 29\n  B8: = DAY(60)\n\
         \x20 # ref closed-form = 3\n  B9: = MONTH(61)\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .trim_end()
            .ends_with("g.vx:16: g.B6: stated 7, oracle 6")
            && out.stdout.lines().count() == 1,
        "{}",
        out.describe()
    );
}

/// In a grid the oracle evaluates a formula cell a case reads, and reads a
/// cell written below the case; it never takes either for an empty cell.
#[test]
fn the_oracle_evaluates_the_formula_cells_a_grid_case_reads() {
    let f = fixture(
        "oracle-formulas",
        "g.vx",
        "# vinex 0.1\ngrid g\n  A1: = 2\n  A2: = A1 * 10\n\
         \x20 # ref closed-form = 3\n  B1: = A1 + 1\n\
         \x20 # ref closed-form = 21\n  B2: = A2 + 1\n\
         \x20 # ref closed-form = 5\n  B3: = C1 + 1\n\
         \x20 # ref closed-form = 2\n  B4: = A1 - 1\n\
         \x20 C1: 4\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .trim_end()
            .ends_with("g.vx:11: g.B4: stated 2, oracle 1")
            && out.stdout.lines().count() == 1,
        "{}",
        out.describe()
    );
}

/// Excel mode writes numbers in Excel's General format (SPEC §10.2).
#[test]
fn the_oracle_writes_excel_mode_numbers_in_general_format() {
    let f = fixture(
        "oracle-general",
        "g.vx",
        "# vinex 0.1\ngrid g\n  A3: TRUE\n  A5: 2026-01-01\n\
         \x20 # ref closed-form = \"x0.333333333333333\"\n  B1: = \"x\" & 1/3\n\
         \x20 # ref closed-form = 17\n  B2: = LEN(1/3)\n\
         \x20 # ref closed-form = \"1.23456789012346E+17\"\n  B3: = \"\" & 123456789012345678\n\
         \x20 # ref closed-form = \"1E-10\"\n  B4: = \"\" & 1/10000000000\n\
         \x20 # ref closed-form = \"TRUE46023\"\n  B5: = A3 & A5 & A9\n\
         \x20 # ref closed-form = \"T\"\n  B6: = LEFT(A3, \"1\")\n\
         \x20 # ref closed-form = \"x1,234,567\"\n  B7: = \"x\" & 1234567\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .trim_end()
            .ends_with("g.vx:17: g.B7: stated \"x1,234,567\", oracle \"x1234567\"")
            && out.stdout.lines().count() == 1,
        "{}",
        out.describe()
    );
}

/// Excel mode's DATE adds 1900 to a year from 0 to 1899 and a fraction
/// where a whole number is needed is truncated (SPEC §10.2).
#[test]
fn the_oracle_applies_excel_modes_date_year_and_truncation() {
    let f = fixture(
        "oracle-whole",
        "g.vx",
        "# vinex 0.1\ngrid g\n  A5: 2026-01-01\n\
         \x20 # ref closed-form = 1926-01-01\n  B1: = DATE(26, 1, 1)\n\
         \x20 # ref closed-form = !domain\n  B2: = DATE(10000, 1, 1)\n\
         \x20 # ref closed-form = \"a\"\n  B3: = LEFT(\"abc\", 1.9)\n\
         \x20 # ref closed-form = 2025-12-01\n  B4: = EDATE(A5, -1.5)\n\
         \x20 # ref closed-form = 0026-01-01\n  B5: = DATE(26, 1, 1)\n",
    );
    let out = oracle(&["--check", f.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(1), "{}", out.describe());
    assert!(
        out.stdout
            .trim_end()
            .ends_with("g.vx:12: g.B5: stated 0026-01-01, oracle 1926-01-01")
            && out.stdout.lines().count() == 1,
        "{}",
        out.describe()
    );
}

/// `eval_is` means no warning either (review F8).
#[test]
fn eval_is_fails_on_a_warning() {
    let cx = Cx {
        dir: case_dir("eval-is"),
        limit: NO_HANG,
        crashes: RefCell::new(Vec::new()),
        timed_out: Cell::new(false),
    };
    let e = cx
        .eval_is("FV(0.5%/month, 30 years, -100 USD/week)", "436,775.70 USD")
        .unwrap_err();
    assert!(e.contains("convention"), "{e}");
}

#[test]
fn the_harness_compares_a_text_value() {
    let file = |stated: &str| {
        format!(
            "# vinex 0.1\n# ref closed-form = {stated}\nt = LEFT(\"a\\\"b\", 2)  # => \"a\\\"\"\n"
        )
    };
    let right = fixture("text-right", "a.vx", &file("\"a\\\"\""));
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture("text-wrong", "a.vx", &file("\"a\\\"b\""));
    let e = check_file(&wrong).unwrap_err();
    assert!(
        e.contains("a.vx:2: t: stated \"a\\\"b\", vinex \"a\\\"\""),
        "{e}"
    );
    let number = fixture("text-number", "a.vx", &file("12"));
    let e = check_file(&number).unwrap_err();
    assert!(e.contains("a.vx:2: t: stated 12, vinex \"a\\\"\""), "{e}");
}

#[test]
fn the_harness_compares_a_documented_text() {
    let file = |stated: &str| {
        format!(
            "# vinex 0.1\n# docs UPPER https://support.microsoft.com/office/x\n\
             # ref excel-doc UPPER: {stated}\nt = UPPER(\"2-way street\")  # => \"2-WAY STREET\"\n"
        )
    };
    let right = fixture("doc-text-right", "a.vx", &file("\"2-WAY STREET\""));
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture("doc-text-wrong", "a.vx", &file("\"2-WAY Street\""));
    let e = check_file(&wrong).unwrap_err();
    assert!(
        e.contains("a.vx:3: t: stated \"2-WAY Street\", vinex \"2-WAY STREET\""),
        "{e}"
    );
}

#[test]
fn the_harness_compares_a_date() {
    let file = |stated: &str| {
        format!(
            "# vinex 0.1\n# docs EDATE https://support.microsoft.com/office/x\n\
             # ref excel-doc EDATE: {stated}\n# ref closed-form = {stated}\n\
             d = EDATE(2011-01-15, 1)  # => 2011-02-15\n"
        )
    };
    let right = fixture("date-right", "a.vx", &file("2011-02-15"));
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture("date-wrong", "a.vx", &file("2011-02-16"));
    let e = check_file(&wrong).unwrap_err();
    for line in [3, 4] {
        assert!(
            e.contains(&format!(
                "a.vx:{line}: d: stated 2011-02-16, vinex 2011-02-15"
            )),
            "{e}"
        );
    }
}

#[test]
fn the_harness_compares_a_bool() {
    let file = |stated: &str| {
        format!(
            "# vinex 0.1\n# docs ISNUMBER https://support.microsoft.com/office/x\n\
             # ref excel-doc ISNUMBER: {stated}\n# ref closed-form = {stated}\n\
             b = ISNUMBER(4)  # => true\n"
        )
    };
    let right = fixture("bool-right", "a.vx", &file("true"));
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture("bool-wrong", "a.vx", &file("false"));
    let e = check_file(&wrong).unwrap_err();
    for line in [3, 4] {
        assert!(
            e.contains(&format!("a.vx:{line}: b: stated false, vinex true")),
            "{e}"
        );
    }
}

/// The oracle's output lines for `expr`, which it computes.
fn oracle_lines(expr: &str) -> Vec<String> {
    let out = oracle(&[expr]).unwrap();
    assert_eq!(out.code, Some(0), "{expr}: {}", out.describe());
    out.stdout.lines().map(str::to_string).collect()
}

#[test]
fn the_oracle_reads_a_plain_numbers_canonical_text() {
    for (expr, first) in [
        ("LEN(1234567)", "7/1"),
        ("LEN(1/3)", "36/1"),
        ("LEN(10%)", "3/1"),
        ("LEN(0.0000001)", "4/1"),
        ("LEN(10000000000000000000000000000000000)", "4/1"),
        ("LEN(-1000000000000000000000000000000000)", "35/1"),
        ("LEFT(1234.5, 2)", "\"12\""),
        ("RIGHT(-0.000001, 3)", "\"001\""),
        ("MID(1/7, 3, 4)", "\"1428\""),
        ("FIND(5, 12345)", "5/1"),
        ("SUBSTITUTE(1234, 2, 9)", "\"1934\""),
        ("UPPER(\"a\\\"ß\")", "\"A\\\"SS\""),
        ("LOWER(\"ÀB\")", "\"àb\""),
        ("LEN(5 USD)", "!type"),
        ("LEN(true)", "!type"),
        ("LEN(2026-01-05)", "!type"),
        ("FIND(\"z\", \"abc\")", "!not-found"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
}

#[test]
fn the_oracle_checks_a_text_reference() {
    let file = |stated: &str| {
        format!("# vinex 0.1\n# ref closed-form = {stated}\nt = LEFT(1234.5, 2)  # => \"12\"\n")
    };
    let right = fixture("oracle-text-right", "t.vx", &file("\"12\""));
    let out = oracle(&["--check", right.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
    for (stated, oracle_says) in [("\"1,\"", "\"12\""), ("12", "\"12\"")] {
        let wrong = fixture("oracle-text-wrong", "t.vx", &file(stated));
        let out = oracle(&["--check", wrong.to_str().unwrap()]).unwrap();
        assert!(
            out.code == Some(1)
                && out
                    .stdout
                    .contains(&format!("t.vx:2: t: stated {stated}, oracle {oracle_says}")),
            "{}",
            out.describe()
        );
    }
}

#[test]
fn the_oracle_follows_excels_text_rules() {
    for (expr, first) in [
        (
            "PROPER(\"hello-world o'neil 2-way\")",
            "\"Hello-World O'Neil 2-Way\"",
        ),
        ("TRIM(\"  a \\t b  \")", "\"a \\t b\""),
        ("LEFT(\"abc\", -1)", "!arg"),
        ("MID(\"abcdef\", 0, 2)", "!arg"),
        ("MID(\"abcdef\", 2, -1)", "!arg"),
        ("MID(\"Fluid Flow\", 20, 5)", "\"\""),
        ("SUBSTITUTE(\"abc\", \"\", \"x\")", "\"abc\""),
        ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 2)", "\"a-b+c\""),
        ("SUBSTITUTE(\"a-b\", \"-\", \"+\", 0)", "!arg"),
        ("FIND(\"\", \"abc\")", "1/1"),
        ("FIND(\"b\", \"abcb\", 3)", "4/1"),
        ("FIND(\"b\", \"abc\", 5)", "!arg"),
        ("FIND(\"b\", \"abc\", 0)", "!arg"),
        ("CONCAT(\"a\", \"b\")", "\"ab\""),
        ("CONCAT()", "!arg"),
        ("LEN(\"👍🏽\")", "2/1"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
}

#[test]
fn the_oracle_formats_numbers_and_dates() {
    for (expr, first) in [
        ("TEXT(5, \"000.0\")", "\"005.0\""),
        ("TEXT(5, \"0.##\")", "\"5.\""),
        ("TEXT(0, \"#\")", "\"\""),
        ("TEXT(0.5, \"#.00\")", "\".50\""),
        ("TEXT(1234.567, \"#,##0.00\")", "\"1,234.57\""),
        ("TEXT(5, \"0,000\")", "\"0,005\""),
        ("TEXT(-0.4, \"0\")", "\"0\""),
        ("TEXT(-2.5, \"0\")", "\"-3\""),
        ("TEXT(0.125, \"0.0%\")", "\"12.5%\""),
        ("TEXT(5 USD, \"0.00\")", "\"5.00\""),
        ("TEXT(1234, \"#,##0,\")", "!arg"),
        (
            "TEXT(2026-03-05, \"dddd d mmmm yyyy\")",
            "\"Thursday 5 March 2026\"",
        ),
        ("TEXT(2026-03-05, \"DD/MM/YY\")", "\"05/03/26\""),
        ("TEXT(2026-03-05, \"0\")", "!type"),
        ("TEXT(5, \"yyyy\")", "!type"),
        ("TEXT(\"abc\", \"0\")", "!type"),
        ("TEXT(true, \"0\")", "!type"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
}

#[test]
fn the_harness_maps_a_documented_excel_error_to_its_codes() {
    let file = |stated: &str| {
        format!(
            "# vinex 0.1\n# docs FLOOR https://support.microsoft.com/office/x\n\
             # ref excel-doc FLOOR: {stated}\nf = FLOOR(2.5, -2)  # => !domain\n"
        )
    };
    let right = fixture("doc-error-right", "a.vx", &file("#NUM!"));
    assert_eq!(check_file(&right), Ok(()));
    let wrong = fixture("doc-error-wrong", "a.vx", &file("#VALUE!"));
    let e = check_file(&wrong).unwrap_err();
    assert!(
        e.contains("a.vx:3: f: stated #VALUE! (type or arg), vinex !domain"),
        "{e}"
    );
    let unknown = fixture("doc-error-unknown", "a.vx", &file("#SPILL!"));
    let e = check_file(&unknown).unwrap_err();
    assert!(e.contains("unreadable excel-doc value `#SPILL!`"), "{e}");
}

#[test]
fn the_oracle_computes_mod_floor_and_ceiling_with_units() {
    for (expr, first) in [
        ("MOD(10 USD, 3)", "1/1 USD"),
        ("MOD(-3, 2)", "1/1"),
        ("MOD(3, -2)", "-1/1"),
        ("MOD(1 year, 5 months)", "1/6 year"),
        ("MOD(10, 3 USD)", "!unit-mismatch"),
        ("MOD(10 USD, 3 EUR)", "!unit-mismatch"),
        ("MOD(5, 0)", "!div-zero"),
        ("FLOOR(12.34 USD, 0.05)", "123/10 USD"),
        ("FLOOR(-2.5, 2)", "-4/1"),
        ("FLOOR(2.5, -2)", "!domain"),
        ("FLOOR(5, 0)", "!div-zero"),
        ("CEILING(-2.5, 2)", "-2/1"),
        ("CEILING(5, 0)", "0/1"),
        ("ROUND(-1.475, 2)", "-37/25"),
        ("ROUNDUP(-3.14159, 1)", "-16/5"),
        ("ROUNDDOWN(-3.14159, 1)", "-31/10"),
        ("ROUNDBANK(-2.5)", "-2/1"),
        ("INT(-8.9)", "-9/1"),
        ("MEDIAN(1, 2, 3, 4, 5, 6)", "7/2"),
        ("LOG(8, 1)", "!div-zero"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
}

#[test]
fn the_oracle_computes_dates() {
    for (expr, first) in [
        ("DATE(2008, 14, 2)", "2009-02-02"),
        ("DATE(2008, 1, 35)", "2008-02-04"),
        ("DATE(2008, -3, 2)", "2007-09-02"),
        ("DATE(26, 1, 1)", "0026-01-01"),
        ("DATE(0, 13, 1)", "0001-01-01"),
        ("DATE(2026, 0, 0)", "2025-11-30"),
        ("DATE(0, 12, 32)", "0001-01-01"),
        ("DATE(0, 1, 1)", "!domain"),
        ("DATE(10000, 1, 1)", "!domain"),
        ("DATE(2026, 1.5, 1)", "!arg"),
        ("WEEKDAY(2008-02-14)", "5/1"),
        ("WEEKDAY(2008-02-14, 2)", "4/1"),
        ("WEEKDAY(2008-02-14, 3)", "3/1"),
        ("WEEKDAY(2026-12-10, 16)", "6/1"),
        ("WEEKDAY(2026-12-10, 4)", "!domain"),
        ("WEEKDAY(2026-12-10, 1.5)", "!arg"),
        ("WEEKDAY(5)", "!type"),
        ("EDATE(2011-01-31, 1)", "2011-02-28"),
        ("EDATE(2011-01-15, -1)", "2010-12-15"),
        ("EDATE(9999-12-01, 1)", "!domain"),
        ("EOMONTH(2011-01-01, -3)", "2010-10-31"),
        ("EOMONTH(2024-01-15, 1)", "2024-02-29"),
        ("DAYS(2021-03-15, 2021-02-01)", "42/1 day"),
        ("YEAR(2023-07-05)", "2023/1"),
        ("MONTH(2011-04-15)", "4/1"),
        ("DAY(2011-04-15)", "15/1"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
}

#[test]
fn the_oracle_checks_a_date_reference() {
    let file = |stated: &str| {
        format!("# vinex 0.1\n# ref closed-form = {stated}\nd = EDATE(2011-01-31, 1)  # => 2011-02-28\n")
    };
    let right = fixture("oracle-date-right", "d.vx", &file("2011-02-28"));
    let out = oracle(&["--check", right.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
    for stated in ["2011-03-03", "40602", "\"2011-02-28\""] {
        let wrong = fixture("oracle-date-wrong", "d.vx", &file(stated));
        let out = oracle(&["--check", wrong.to_str().unwrap()]).unwrap();
        assert!(
            out.code == Some(1)
                && out
                    .stdout
                    .contains(&format!("d.vx:2: d: stated {stated}, oracle 2011-02-28")),
            "{}",
            out.describe()
        );
    }
}

#[test]
fn the_oracle_computes_logic_lookups_and_the_last_maths() {
    for (expr, first) in [
        ("SIGN(-0.00001)", "-1/1"),
        ("SIGN(4 - 4)", "0/1"),
        ("SIGN(-5 USD)", "-1/1"),
        ("SIGN(\"a\")", "!type"),
        ("LN(0)", "!domain"),
        ("LOG10(0)", "!domain"),
        ("EXP(1 USD)", "!unit-mismatch"),
        ("EXP(100000)", "!limit"),
        ("ISNUMBER(4)", "true"),
        ("ISNUMBER(1 / 0)", "false"),
        ("ISNUMBER(2026-01-01)", "false"),
        ("ISTEXT(\"\")", "true"),
        ("ISBLANK(\"Gold\")", "false"),
        ("ISERROR(1 / 0)", "true"),
        ("ISERROR(1)", "false"),
        ("IF(true, 1, 2)", "1/1"),
        ("IF(false, 1)", "false"),
        ("IF(1, 2, 3)", "!type"),
        ("IF(false, 1 / 0, 2)", "2/1"),
        ("IFS(58 > 89, \"A\", 58 > 59, \"D\", true, \"F\")", "\"F\""),
        ("IFS(false, 1)", "!not-found"),
        (
            "SWITCH(3, 1, \"Sunday\", 3, \"Tuesday\", \"No match\")",
            "\"Tuesday\"",
        ),
        ("SWITCH(99, 1, \"Sunday\", \"No match\")", "\"No match\""),
        ("SWITCH(99, 1, \"Sunday\")", "!not-found"),
        ("SWITCH(\"A\", \"a\", 1, 0)", "0/1"),
        ("IFERROR(210 / 35, \"e\")", "6/1"),
        (
            "IFERROR(55 / 0, \"Error in calculation\")",
            "\"Error in calculation\"",
        ),
        ("IFERROR(1 / 0, 1 / 0)", "!div-zero"),
        ("IFNA(1 / 0, 0)", "!div-zero"),
        ("IFNA(XLOOKUP(3, [1], [2]), \"x\")", "\"x\""),
        ("AND(true, false)", "false"),
        ("AND([])", "true"),
        ("OR([false, true])", "true"),
        ("OR([])", "false"),
        ("XOR(true, true, true)", "true"),
        ("AND(1)", "!type"),
        ("NOT(true)", "false"),
        ("NOT(1 + 1 == 2)", "false"),
        ("NOT(1)", "!type"),
        ("XLOOKUP(2, [1, 2, 2], [10, 20, 30])", "20/1"),
        ("XLOOKUP(\"B\", [\"a\", \"b\"], [1, 2], 0)", "0/1"),
        ("XLOOKUP(3, [1, 2], [3, 4])", "!not-found"),
        ("XLOOKUP(1, [1, 2], [3])", "!arg"),
        ("VALUE(\"1,000\")", "1000/1"),
        ("VALUE(\"5%\")", "1/20"),
        ("VALUE(\"x\")", "!type"),
        // SPEC §12.2: XLOOKUP's fallback is read only when nothing matches, an
        // error key never matches, an error in a list is the function's to
        // handle, and a list is not an error.
        ("XLOOKUP(1, [1], [2], 1/0)", "2/1"),
        ("XLOOKUP(1, [1/0, 1], [2, 3])", "3/1"),
        ("XLOOKUP(2, [1, 2], [1/0, 5])", "5/1"),
        ("XLOOKUP(1, [1, 2], [1/0, 5])", "!div-zero"),
        ("IFNA(XLOOKUP(5, [1/0], [1]), 0)", "0/1"),
        ("ISERROR([1/0])", "false"),
        ("AND([true, 1/0])", "!div-zero"),
        // §9.3 reads a number as §4.4 writes it.
        ("VALUE(\".5\")", "1/2"),
    ] {
        assert_eq!(oracle_lines(expr)[0], first, "{expr}");
    }
    for (expr, last) in [
        ("EXP(1)", "2.7182818284590"),
        ("LN(86)", "4.4543472962535"),
        ("LOG10(86)", "1.9344984512436"),
        ("PI()", "3.1415926535898"),
    ] {
        assert_eq!(oracle_lines(expr).last().unwrap(), last, "{expr}");
    }
}

#[test]
fn the_oracle_checks_a_bool_reference() {
    let file = |stated: &str| {
        format!("# vinex 0.1\n# ref closed-form = {stated}\nb = ISNUMBER(4)  # => true\n")
    };
    let right = fixture("oracle-bool-right", "b.vx", &file("true"));
    let out = oracle(&["--check", right.to_str().unwrap()]).unwrap();
    assert_eq!(out.code, Some(0), "{}", out.describe());
    for stated in ["false", "1", "\"true\""] {
        let wrong = fixture("oracle-bool-wrong", "b.vx", &file(stated));
        let out = oracle(&["--check", wrong.to_str().unwrap()]).unwrap();
        assert!(
            out.code == Some(1)
                && out
                    .stdout
                    .contains(&format!("b.vx:2: b: stated {stated}, oracle true")),
            "{}",
            out.describe()
        );
    }
}

/// A copy of `tests/builtins/*.vx` in a fresh directory, with `edit` applied
/// to each file's text.
fn builtins_copy(test: &str, edit: impl Fn(&str, String) -> String) -> PathBuf {
    let dir = case_dir(&format!("fixture-{test}"));
    for entry in std::fs::read_dir(root().join("tests/builtins")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|x| x == "vx") {
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::write(dir.join(&name), edit(&name, text)).unwrap();
        }
    }
    dir
}

#[test]
fn the_coverage_guard_names_a_built_in_without_a_reference() {
    let dir = builtins_copy("coverage-pi", |name, text| {
        if name != "maths.vx" {
            return text;
        }
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| !(l.starts_with("# ref excel-doc PI:") || l.contains("= 3.141592653590")))
            .collect();
        kept.join("\n") + "\n"
    });
    let e = coverage_of(&dir).unwrap_err();
    assert!(
        e.contains("PI: no excel-doc or closed-form reference"),
        "{e}"
    );
    assert!(!e.contains("SIGN"), "{e}");
}

#[test]
fn the_coverage_guard_reads_computed_columns_and_lists_every_failure() {
    let dir = builtins_copy("coverage-prev", |name, text| match name {
        "tables.vx" => text
            .replace("previous = prev(amount)", "previous = amount + 0 ")
            .replace("two_back = prev(amount, 2)", "two_back = amount + 0    "),
        "logic.vx" => text.replace(
            "# vinex-rule §5: equal text",
            "# vinex-rule §99.9: no such section",
        ),
        _ => text,
    });
    let e = coverage_of(&dir).unwrap_err();
    for needle in [
        "prev: no value case",
        "logic.vx:",
        ": SPEC.md has no section §99.9",
    ] {
        assert!(e.contains(needle), "{needle}: {e}");
    }
    assert!(!e.contains("row:"), "{e}");
    assert_eq!(coverage_of(&root().join("tests/builtins")), Ok(()));
}

#[test]
fn an_excel_doc_reference_names_the_function_its_case_calls() {
    let f = fixture(
        "doc-other-function",
        "a.vx",
        "# vinex 0.1\n# docs SIGN https://support.microsoft.com/office/x\n\
         # ref excel-doc SIGN: 3.141592654\npi_doc = PI()  # => 3.1416\n",
    );
    let e = check_file(&f).unwrap_err();
    assert!(
        e.contains("a.vx:3: pi_doc: an excel-doc SIGN reference on a case that calls PI"),
        "{e}"
    );
}

#[test]
fn the_coverage_guard_counts_only_references_on_value_cases() {
    let dir = builtins_copy("coverage-error-ref", |name, text| {
        if name != "maths.vx" {
            return text;
        }
        let kept: Vec<&str> = text
            .lines()
            .filter(|l| !(l.starts_with("# ref excel-doc PI:") || l.contains("= 3.141592653590")))
            .collect();
        (kept.join("\n") + "\n").replace(
            "pi_argument = PI(1)",
            "# ref closed-form = !arg\npi_argument = PI(1)",
        )
    });
    let e = coverage_of(&dir).unwrap_err();
    assert!(
        e.contains("PI: no excel-doc or closed-form reference"),
        "{e}"
    );
}

#[test]
fn a_vinex_rule_for_a_vinex_built_in_cites_a_section_that_names_it() {
    let dir = builtins_copy("coverage-rule-section", |name, text| match name {
        "maths.vx" => ["§8.2", "§12.1", "§13.1"].iter().fold(text, |t, s| {
            t.replace(
                &format!("# vinex-rule {s}: UNITOF"),
                "# vinex-rule §4.1: UNITOF",
            )
        }),
        _ => text,
    });
    let e = coverage_of(&dir).unwrap_err();
    assert!(
        e.contains("UNITOF: no vinex-rule citation of a section that names it"),
        "{e}"
    );
}

// ---------------------------------------------------------------------------
// scripts/mutants.py: survivors compared with mutants/KNOWN.md (phase 7).

/// A copy of the `tests/mutants` fixture in a fresh directory, with its
/// `KNOWN.md` replaced by `edit(KNOWN.md)`.
fn mutants_fixture(test: &str, edit: impl Fn(String) -> String) -> PathBuf {
    let from = root().join("tests/mutants");
    let dir = case_dir(&format!("mutants-{test}"));
    for sub in ["src", "run"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    for file in ["src/sample.rs", "run/outcomes.json"] {
        std::fs::copy(from.join(file), dir.join(file)).unwrap();
    }
    let known = std::fs::read_to_string(from.join("KNOWN.md")).unwrap();
    std::fs::write(dir.join("KNOWN.md"), edit(known)).unwrap();
    dir
}

/// `scripts/mutants.py` on the fixture in `dir`: its `KNOWN.md` and run.
fn mutants_script(dir: &Path) -> Out {
    let script = root().join("scripts/mutants.py");
    let path = |p: &str| dir.join(p).to_str().unwrap().to_string();
    let (known, src, run) = (path("KNOWN.md"), path(""), path("run"));
    python(&[
        script.to_str().unwrap(),
        "--known",
        &known,
        "--root",
        &src,
        &run,
    ])
    .unwrap()
}

#[test]
fn the_mutants_script_fails_on_an_unrecorded_survivor_but_not_a_moved_one() {
    let dir = mutants_fixture("unrecorded", |known| known);
    let out = mutants_script(&dir);
    assert!(
        out.code == Some(1)
            && out.stdout.contains("replace / with % in half")
            && !out.stdout.contains("replace > with >= in clamp"),
        "{}",
        out.describe()
    );
}

#[test]
fn the_mutants_script_passes_once_every_survivor_is_recorded() {
    let dir = mutants_fixture("recorded", |known| {
        known + "| `src/sample.rs` | `half` | `replace / with % in half` | `n / 2` | 1 | M12 | |\n"
    });
    let out = mutants_script(&dir);
    assert_eq!(out.code, Some(0), "{}", out.describe());
}

#[test]
fn the_mutants_script_reports_a_recorded_survivor_now_caught_without_failing() {
    let dir = mutants_fixture("now-caught", |known| {
        known
            + "| `src/sample.rs` | `half` | `replace / with % in half` | `n / 2` | 1 | M12 | |\n\
               | `src/sample.rs` | `half` | `replace / with * in half` | `n / 2` | 1 | M8 | |\n"
    });
    let out = mutants_script(&dir);
    let caught = out.stdout.split("now caught").nth(1).unwrap_or("");
    assert!(
        out.code == Some(0)
            && caught.contains("replace / with * in half")
            && !caught.contains("replace / with % in half"),
        "{}",
        out.describe()
    );
}

/// A fixture whose run missed one mutant: `name` (cargo-mutants'
/// `file:line:col: description`) in function `function`, which spans
/// `lines` of `src/sample.rs`, here `source`. `rows` are KNOWN.md's.
fn one_survivor(
    test: &str,
    source: &str,
    function: (&str, u32, u32),
    name: &str,
    rows: &str,
) -> PathBuf {
    let line: u32 = name.split(':').nth(1).unwrap().parse().unwrap();
    let (function, first, last) = function;
    let mutant = json!({
        "name": name,
        "file": "src/sample.rs",
        "function": {
            "function_name": function,
            "span": {"start": {"line": first, "column": 1}, "end": {"line": last, "column": 2}}
        },
        "span": {"start": {"line": line, "column": 1}, "end": {"line": line, "column": 2}}
    });
    let run = json!({"outcomes": [{"scenario": {"Mutant": mutant}, "summary": "MissedMutant"}]});
    let dir = mutants_fixture(test, |_| {
        "| File | Function | Mutation | Source line | Occurrence | Owner | Note |\n\
         |---|---|---|---|---|---|---|\n"
            .to_string()
            + rows
    });
    std::fs::write(dir.join("src/sample.rs"), source).unwrap();
    std::fs::write(dir.join("run/outcomes.json"), run.to_string()).unwrap();
    dir
}

#[test]
fn the_mutants_script_tells_identical_lines_of_a_function_apart() {
    for (occurrence, code) in [(1, 1), (2, 0)] {
        let dir = one_survivor(
            "occurrence",
            "pub fn twice(n: i64) -> i64 {\n    let n = n + 1;\n    let n = n + 1;\n    n\n}\n",
            ("twice", 1, 5),
            "src/sample.rs:3:15: replace + with - in twice",
            &format!(
                "| `src/sample.rs` | `twice` | `replace + with - in twice` | `let n = n + 1;` \
                 | {occurrence} | M12 | |\n"
            ),
        );
        let out = mutants_script(&dir);
        assert_eq!(out.code, Some(code), "{occurrence}: {}", out.describe());
    }
}

#[test]
fn a_new_survivors_row_can_be_pasted_into_known_md() {
    let source = "pub fn either(a: bool, b: bool) -> bool {\n    a || b || `x` == '`'\n}\n";
    let name = "src/sample.rs:2:7: replace || with && in either";
    let dir = one_survivor("paste", source, ("either", 1, 3), name, "");
    let out = mutants_script(&dir);
    let row = out
        .stdout
        .lines()
        .find(|l| l.contains("either"))
        .unwrap_or_else(|| panic!("{}", out.describe()));
    let dir = one_survivor("paste", source, ("either", 1, 3), name, &format!("{row}\n"));
    let out = mutants_script(&dir);
    assert_eq!(out.code, Some(0), "{row}\n{}", out.describe());
}

#[test]
fn the_mutants_script_counts_each_files_outcomes() {
    let dir = mutants_fixture("counts", |known| known);
    let out = mutants_script(&dir);
    assert!(
        out.stdout
            .contains("| File | Mutants | Caught | Missed | Timeouts | Unviable |\n")
            && out
                .stdout
                .contains("| `src/sample.rs` | 3 | 1 | 2 | 0 | 0 |\n"),
        "{}",
        out.describe()
    );
}

#[test]
fn the_mutants_script_reports_each_runs_duration() {
    let dir = mutants_fixture("durations", |known| known);
    let out = mutants_script(&dir);
    assert!(
        out.stdout
            .contains("| Run | Mutants | Started | Duration | Mean caught | Mean missed |\n")
            && out
                .stdout
                .contains("| 3 | 2026-12-11T01:00:00Z | 3m 12s | 12 s | 40 s |\n"),
        "{}",
        out.describe()
    );
}

#[test]
fn the_mutants_script_rejects_a_run_it_cannot_read() {
    for (outcomes, message) in [
        (
            "{\"outcomes\": [{\"scenario\": {\"Mutant\": {}}}]}",
            "outcomes.json",
        ),
        ("not json", "outcomes.json"),
    ] {
        let dir = mutants_fixture("unreadable", |known| known);
        std::fs::write(dir.join("run/outcomes.json"), outcomes).unwrap();
        let out = mutants_script(&dir);
        assert!(
            out.code == Some(2)
                && out.stderr.starts_with("mutants.py: ")
                && out.stderr.contains(message)
                && !out.stderr.contains("Traceback"),
            "{outcomes}: {}",
            out.describe()
        );
    }
}

#[test]
fn the_mutants_script_reports_a_recorded_row_no_mutant_matches() {
    let dir = mutants_fixture("stale", |known| {
        known
            + "| `src/sample.rs` | `half` | `replace / with % in half` | `n / 2` | 1 | M12 | |\n\
                 | `src/sample.rs` | `half` | `replace / with % in half` | `n / 3` | 1 | M12 | |\n\
                 | `src/other.rs` | `f` | `replace f -> i64 with 0` | `1` | 1 | M12 | |\n"
    });
    let out = mutants_script(&dir);
    let stale = out.stdout.split("no mutant matches").nth(1).unwrap_or("");
    assert!(
        out.code == Some(0) && stale.contains("`n / 3`") && !stale.contains("other.rs"),
        "{}",
        out.describe()
    );
}
