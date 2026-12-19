//! End-to-end tests through the `vinex` binary.

use std::path::{Path, PathBuf};

mod common;

fn vinex(args: &[&str]) -> (i32, String, String) {
    let out = common::vinex(args).run();
    (out.code.unwrap_or(-1), out.stdout, out.stderr)
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn temp_copy(name: &str, contents: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vinex-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, contents).unwrap();
    p
}

fn eval(expr: &str) -> String {
    let (code, out, err) = vinex(&["eval", expr]);
    assert_eq!(code, 0, "{expr}: {err}");
    out.trim().to_string()
}

#[test]
fn spec_examples_are_up_to_date() {
    // Every `vinex isolated` block in SPEC.md must recompute to the
    // results written in it.
    let spec = root().join("SPEC.md");
    let (code, _, err) = vinex(&["calc", "--check", spec.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn example_model_is_up_to_date() {
    let p = root().join("examples/pricing.vx");
    let (code, _, err) = vinex(&["calc", "--check", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn version_prints_the_name_and_crate_version() {
    // SPEC §14: before the command, `--version` prints `vinex <version>`
    // and a newline, `--json` or not. After `check` it is an unknown option.
    let expected = format!("vinex {}\n", env!("CARGO_PKG_VERSION"));
    for args in [&["--version"][..], &["-V"], &["--json", "--version"]] {
        let (code, out, err) = vinex(args);
        assert_eq!(
            (code, out.as_str(), err.as_str()),
            (0, expected.as_str(), ""),
            "{args:?}"
        );
    }
    let (code, out, err) = vinex(&["check", "--version"]);
    assert_eq!(code, 2, "{out}{err}");
    assert!(err.starts_with("error[usage]: "), "{err}");
}

#[test]
fn exact_arithmetic_and_units() {
    assert_eq!(eval("0.1 + 0.2 == 0.3"), "true");
    assert_eq!(eval("-2^2"), "-4");
    assert_eq!(eval("2^3^2"), "512");
    assert_eq!(eval("1250 * 1.07^12"), "2,815.2395");
    assert_eq!(eval("(42 km/h * 3 h) to mi"), "78.2928 mi");
    assert_eq!(eval("2 min * 60 km/h"), "2 km");
    assert_eq!(eval("100 USD / 4 USD"), "25");
    assert_eq!(eval("SQRT(9 m^2)"), "3 m");
    assert_eq!(eval("6%/year to %/month"), "0.5%/month");
    assert_eq!(
        eval("PMT(6%/year to %/month, 30 years, 300_000 USD)"),
        "-1,798.65 USD/month"
    );
    assert_eq!(eval("DAYS(2026-12-07, 2026-01-15)"), "326 days");
    assert_eq!(eval("EDATE(2026-01-31, 1)"), "2026-02-28");
}

#[test]
fn short_circuiting_functions_evaluate_only_what_they_return() {
    // Each `bN` reads the value that names it: evaluating it as an untaken
    // branch would make it a cycle.
    let p = temp_copy(
        "lazy.vx",
        "# vinex 0.1\n\
         s = SWITCH(2, 1, b1, 2, 10, b1)\nb1 = s + 1\n\
         d = SWITCH(3, 1, b2, 2, b2, 20)\nb2 = d + 1\n\
         i = IFS(false, b3, true, 30)\nb3 = i + 1\n\
         n = IFNA(1, b4)\nb4 = n + 1\n\
         e = IFERROR(2, b5)\nb5 = e + 1\n\
         f = IF(false, b6, 40)\nb6 = f + 1\n\
         o = false and b7\nb7 = NOT(o)\n\
         c = 5 ?? b8\nb8 = c + 1\n\
         none = IFNA(SWITCH(3, 1, 2), \"none\")\n\
         other = ISERROR(IFNA(1/0, 5))\n\
         first = SWITCH(1/0, 1, 2)\n",
    );
    let file = p.to_str().unwrap();
    let names = [
        "s", "b1", "d", "b2", "i", "b3", "n", "b4", "e", "b5", "f", "b6", "o", "b7", "c", "b8",
        "none", "other", "first",
    ];
    let mut args = vec!["get", file];
    args.extend(names);
    let (code, out, err) = vinex(&args);
    assert_eq!(code, 1, "{out}{err}");
    let expected = "s = 10\nb1 = 11\nd = 20\nb2 = 21\ni = 30\nb3 = 31\nn = 1\nb4 = 2\n\
                    e = 2\nb5 = 3\nf = 40\nb6 = 41\no = false\nb7 = true\nc = 5\nb8 = 6\n\
                    none = \"none\"\nother = true\n";
    assert_eq!(out, expected, "{err}");
    assert!(err.contains(": error[div-zero]"), "{err}");
    assert!(err.ends_with("  affects: first\n"), "{err}");
}

#[test]
fn errors_have_codes_and_hints() {
    let (code, _, err) = vinex(&["eval", "29 USD + 7%"]);
    assert_eq!(code, 1);
    assert!(err.contains("error[unit-mismatch]"), "{err}");
    assert!(err.contains("29 USD * (1 + 7%)"), "{err}");

    let (code, _, err) = vinex(&["eval", "1 USD + 1 EUR"]);
    assert_eq!(code, 1);
    assert!(err.contains("convert one side with `to USD`"), "{err}");

    let (_, _, err) = vinex(&["eval", "2026-01-31 + 1 month"]);
    assert!(err.contains("EDATE"), "{err}");

    let (_, _, err) = vinex(&["eval", "TODAY()"]);
    assert!(err.contains("as_of"), "{err}");
}

#[test]
fn check_reports_cycles_and_unknown_names() {
    let p = temp_copy(
        "errors.vx",
        "# vinex 0.1\nrevenue = 10 USD\na = b + 1\nb = a * 2\nc = reveune * 2\n",
    );
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        err.contains("circular dependency: a → b → a")
            || err.contains("circular dependency: b → a → b"),
        "{err}"
    );
    assert!(err.contains("did you mean `revenue`?"), "{err}");
}

#[test]
fn calc_writes_annotations_and_is_idempotent() {
    let src = std::fs::read_to_string(root().join("examples/pricing.vx")).unwrap();
    let stripped: String = src
        .lines()
        .map(|l| match l.find("  # =>") {
            Some(k) => l[..k].trim_end().to_string(),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let p = temp_copy("pricing.vx", &stripped);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["calc", "--check", path]);
    assert_eq!(code, 3, "{err}");
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    let (code, _, _) = vinex(&["calc", "--check", path]);
    assert_eq!(code, 0);
    // `calc` writes a new annotation two spaces after its line; `fmt` lines
    // it up with its block's, as the example is.
    let (code, _, err) = vinex(&["fmt", path]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
}

#[test]
fn set_is_a_what_if_by_default() {
    let p = root().join("examples/pricing.vx");
    let path = p.to_str().unwrap();
    let (code, out, _) = vinex(&["set", path, "churn=3%/month", "--get", "ltv"]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "ltv = 966.67 USD    (was 725 USD)");
    let (_, out, _) = vinex(&[
        "set",
        path,
        "customers[plan == \"pro\"].seats=14",
        "--get",
        "total_mrr",
    ]);
    assert_eq!(
        out.trim(),
        "total_mrr = 4,334 USD/month    (was 4,276 USD/month)"
    );
    let (code, _, err) = vinex(&["set", path, "ltv=1 USD"]);
    assert_eq!(code, 2);
    assert!(err.contains("--force"), "{err}");
}

#[test]
fn set_write_edits_only_the_target() {
    let src = std::fs::read_to_string(root().join("examples/pricing.vx")).unwrap();
    let p = temp_copy("write.vx", &src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&[
        "set",
        path,
        "churn=5%/month",
        "customers[2].seats=50",
        "--write",
    ]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::read_to_string(&p).unwrap();
    let changed: Vec<(&str, &str)> = src
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(after.contains("churn = 5%/month"));
    assert!(after.contains("| team |    50 |"));
}

#[test]
fn json_output() {
    let p = root().join("examples/pricing.vx");
    let (code, out, _) = vinex(&["get", p.to_str().unwrap(), "ltv", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["ltv"]["display"], "725 USD");
    assert_eq!(v["values"]["ltv"]["fraction"], "725/1");
    assert_eq!(v["values"]["ltv"]["unit"], "USD");
}

#[test]
fn markdown_blocks() {
    let md = "# Doc\n\n```vinex\nprice = 29 USD/month\n```\n\ntext\n\n```vinex\nannual = price * 12 months\n```\n\n```vinex skip\nbroken = = =\n```\n";
    let p = temp_copy("doc.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::read_to_string(&p).unwrap();
    assert!(
        after.contains("annual = price * 12 months  # => 348 USD"),
        "{after}"
    );
    assert!(after.contains("broken = = ="));
    assert!(Path::new(&p).exists());
}

#[test]
fn number_literals_have_a_range_and_a_digit_limit() {
    // In range: these still evaluate.
    assert_eq!(eval("1e9999"), "1e9999");
    assert_eq!(eval("1e-9999"), "1e-9999");
    assert_eq!(eval(&"1".repeat(1000)), "1.11111e999");
    // Out of range or too long: a `limit` error at the literal.
    for expr in ["1e10001", "1e-10001", &"1".repeat(1001)] {
        let (code, _, err) = vinex(&["eval", expr]);
        assert_eq!(code, 1, "{expr}");
        assert!(
            err.starts_with("<expr>:1:1: error[limit]: "),
            "{expr}: {err}"
        );
    }
}

#[test]
fn data_cells_beyond_the_number_limits_are_limit_errors() {
    let p = temp_copy(
        "huge-cell.vx",
        "# vinex 0.1\ntable t\n| item | price: USD | n |\n| ---- | ---------- | - |\n\
         | x    | 1e999999   | 1e-999999 |\n",
    );
    let (code, out, _) = vinex(&["get", p.to_str().unwrap(), "t[1].price", "t[1].n", "--json"]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t[1].price"]["error"]["code"], "limit", "{out}");
    assert_eq!(v["values"]["t[1].n"]["error"]["code"], "limit", "{out}");
}

#[test]
fn value_of_a_huge_number_is_a_limit_error() {
    let (code, _, err) = vinex(&["eval", "VALUE(\"1e999999\")"]);
    assert_eq!(code, 1);
    assert!(err.starts_with("<expr>:1:1: error[limit]: "), "{err}");
}

#[test]
fn set_with_a_huge_number_is_refused() {
    let src =
        "# vinex 0.1\nx = 1\ntable t\n| item | price: USD |\n| ---- | ---------- |\n| a | 5 |\n";
    let p = temp_copy("huge-set.vx", src);
    let file = p.to_str().unwrap();
    for assignment in ["x=1e999999", "t[1].price=1e999999"] {
        for write in [false, true] {
            let mut args = vec!["set", file, assignment];
            if write {
                args.push("--write");
            }
            let (code, out, err) = vinex(&args);
            assert_eq!(code, 2, "{assignment} write={write}: {out}{err}");
            let target = assignment.split('=').next().unwrap();
            assert!(
                err.starts_with(&format!("<value of {target}>:1:1: error[limit]: ")),
                "{assignment}: {err}"
            );
            assert_eq!(std::fs::read_to_string(&p).unwrap(), src, "{assignment}");
        }
    }
}

#[test]
fn excel_text_with_a_huge_number_is_a_limit_error() {
    let p = temp_copy(
        "huge-excel.vx",
        "# vinex 0.1\ngrid g\n  A1: = \"1e999999\" + 1\n\nx = g.A1\n",
    );
    let (code, out, _) = vinex(&["get", p.to_str().unwrap(), "x", "--json"]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["x"]["error"]["code"], "limit", "{out}");
}

#[test]
fn a_huge_rate_is_a_limit_error() {
    let p = temp_copy(
        "huge-rate.vx",
        "# vinex 0.1\nrate EUR = 1.1 USD\nx = 10 EUR to USD\n",
    );
    let (code, _, err) = vinex(&["set", p.to_str().unwrap(), "--rate", "EUR=1e999999 USD"]);
    assert_eq!(code, 2);
    assert!(
        err.starts_with("<value of --rate EUR>:1:1: error[limit]: "),
        "{err}"
    );
}

/// Runs vinex, killing it after `limit`; `None` means it timed out.
fn vinex_within(args: &[&str], limit: std::time::Duration) -> Option<i32> {
    let out = common::vinex(args).limit(limit).run();
    (!out.timed_out).then(|| out.code.unwrap_or(-1))
}

#[test]
fn max_range_literals_build_fast() {
    // Building 10^10000 or 10^-10000 must not cost a gcd over the whole value.
    let mut src = String::from("# vinex 0.1\n");
    for i in 0..1000 {
        src += &format!("a{i} = 1e10000\nb{i} = 1e-10000\nc{i} = 25e-10000\n");
    }
    let p = temp_copy("max-range.vx", &src);
    let code = vinex_within(
        &["check", p.to_str().unwrap()],
        std::time::Duration::from_secs(10),
    );
    assert_eq!(
        code,
        Some(0),
        "3,000 max-range literals took over 10 s (or failed)"
    );
}

#[test]
fn set_refuses_a_formula_cell_that_does_not_parse() {
    let src = "# vinex 0.1\ntable t\n| a | d = a * 2 |\n| - | --------- |\n| 5 |  |\n";
    let p = temp_copy("bad-formula-set.vx", src);
    let file = p.to_str().unwrap();
    for (assignment, code) in [
        ("t[1].d=1e999999", "<value of t[1].d>:1:1: error[limit]: "),
        ("t[1].d=1 +", "error[usage]: "),
    ] {
        let (exit, out, err) = vinex(&["set", file, assignment, "--force", "--write"]);
        assert_eq!(exit, 2, "{assignment}: {out}{err}");
        assert!(err.starts_with(code), "{assignment}: {err}");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), src, "{assignment}");
    }
}

#[test]
fn literals_are_exact_as_written_and_limit_errors_from_values_are_catchable() {
    let exact = |expr: &str| {
        let (_, out, _) = vinex(&["eval", expr, "--json"]);
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["value"]["exact"].clone()
    };
    assert_eq!(exact("1e5000"), true);
    assert_eq!(exact("1e5000 + 0"), false);
    assert_eq!(eval("IFERROR(VALUE(\"1e999999\"), 0)"), "0");
}

#[test]
fn scaled_max_range_literals_build_fast() {
    // `%`, `‰`, dimensionless units and `%` columns scale a literal; that must not
    // cost a gcd over the whole value either.
    let mut src = String::from("# vinex 0.1\n");
    for i in 0..500 {
        src += &format!("p{i} = 1e9999%\nq{i} = 1e-9997‰\nr{i} = 7e-9990 bp\n");
    }
    src += "\ntable t\n| rate: % |\n| ------- |\n";
    for _ in 0..500 {
        src += "| 1e9999 |\n";
    }
    let p = temp_copy("scaled-max-range.vx", &src);
    let code = vinex_within(
        &["check", p.to_str().unwrap()],
        std::time::Duration::from_secs(10),
    );
    assert_eq!(
        code,
        Some(0),
        "2,000 scaled max-range literals took over 10 s (or failed)"
    );
}

#[test]
fn a_percent_column_can_scale_a_cell_out_of_range() {
    let p = temp_copy(
        "pct-col-range.vx",
        "# vinex 0.1\ntable t\n| r: % |\n| ---- |\n| 1e-9999 |\n| 1e-9998 |\n",
    );
    let (_, out, _) = vinex(&["get", p.to_str().unwrap(), "t[1].r", "t[2].r", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t[1].r"]["error"]["code"], "limit", "{out}");
    assert_eq!(v["values"]["t[2].r"]["type"], "number", "{out}");
}

/// `vinex eval expr` fails with this error line.
fn eval_error(expr: &str) -> String {
    let (code, _, err) = vinex(&["eval", expr]);
    assert_eq!(code, 1, "{expr}: {err}");
    // `<expr>:1:5: error[…]: …`, without its place.
    let first = err.lines().next().unwrap_or_default();
    assert!(first.starts_with("<expr>:"), "{expr}: {err}");
    first.splitn(4, ": ").skip(1).collect::<Vec<_>>().join(": ")
}

#[test]
fn finance_functions_refuse_zero_periods_and_zero_divisors() {
    for (expr, error) in [
        (
            "PMT(0, 0, 100)",
            "error[domain]: PMT needs a non-zero number of periods",
        ),
        (
            "PMT(5%, 0, 100)",
            "error[domain]: PMT needs a non-zero number of periods",
        ),
        (
            "PMT(-1, 2, 100, 0, 1)",
            "error[div-zero]: PMT divides by zero (1 + rate × type = 0)",
        ),
        (
            "PMT(-2, 2, 100)",
            "error[div-zero]: PMT divides by zero ((1 + rate)^periods = 1)",
        ),
        (
            "PV(-1, 2, 100)",
            "error[div-zero]: PV with a rate of -100% divides by zero",
        ),
        (
            "FV(-1, -2, 100)",
            "error[div-zero]: FV with a rate of -100% divides by zero",
        ),
        (
            "NPV(-1, 100)",
            "error[div-zero]: NPV with a rate of -100% divides by zero",
        ),
    ] {
        assert_eq!(eval_error(expr), error, "{expr}");
    }
    assert_eq!(eval("FV(5%, 0, -100, -1000)"), "1,000");
    assert_eq!(eval("PV(5%, 0, -100, -1000)"), "1,000");
    assert_eq!(eval("NPV(10%, 110, 121)"), "200");
}

/// `vinex eval expr --json`'s value string.
fn eval_value(expr: &str) -> String {
    let (code, out, err) = vinex(&["eval", expr, "--json"]);
    assert_eq!(code, 0, "{expr}: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    v["value"]["value"].as_str().unwrap_or_default().to_string()
}

#[test]
fn exp_ln_log_and_fractional_powers_work_across_the_range() {
    let starts = |expr: &str, prefix: &str| {
        let v = eval_value(expr);
        assert!(v.starts_with(prefix), "{expr}: {v}");
    };
    starts("EXP(-1000) * 1e435", "5.075958897549");
    starts("LN(1e-400)", "-921.0340371976");
    starts("LN(1e400)", "921.0340371976");
    starts("LOG10(1e-400)", "-400");
    starts("LOG(1e400, 10)", "400");
    starts("1e-400^0.5 * 1e200", "1");
    starts("1e9999^0.5 / 1e4999", "3.162277660168");
    starts("EXP(1)", "2.718281828459045");
    assert_eq!(
        eval_error("EXP(30000)").split(':').next().unwrap(),
        "error[limit]"
    );
    assert_eq!(
        eval_error("LN(0)"),
        "error[domain]: LN needs a positive number"
    );
}

#[test]
fn date_functions_with_huge_whole_numbers_are_out_of_range() {
    for expr in [
        "EDATE(2026-01-01, 1e30)",
        "EOMONTH(2026-01-01, -1e30)",
        "DATE(2026, 1e30, 1)",
        "DATE(2026, 1, 1e30)",
        "DATE(-1e30, 1, 1)",
    ] {
        assert_eq!(
            eval_error(expr),
            "error[domain]: date is out of range (0001-01-01 to 9999-12-31)",
            "{expr}"
        );
    }
    assert_eq!(
        eval_error("DATE(2026, 1.5, 1)"),
        "error[arg]: the month must be a whole number, found 1.5"
    );
}

#[test]
fn an_upper_case_md_extension_is_markdown() {
    let p = temp_copy("NOTES.MD", "Some prose.\n\n```vinex\nx = 1\n```\n");
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(err.ends_with("NOTES.MD: ok\n"), "{err}");
}

#[test]
fn only_regular_files_are_read() {
    let dir = temp_copy("placeholder.vx", "")
        .parent()
        .unwrap()
        .to_path_buf();
    let d = dir.join("folder.vx");
    std::fs::create_dir_all(&d).unwrap();
    let (code, _, err) = vinex(&["check", d.to_str().unwrap()]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.starts_with("error[path]: vinex reads .vx and Markdown files; refusing `"),
        "{err}"
    );
    #[cfg(unix)]
    {
        // A FIFO is refused before it is opened, so this doesn't block.
        let fifo = dir.join("pipe.vx");
        let _ = std::fs::remove_file(&fifo);
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        let code = vinex_within(
            &["check", fifo.to_str().unwrap()],
            std::time::Duration::from_secs(10),
        );
        assert_eq!(code, Some(2));
    }
}

fn vinex_stdin(args: &[&str], stdin: &str) -> (i32, String, String) {
    let out = common::vinex(args).stdin(stdin).run();
    (out.code.unwrap_or(-1), out.stdout, out.stderr)
}

#[test]
fn stdin_is_markdown_with_the_markdown_flag() {
    let md = "Some prose.\n\n```vinex\nx = 2 * 3\n```\n";
    let (code, out, err) = vinex_stdin(&["get", "-", "x", "--markdown"], md);
    assert_eq!((code, out.as_str()), (0, "6\n"), "{err}");
    // As Markdown: the prose is not read as declarations.
    let (code, _, err) = vinex_stdin(&["check", "-", "--markdown"], md);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn the_markdown_flag_needs_stdin() {
    let p = temp_copy("flag.vx", "x = 1\n");
    let file = p.to_str().unwrap();
    for args in [
        vec!["check", file, "--markdown"],
        vec!["check", "-", file, "--markdown"],
        vec!["get", file, "x", "--markdown"],
        vec!["eval", "1", "--markdown"],
    ] {
        let (code, _, err) = vinex_stdin(&args, "x = 1\n");
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(
            err.starts_with("error[usage]: --markdown applies to stdin (`-`) only"),
            "{args:?}: {err}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_is_read_as_its_target() {
    let real = temp_copy("target.md", "Prose.\n\n```vinex\nx = 2 * 3\n```\n");
    let link = real.with_file_name("alias.vx");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    // As Markdown: the prose is not read as declarations.
    let (code, _, err) = vinex(&["check", link.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn calc_on_stdin_with_json_puts_the_document_in_content() {
    let (code, out, err) = vinex_stdin(&["calc", "-", "--json"], "x = 1 + 1\n");
    assert_eq!(code, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).expect("stdout is JSON");
    assert_eq!(
        report["files"][0]["content"],
        "# vinex 0.1\nx = 1 + 1  # => 2\n"
    );
    // Nothing was written to disk; the document went to stdout.
    assert_eq!(report["files"][0]["written"], false);
    assert_eq!(report["files"][0]["stdout"], true);
}

#[cfg(unix)]
#[test]
fn set_write_refuses_a_symlink() {
    let real = temp_copy("set-real.vx", "# vinex 0.1\nx = 1\n");
    let link = real.with_file_name("set-link.vx");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (code, _, err) = vinex(&["set", link.to_str().unwrap(), "x=2", "--write"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("error[path]: refusing to write through the symlink"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(&real).unwrap(),
        "# vinex 0.1\nx = 1\n"
    );
    // Up to date: still refused.
    let (code, _, err) = vinex(&["calc", link.to_str().unwrap()]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn set_write_on_stdin_prints_the_document() {
    let src = "# vinex 0.1\nx = 1\ny = x * 2  # => 2\n";
    let (code, out, err) = vinex_stdin(&["set", "-", "x=5", "--write"], src);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "# vinex 0.1\nx = 5\ny = x * 2  # => 2\n");
    assert!(err.contains("x = 5    (was 1)"), "{err}");
    let (code, out, err) = vinex_stdin(&["set", "-", "x=5", "--write", "--json"], src);
    assert_eq!(code, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).expect("stdout is JSON");
    assert_eq!(report["content"], "# vinex 0.1\nx = 5\ny = x * 2  # => 2\n");
    assert_eq!(
        (&report["written"], &report["stdout"]),
        (&false.into(), &true.into())
    );
}

#[test]
fn calc_says_when_it_added_the_version_line() {
    let p = temp_copy("pragma.vx", "x = 1\n");
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(
        err.ends_with("pragma.vx: ok, added the version line\n"),
        "{err}"
    );
    assert!(!err.contains("warning[pragma]"), "{err}");
    std::fs::write(&p, "x = 1\ny = x + 1\n").unwrap();
    let (_, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert!(
        err.ends_with("pragma.vx: ok, updated 1 result(s), added the version line\n"),
        "{err}"
    );
}

/// Names in `dir` other than `keep`: leftovers such as temporary files.
#[cfg(unix)]
fn others_in(dir: &Path, keep: &[&str]) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !keep.contains(&n.as_str()))
        .collect()
}

#[cfg(unix)]
#[test]
fn calc_replaces_the_file_atomically() {
    use std::os::unix::fs::MetadataExt;
    let dir = std::env::temp_dir().join(format!("vinex-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("m.vx");
    std::fs::write(&p, "x = 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    let before = std::fs::metadata(&p).unwrap().ino();
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# vinex 0.1\nx = 1\n");
    // A new file was renamed over the old one, and nothing was left behind.
    assert_ne!(std::fs::metadata(&p).unwrap().ino(), before);
    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "permissions are kept");
    assert_eq!(others_in(&dir, &["m.vx"]), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn calc_writes_in_place_when_it_cannot_create_a_file_beside() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // Root can create files in a read-only directory; nothing to test then.
    // SAFETY: geteuid has no preconditions and can't fail.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = std::env::temp_dir().join(format!("vinex-ro-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("m.vx");
    std::fs::write(&p, "x = 1\n").unwrap();
    let before = std::fs::metadata(&p).unwrap().ino();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# vinex 0.1\nx = 1\n");
    assert_eq!(std::fs::metadata(&p).unwrap().ino(), before);
}

#[cfg(unix)]
#[test]
fn calc_keeps_the_file_group() {
    use std::os::unix::fs::MetadataExt;
    let dir = std::env::temp_dir().join(format!("vinex-group-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("m.vx");
    std::fs::write(&p, "x = 1\n").unwrap();
    let gid = std::fs::metadata(&p).unwrap().gid();
    // Another group this user is in, if there is one.
    let ids = std::process::Command::new("id")
        .arg("-G")
        .output()
        .unwrap()
        .stdout;
    let Some(other) = String::from_utf8_lossy(&ids)
        .split_whitespace()
        .filter_map(|g| g.parse::<u32>().ok())
        .find(|&g| g != gid)
    else {
        return;
    };
    std::os::unix::fs::chown(&p, None, Some(other)).unwrap();
    let before = std::fs::metadata(&p).unwrap().ino();
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::metadata(&p).unwrap();
    assert_ne!(after.ino(), before, "replaced");
    assert_eq!(after.gid(), other, "group kept");
}

#[test]
fn text_with_control_characters_displays_escaped_and_reads_back() {
    assert_eq!(eval(r#""a\u{1b}b""#), r#""a\u{1b}b""#);
    assert_eq!(eval(r#"LEN("a\u{1b}b")"#), "3");
    // An error quoting a raw control character shows it escaped.
    let (code, _, err) = vinex(&["eval", "\"\u{1b}[2J\" + nope\u{9b}"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("\\u{1b}[2J"), "{err}");
    assert!(
        !err.contains('\u{1b}') && !err.contains('\u{9b}'),
        "{err:?}"
    );
}

/// No raw control (but tab and line feed), reordering, tag or invisible
/// character anywhere in `s` (SPEC §14.6).
fn no_raw_controls(s: &str) -> bool {
    use vinex::text::{class, Class};
    !s.chars().any(|c| {
        c != '\t'
            && c != '\n'
            && matches!(
                class(c),
                Some(Class::Reordering | Class::LineStructure | Class::Tag | Class::Invisible)
            )
    })
}

#[test]
fn set_write_refuses_a_joiner_outside_an_emoji() {
    let p = temp_copy("zwj-set.vx", "# vinex 0.1\nrole = \"user\"\n");
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "role=\"admin\u{200d}\"", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: the value must not contain control or invisible characters\n"
        )
    );
    let flag = "role=\"\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}\"";
    let (code, _, err) = vinex(&["set", path, flag, "--write"]);
    assert_eq!(code, 0, "{err}");
    let (_, out, err) = vinex(&["check", path]);
    assert!(!err.contains("warning"), "{out}{err}");
}

#[test]
fn json_output_never_carries_dangerous_characters_raw() {
    // JSON escapes them (`\u202e`, a surrogate pair for a tag character),
    // so the decoded text is exact and the bytes on a terminal are safe.
    let name = if cfg!(unix) {
        "j\u{202e}son.vx"
    } else {
        "json.vx"
    };
    let p = temp_copy(
        name,
        "# vinex 0.1\n# The \u{200b}price\nprice = 1\ns = \"a\\u{202e}b\\u{2028}c\\u{e0041}\\u{200b}\"\ntotal = price + 1 # => 9\u{200b}\ntable tb\n| name |\n| x\\u{200b} |\n",
    );
    let f = p.to_str().unwrap();
    for args in [
        vec!["get", f, "s", "tb", "--json"],
        vec!["get", f, "\"x\u{200b}\" & price", "--json"],
        vec!["get", f, "price + 1 \u{202e}", "--json"],
        vec!["eval", "\"\\u{202e}x\"", "--json"],
        vec!["inputs", f, "--json"],
        vec!["check", f, "--json"],
        vec!["calc", "--check", f, "--json"],
        vec!["calc", "-", "--json"],
        vec!["set", f, "pr\u{202e}ice=3", "--json"],
        vec!["set", f, "--rate", "EUR=1.20 USD\u{202e}", "--json"],
        vec!["set", f, "s=\"\\u{200b}\"", "--json"],
        vec!["--max-steps", "1", "check", f, "--json"],
    ] {
        let (_, out, err) = vinex(&args);
        assert!(no_raw_controls(&out), "{args:?}: {out:?}");
        assert!(no_raw_controls(&err), "{args:?}: {err:?}");
    }
    let (_, out, _) = vinex(&["get", f, "s", "--json"]);
    assert!(
        out.contains("\\u202eb\\u2028c\\udb40\\udc41\\u200b"),
        "{out}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        v["values"]["s"]["value"],
        "a\u{202e}b\u{2028}c\u{e0041}\u{200b}"
    );
}

#[cfg(unix)]
#[test]
fn json_fields_have_one_form_each() {
    // §14.3: a file name and a name are exact (JSON-escaped only); a
    // message shows a dangerous character as its `\u{…}` escape.
    let raw = |s: &str| s.contains('\u{202e}');
    let json = |args: &[&str]| -> serde_json::Value {
        let (_, out, err) = vinex(args);
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: {e}: {out}{err}"))
    };
    let p = temp_copy(
        "one\u{202e}form.vx",
        "# vinex 0.1\nx = nosuch\ny = 1 + 1 # => 2\n",
    );
    let f = p.to_str().unwrap();
    let missing = p.with_file_name("no\u{202e}such.vx");
    for args in [
        vec!["check", f, "--json"],
        vec!["check", missing.to_str().unwrap(), "--json"],
        vec!["--max-steps", "1", "check", f, "--json"],
    ] {
        let v = json(&args);
        let file = &v["files"][0]["file"];
        assert!(file.as_str().is_some_and(raw), "{args:?}: {v}");
        let e = &v["errors"][0];
        assert_eq!(&e["file"], file, "{args:?}: {v}");
        assert!(!e["message"].as_str().is_some_and(raw), "{args:?}: {v}");
    }
    let v = json(&["set", f, "pr\u{202e}ice", "--json"]);
    let m = v["errors"][0]["message"].as_str().unwrap();
    assert!(m.contains("pr\\u{202e}ice"), "{v}");
    let v = json(&["get", f, "pr\u{202e}ice", "--json"]);
    assert_eq!(v["errors"][0]["names"][0], "pr\u{202e}ice", "{v}");
    assert!(v["values"].get("pr\u{202e}ice").is_some(), "{v}");
}

#[test]
fn file_names_descriptions_and_json_never_carry_raw_control_characters() {
    // Windows doesn't allow control characters in file names.
    #[cfg(unix)]
    {
        let bad = temp_copy("se\u{1b}[2Jcret.env", "SECRET=1\n");
        let (code, out, err) = vinex(&["check", bad.to_str().unwrap()]);
        assert_eq!(code, 2);
        assert!(err.contains("se\\u{1b}[2Jcret.env"), "{err}");
        assert!(no_raw_controls(&out) && no_raw_controls(&err), "{err:?}");
    }

    // A C1 character in the name is exercised where the OS allows it.
    let name = if cfg!(unix) { "e\u{9b}sc.vx" } else { "esc.vx" };
    // Raw control characters in the file are parse errors (§4.4), shown
    // escaped; `t` holds one written as an escape.
    let p = temp_copy(
        name,
        "# vinex 0.1\n## Sec\u{1b}tion\n# The \u{7f}price\nprice = 1\nt = \"\\u{9b}\"\n\ntable tb\n| name |\n| a\u{1b}b |\n",
    );
    for args in [
        vec!["get", p.to_str().unwrap(), "tb"],
        vec!["get", p.to_str().unwrap(), "tb", "t"],
        vec!["inputs", p.to_str().unwrap()],
        vec!["inputs", p.to_str().unwrap(), "--json"],
        vec!["check", p.to_str().unwrap()],
        vec!["get", p.to_str().unwrap(), "t", "--json"],
        vec!["calc", "--check", p.to_str().unwrap()],
    ] {
        let (_, out, err) = vinex(&args);
        assert!(no_raw_controls(&out), "{args:?}: {out:?}");
        assert!(no_raw_controls(&err), "{args:?}: {err:?}");
    }
    let (_, out, _) = vinex(&["get", p.to_str().unwrap(), "t", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t"]["value"], "\u{9b}", "JSON keeps the text");
}

#[test]
fn json_text_fields_show_invisible_characters_escaped() {
    // Comments may hold invisible characters (§4.2); JSON text shows them
    // escaped, as text output does (§14.3).
    let p = temp_copy(
        "invisible-json.vx",
        "# vinex 0.1\n## Sec\u{200b}tion\n# The\u{2060} price\nprice = 1\ntotal = price + 1 # => 9\u{200b}\n",
    );
    let (_, out, _) = vinex(&["inputs", p.to_str().unwrap(), "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["inputs"][0]["description"], "The\\u{2060} price", "{out}");
    assert_eq!(v["inputs"][0]["section"], "Sec\\u{200b}tion", "{out}");
    let (_, out, _) = vinex(&["calc", "--check", "--json", p.to_str().unwrap()]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["files"][0]["changes"][0]["old"], "9\\u{200b}", "{out}");
}

#[test]
fn set_finds_a_name_however_it_is_written() {
    // A name is its NFKC form (§4.3): a fullwidth target is `price`.
    let p = temp_copy("nfkc-set.vx", "# vinex 0.1\nprice = 1\ntotal = price * 2\n");
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", path, "\u{ff50}\u{ff52}\u{ff49}\u{ff43}\u{ff45}=5"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with("price = 5 "),
        "the name as normalised: {out}"
    );
    let (_, out, _) = vinex(&[
        "get",
        path,
        "--json",
        "\u{ff50}\u{ff52}\u{ff49}\u{ff43}\u{ff45}",
        "total",
    ]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["price"]["display"], "1", "{out}");
    // A table cell and a rate code too.
    let p = temp_copy(
        "nfkc-cell.vx",
        "# vinex 0.1\nrate EUR = 1.10 USD\ntable tb\n| price |\n| 1 |\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", path, "\u{ff54}\u{ff42}[1].\u{ff50}rice=10"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("tb[1].price = 10 "), "{out}");
    let (code, _, err) = vinex(&[
        "set",
        path,
        "--rate",
        "\u{ff25}\u{ff35}\u{ff32}=1.20 USD",
        "--write",
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(std::fs::read_to_string(&p)
        .unwrap()
        .contains("rate EUR = 1.20 USD\n"));
}

/// The extended ACL entries of `p`, each as its subject's UUID, its rule
/// and its permissions (`FFFFEEEE-… allow write`). `ls -le` names the
/// subject, and prints a raw UUID when the name lookup fails (as it does at
/// times while the suite runs): the UUID is the entry's own.
#[cfg(target_os = "macos")]
fn acl_entries(p: &Path) -> Vec<String> {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn acl_get_file(path: *const c_char, kind: c_int) -> *mut c_void;
        fn acl_to_text(acl: *mut c_void, len: *mut isize) -> *mut c_char;
        fn acl_free(obj: *mut c_void) -> c_int;
    }
    const ACL_TYPE_EXTENDED: c_int = 0x100;
    let path = CString::new(p.as_os_str().as_bytes()).unwrap();
    // SAFETY: `path` is NUL-terminated and outlives the call.
    let acl = unsafe { acl_get_file(path.as_ptr(), ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        return Vec::new(); // no ACL
    }
    // SAFETY: `acl` is a valid ACL from `acl_get_file`; a null length
    // pointer is allowed.
    let text = unsafe { acl_to_text(acl, std::ptr::null_mut()) };
    assert!(!text.is_null(), "acl_to_text failed");
    // SAFETY: `acl_to_text` returns a NUL-terminated string, read before
    // it is freed.
    let entries = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("!#"))
        // `user:UUID:name:id:allow:write`: the name and id are looked up.
        .map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            assert!(f.len() >= 6, "{l}");
            format!("{} {}", f[1], f[4..].join(" "))
        })
        .collect();
    // SAFETY: both were allocated by the ACL library, and freed once each.
    unsafe {
        acl_free(text.cast());
        acl_free(acl);
    }
    entries
}

#[cfg(target_os = "macos")]
#[test]
fn calc_keeps_acls_and_extended_attributes() {
    // A directory of its own, emptied first: a pid reused from an earlier
    // run must not find that run's file (with its ACL) here.
    let dir = std::env::temp_dir().join(format!("vinex-acl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("acl.vx");
    std::fs::write(&p, "x = 1\n").unwrap();
    // Everything known about the file, for a failure message.
    let state = || {
        let out = |cmd: &str, args: &[&str]| {
            let o = std::process::Command::new(cmd)
                .args(args)
                .arg(&p)
                .output()
                .unwrap();
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        };
        format!(
            "ls -le: {}xattr -l: {}",
            out("ls", &["-le"]),
            out("xattr", &["-l"])
        )
    };
    let run = |cmd: &str, args: &[&str]| {
        let out = std::process::Command::new(cmd)
            .args(args)
            .arg(&p)
            .output()
            .unwrap();
        assert!(out.status.success(), "{cmd} {args:?}: {out:?}\n{}", state());
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    run("chmod", &["+a", "user:nobody allow write"]);
    run("xattr", &["-w", "com.example.tag", "hello"]);
    // One entry, for a subject's UUID (36 characters).
    let acl = acl_entries(&p);
    assert!(
        matches!(&acl[..], [e] if e.strip_suffix(" allow write").is_some_and(|u| u.len() == 36)),
        "{acl:?}\n{}",
        state()
    );
    let (code, out, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}\n{}", state());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# vinex 0.1\nx = 1\n");
    // The same entry, compared by its subject's UUID, not by name.
    assert_eq!(acl_entries(&p), acl, "{}", state());
    assert_eq!(
        run("xattr", &["-p", "com.example.tag"]).trim(),
        "hello",
        "{}",
        state()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "linux")]
#[test]
fn calc_keeps_extended_attributes() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let p = temp_copy("xattr.vx", "x = 1\n");
    let c = CString::new(p.as_os_str().as_bytes()).unwrap();
    let (name, value) = (c"user.vinex_test", b"hello");
    // SAFETY: valid NUL-terminated path and name; `value` outlives the call.
    let set = unsafe {
        libc::setxattr(
            c.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };
    if set != 0 {
        return; // this filesystem has no user extended attributes
    }
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let mut buf = [0u8; 16];
    // SAFETY: valid NUL-terminated path and name; `buf` is writable for its length.
    let n = unsafe {
        libc::getxattr(
            c.as_ptr(),
            name.as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    assert_eq!(usize::try_from(n).ok().map(|n| &buf[..n]), Some(&value[..]));
}

#[test]
fn refusals_and_read_errors_are_json_under_json() {
    let bad = temp_copy("refused.env", "SECRET=hunter2\n");
    let bad = bad.to_str().unwrap();
    let missing = bad.replace("refused.env", "missing.vx");
    let json = |args: &[&str]| -> serde_json::Value {
        let (code, out, err) = vinex(args);
        assert_eq!(code, 2, "{args:?}: {err}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: {e}: {out:?}"))
    };
    for args in [
        vec!["get", bad, "x", "--json"],
        vec!["eval", "1", "-f", bad, "--json"],
        vec!["set", bad, "x=2", "--json"],
        vec!["inputs", bad, "--json"],
        vec!["get", &missing, "x", "--json"],
    ] {
        let v = json(&args);
        assert_eq!(v["ok"], false, "{args:?}: {v}");
        assert_eq!(v["errors"][0]["code"], "path", "{args:?}: {v}");
        assert!(v["errors"][0]["file"].is_string(), "{args:?}: {v}");
    }
    for cmd in ["check", "calc"] {
        let v = json(&[cmd, bad, "--json"]);
        assert_eq!(v["ok"], false, "{v}");
        assert_eq!(v["files"][0]["file"], bad, "{v}");
        assert_eq!(v["errors"][0]["code"], "path", "{v}");
        assert_eq!(v["errors"][0]["file"], bad, "{v}");
        assert_eq!(v["files"][0]["ok"], false, "{v}");
        assert!(!v.to_string().contains("hunter2"), "{v}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn calc_updates_a_file_whose_acl_denies_delete() {
    let p = temp_copy("nodelete.vx", "x = 1 + 1\n");
    let dir = p.parent().unwrap().to_path_buf();
    let acl = |args: &[&str]| {
        let out = std::process::Command::new("chmod")
            .args(args)
            .arg(&p)
            .output()
            .unwrap();
        assert!(out.status.success(), "chmod {args:?}: {out:?}");
    };
    acl(&["+a", "group:staff deny delete"]);
    let (code, _, err) = vinex(&["calc", p.to_str().unwrap()]);
    let leftovers = others_in(&dir, &["nodelete.vx"]);
    let listing = std::process::Command::new("ls")
        .arg("-le")
        .arg(&p)
        .output()
        .unwrap()
        .stdout;
    acl(&["-N"]); // so the test directory can be cleaned up
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "# vinex 0.1\nx = 1 + 1  # => 2\n"
    );
    assert!(
        String::from_utf8_lossy(&listing).contains("deny delete"),
        "the ACL is kept: {}",
        String::from_utf8_lossy(&listing)
    );
    assert_eq!(leftovers, Vec::<String>::new());
}

#[test]
fn set_write_refuses_two_assignments_to_one_target() {
    let src = "# vinex 0.1\nchurn = 4%/month\n";
    let p = temp_copy("twice.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "churn=5%/month", "churn=3%/month", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (2, "error[usage]: `churn` is assigned more than once\n")
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
    let src = "# vinex 0.1\ntable c\n| plan | seats |\n| ---- | ----- |\n| pro  | 3     |\n";
    let p = temp_copy("twice-cell.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&[
        "set",
        path,
        "c[1].seats=5",
        "c[plan == \"pro\"].seats=6",
        "--write",
    ]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(
        err,
        "error[usage]: `c[plan == \"pro\"].seats` and `c[1].seats` are the same cell\n"
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
}

#[test]
fn calc_writes_control_characters_in_computed_text_as_escapes() {
    let src = "# vinex 0.1\ntable t\n| a | b = \"x\\u{1b}[2Jy\" | c = \"p\\nq\" |\n\
               | - | - | - |\n| 1 | | |\n";
    let row = r#"| 1 | "x\u{1b}[2Jy" | "p\nq" |"#;
    let after = src.replace("| 1 | | |", row);
    let (code, out, err) = vinex_stdin(&["calc", "-"], src);
    assert_eq!((code, out.as_str()), (0, after.as_str()), "{err}");
    let p = temp_copy("controls.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), after);
    let (code, out, err) = vinex(&["check", path]);
    assert_eq!(code, 0, "{out}{err}");
    let (_, out, _) = vinex(&["get", path, "t[1].b", "t[1].c", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t[1].b"]["value"], "x\u{1b}[2Jy");
    assert_eq!(v["values"]["t[1].c"]["value"], "p\nq");
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), after);
}

#[test]
fn set_write_writes_what_was_typed_as_a_data_cell() {
    let src = "# vinex 0.1\nprice = 10\ntable t\n| v | n |\n| - | - |\n| x | 1 |\n";
    let p = temp_copy("typed.vx", src);
    let path = p.to_str().unwrap();
    let row = |args: &[&str]| {
        let mut all = vec!["set", path];
        all.extend(args);
        all.push("--write");
        let (code, _, err) = vinex(&all);
        assert_eq!(code, 0, "{args:?}: {err}");
        let after = std::fs::read_to_string(&p).unwrap();
        let line = after.lines().nth(5).unwrap().to_string();
        let cells: Vec<&str> = line.split(" |").map(str::trim).collect();
        format!("{} |", cells[..cells.len() - 1].join(" | "))
    };
    assert_eq!(
        row(&["t[1].v=price * 2", "t[1].n=1,000"]),
        "| = price * 2 | 1,000 |"
    );
    assert_eq!(
        row(&["t[1].v=New York", "t[1].n=12%"]),
        "| New York | 12% |"
    );
    assert_eq!(row(&["t[1].v=\"price\"", "t[1].n="]), "| price |  |");
    assert_eq!(
        row(&["t[1].v=\"12\"", "t[1].n=nope * 2"]),
        r#"| "12" | nope * 2 |"#
    );
    let (_, out, _) = vinex(&["get", path, "t[1].v", "t[1].n", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t[1].v"]["value"], "12");
    assert_eq!(v["values"]["t[1].n"]["value"], "nope * 2");
    let (code, _, err) = vinex(&["set", path, "t[1].v=\"a\nb\"", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (2, "error[usage]: the value must be a single line\n")
    );
    let (code, _, err) = vinex(&["set", path, "price=\"a\u{1b}\"", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: the value must not contain control or invisible characters\n"
        )
    );
}

#[test]
fn set_rate_write_edits_the_declared_rate_only() {
    let src = "# vinex 0.1\nrate USD = 0.92 EUR\nx = 10 EUR to USD\n";
    let p = temp_copy("reverse.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "--rate", "EUR=1.10 USD", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: only the reverse rate is declared (line 2); edit it by hand\n"
        )
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
    let src = "# vinex 0.1\nrate EUR = 1.08 USD\nrate EUR = 1.09 USD\n";
    let p = temp_copy("twice-rate.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "--rate", "EUR=1.10 USD", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: `rate EUR` is declared more than once (lines 2, 3)\n"
        )
    );
    let src = "# vinex 0.1\nrate EUR = 1.08 USD  # ECB\n";
    let p = temp_copy("rate.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&[
        "set",
        path,
        "--rate",
        "EUR=1.10 USD",
        "--rate",
        "EUR=1.2 USD",
        "--write",
    ]);
    assert_eq!(
        (code, err.as_str()),
        (2, "error[usage]: --rate `EUR` is given more than once\n")
    );
    let (code, _, err) = vinex(&["set", path, "--rate", "EUR=1.10 USD", "--write"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "# vinex 0.1\nrate EUR = 1.10 USD  # ECB\n"
    );
}

#[test]
fn sorting_values_that_cannot_be_compared_is_an_error_not_a_crash() {
    let mut src = String::from("# vinex 0.1\ntable t\n| k |\n| - |\n");
    for i in 0..40 {
        if i % 3 == 0 {
            src.push_str("| x |\n");
        } else {
            src.push_str(&format!("| {} |\n", (i * 37) % 101));
        }
    }
    src.push_str("s = t sort by k\n");
    let p = temp_copy("sort-mixed.vx", &src);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[type]: cannot compare"), "{err}");
    let values: Vec<String> = (0..40)
        .map(|i| {
            format!(
                "{} {}",
                (i * 37) % 101 + 1,
                if i % 2 == 0 { "km" } else { "USD" }
            )
        })
        .collect();
    let (code, _, err) = vinex(&["eval", &format!("MEDIAN({})", values.join(", "))]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[unit-mismatch]"), "{err}");
}

#[test]
fn set_rate_targets_the_declared_pair() {
    let src = "# vinex 0.1\nrate EUR = 1.10 USD\ny = 10 EUR to USD  # => 11 USD\n";
    let p = temp_copy("pair.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "--rate", "EUR=0.9 GBP", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: `rate EUR` converts to USD (line 2); edit it by hand\n"
        )
    );
    for write in [true, false] {
        let mut args = vec!["set", path, "--rate", "EUR=1.2 EUR"];
        if write {
            args.push("--write");
        }
        let (code, _, err) = vinex(&args);
        assert_eq!(
            (code, err.as_str()),
            (2, "error[usage]: a rate converts one currency to another\n")
        );
    }
    assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
}

#[test]
fn set_reports_a_typed_column_error_with_and_without_write() {
    let src = "# vinex 0.1\ntable t\n| d: date | price: USD |\n| - | - |\n| 2026-01-01 | 5 |\n";
    let p = temp_copy("typed-col.vx", src);
    let path = p.to_str().unwrap();
    for write in [false, true] {
        std::fs::write(&p, src).unwrap();
        let mut args = vec!["set", path, "t[1].d=2026-02-30", "t[1].price=abc"];
        if write {
            args.push("--write");
        }
        let (code, out, err) = vinex(&args);
        assert_eq!(code, 1, "{out}{err}");
        assert!(out.contains("t[1].d = !type"), "{out}");
        assert!(
            err.contains("2026-02-30 is not a valid date (February 2026 has 28 days)"),
            "{err}"
        );
        assert!(out.contains("t[1].price = !type"), "{out}");
        assert!(!err.contains("would not read back"), "{err}");
    }
    let (code, out, _) = vinex(&["check", path]);
    assert_eq!(code, 1, "{out}");
}

#[test]
fn set_recognises_built_in_functions_in_any_case() {
    let src = "# vinex 0.1\nx = 10\ntable t\n| n |\n| - |\n| 1 |\n";
    let p = temp_copy("lower-fn.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "t[1].n=round(x / 3, 2)", "--write"]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::read_to_string(&p).unwrap();
    assert!(after.contains("| = round(x / 3, 2) |"), "{after}");
}

#[test]
fn set_writes_a_formula_with_an_escaped_pipe_as_typed() {
    let src = "# vinex 0.1\ntable t\n| name |\n| ---- |\n| x |\n";
    let p = temp_copy("formula-pipe.vx", src);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, r#"t[1].name= ="a\|b" & "c|d""#, "--write"]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::read_to_string(&p).unwrap();
    assert!(after.contains(r#"| = "a\|b" & "c\|d" |"#), "{after}");
    let (_, out, _) = vinex(&["get", path, "t[1].name", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["values"]["t[1].name"]["value"], "a|bc|d");
}

#[test]
fn set_refuses_duplicate_targets_even_without_write() {
    let src = "# vinex 0.1\nchurn = 4%/month\nrate EUR = 1.1 USD\ntable t\n| n |\n| - |\n| 1 |\n";
    let p = temp_copy("dup-whatif.vx", src);
    let path = p.to_str().unwrap();
    for (args, msg) in [
        (
            vec!["churn=5%/month", "churn=3%/month"],
            "`churn` is assigned more than once",
        ),
        (
            vec!["t[1].n=5", "t[1].n=6"],
            "`t[1].n` and `t[1].n` are the same cell",
        ),
        (
            vec!["--rate", "EUR=1 USD", "--rate", "EUR=2 USD"],
            "--rate `EUR` is given more than once",
        ),
    ] {
        let mut all = vec!["set", path];
        all.extend(args);
        let (code, _, err) = vinex(&all);
        assert_eq!(
            (code, err.as_str()),
            (2, format!("error[usage]: {msg}\n").as_str())
        );
    }
    let (code, _, err) = vinex(&["set", path, "--rate", "EUR=1.1\u{1b} USD", "--write"]);
    assert_eq!(
        (code, err.as_str()),
        (
            2,
            "error[usage]: the value must not contain control or invisible characters\n"
        )
    );
}

#[test]
fn calc_does_not_write_into_a_block_it_cannot_map_back() {
    // Under a fence indented by 2, CommonMark reads the tab as 2 spaces.
    let md = "  ```vinex\n  x = 1 +\n\t1  # => 5\n  ```\n\n```vinex\ny = 2 * 3\n```\n";
    let p = temp_copy("unmapped.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("1:3: warning[fence-indent]"), "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        md.replace("y = 2 * 3", "y = 2 * 3  # => 6")
    );
}

#[test]
fn set_does_not_write_into_a_block_it_cannot_map_back() {
    let md = "  ```vinex\n  x = 1\n  y = x +\n\t1\n  ```\n";
    let p = temp_copy("unmapped-set.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "x=4", "--write"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(
            "error[usage]: line 2 is in a block vinex can't write into (see `vinex check`)"
        ),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), md);
}

#[test]
fn set_writes_a_cell_of_an_indented_fence_in_place() {
    let md = "  ```vinex\n  table t\n  | n | a |\n  | - | - |\n  | é | 1 |\n  ```\n";
    let p = temp_copy("indented-set.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "t[1].n=ü", "--write"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        md.replace("| é | 1 |", "| ü | 1 |")
    );
}

#[test]
fn columns_in_an_indented_fence_are_the_file_columns() {
    let md = "Prose.\n\n  ```vinex\n  x = 1 / 0\n  ```\n";
    let p = temp_copy("indented-col.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["check", path]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("indented-col.md:4:7: error[div-zero]"),
        "{err}"
    );
    let (_, out, _) = vinex(&["check", path, "--json"]);
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["errors"][0]["col"], 7, "{out}");
    let (_, _, err) = vinex(&["eval", "x", "-f", path]);
    assert!(
        err.starts_with(&format!("{path}:4:7: error[div-zero]")),
        "{err}"
    );
}

#[test]
fn a_markdown_file_with_a_byte_order_mark_is_read_as_commonmark_reads_it() {
    let md =
        "\u{feff}```vinex\nx = 1 + 1  # => 7\n```\n\nProse.\n\n```vinex\ny = 2 + 2  # => 5\n```\n";
    let p = temp_copy("bom.md", md);
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["calc", "--check", path]);
    assert_eq!(code, 3, "{err}");
    let (code, _, err) = vinex(&["calc", path]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        md.replace("# => 7", "# => 2").replace("# => 5", "# => 4")
    );
}

#[test]
fn only_one_leading_byte_order_mark_is_skipped_in_markdown() {
    // The second mark is text, as CommonMark reads it: the first fence is
    // then a paragraph's inline code, not a vinex block, and the block after
    // it keeps its own line numbers.
    let md = "\u{feff}\u{feff}```vinex\nprice = 10 USD\n\n```vinex\nx = 1\ny = qty\n```\n";
    let p = temp_copy("two_boms.md", md);
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["check", path]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(err.matches(": error[").count(), 1, "{err}");
    assert!(
        err.contains("two_boms.md:6:5: error[unknown-name]: unknown name `qty`"),
        "{err}"
    );
    assert!(!err.contains("warning["), "{err}");
    let (code, out, err) = vinex(&["get", path, "price"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("unknown name `price`"), "{err}");
    // Once a panic (two refused characters mapped to one place).
    let p = temp_copy(
        "two_boms_refused.md",
        "\u{feff}\u{feff}```vinex\nix\n\x01\n\x01",
    );
    let (code, out, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(err.ends_with("two_boms_refused.md: ok\n"), "{out}{err}");
}

#[test]
fn a_table_or_row_with_error_cells_fails_get_and_eval() {
    let f = temp_copy(
        "broken_cells.vx",
        "# vinex 0.1\ntable t\n| a | b = c + 1 | c = b + 1 |\n| - | - | - |\n| 1 | | |\n",
    );
    let p = f.to_str().unwrap();
    let (code, out, err) = vinex(&["get", p, "t"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("!cycle"), "{out}");
    assert!(err.contains(": error[cycle]"), "{err}");
    assert!(err.contains("  affects: t[1].b"), "{err}");
    let (code, out, _) = vinex(&["get", p, "t[1]", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["ok"], false, "{j}");
    let names: Vec<&str> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["names"][0].as_str().unwrap())
        .collect();
    assert_eq!(names, ["t[1].b", "t[1].c"], "{j}");
    assert_eq!(j["errors"][0]["code"], "cycle", "{j}");
    let (code, out, _) = vinex(&["eval", "-f", p, "t select a, b", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["ok"], false, "{j}");
    assert_eq!(
        j["errors"][0]["names"],
        serde_json::json!(["t[1].b"]),
        "{j}"
    );
    // The cells it doesn't hold don't count.
    let (code, out, err) = vinex(&["eval", "-f", p, "t select a"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn set_takes_at_names_in_a_cell_formula() {
    let f = temp_copy(
        "set_at.vx",
        "# vinex 0.1\ntable t\n| a | b |\n| - | - |\n| 1 | = @a + 1 |\n| 2 | 5 |\n",
    );
    let p = f.to_str().unwrap();
    for assignment in ["t[2].b= =@a * 10", "t[2].b=@a * 10"] {
        let (code, out, err) = vinex(&["set", p, assignment]);
        assert_eq!(code, 0, "{assignment}: {out}{err}");
        assert!(out.contains("t[2].b = 20"), "{assignment}: {out}");
    }
}

#[test]
fn running_out_of_steps_gives_the_same_error_in_any_order() {
    // Each value takes a bit over 2,000 steps: either fits in 3,000, both don't.
    let list = format!("[{}1]", "1, ".repeat(999));
    let f = temp_copy(
        "steps.vx",
        &format!("# vinex 0.1\na = SUM({list})\nb = SUM({list})\n"),
    );
    let p = f.to_str().unwrap();
    let ab = vinex(&["get", p, "a", "b", "--max-steps", "3000"]);
    let ba = vinex(&["get", p, "b", "a", "--max-steps", "3000"]);
    assert_eq!(ab.0, 2, "{ab:?}");
    assert_eq!((ab.1.as_str(), ab.2.lines().count()), ("", 1), "{ab:?}");
    assert!(ab.2.starts_with("error[resource]: "), "{ab:?}");
    assert_eq!(ab, ba);
    assert_eq!(vinex(&["get", p, "a", "b", "--max-steps", "5000"]).0, 0);
}

#[test]
fn running_out_of_steps_in_a_computed_column_is_one_error() {
    let rows: String = (0..2000)
        .map(|i| format!("| c{} | {} |  |\n", i % 7, i % 13))
        .collect();
    let f = temp_copy(
        "column_steps.vx",
        &format!(
            "# vinex 0.1\ntable orders\n\
             | customer | amount | customer_total = SUM((orders where customer == @customer).amount) |\n\
             | - | - | - |\n{rows}"
        ),
    );
    let p = f.to_str().unwrap();
    let (code, out, err) = vinex(&["check", p, "--max-steps", "100000"]);
    assert_eq!(code, 2, "{out}{err}");
    assert_eq!(err.matches("error[").count(), 1, "{err}");
    assert!(err.contains("error[resource]"), "{err}");
    let (code, out, err) = vinex(&["check", p, "--max-steps", "100000", "--json"]);
    assert_eq!(code, 2, "{err}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"].as_array().unwrap().len(), 1, "{j}");
    assert_eq!(j["errors"][0]["code"], "resource", "{j}");
}

#[test]
fn checking_annotations_shows_only_the_values_that_have_one() {
    // `v40` holds 2^40 numbers and nothing annotates it: `get` and `eval`
    // never build its display just to check the file's annotations.
    let mut text = "# vinex 0.1\nv0 = 1\n".to_string();
    for i in 1..=40 {
        text.push_str(&format!("v{i} = [v{}, v{}]\n", i - 1, i - 1));
    }
    text.push_str("w = ROWS(v40)  # => 3\n");
    let f = temp_copy("doubling_unannotated.vx", &text);
    let p = f.to_str().unwrap();
    let (code, out, err) = vinex(&["get", p, "v3", "--max-memory", "64M"]);
    assert_eq!(
        (code, out.trim()),
        (0, "[[[1, 1], [1, 1]], [[1, 1], [1, 1]]]"),
        "{err}"
    );
    assert!(
        err.contains(":43:16: warning[stale-annotation]: 1 stale annotation (line 43)"),
        "{err}"
    );
    assert!(!err.contains("annotations-unchecked"), "{err}");
    // Nor a grid formula cell or a table's computed cell that reads it.
    for (name, tail) in [
        ("grid", "grid g\n  A1: = $v40\nw = 2\n"),
        (
            "table",
            "table t\n| a | b = v40 |\n| - | - |\n| 1 |  |\nw = 2\n",
        ),
    ] {
        let mut text = "# vinex 0.1\nv0 = 1\n".to_string();
        for i in 1..=40 {
            text.push_str(&format!("v{i} = [v{}, v{}]\n", i - 1, i - 1));
        }
        text.push_str(tail);
        let f = temp_copy(&format!("doubling_{name}.vx"), &text);
        let (code, out, err) = vinex(&["get", f.to_str().unwrap(), "w", "--max-memory", "64M"]);
        assert_eq!((code, out.trim(), err.as_str()), (0, "2", ""), "{name}");
    }
}

#[test]
fn values_shown_in_more_ways_than_memory_allows_fail_with_a_resource_error() {
    // `v40` holds 2^40 numbers: its display can't be built, and its
    // annotation can't be checked.
    let mut text = "# vinex 0.1\nv0 = 1\n".to_string();
    for i in 1..=40 {
        text.push_str(&format!("v{i} = [v{}, v{}]\n", i - 1, i - 1));
    }
    text = text.replace("v40 = [v39, v39]\n", "v40 = [v39, v39]  # => 1\n");
    let f = temp_copy("doubling.vx", &text);
    let p = f.to_str().unwrap();
    let start = std::time::Instant::now();
    for args in [
        &["get", p, "v40"][..],
        &["get", p, "v40", "--json"],
        &["check", p],
        &["calc", p],
    ] {
        let mut args = args.to_vec();
        args.extend(["--max-memory", "64M"]);
        let (code, out, err) = vinex(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(
            err.contains("error[resource]") || out.contains("\"resource\""),
            "{args:?}: {out}{err}"
        );
    }
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
    // What can be shown is; `get` says it couldn't check the annotations.
    let (code, out, err) = vinex(&["get", p, "v3", "--max-memory", "64M"]);
    assert_eq!(
        (code, out.trim()),
        (0, "[[[1, 1], [1, 1]], [[1, 1], [1, 1]]]"),
        "{err}"
    );
    assert!(
        err.starts_with("warning[annotations-unchecked]: annotations not checked: "),
        "{err}"
    );
    assert!(err.contains("needs more than 64M of memory"), "{err}");
}

/// Review S2 (M5 phase 4): `set` out of time while it selects a row is a
/// `resource` error, not a usage error about its target.
#[test]
fn set_out_of_time_selecting_a_row_is_a_resource_error() {
    let mut text =
        "# vinex 0.1\ntable t\n| value | balance = (prev(balance) ?? 0) + value |\n| - | - |\n"
            .to_string();
    for i in 0..50_000 {
        text.push_str(&format!("| {} |  |\n", i % 97 + 1));
    }
    let f = temp_copy("set_timeout.vx", &text);
    let p = f.to_str().unwrap();
    let (code, out, err) = vinex(&["set", p, "t[1].value=5", "--write", "--timeout", "1ms"]);
    assert_eq!(code, 2, "{out}{err}");
    assert_eq!(
        err,
        format!("error[resource]: `{p}` took longer than 1ms; raise the limit with --timeout\n")
    );
    assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
}

#[test]
fn a_table_whose_cells_run_out_of_a_resource_while_shown_is_a_resource_error() {
    // The limit runs out while the table's cells are read for display, after
    // the table itself was found: once a panic in debug builds ("table cells
    // used before reading"), as with a 200,000-row table under 128M.
    let f = temp_copy(
        "cells_out_of_steps.vx",
        "# vinex 0.1\ntable t\n| v | w = v * 2 |\n| - | - |\n| 1 |  |\n| 2 |  |\n| 3 |  |\n",
    );
    let p = f.to_str().unwrap();
    for args in [
        &["get", p, "t"][..],
        &["get", p, "t", "--json"],
        &["eval", "t", "--file", p],
        &["eval", "t", "--file", p, "--json"],
    ] {
        let mut args = args.to_vec();
        args.extend(["--max-steps", "5"]);
        let (code, out, err) = vinex(&args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        // Only the error: nothing built from the cells left unread.
        if args.contains(&"--json") {
            let j: serde_json::Value = serde_json::from_str(&out).unwrap();
            let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
            assert_eq!(
                keys,
                ["errors", "ok", "schema", "warnings"],
                "{args:?}: {out}"
            );
            assert_eq!(j["errors"].as_array().unwrap().len(), 1, "{args:?}: {out}");
            assert_eq!(j["errors"][0]["code"], "resource", "{args:?}: {out}");
            assert_eq!(err, "", "{args:?}");
        } else {
            assert_eq!(out, "", "{args:?}: {err}");
            assert!(err.starts_with("error[resource]: "), "{args:?}: {err}");
            assert_eq!(err.lines().count(), 1, "{args:?}: {err}");
        }
    }
}

#[test]
fn a_command_that_takes_longer_than_its_timeout_stops_and_every_file_left_fails() {
    // A 200,000-row running balance: seconds of work in a debug build.
    let mut text =
        "# vinex 0.1\ntable t\n| value | balance = (prev(balance) ?? 0) + value |\n| - | - |\n"
            .to_string();
    for i in 0..200_000 {
        text.push_str(&format!("| {} |  |\n", i % 97 + 1));
    }
    let slow = temp_copy("timeout.vx", &text);
    let tiny = temp_copy("timeout_tiny.vx", "y = 1 + 1  # => 5\n");
    let (slow_p, tiny_p) = (slow.to_str().unwrap(), tiny.to_str().unwrap());
    let start = std::time::Instant::now();
    let (code, _, err) = vinex(&["check", slow_p]);
    let whole = start.elapsed();
    assert_eq!(code, 0, "{err}");
    let start = std::time::Instant::now();
    let (code, out, err) = vinex(&["calc", slow_p, tiny_p, "--timeout", "300ms"]);
    let stopped = start.elapsed();
    // It stops when the time is up, not after the work it would have done.
    assert!(
        stopped < whole / 2,
        "{stopped:?} with the timeout, {whole:?} without"
    );
    assert_eq!(code, 2, "{out}{err}");
    assert_eq!(err.matches("error[").count(), 2, "{err}");
    assert!(
        err.contains("took longer than 300ms; raise the limit with --timeout"),
        "{err}"
    );
    assert!(err.contains("timeout_tiny.vx"), "{err}");
    // Nothing is written once the time is up, not even a file not yet begun.
    assert_eq!(std::fs::read_to_string(&slow).unwrap(), text);
    assert_eq!(
        std::fs::read_to_string(&tiny).unwrap(),
        "y = 1 + 1  # => 5\n"
    );
    let (code, _, err) = vinex(&["check", slow_p, "--timeout", "soon"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("`soon` is not a duration such as 30s or 500ms"),
        "{err}"
    );
}

#[test]
fn a_zero_resource_limit_is_a_usage_error() {
    for flag in ["--max-steps=0", "--max-memory=0", "--timeout=0s"] {
        let (code, out, err) = vinex(&["eval", flag, "1"]);
        assert_eq!(code, 2, "{flag}: {out}{err}");
        assert!(
            err.starts_with("error[usage]: invalid value"),
            "{flag}: {err}"
        );
        assert!(err.contains("try '--help'"), "{flag}: {err}");
        let (code, out, _) = vinex(&["eval", flag, "1", "--json"]);
        assert_eq!(code, 2, "{flag}: {out}");
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(j["errors"][0]["code"], "usage", "{out}");
        assert!(j["errors"][0]["file"].is_null(), "{out}");
    }
}

#[test]
fn inputs_json_reports_every_static_error_and_each_erroring_input_once() {
    let p = temp_copy(
        "inputs-errors.vx",
        "# vinex 0.1\na = 1 / 0\nb = = 2\nc = 3 foo\nd = a\ne = 1 / 0\n",
    );
    let (_, out, _) = vinex(&["inputs", p.to_str().unwrap(), "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let at: Vec<(String, u64)> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["code"].as_str().unwrap().to_string(),
                e["line"].as_u64().unwrap(),
            )
        })
        .collect();
    let want = [
        ("parse", 3),
        ("unknown-unit", 4),
        ("div-zero", 2),
        ("div-zero", 6),
    ];
    let want: Vec<(String, u64)> = want.iter().map(|(c, l)| (c.to_string(), *l)).collect();
    assert_eq!(at, want, "{j}");
}

#[test]
fn inputs_exits_1_when_the_file_has_errors() {
    let bad = temp_copy("inputs-exit.vx", "# vinex 0.1\na = 1 / 0\nb = 2\n");
    let (code, out, _) = vinex(&["inputs", bad.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}");
    let (code, out, _) = vinex(&["inputs", bad.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let good = temp_copy("inputs-ok.vx", "# vinex 0.1\nb = 2\nc = = 1\n");
    assert_eq!(vinex(&["inputs", good.to_str().unwrap()]).0, 1);
    let good = temp_copy("inputs-fine.vx", "# vinex 0.1\nb = 2\n");
    assert_eq!(vinex(&["inputs", good.to_str().unwrap(), "--json"]).0, 0);
}

#[test]
fn spec_md_holds_no_raw_dangerous_or_invisible_characters() {
    // Examples of such characters are written as escapes (`\u202e`); emoji
    // sequences keep their joiners (§4.4).
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    for (no, line) in spec.lines().enumerate() {
        let found = vinex::text::refused_anywhere(line).or_else(|| vinex::text::invisible_in(line));
        assert!(found.is_none(), "SPEC.md:{}: {found:?}", no + 1);
    }
}

#[test]
fn markdown_with_no_shared_block_is_a_json_error_under_json() {
    let p = temp_copy("iso.md", "# Doc\n\n```vinex isolated\nx = 1\n```\n");
    let f = p.to_str().unwrap();
    for args in [
        vec!["get", f, "x", "--json"],
        vec!["set", f, "x=2", "--json"],
        vec!["inputs", f, "--json"],
        vec!["eval", "1", "-f", f, "--json"],
    ] {
        let (code, out, err) = vinex(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
        let j: serde_json::Value =
            serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: {e}: {out:?}"));
        assert_eq!(j["errors"][0]["code"], "path", "{j}");
        assert_eq!(j["errors"][0]["file"], f, "{j}");
    }
    let (code, _, err) = vinex(&["get", f, "x"]);
    assert_eq!(code, 2);
    assert_eq!(
        err,
        format!("error[path]: {f} has no shared ```vinex blocks\n")
    );
}

#[test]
fn json_locates_an_error_within_a_long_multi_line_expression() {
    let expr = format!("{}1 +\n 2/0", "1 + ".repeat(200));
    let (_, out, _) = vinex(&["eval", &expr, "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let e = &j["value"]["error"];
    assert_eq!(
        (&e["line"], &e["col"]),
        (&serde_json::json!(2), &serde_json::json!(2)),
        "{j}"
    );
    let expr = format!("{}é/0", "1 + ".repeat(300));
    let (_, out, _) = vinex(&["eval", &expr, "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"][0]["col"], 1201, "{j}");
}

#[test]
fn data_cell_errors_are_located_at_their_cell() {
    let p = temp_copy(
        "cell-errors.vx",
        "# vinex 0.1\ntable t\n| k: text | v: number | w: date |\n| - | - | - |\n| a | 1 | 2026-01-01 |\n| b | x | nodate |\n",
    );
    let f = p.to_str().unwrap();
    let (code, out, _) = vinex(&["get", f, "t", "--json"]);
    assert_eq!(code, 1);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let at: Vec<(serde_json::Value, serde_json::Value, serde_json::Value)> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["file"].clone(), e["line"].clone(), e["col"].clone()))
        .collect();
    let want = |col: u64| {
        (
            serde_json::json!(f),
            serde_json::json!(6),
            serde_json::json!(col),
        )
    };
    assert_eq!(at, [want(7), want(11)], "{j}");
    assert_eq!(j["values"]["t"]["rows"][1][1]["error"]["col"], 7, "{j}");
    // check: one diagnostic per cell, each with its own message.
    let (_, out, _) = vinex(&["check", f, "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let errs: Vec<(String, serde_json::Value)> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["message"].as_str().unwrap().to_string(),
                e["names"].clone(),
            )
        })
        .collect();
    assert_eq!(errs.len(), 2, "{j}");
    assert!(
        errs[0].0.contains("`v`") && errs[0].1 == serde_json::json!(["t[2].v"]),
        "{j}"
    );
    assert!(
        errs[1].0.contains("`w`") && errs[1].1 == serde_json::json!(["t[2].w"]),
        "{j}"
    );
}

#[test]
fn grid_literal_and_column_unit_errors_are_located_where_they_start() {
    let p = temp_copy(
        "unit-errors.vx",
        "# vinex 0.1\ntable t\n| a | b: USD = a * 1 EUR |\n| - | - |\n| 1 | |\ngrid g\n  A1: 1e99999\n  A2: = A1 * 2\n",
    );
    let f = p.to_str().unwrap();
    let (_, out, _) = vinex(&["get", f, "t[1].b", "g.A2", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let at = |n: &str| {
        let e = &j["values"][n]["error"];
        (e["file"].clone(), e["line"].clone(), e["col"].clone())
    };
    let json = |l: u64, c: u64| {
        (
            serde_json::json!(f),
            serde_json::json!(l),
            serde_json::json!(c),
        )
    };
    assert_eq!(at("t[1].b"), json(3, 16), "{j}");
    assert_eq!(at("g.A2"), json(7, 7), "{j}");
}

#[test]
fn stale_annotation_warnings_name_their_value_or_cell() {
    let p = temp_copy(
        "stale-names.vx",
        "# vinex 0.1\nx = 1 + 1  # => 3\ntable t\n| a | b = a * 2 |\n| - | --------- |\n| 1 | 5 |\n",
    );
    let f = p.to_str().unwrap();
    for cmd in [vec!["check", f, "--json"], vec!["get", f, "x", "--json"]] {
        let (_, out, _) = vinex(&cmd);
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        let names: Vec<&serde_json::Value> = j["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| &w["names"])
            .collect();
        assert_eq!(
            names,
            [&serde_json::json!(["x"]), &serde_json::json!(["t[1].b"])],
            "{j}"
        );
    }
}

#[test]
fn a_value_requested_twice_is_reported_once_in_json() {
    let p = temp_copy("twice.vx", "# vinex 0.1\nx = 1 / 0\n");
    let (code, out, _) = vinex(&["get", p.to_str().unwrap(), "x", "x", "--json"]);
    assert_eq!(code, 1);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"].as_array().unwrap().len(), 1, "{j}");
}

#[test]
fn a_value_set_and_requested_twice_is_reported_once_in_json() {
    let p = temp_copy("twice-set.vx", "# vinex 0.1\nx = 1\ny = 1 / (x - 2)\n");
    let (code, out, _) = vinex(&[
        "set",
        p.to_str().unwrap(),
        "x=2",
        "--get",
        "y",
        "--get",
        "y",
        "--json",
    ]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"].as_array().unwrap().len(), 1, "{j}");
}

#[test]
fn inputs_reports_the_static_errors_check_finds() {
    let p = temp_copy(
        "inputs-static.vx",
        "# vinex 0.1\na = 1\nx = IF(false, nosuch, 1)\n",
    );
    let f = p.to_str().unwrap();
    assert_eq!(vinex(&["check", f]).0, 1);
    let (code, out, _) = vinex(&["inputs", f, "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"][0]["code"], "unknown-name", "{j}");
    assert_eq!(
        (&j["errors"][0]["line"], &j["errors"][0]["col"]),
        (&serde_json::json!(3), &serde_json::json!(15)),
        "{j}"
    );
    let (code, _, err) = vinex(&["inputs", f]);
    assert_eq!(code, 1);
    assert!(err.contains("error[unknown-name]"), "{err}");
}

#[test]
fn an_error_in_a_value_given_to_set_is_named_by_its_target() {
    let p = temp_copy(
        "set-label.vx",
        "# vinex 0.1\nchurn = 4%\nltv = 100 / churn\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", path, "churn=2 / 0", "--get", "ltv"]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(
        err,
        "<value of churn>:1:1: error[div-zero]: division by zero\n \
         1 | 2 / 0\n   | ^^^^^\n  affects: ltv (through churn)\n"
    );
}

#[test]
fn a_set_refusal_is_a_usage_error() {
    let p = temp_copy("set-usage.vx", "# vinex 0.1\nx = 1\n");
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["set", path, "nosuch=1"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(
        err,
        format!("error[usage]: `nosuch` is not a value in {path}\n")
    );
    let (code, out, _) = vinex(&["set", path, "nosuch=1", "--json"]);
    assert_eq!(code, 2, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"][0]["code"], "usage", "{out}");
}

#[test]
fn a_set_value_beyond_the_literal_limits_is_a_limit_error_in_the_value() {
    let p = temp_copy("set-limit.vx", "# vinex 0.1\nx = 1\n");
    let path = p.to_str().unwrap();
    let (code, out, _) = vinex(&["set", path, "x=2 * 1e999999", "--json"]);
    assert_eq!(code, 2, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let e = &j["errors"][0];
    assert_eq!(
        (&e["code"], &e["file"], &e["line"], &e["col"]),
        (
            &"limit".into(),
            &serde_json::Value::Null,
            &1.into(),
            &5.into()
        ),
        "{out}"
    );
    assert_eq!(e["names"], serde_json::json!(["x"]), "{out}");
    let (code, _, err) = vinex(&["set", path, "x=2 * 1e999999"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(
        err,
        "<value of x>:1:5: error[limit]: number is out of range (beyond 10^10000)\n \
         1 | 2 * 1e999999\n   |     ^^^^^^^^\n"
    );
    let (_, out, _) = vinex(&["set", path, "--rate", "EUR=1e999999 USD", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        j["errors"][0]["names"],
        serde_json::json!(["--rate EUR"]),
        "{out}"
    );
}

#[test]
fn inputs_prints_each_error_once_in_the_layout() {
    let p = temp_copy("inputs-text.vx", "# vinex 0.1\na = 1 / 0\nb = = 2\n");
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["inputs", path]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(out, "a = !div-zero\nb = !parse\n");
    assert_eq!(
        err,
        format!(
            "{path}:3:5: error[parse]: expected a value, found `=`\n 3 | b = = 2\n   |     ^\n\
             {path}:2:5: error[div-zero]: division by zero\n 2 | a = 1 / 0\n   |     ^^^^^\n  \
             affects: a\n"
        )
    );
}

#[test]
fn check_shows_a_stale_annotation_at_its_column_with_its_source_line() {
    let p = temp_copy("stale-col.vx", "# vinex 0.1\nx = 1 + 1  # => 3\n");
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["check", path]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        err,
        format!(
            "{path}:2:12: warning[stale-annotation]: `3` → `2`\n \
             2 | x = 1 + 1  # => 3\n   |            ^^^^^^\n  hint: run `vinex calc {path}`\n  \
             affects: x\n\
             {path}: ok, 1 warning(s)\n"
        )
    );
}

#[test]
fn get_sums_up_stale_annotations_in_one_warning_at_the_first() {
    let p = temp_copy(
        "stale-sum.vx",
        "# vinex 0.1\na = 1\nx = a + 1  # => 3\ny = a + 2  # => 4\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["get", path, "a"]);
    assert_eq!((code, out.as_str()), (0, "1\n"), "{err}");
    assert_eq!(
        err,
        format!(
            "{path}:3:12: warning[stale-annotation]: 2 stale annotations (lines 3, 4)\n \
             3 | x = a + 1  # => 3\n   |            ^^^^^^\n  hint: run `vinex calc {path}`\n"
        )
    );
}

#[test]
fn eval_set_and_inputs_report_stale_annotations_too() {
    let p = temp_copy("stale-all.vx", "# vinex 0.1\na = 1\nx = a + 1  # => 3\n");
    let path = p.to_str().unwrap();
    let warning = format!("{path}:3:12: warning[stale-annotation]: 1 stale annotation (line 3)\n");
    for args in [
        &["eval", "a", "-f", path][..],
        &["set", path, "a=2"],
        &["inputs", path],
    ] {
        let (code, _, err) = vinex(args);
        assert_eq!(code, 0, "{args:?}: {err}");
        assert!(err.starts_with(&warning), "{args:?}: {err}");
        let mut json = args.to_vec();
        json.push("--json");
        let (_, out, _) = vinex(&json);
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            j["warnings"][0]["code"], "stale-annotation",
            "{args:?}: {out}"
        );
    }
}

#[test]
fn the_stale_summary_lists_at_most_20_lines() {
    let body: String = (1..=25)
        .map(|k| format!("x{k} = {k} + 0  # => 0\n"))
        .collect();
    let p = temp_copy("stale-many.vx", &format!("# vinex 0.1\n{body}"));
    let path = p.to_str().unwrap();
    let (code, _, err) = vinex(&["get", path, "x1"]);
    assert_eq!(code, 0, "{err}");
    let lines: Vec<String> = (2..=21).map(|l| l.to_string()).collect();
    assert!(
        err.starts_with(&format!(
            "{path}:2:13: warning[stale-annotation]: 25 stale annotations (lines {} and 5 more)\n",
            lines.join(", ")
        )),
        "{err}"
    );
    let body: String = (1..=1000)
        .map(|k| format!("x{k} = {k} + 0  # => 0\n"))
        .collect();
    let p = temp_copy("stale-1000.vx", &format!("# vinex 0.1\n{body}"));
    let (_, _, err) = vinex(&["get", p.to_str().unwrap(), "x1"]);
    assert!(
        err.contains(": 1,000 stale annotations (lines 2, 3, "),
        "{err}"
    );
    assert!(err.contains(", 21 and 980 more)\n"), "{err}");
}

#[test]
fn nothing_goes_to_stderr_under_json_with_stale_annotations() {
    let p = temp_copy("stale-json.vx", "# vinex 0.1\na = 1\nb = a + 1  # => 3\n");
    let path = p.to_str().unwrap();
    // tests/common fails any --json run that writes to stderr.
    for args in [
        &["get", path, "b"][..],
        &["eval", "b", "-f", path],
        &["set", path, "a=2"],
        &["inputs", path],
        &["check", path],
        &["calc", "--check", path],
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        vinex(&args);
    }
}

#[test]
fn clap_errors_in_json_keep_what_is_wrong_and_how_to_fix_it() {
    let (code, out, _) = vinex(&["get", "--json"]);
    assert_eq!(code, 2, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let e = &j["errors"][0];
    assert_eq!(
        e["message"], "the following required arguments were not provided: <FILE>, <NAMES>...",
        "{out}"
    );
    assert!(
        e["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("Usage: vinex get"),
        "{out}"
    );
    let (_, out, _) = vinex(&["check", "--bogus", "x.vx", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(
        j["errors"][0]["hint"]
            .as_str()
            .unwrap_or_default()
            .contains("'-- --bogus'"),
        "{out}"
    );
}

#[test]
fn json_may_come_before_the_command() {
    let p = temp_copy("json-first.vx", "# vinex 0.1\nx = 1\n");
    let (code, out, err) = vinex(&["--json", "check", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}{err}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["ok"], true, "{out}");
}

#[test]
fn vinex_alone_prints_its_help() {
    let (code, out, err) = vinex(&[]);
    assert_eq!(code, 2, "{out}{err}");
    assert!(!err.contains("error["), "{err}");
    assert!(err.contains("Usage: vinex"), "{err}");
    let (code, out, _) = vinex(&["--json"]);
    assert_eq!(code, 2, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let msg = j["errors"][0]["message"].as_str().unwrap_or_default();
    assert!(msg.contains("requires a subcommand"), "{out}");
}

#[test]
fn get_shows_the_first_20_places_cells_failed_then_how_many_more_cells() {
    // 25 rows with their own failing override (25 places), then 5 rows
    // failing in the column formula (a 26th place).
    let mut src = String::from("# vinex 0.1\ntable t\n| x | y = 1 / x |\n| - | - |\n");
    for k in 1..=25 {
        src.push_str(&format!("| 1 | = {k} / 0 |\n"));
    }
    src.push_str(&"| 0 | |\n".repeat(5));
    let p = temp_copy("more-places.vx", &src);
    let (code, _, err) = vinex(&["get", p.to_str().unwrap(), "t"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(err.matches(": error[div-zero]").count(), 20, "{err}");
    assert!(err.contains(":24:9: error[div-zero]"), "{err}");
    assert!(
        err.ends_with("  affects: t[20].y\n… and 10 more cells with errors\n"),
        "{err}"
    );
}

#[test]
fn set_get_evaluates_expressions_as_get_does() {
    let p = temp_copy(
        "set-get-expr.vx",
        "# vinex 0.1\nchurn = 4%\nltv = 100 / churn\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", path, "churn=5%", "--get", "ltv * 2"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "ltv * 2 = 4,000    (was 5,000)\n"),
        "{err}"
    );
    let (code, _, err) = vinex(&["set", path, "churn=5%", "--get", "ltv / 0"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        err,
        "<expr>:1:1: error[div-zero]: division by zero\n 1 | ltv / 0\n   | ^^^^^^^\n"
    );
    // An error in a value given is named by its label alone.
    let (_, _, err) = vinex(&["set", path, "churn=1/0"]);
    assert_eq!(
        err,
        "<value of churn>:1:1: error[div-zero]: division by zero\n 1 | 1/0\n   | ^^^\n"
    );
    let (_, out, _) = vinex(&["set", path, "churn=5%", "--get", "nosuch", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (&j["errors"][0]["line"], &j["errors"][0]["col"]),
        (&1.into(), &1.into()),
        "{out}"
    );
}

#[test]
fn affects_names_an_expression_by_its_label() {
    let p = temp_copy("affects-label.vx", "# vinex 0.1\nx = 1 / 0\n");
    let path = p.to_str().unwrap();
    // Once per place, naming every request that reaches it.
    let (_, _, err) = vinex(&["get", path, "x", "MAX(x, 1)", "x"]);
    assert_eq!(err.matches("error[").count(), 1, "{err}");
    assert!(
        err.ends_with("  affects: x, <expr 2> (through x)\n"),
        "{err}"
    );
    let (_, out, _) = vinex(&["get", path, "x", "MAX(x, 1)", "x", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["errors"].as_array().map(Vec::len), Some(2), "{out}");
    let (_, _, err) = vinex(&["eval", "MAX(x, 1)", "-f", path]);
    assert!(err.ends_with("  affects: <expr> (through x)\n"), "{err}");
    let (_, _, err) = vinex(&["set", path, "x=1/0", "--get", "MAX(x, 1)"]);
    assert!(
        err.starts_with("<value of x>:1:1: error[div-zero]"),
        "{err}"
    );
    assert!(err.ends_with("  affects: <expr> (through x)\n"), "{err}");
}

#[test]
fn the_stale_hint_is_one_command_to_paste() {
    let dir = std::env::temp_dir().join(format!("vinex-test-{}-hint", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("my model.vx"), "# vinex 0.1\nx = 1 + 1  # => 3\n").unwrap();
    let run = |args: &[&str]| common::vinex(args).dir(&dir).run();
    let hint = "  hint: run `vinex calc 'my model.vx'`\n";
    assert!(run(&["check", "my model.vx"]).stderr.contains(hint));
    assert!(run(&["get", "my model.vx", "x"]).stderr.ends_with(hint));
    let j: serde_json::Value =
        serde_json::from_str(&run(&["check", "my model.vx", "--json"]).stdout).unwrap();
    assert_eq!(j["warnings"][0]["hint"], "run `vinex calc 'my model.vx'`");
    let md = "```vinex\nx = 1 + 1  # => 3\n```\n";
    let out = common::vinex(["get", "-", "x", "--markdown"])
        .stdin(md)
        .run();
    assert!(
        out.stderr
            .ends_with("  hint: run `vinex calc --markdown -`\n"),
        "{}",
        out.stderr
    );
}

#[test]
fn a_crlf_markdown_file_is_evaluated() {
    let p = temp_copy("crlf.md", "# Doc\r\n\r\n```vinex\r\na = 1 + 1\r\n```\r\n");
    let path = p.to_str().unwrap();
    let (code, out, err) = vinex(&["get", path, "a"]);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "2\n", ""));
    let (code, _, err) = vinex(&["check", path]);
    assert_eq!(code, 0, "{err}");
    // A lone carriage return on the fence line is still refused.
    let p = temp_copy("lone-cr.md", "```vinex\risolated\na = 1\n```\n");
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[fence-attribute]"), "{err}");
}

#[test]
fn cause_names_cells_and_grid_cells_at_the_cell() {
    let p = temp_copy(
        "cause-cells.vx",
        "# vinex 0.1\ntable t\n| a | b = a * 2 |\n| - | - |\n| = 1 / 0 |   |\n\
         x = t[1].b\ngrid g\n  A1: = x + 1\n  A2: 1e99999\ny = g.A1\nz = g.A2 * 2\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, _) = vinex(&["get", path, "y", "t", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let frame = |kind: &str, name: &str, line: u32, col: u32| serde_json::json!({"kind": kind, "name": name, "file": path, "line": line, "col": col});
    assert_eq!(
        j["errors"][0]["cause"],
        serde_json::json!([
            frame("cell", "g.A1", 8, 7),
            frame("value", "x", 6, 5),
            frame("cell", "t[1].b", 5, 13),
            frame("cell", "t[1].a", 5, 3),
        ]),
        "{out}"
    );
    let (_, out_z, _) = vinex(&["get", path, "z", "--json"]);
    let z: serde_json::Value = serde_json::from_str(&out_z).unwrap();
    assert_eq!(
        z["errors"][0]["cause"],
        serde_json::json!([frame("cell", "g.A2", 9, 7)]),
        "{out_z}"
    );
    // A table's cells are reported as themselves.
    let cells: Vec<_> = j["errors"].as_array().unwrap()[1..]
        .iter()
        .map(|e| (e["names"][0].clone(), e["cause"].clone()))
        .collect();
    assert_eq!(
        cells,
        [
            ("t[1].a".into(), serde_json::json!([])),
            (
                "t[1].b".into(),
                serde_json::json!([frame("cell", "t[1].a", 5, 3)])
            )
        ],
        "{out}"
    );
}

#[test]
fn affects_shows_the_cause_with_one_place_each_side_of_the_rest() {
    let mut s = String::from("# vinex 0.1\ntable t\n| a | run = (prev(run) ?? 0) + 1 / a |\n");
    s.push_str("| - | - |\n| 0 | |\n");
    s.push_str(&"| 1 | |\n".repeat(1_199));
    s.push_str("fn f(x) = 1 / x\nfn g(x) = f(x) + 1\ny = g(0)\nz = t[3].run\n");
    let p = temp_copy("through-text.vx", &s);
    let path = p.to_str().unwrap();
    let affects = |args: &[&str]| {
        let (_, _, err) = vinex(args);
        err.lines()
            .filter(|l| l.starts_with("  affects: "))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    // A request that is one cell is named as that cell.
    assert_eq!(
        affects(&["get", path, "t[-1].run"]),
        ["  affects: t[1200].run (through t[1199].run → … 1,197 more … → t[1].run)"]
    );
    assert_eq!(
        affects(&["get", path, "z"]),
        ["  affects: z (through t[3].run → t[2].run → t[1].run)"]
    );
    assert_eq!(
        affects(&["get", path, "y", "f(0) + 1"]),
        ["  affects: y (through g() at 1207:5 → f() at 1206:11), <expr 2> (through f() at <expr 2>:1:1)"]
    );
    let set = ["set", path, "y=f(0)", "--force", "--get", "y"];
    assert_eq!(
        affects(&set),
        ["  affects: y (through f() at <value of y>:1:1)"]
    );
}

#[test]
fn a_value_given_to_set_is_a_cause_frame_located_in_its_text() {
    let p = temp_copy(
        "set-frame.vx",
        "# vinex 0.1\nchurn = 4%\nltv = 100 / churn\n",
    );
    let path = p.to_str().unwrap();
    let (code, out, _) = vinex(&["set", path, "churn=1/0", "--get", "ltv", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        j["errors"][0]["cause"],
        serde_json::json!([{"kind": "value", "name": "churn", "file": null, "line": 1,
                            "col": 1}]),
        "{out}"
    );
}

#[test]
fn a_file_for_another_version_answers_every_request_with_its_error() {
    let text = "# vinex 0.2\nx = 1\n";
    let p = temp_copy("v02.vx", text);
    let f = p.to_str().unwrap();
    let says = "v02.vx:1:1: error[parse]: this file is written for vinex 0.2; this vinex reads 0.1";
    for args in [
        vec!["get", f, "x", "x * 2"],
        vec!["eval", "-f", f, "x + 1"],
        vec!["set", f, "x=2", "--write"],
        vec!["set", f, "x=2", "--get", "x"],
        vec!["set", f, "--rate", "EUR=1 USD", "--write"],
    ] {
        let (code, _, err) = vinex(&args);
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains(says), "{args:?}: {err}");
        assert!(!err.contains("unknown name"), "{args:?}: {err}");
    }
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        text,
        "nothing is written"
    );
    let (code, out, _) = vinex(&["set", f, "--rate", "EUR=1 USD", "--write", "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &j["ok"]), (1, &serde_json::json!(false)), "{j}");
    assert_eq!(j["errors"][0]["code"], "parse", "{j}");
}

#[test]
fn a_static_missing_column_is_reported_once_where_it_is_read() {
    let p = temp_copy(
        "refs.vx",
        "# vinex 0.1\ntable items\n| name | qty |\n| - | - |\n| x | 1 |\n\
         b = IFERROR(SUM(items.qtty), 0)\nc = SUM(items.qtty)\n",
    );
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(err.matches("error[ref]").count(), 2, "{err}");
    assert!(
        err.contains("refs.vx:6:23: error[ref]: no column `qtty` in `items`"),
        "{err}"
    );
}

#[test]
fn set_get_takes_one_value_per_flag() {
    let p = root().join("examples/pricing.vx");
    let f = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", f, "--get", "ltv", "churn=3%/month"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "ltv = 966.67 USD    (was 725 USD)\n"),
        "{err}"
    );
    let (code, out, err) = vinex(&[
        "set",
        f,
        "churn=3%/month",
        "--get",
        "ltv",
        "--get",
        "ltv * 2",
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "ltv = 966.67 USD    (was 725 USD)\nltv * 2 = 1,933.33 USD    (was 1,450 USD)\n"
    );
}

#[test]
fn set_splits_an_assignment_at_its_first_plain_equals_sign() {
    let p = temp_copy(
        "split.vx",
        "# vinex 0.1\ntable t\n| k | v | b |\n| - | - | - |\n| a=b | 1 | 2 |\n| c | 3 | 4 |\n",
    );
    let f = p.to_str().unwrap();
    let (code, _, err) = vinex(&[
        "set",
        f,
        "t[k == \"a=b\"].v=5",
        "t[k != \"c\"].b=7",
        "--write",
    ]);
    assert_eq!(code, 0, "{err}");
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains("| a=b | 5 | 7 |"), "{text}");
    let (code, _, err) = vinex(&["set", f, "t[1].b==5"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("error[usage]"), "{err}");
    assert!(
        err.contains("hint: to write an override, write `t[1].b= =5`"),
        "{err}"
    );
    // A value has no cell override: no such hint.
    let (code, _, err) = vinex(&["set", f, "x==5"]);
    assert_eq!(code, 2, "{err}");
    assert!(!err.contains("= =5"), "{err}");
}

#[test]
fn a_what_if_override_has_the_static_errors_of_the_file_it_describes() {
    let p = temp_copy(
        "ovr.vx",
        "# vinex 0.1\ntable items\n| name | qty |\n| - | - |\n| x | 1 |\n\
         table other\n| qtty |\n| - |\n| 5 |\nv = other\nr = IFERROR(SUM(v.qtty), 0)\n",
    );
    let f = p.to_str().unwrap();
    let (code, out, err) = vinex(&["set", f, "--force", "v=items", "--get", "r"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("r = !ref"), "{out}");
    assert!(err.contains("no column `qtty` in `v`"), "{err}");
}

#[test]
fn a_rejected_function_is_its_error_only_under_its_own_name() {
    let p = temp_copy(
        "rej.vx",
        "# vinex 0.1\nfn F(a, a) = a\nr = F(1, 2)\ns = f(1, 2)\n",
    );
    let f = p.to_str().unwrap();
    let (code, _, err) = vinex(&["get", f, "r"]);
    assert_eq!(code, 1);
    assert!(err.contains("error[duplicate-name]"), "{err}");
    let (_, _, err) = vinex(&["get", f, "s"]);
    assert!(
        err.contains("unknown function `F`") || err.contains("unknown function `f`"),
        "{err}"
    );
}

#[test]
fn calc_check_says_which_annotations_it_would_remove() {
    let p = temp_copy("lit.vx", "# vinex 0.1\nlit = 5  # => 4\n");
    let (code, out, err) = vinex(&["calc", "--check", p.to_str().unwrap()]);
    assert_eq!(code, 3, "{out}{err}");
    assert!(
        format!("{out}{err}").contains(":2: would change: `4` → removed"),
        "{out}{err}"
    );
    let (_, out, err) = vinex(&["check", p.to_str().unwrap()]);
    assert!(
        format!("{out}{err}")
            .contains("warning[stale-annotation]: `4` is removed: a literal input isn't annotated"),
        "{out}{err}"
    );
}

#[test]
fn check_overrides_lists_every_per_row_override() {
    let p = root().join("examples/pricing.vx");
    let (code, out, err) = vinex(&["check", p.to_str().unwrap(), "--overrides"]);
    assert_eq!(code, 0, "{out}{err}");
    let shown = p.display().to_string();
    assert!(
        err.contains(&format!(
            "{shown}:25:50: override: customers[3].mrr = 3000 USD/month \
             (the column formula gives 3,600 USD/month)\n"
        )),
        "{err}"
    );
    assert!(
        err.ends_with(&format!("{shown}: ok, 1 override(s)\n")),
        "{err}"
    );
    // Without the flag, overrides aren't listed.
    let (_, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert!(!err.contains("override"), "{err}");
}

#[test]
fn a_bracket_read_as_an_index_says_why() {
    let p = temp_copy(
        "index.vx",
        "# vinex 0.1\ntable t\n| plan |\n| - |\n| a |\nflag = true\n",
    );
    let (code, _, err) = vinex(&["get", p.to_str().unwrap(), "t[flag]"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("error[type]: a row index must be a whole number, found bool"),
        "{err}"
    );
    assert!(
        err.contains(
            "hint: `[flag]` names no column of the table, so it is a row index; \
             a row condition names one, as in `[plan == …]`"
        ),
        "{err}"
    );
}

#[test]
fn a_grid_reference_past_excels_sheet_is_a_parse_error_wherever_it_is_written() {
    let p = temp_copy(
        "past.vx",
        "# vinex 0.1\ngrid g\n  A1: 1\n  A2: = SUM(ZZZ:ZZZ)\n  A3: = g.XFE1\n  A4: = A2000000\n  \
         A5: = COUNT(A1:XFE1)\n  A6: = SUM(1:2000000)\nx = g.XFE1\ny = SUM(g.A1:A9999999)\n",
    );
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    let errors: Vec<&str> = err.lines().filter(|l| l.contains(": error[")).collect();
    assert_eq!(
        errors
            .iter()
            .map(|l| l.split_once(": error").unwrap().1)
            .collect::<Vec<_>>(),
        [
            "[parse]: `ZZZ` is past column XFD",
            "[parse]: `XFE1` is past column XFD",
            "[parse]: `A2000000` is past row 1,048,576",
            "[parse]: `XFE1` is past column XFD",
            "[parse]: `2000000` is past row 1,048,576",
            "[parse]: `XFE1` is past column XFD",
            "[parse]: `A9999999` is past row 1,048,576",
        ],
        "{err}"
    );
    assert!(err.contains("past.vx:4:13: error[parse]"), "{err}");
    assert!(err.contains("past.vx:10:14: error[parse]"), "{err}");
}

#[test]
fn whole_column_ranges_are_gathered_once_and_only_where_cells_are() {
    // Share of total: each `SUM(A:A)` reads the same column, gathered once.
    let mut share = String::from("# vinex 0.1\ngrid g\n");
    for i in 1..=1000 {
        share.push_str(&format!("  A{i}: {i}\n"));
    }
    for i in 1..=1000 {
        share.push_str(&format!("  B{i}: = A{i} / SUM(A:A)\n"));
    }
    // Sparse: two declared numbers a million rows apart; one sum works
    // through the million places once.
    let mut sparse = String::from("# vinex 0.1\ngrid h\n  A1: 1\n  A1000000: 2\n");
    for i in 1..=100 {
        sparse.push_str(&format!("  B{i}: = SUM(A:A)\n"));
    }
    for (name, src, steps) in [
        ("share.vx", share, "100000"),
        ("sparse.vx", sparse, "2000000"),
    ] {
        let p = temp_copy(name, &src);
        let (code, _, err) = vinex(&["check", p.to_str().unwrap(), "--max-steps", steps]);
        assert_eq!(code, 0, "{name}: {err}");
    }
}

#[test]
fn a_bracket_read_as_a_condition_says_why_and_how_to_index() {
    let p = temp_copy(
        "parent.vx",
        "# vinex 0.1\ntable t\n| name | parent | parent_name = t[parent].name |\n| - | - | - |\n\
         | root | 1 | |\n| kid | 1 | |\nparent = 2\nseats = t[parent].name\n",
    );
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("error[type]: the row condition must be true or false, found a number"),
        "{err}"
    );
    // In a computed column: this row's value, or the top-level one.
    assert!(
        err.contains(
            "hint: `[parent]` names the column `parent` of `t`, so it is a row condition; \
             for a row number write `[@parent]` (this row's value) or `[$parent]` (the \
             top-level value)"
        ),
        "{err}"
    );
    // Outside a row: only the top-level one.
    assert!(
        err.contains(
            "hint: `[parent]` names the column `parent` of `t`, so it is a row condition; \
             for a row number write `[$parent]` (the top-level value)"
        ),
        "{err}"
    );
}

#[test]
fn json_tells_a_removed_annotation_from_a_cell_that_becomes_empty() {
    let p = temp_copy(
        "removed.vx",
        "# vinex 0.1\ntable t\n| a | b = IF(a > 1, a, blank) |\n| - | - |\n| 1 | 5 |\n\
         lit = 5  # => 5\n",
    );
    let (code, out, err) = vinex(&["calc", "--check", "--json", p.to_str().unwrap()]);
    assert_eq!(code, 3, "{out}{err}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        j["files"][0]["changes"],
        serde_json::json!([
            {"line": 5, "old": "5", "new": ""},
            {"line": 6, "old": "5", "new": "", "removed": true}
        ]),
        "{out}"
    );
}

#[test]
fn converting_calendar_months_to_days_warns_convention() {
    let (code, out, _) = vinex(&["eval", "3 months to days", "--json"]);
    assert_eq!(code, 0, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["value"]["display"], "91.3106 days");
    let w = j["warnings"].as_array().unwrap();
    assert_eq!(w.len(), 1, "{out}");
    assert_eq!(
        (&w[0]["code"], &w[0]["line"], &w[0]["col"]),
        (
            &serde_json::json!("convention"),
            &serde_json::json!(1),
            &serde_json::json!(10)
        )
    );
    assert_eq!(
        w[0]["message"],
        "months to days uses 1 month = 30.436875 days (1/12 of a 365.2425-day year)"
    );
    assert_eq!(w[0]["hint"], "for calendar months, use EDATE(date, n)");
    let (code, out, err) = vinex(&["eval", "3 months to days"]);
    assert_eq!((code, out.as_str()), (0, "91.3106 days\n"));
    assert_eq!(
        err,
        "<expr>:1:10: warning[convention]: months to days uses 1 month = 30.436875 days (1/12 of a 365.2425-day year)\n 1 | 3 months to days\n   |          ^^^^^^^\n  hint: for calendar months, use EDATE(date, n)\n"
    );
    let (code, out, err) = vinex(&["eval", "1 year to months"]);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "12 months\n", ""));
}

#[test]
fn get_reports_the_convention_warnings_its_request_raised() {
    let src = "# vinex 0.1\na = 3 months to days\nb = a + 1 day\nc = 1 year to h\n";
    let p = temp_copy("convention-get.vx", src);
    let path = p.to_str().unwrap();
    let (code, out, _) = vinex(&["get", path, "b", "--json"]);
    assert_eq!(code, 0, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let w: Vec<(String, u64, u64)> = j["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["code"] == "convention")
        .map(|w| {
            (
                w["file"].as_str().unwrap().to_string(),
                w["line"].as_u64().unwrap(),
                w["col"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(w, [(path.to_string(), 2, 14)]);
    let (_, _, err) = vinex(&["get", path, "b"]);
    assert!(
        err.contains(":2:14: warning[convention]: months to days"),
        "{err}"
    );
    assert!(!err.contains("years to"), "{err}");
}

#[test]
fn set_reports_the_convention_warnings_its_request_raised_before_the_read_back() {
    let src = "# vinex 0.1\nm = 3 months\nd = m to days  # => 91.3106 days\nc = 1 year to h  # => 8,765.82 h\n";
    for write in [false, true] {
        let p = temp_copy("convention-set.vx", src);
        let path = p.to_str().unwrap();
        let mut args = vec!["set", path, "m=4 months", "--get", "d", "--json"];
        if write {
            args.push("--write");
        }
        let (code, out, _) = vinex(&args);
        assert_eq!(code, 0, "{out}");
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        let w: Vec<u64> = j["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["code"] == "convention")
            .map(|w| w["line"].as_u64().unwrap())
            .collect();
        assert_eq!(w, [3], "write: {write}: {out}");
    }
}

/// The `convention` warnings `check --json` reports on `src`: (line, col).
fn conventions(name: &str, src: &str) -> Vec<(u64, u64)> {
    let p = temp_copy(name, src);
    let (_, out, _) = vinex(&["check", p.to_str().unwrap(), "--json"]);
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    j["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["code"] == "convention")
        .map(|w| (w["line"].as_u64().unwrap(), w["col"].as_u64().unwrap()))
        .collect()
}

#[test]
fn check_reports_every_convention_warning_once_per_formula_and_unit_pair() {
    let src = "# vinex 0.1\na = 3 months to days\nb = 1 year to months\nc = (2 months to days) + (1 month to days)\nd = 1 year to h\n";
    assert_eq!(
        conventions("conv-check.vx", src),
        [(2, 14), (4, 15), (5, 12)]
    );
}

#[test]
fn aligning_units_for_arithmetic_comparisons_and_functions_warns_convention() {
    let src = "# vinex 0.1\ne = 1 month + 1 day\nf = 1 month > 20 days\ng = 1 day * 5 USD/month\nh = SUM([1 month, 1 day])\nk = 2 weeks + 1 week\nl = 1 year - 6 months\nm = MAX([3 days, 1 month])\n";
    assert_eq!(
        conventions("conv-align.vx", src),
        [(2, 5), (3, 5), (4, 5), (5, 5), (8, 5)]
    );
}

#[test]
fn a_data_cell_converted_into_its_columns_unit_warns_convention_once_per_column() {
    let src = "# vinex 0.1\ntable t\n| d: days | e: h |\n| - | - |\n| 1 month | 1 year |\n| 2 | 3 |\n| 2 months | 1 month |\n";
    assert_eq!(
        conventions("conv-cells.vx", src),
        [(5, 3), (5, 13), (7, 14)]
    );
}

#[test]
fn set_reports_a_converted_data_cells_convention_warning_at_the_cell() {
    let src = "# vinex 0.1\ntable t\n| d: days |\n| - |\n| 2 |\nx = 2 + 3\n";
    let p = temp_copy("convention-set-cell.vx", src);
    let (code, out, _) = vinex(&[
        "set",
        p.to_str().unwrap(),
        "t[1].d=1 month",
        "--get",
        "x",
        "--json",
    ]);
    assert_eq!(code, 0, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let w: Vec<(u64, u64)> = j["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["code"] == "convention")
        .map(|w| (w["line"].as_u64().unwrap(), w["col"].as_u64().unwrap()))
        .collect();
    assert_eq!(w, [(5, 3)], "{out}");
}

#[test]
fn a_computed_result_converted_into_its_headers_unit_warns_convention_once_per_column() {
    let mut src =
        "# vinex 0.1\ntable t\n| m: months | d: days = m | e: h = m * 2 |\n| - | - | - |\n"
            .to_string();
    src.push_str(&"| 1 | | |\n".repeat(50));
    assert_eq!(conventions("conv-header.vx", &src), [(3, 25), (3, 36)]);
    // One row: the last conversion is the column's, not the next formula's.
    let one = "# vinex 0.1\ntable t\n| m: months | d: days = m |\n| - | - |\n| 1 | |\n";
    assert_eq!(conventions("conv-header-one.vx", one), [(3, 25)]);
}

#[test]
fn finance_period_arguments_warn_convention_unless_calendar_to_calendar() {
    let src = "# vinex 0.1\np = PMT(0.5%/month, 52 weeks, 1000 USD)\nq = PMT(6%/year to %/month, 30 years, 300000 USD)\n";
    assert_eq!(conventions("conv-finance.vx", src), [(2, 5)]);
}

#[test]
fn a_typed_column_rejects_a_formula_result_of_another_type() {
    let src = "# vinex 0.1\ntable t\n| n: number | z: text | d: date | c: USD | k: USD = 1 USD | ok: number |\n| - | - | - | - | - | - |\n| = \"x\" | = 1 + 1 | = 5 | = \"y\" | = \"w\" | = 2 |\n";
    let p = temp_copy("typed-formulas.vx", src);
    let (code, out, _) = vinex(&["check", p.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let errors: Vec<(String, u64, String)> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["code"].as_str().unwrap().to_string(),
                e["col"].as_u64().unwrap(),
                e["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let want = [
        (5, "column `n` holds number values, found text"),
        (13, "column `z` holds text values, found number"),
        (23, "column `d` holds date values, found number"),
        (29, "column `c` holds USD values, found text"),
        (37, "column `k` holds USD values, found text"),
    ];
    let want: Vec<(String, u64, String)> = want
        .iter()
        .map(|(c, m)| ("type".to_string(), *c, m.to_string()))
        .collect();
    assert_eq!(errors, want, "{out}");
}

#[test]
fn unit_literals_mixing_calendar_and_fixed_time_warn_convention() {
    let src = "# vinex 0.1\na = 20 days/month\nb = 1 h*month\nc = 2 USD/h*month\nd = 20 days/month * 12 months\ne = 2 USD/month*year\nf = 5 km/h\n";
    assert_eq!(
        conventions("conv-literals.vx", src),
        [(2, 5), (3, 5), (4, 5), (5, 5)]
    );
    let (code, _, err) = vinex(&["eval", "160 h/month"]);
    assert_eq!(code, 0);
    assert!(err.contains("<expr>:1:1: warning[convention]"), "{err}");
    let (code, _, err) = vinex(&["eval", "VALUE(\"20 days/month\")"]);
    assert_eq!(code, 0);
    assert!(err.contains("warning[convention]"), "{err}");
}

#[test]
fn data_and_grid_cells_mixing_calendar_and_fixed_time_warn_convention() {
    let src = "# vinex 0.1\ntable t\n| r |\n| - |\n| 20 days/month |\n| 21 days/month |\ngrid g\n  A1: 160 h/month\n  A2: 3\n";
    assert_eq!(conventions("conv-literal-cells.vx", src), [(5, 3), (8, 7)]);
}

#[test]
fn excel_text_read_as_a_number_mixing_calendar_and_fixed_time_warns_convention() {
    let src = "# vinex 0.1\ntable t excel\n| a | b = a * 2 |\n| - | - |\n| \"20 days/month\" | |\n";
    assert_eq!(conventions("conv-excel.vx", src), [(3, 11)]);
}

#[test]
fn rates_around_a_loop_must_agree_exactly_whatever_the_currency_names() {
    let loop_of = |hub: &str| {
        format!(
            "# vinex 0.1\nrate {hub} = 1 CAD\nrate {hub} = 1 CHF\nrate {hub} = 1 DKK\nrate CAD = 1.0000000009 CHF\nrate CHF = 1.0000000009 DKK\nrate DKK = 1.0000000009 CAD\n"
        )
    };
    for hub in ["AUD", "ZAR"] {
        let p = temp_copy(&format!("tol-{hub}.vx"), &loop_of(hub));
        let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
        assert_eq!(code, 1, "{hub}: {err}");
        assert!(err.contains("error[rate-conflict]"), "{hub}: {err}");
    }
    let exact = "# vinex 0.1\nrate EUR = 1.08 USD\nrate USD = 5 BRL\nrate EUR = 5.4 BRL\n";
    let p = temp_copy("tol-exact.vx", exact);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let off = "# vinex 0.1\nrate EUR = 1.08 USD\nrate USD = 5 BRL\nrate EUR = 5.4000000001 BRL\n";
    let p = temp_copy("tol-off.vx", off);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
}

#[test]
fn data_cell_convention_warnings_are_once_per_column_of_each_table() {
    let src = "# vinex 0.1\ntable t\n| d: days |\n|---|\n| 1 month |\ntable u\n| d: days |\n|---|\n| 2 months |\n";
    assert_eq!(conventions("conv-two-tables.vx", src), [(5, 3), (9, 3)]);
}

#[test]
fn set_places_a_cells_convention_warning_at_its_text_and_shows_the_new_text() {
    let src =
        "# vinex 0.1\ntable t\n| name | d: days |\n|---|---|\n|é|3 days|\n|ü   |      4 days |\n";
    for (target, write, at, shown) in [
        ("t[1].d=1 month", false, "pad.vx:5:4:", " 5 | |é|1 month|"),
        (
            "t[2].d=2 months",
            false,
            "pad.vx:6:13:",
            " 6 | |ü   |      2 months |",
        ),
        ("t[1].d=1 month", true, "pad.vx:5:5:", " 5 | |é| 1 month |"),
    ] {
        let p = temp_copy("pad.vx", src);
        let dir = p.parent().unwrap();
        let mut args = vec!["set", "pad.vx", target];
        if write {
            args.push("--write");
        }
        let out = common::vinex(&args).dir(dir).run();
        assert_eq!(out.code, Some(0), "{}", out.describe());
        assert!(out.stderr.contains(at), "{target}: {}", out.stderr);
        assert!(out.stderr.contains(shown), "{target}: {}", out.stderr);
    }
}

#[test]
fn get_and_eval_report_the_data_cell_conversions_their_request_reads() {
    let src = "# vinex 0.1\ntable t\n| d: days |\n|---|\n| 1 month |\n| 2 h |\ntotal = SUM(t.d)\nother = 1 + 1\ngrid g\n  A1: 20 days/month\n";
    let p = temp_copy("conv-get-cells.vx", src);
    let f = p.to_str().unwrap();
    let (code, _, err) = vinex(&["get", f, "total"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains(":5:3: warning[convention]"), "{err}");
    let (_, _, err) = vinex(&["eval", "-f", f, "t.d"]);
    assert!(err.contains(":5:3: warning[convention]"), "{err}");
    let (_, _, err) = vinex(&["get", f, "g.A1"]);
    assert!(err.contains(":10:7: warning[convention]"), "{err}");
    let (_, _, err) = vinex(&["get", f, "other"]);
    assert!(!err.contains("convention"), "{err}");
    assert_eq!(conventions("conv-get-cells.vx", src), [(5, 3), (10, 7)]);
}

#[test]
fn a_date_moved_by_a_unit_declared_from_months_or_years_needs_edate() {
    let src = "# vinex 0.1\nunit quarter = 3 months\nunit cycle = 400 years\na = 2026-01-01 + 1 quarter\nb = 2000-01-01 + 1 cycle\n";
    let p = temp_copy("date-calendar-units.vx", src);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        err.matches("calendar months and years have different lengths")
            .count(),
        2,
        "{err}"
    );
    assert!(!err.contains("convention"), "{err}");
}

#[test]
fn a_reverse_rate_pair_quotes_the_first_rate_as_written() {
    let src = "# vinex 0.1\nrate GBP = 150.4 JPY\nrate JPY = 0.0066 GBP\nrate USD = 1234.567 BRL\nrate BRL = 0.00081 USD\n";
    let p = temp_copy("reverse-quote.vx", src);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("already declared as rate GBP = 150.4 JPY"),
        "{err}"
    );
    assert!(
        err.contains("already declared as rate USD = 1234.567 BRL"),
        "{err}"
    );
}

#[test]
fn a_rate_conflict_lists_and_locates_each_pair_once() {
    let src = "# vinex 0.1\nrate EUR = 1.08 USD\nrate USD = 5 BRL\nrate EUR = 5.5 BRL\nrate EUR = 1.08 USD\n";
    let p = temp_copy("conflict-dup.vx", src);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains(":4:6: error[rate-conflict]: rates disagree around a loop: EUR → USD (line 2), USD → BRL (line 3), EUR → BRL (line 4)\n"),
        "{err}"
    );
}

#[test]
fn grid_and_set_formulas_hint_how_to_use_a_value_or_cell_written_in_a_unit() {
    let src = "# vinex 0.1\nseats = 4\nx = 1\ntable t\n| a | b |\n| - | - |\n| 1 | 2 |\ngrid f\n  A1: 3\n  B1: = 2 USD*A1\n  B3: = 10 USD/seats\n";
    let p = temp_copy("unit-names-grid.vx", src);
    let f = p.to_str().unwrap();
    let (code, _, err) = vinex(&["check", f]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("hint: to multiply by the cell `A1`, write `2 USD * A1`"),
        "{err}"
    );
    assert!(
        err.contains("hint: to divide by the value `seats`, write `10 USD / seats`"),
        "{err}"
    );
    for target in ["x=10 USD/seats", "t[1].b= = 10 USD/seats"] {
        let (code, _, err) = vinex(&["set", f, target]);
        assert_eq!(code, 2, "{err}");
        assert!(
            err.contains("to divide by the value `seats`, write `10 USD / seats`"),
            "{target}: {err}"
        );
    }
}

#[test]
fn a_fraction_of_a_day_added_to_a_date_isnt_restated_in_days() {
    let (code, _, err) = vinex(&["eval", "2026-01-01 + 0.5 days"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("error[type]: dates move by whole days\n"),
        "{err}"
    );
    let (_, _, err) = vinex(&["eval", "2026-01-01 + 36 h"]);
    assert!(
        err.contains("dates move by whole days; 36 h is 1.5 days"),
        "{err}"
    );
}

#[test]
fn excluded_and_lower_case_currency_codes_get_a_hint_that_says_why() {
    let (_, _, err) = vinex(&["eval", "1 XTS"]);
    assert!(
        err.contains("hint: `XTS` is ISO 4217's code for testing, which vinex leaves out"),
        "{err}"
    );
    let (_, _, err) = vinex(&["eval", "1 XXX"]);
    assert!(
        err.contains("hint: `XXX` is ISO 4217's code for no currency, which vinex leaves out"),
        "{err}"
    );
    let p = temp_copy("rate-case.vx", "# vinex 0.1\nrate eur = 1.08 USD\n");
    let (_, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert!(
        err.contains("`eur` is not an ISO 4217 currency code"),
        "{err}"
    );
    assert!(err.contains("hint: did you mean `EUR`?"), "{err}");
}

#[test]
fn a_formula_result_in_a_unit_column_is_checked_like_a_literal() {
    let src = "# vinex 0.1\ntable t\n| p: % | q: % = 5 USD | r: h = 2 days |\n| - | - | - |\n| = 5 USD | | |\n| 5 USD | | |\n";
    let p = temp_copy("unit-col-formulas.vx", src);
    let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        err.matches("column `p` holds % values, found USD").count(),
        2,
        "{err}"
    );
    assert_eq!(
        err.matches("column `q` holds % values, found USD").count(),
        1,
        "{err}"
    );
    assert!(!err.contains("cannot convert"), "{err}");
}

#[test]
fn a_built_in_given_an_error_returns_the_first_one() {
    for expr in [
        "TEXT(1/0, \"0.00\")",
        "COUNT(1, 1/0)",
        "DATE(2020, 1/0, 1/0)",
    ] {
        assert_eq!(
            eval_error(expr),
            "error[div-zero]: division by zero",
            "{expr}"
        );
    }
}

#[test]
fn a_wrong_argument_count_wins_over_an_error_or_blank_argument() {
    for (expr, msg) in [
        ("ABS(1/0, 2)", "ABS takes 1 argument(s), got 2"),
        ("LEN(\"a\", 1/0)", "LEN takes 1 argument(s), got 2"),
        ("LEN(blank, 1)", "LEN takes 1 argument(s), got 2"),
        ("MOD(1/0)", "MOD takes 2 argument(s), got 1"),
        ("PI(1/0)", "PI takes 0 argument(s), got 1"),
    ] {
        assert_eq!(eval_error(expr), format!("error[arg]: {msg}"), "{expr}");
    }
}

#[test]
fn switch_returns_an_error_in_a_case_it_tries() {
    assert_eq!(
        eval_error("SWITCH(1, 1/0, \"x\", \"y\")"),
        "error[div-zero]: division by zero"
    );
    // A case after the one that matches isn't evaluated.
    assert_eq!(eval("SWITCH(1, 1, \"x\", 1/0, \"y\")"), "\"x\"");
    // Cases match as lookups do.
    assert_eq!(
        eval_error("SWITCH(5, 5 USD, \"x\", \"y\")"),
        "error[unit-mismatch]: cannot compare a plain number with USD"
    );
    assert_eq!(
        eval("SWITCH(\"a\", 1, \"x\", \"a\", \"y\", \"z\")"),
        "\"y\""
    );
}

#[test]
fn xlookup_returns_an_error_key() {
    assert_eq!(
        eval_error("XLOOKUP(1/0, [1, 2], [3, 4])"),
        "error[div-zero]: division by zero"
    );
}

#[test]
fn a_lookup_comparing_different_dimensions_is_a_unit_mismatch() {
    assert_eq!(
        eval_error("XLOOKUP(5, [1 USD, 5 USD], [3, 4])"),
        "error[unit-mismatch]: cannot compare a plain number with USD"
    );
    // Values of other kinds never match; error cells in the list are skipped.
    assert_eq!(eval("XLOOKUP(\"b\", [1, \"b\"], [3, 4])"), "4");
    assert_eq!(eval("XLOOKUP(2, [1/0, 2], [3, 4])"), "4");
}

#[test]
fn text_made_from_a_value_holding_an_error_is_that_error() {
    for expr in [
        "\"a\" & [1, 1/0]",
        "[1, [2, 1/0]] & \"a\"",
        "CONCAT([[1, 1/0]])",
        "TEXTJOIN(\",\", true, [[1/0]])",
    ] {
        assert_eq!(
            eval_error(expr),
            "error[div-zero]: division by zero",
            "{expr}"
        );
    }
}

#[test]
fn joining_a_table_to_text_is_a_type_error() {
    let p = temp_copy(
        "cat-table.vx",
        "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n",
    );
    let (code, _, err) = vinex(&["eval", "\"a\" & t", "-f", p.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.starts_with("<expr>:1:1: error[type]: cannot join a table to text"),
        "{err}"
    );
    assert!(
        err.contains("hint: join a column's values with `TEXTJOIN(\", \", true, t.column)`"),
        "{err}"
    );
}

#[test]
fn a_text_function_given_a_table_is_a_type_error() {
    let p = temp_copy(
        "text-table.vx",
        "# vinex 0.1\ntable t\n| a | b = 1 / a |\n| - | --------- |\n| 1 |   |\n| 0 |   |\n",
    );
    for expr in ["UPPER(t)", "LEN(t)", "LEFT(t, 2)", "CONCAT([t])"] {
        let (code, _, err) = vinex(&["eval", expr, "-f", p.to_str().unwrap()]);
        assert_eq!(code, 1, "{expr}: {err}");
        assert!(
            err.contains("error[type]: cannot make text of a table"),
            "{expr}: {err}"
        );
        assert!(
            err.contains("hint: join a column's values with `TEXTJOIN(\", \", true, t.column)`"),
            "{expr}: {err}"
        );
    }
}

#[test]
fn sorting_by_a_column_with_an_error_cell_is_that_error() {
    let p = temp_copy(
        "sort-error.vx",
        "# vinex 0.1\ntable t\n| a | b = 1 / a |\n| - | --------- |\n| 1 |   |\n| 0 |   |\n",
    );
    let (code, out, _) = vinex(&["eval", "t sort by b", "-f", p.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    // Where it started (the column formula), through the cell it is in.
    let e = &j["errors"][0];
    assert_eq!(
        (&e["code"], &e["line"], &e["col"]),
        (&"div-zero".into(), &3.into(), &11.into()),
        "{out}"
    );
    assert_eq!(e["cause"][0]["name"], "t[2].b", "{out}");
    assert_eq!(e["cause"][0]["line"], 6, "{out}");
}

#[test]
fn a_blank_argument_to_a_built_in_is_a_blank_error() {
    let p = temp_copy("blank-arg.vx", "# vinex 0.1\nx = blank\n");
    let f = p.to_str().unwrap();
    for expr in ["CONCAT(\"a\", x)", "LEN(x)", "YEAR(x)", "ROUND(x, 2)"] {
        let (code, _, err) = vinex(&["eval", expr, "-f", f]);
        assert_eq!(code, 1, "{expr}: {err}");
        assert!(err.contains("error[blank]: "), "{expr}: {err}");
    }
    // Functions that look at a blank, and aggregates, which skip it.
    for (expr, shown) in [
        ("ISBLANK(x)", "true"),
        ("ISNUMBER(x)", "false"),
        ("SUM(x, 1)", "1"),
        ("COUNTBLANK([x, 1])", "1"),
        ("IF(true, x, 1)", "blank"),
        ("IFERROR(x, 1)", "blank"),
        ("x ?? 2", "2"),
    ] {
        let (code, out, err) = vinex(&["eval", expr, "-f", f]);
        assert_eq!((code, out.trim()), (0, shown), "{expr}: {err}");
    }
}

#[test]
fn converting_a_blank_is_a_blank_error() {
    assert_eq!(
        eval_error("blank to km"),
        "error[blank]: cannot convert a blank value"
    );
}

#[test]
fn every_comparison_with_a_blank_is_a_blank_error() {
    for expr in [
        "blank == blank",
        "blank != blank",
        "1 == blank",
        "blank < 1",
    ] {
        assert_eq!(
            eval_error(expr),
            "error[blank]: comparison with a blank value",
            "{expr}"
        );
    }
}

#[test]
fn blank_cells_in_a_lookup_list_never_match_and_a_blank_key_is_an_error() {
    assert_eq!(eval("XLOOKUP(1, [blank, 1], [3, 4])"), "4");
    assert_eq!(eval("SWITCH(1, blank, \"x\", 1, \"y\")"), "\"y\"");
    for expr in ["XLOOKUP(blank, [], [])", "SWITCH(blank, \"z\", 1)"] {
        assert_eq!(
            eval_error(expr),
            "error[blank]: a blank lookup key",
            "{expr}"
        );
    }
}

#[test]
fn a_condition_meeting_a_blank_cell_names_the_row_and_column_and_both_ways_out() {
    let p = temp_copy(
        "where-blank.vx",
        "# vinex 0.1\ntable t\n| r |\n| - |\n| EU |\n|  |\n| US |\neu = t where r == \"EU\"\n",
    );
    let (code, _, err) = vinex(&["get", p.to_str().unwrap(), "eu"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("error[blank]: row 2: `r` is blank: comparison with a blank value"),
        "{err}"
    );
    assert!(
        err.contains(
            "hint: skip blank rows with `where not ISBLANK(r) and r == \"EU\"`, \
             or give a default with `where (r ?? \"\") == \"EU\"`"
        ),
        "{err}"
    );
}

#[test]
fn a_list_holding_an_error_at_any_depth_fails_check_naming_where_it_is() {
    let p = temp_copy(
        "list-errors.vx",
        "# vinex 0.1\nx = [1, 1/0]\nl = [1, [2, 1/0]]\nok = IFERROR(x, 0)\n",
    );
    let (code, out, _) = vinex(&["check", p.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let names: Vec<&serde_json::Value> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["names"])
        .collect();
    // `ok` is `x`'s list: named once, as a whole.
    assert_eq!(
        names,
        [
            &serde_json::json!(["x[2]", "ok"]),
            &serde_json::json!(["l[2][2]"])
        ],
        "{out}"
    );
}

#[test]
fn a_cell_holding_a_list_with_an_error_fails_check_and_get_alike() {
    let p = temp_copy(
        "cell-list-errors.vx",
        "# vinex 0.1\ntable t\n| a | c |\n| - | - |\n| 1 | = [a, 1/a] |\n| 0 | = [a, 1/a] |\n\
         grid g\n  A1: = [1, 1/0]\n",
    );
    let f = p.to_str().unwrap();
    let (code, out, _) = vinex(&["check", f, "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let names: Vec<&serde_json::Value> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["names"])
        .collect();
    assert_eq!(
        names,
        [
            &serde_json::json!(["t[2].c[2]"]),
            &serde_json::json!(["g.A1[2]"])
        ],
        "{out}"
    );
    for (what, place) in [
        ("t", "t[2].c[2]"),
        ("t[2]", "t[2].c[2]"),
        ("t[2].c", "t[2].c[2]"),
        ("g.A1", "g.A1[2]"),
    ] {
        let (code, _, err) = vinex(&["get", f, what]);
        assert_eq!(code, 1, "{what}: {err}");
        assert!(err.contains(&format!("affects: {place}")), "{what}: {err}");
    }
}

#[test]
fn every_value_holding_a_list_with_an_error_is_named_once() {
    let p = temp_copy(
        "list-holders.vx",
        "# vinex 0.1\nx = [1, LEN(blank)]\ny = [x]\nz = [[2, 1/0], x]\nw = IF(true, z, 0)\n",
    );
    let (code, out, _) = vinex(&["check", p.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let names: Vec<(&serde_json::Value, &serde_json::Value)> = j["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (&e["code"], &e["names"]))
        .collect();
    // A list held by another value is named once, by the path to it
    // there, with the shallowest error it holds (the first if several).
    assert_eq!(
        names,
        [
            (
                &serde_json::json!("blank"),
                &serde_json::json!(["x[2]", "y[1]", "z[2]"])
            ),
            (
                &serde_json::json!("div-zero"),
                &serde_json::json!(["z[1][2]", "w"])
            ),
        ],
        "{out}"
    );
}

#[test]
fn getting_a_list_holding_an_error_exits_1_naming_where_it_is() {
    let p = temp_copy("get-list-errors.vx", "# vinex 0.1\nx = [1, [1/0]]\n");
    let (code, out, err) = vinex(&["get", p.to_str().unwrap(), "IFERROR(x, 0)"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out.trim(), "[1, [!div-zero]]");
    let (code, out, _) = vinex(&["get", p.to_str().unwrap(), "x", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["values"]["x"]["type"], "list", "{out}");
    assert_eq!(
        j["errors"][0]["names"],
        serde_json::json!(["x[2][1]"]),
        "{out}"
    );
}

#[test]
fn the_mean_of_percents_is_a_percent() {
    assert_eq!(eval("AVERAGE(5%, 2%)"), "3.5%");
    assert_eq!(eval("AVERAGE(5%, 2)"), "1.025");
}

#[test]
fn the_median_of_percents_is_a_percent_for_either_count() {
    assert_eq!(eval("MEDIAN(5%, 10%, 20%)"), "10%");
    assert_eq!(eval("MEDIAN(5%, 10%)"), "7.5%");
}

#[test]
fn min_max_and_median_keep_the_percent_only_when_every_number_is_one() {
    assert_eq!(eval("MIN(5%, 1)"), "0.05");
    assert_eq!(eval("MAX(5%, 0)"), "0.05");
    assert_eq!(eval("MEDIAN(1, 5%, 10%)"), "0.1");
    assert_eq!(eval("MEDIAN(1, 5%, 10%, 20%)"), "0.15");
    assert_eq!(eval("MIN(5%, 2%)"), "2%");
    assert_eq!(eval("MAX([5%, 2%])"), "5%");
}

#[test]
fn text_made_from_a_list_counts_its_items_against_max_steps() {
    let items = vec!["1"; 200_000].join(",");
    let p = temp_copy(
        "text-steps.vx",
        &format!("# vinex 0.1\nL = [{items}]\ny = \"a\" & L\nc = CONCAT([L])\nz = COUNT(L)\n"),
    );
    let f = p.to_str().unwrap();
    let code = |name: &str| vinex(&["get", f, name, "--max-steps", "300000"]).0;
    // Building `L` fits; reading its 200,000 items doesn't, however it is read.
    assert_eq!(code("L"), 0);
    assert_eq!(code("z"), 2);
    assert_eq!(code("y"), 2);
    assert_eq!(code("c"), 2);
}

#[test]
fn a_condition_names_the_column_whose_cell_is_blank_and_no_other() {
    let p = temp_copy(
        "where-which-blank.vx",
        "# vinex 0.1\nx = blank\ntable t\n| r | s |\n| - | - |\n| EU | EU |\n| US |  |\n\
         a = t where r == s\nw = t where r == x\n",
    );
    let f = p.to_str().unwrap();
    let (_, _, err) = vinex(&["get", f, "a"]);
    assert!(err.contains("error[blank]: row 2: `s` is blank:"), "{err}");
    assert!(err.contains("`where not ISBLANK(s) and r == s`"), "{err}");
    let (_, _, err) = vinex(&["get", f, "w"]);
    assert!(
        err.contains("error[blank]: row 1: comparison with a blank value"),
        "{err}"
    );
}

#[test]
fn a_blank_condition_hint_pastes_back_as_a_condition_that_holds() {
    let table = "# vinex 0.1\ntable t\n| r | n |\n| - | - |\n| EU | 1 |\n|  | 2 |\n| US | 3 |\n";
    for cond in [
        "where not (r == \"US\")",
        "where (r ?? \"\") == \"EU\" or r == \"US\"",
        "where r == \"EU\" or r == \"US\"",
        "where n > 0 and\n  r == \"EU\"",
        "where ((r == \"EU\"))",
    ] {
        let p = temp_copy("hint-paste.vx", &format!("{table}eu = t {cond}\n"));
        let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
        assert_eq!(code, 1, "{cond}: {err}");
        let hint = err
            .lines()
            .find_map(|l| l.trim().strip_prefix("hint: skip blank rows with "))
            .unwrap_or_else(|| panic!("{cond}: no hint: {err}"));
        let ways: Vec<&str> = hint.split('`').skip(1).step_by(2).collect();
        assert_eq!(ways.len(), 2, "{cond}: {hint}");
        for way in ways {
            assert!(!way.contains('\n') && !way.contains("\\u"), "{cond}: {way}");
            let p = temp_copy("hint-pasted.vx", &format!("{table}eu = t {way}\n"));
            let (code, _, err) = vinex(&["check", p.to_str().unwrap()]);
            assert_eq!(code, 0, "{cond} → {way}: {err}");
        }
    }
}

#[test]
fn excel_mode_counts_error_cells_as_excel_does() {
    let p = temp_copy(
        "excel-count.vx",
        "# vinex 0.1\ngrid g\n  A1: 5\n  A2: = 1/0\n  B1: = COUNT(A1, A2)\n  B2: = COUNTA(A1, A2)\n  \
         B3: = COUNTBLANK(A2)\n  B4: = IFERROR(COUNT(A1, A2), \"e\")\n  B5: = SUM(A1, A2)\n",
    );
    let f = p.to_str().unwrap();
    for (cell, shown) in [("g.B1", "1"), ("g.B2", "2"), ("g.B3", "0"), ("g.B4", "1")] {
        let (code, out, err) = vinex(&["get", f, cell]);
        assert_eq!((code, out.trim()), (0, shown), "{cell}: {err}");
    }
    // Other functions still return the error.
    let (code, _, err) = vinex(&["get", f, "g.B5"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[div-zero]"), "{err}");
}

#[test]
fn the_is_functions_look_at_an_error_argument() {
    for (expr, shown) in [
        ("ISERROR(1/0)", "true"),
        ("ISBLANK(1/0)", "false"),
        ("ISNUMBER(1/0)", "false"),
        ("ISTEXT(1/0)", "false"),
    ] {
        assert_eq!(eval(expr), shown, "{expr}");
    }
}

#[test]
fn the_is_functions_and_aggregates_take_a_blank_argument() {
    for (expr, shown) in [
        ("ISERROR(blank)", "false"),
        ("ISBLANK(blank)", "true"),
        ("ISNUMBER(blank)", "false"),
        ("ISTEXT(blank)", "false"),
        ("SUM(blank, 1)", "1"),
        ("PRODUCT(blank, 2)", "2"),
        ("MIN(blank, 3)", "3"),
        ("MAX(blank, -3)", "-3"),
        ("COUNT(blank, 1)", "1"),
        ("COUNTA(blank, 1)", "1"),
        ("COUNTBLANK(blank, 1)", "1"),
        ("AVERAGE(blank, 2)", "2"),
        ("MEDIAN(blank, 3)", "3"),
    ] {
        assert_eq!(eval(expr), shown, "{expr}");
    }
}

#[test]
fn excel_mode_takes_a_blank_argument_as_excel_does() {
    let p = temp_copy(
        "excel-blank-arg.vx",
        "# vinex 0.1\ngrid g\n  A1: 5\n  B1: = LEN(A3)\n  B2: = A3 & \"x\"\n",
    );
    let f = p.to_str().unwrap();
    for (cell, shown) in [("g.B1", "0"), ("g.B2", "\"x\"")] {
        let (code, out, err) = vinex(&["get", f, cell]);
        assert_eq!((code, out.trim()), (0, shown), "{cell}: {err}");
    }
}

#[test]
fn excel_mode_lookups_never_match_an_empty_cell() {
    let p = temp_copy(
        "excel-lookup-blank.vx",
        "# vinex 0.1\ngrid g\n  A1: 5\n  A2: 6\n  B1: = XLOOKUP(0, A3:A4, A1:A2, \"none\")\n  \
         B2: = XLOOKUP(\"\", A3:A4, A1:A2, \"none\")\n",
    );
    let f = p.to_str().unwrap();
    for cell in ["g.B1", "g.B2"] {
        let (code, out, err) = vinex(&["get", f, cell]);
        assert_eq!((code, out.trim()), (0, "\"none\""), "{cell}: {err}");
    }
}

#[test]
fn shown_numbers_read_back_as_the_same_display_at_the_scientific_boundaries() {
    for (expr, shown) in [
        ("10^21 - 1/100000", "1e21"),
        ("-(10^21 - 1/100000)", "-1e21"),
        ("999999999999999999999.999 USD", "1e21 USD"),
        ("999999999999999999999.4", "999,999,999,999,999,999,999.4"),
        ("0.00000099999999", "0.000001"),
        ("9.996e-7 USD", "0.000001 USD"),
        ("0.0000000099999 to %", "0.000001%"),
        ("1e-6", "0.000001"),
        ("0.00000099999949", "9.99999e-7"),
        ("1e21", "1e21"),
    ] {
        assert_eq!(eval(expr), shown, "{expr}");
        // An annotation written from it reads back as the same display.
        let back = eval(&shown.replace(',', ""));
        assert_eq!(back, shown, "{expr} → {shown}");
    }
}

#[test]
fn the_cli_never_caps_a_report() {
    // 100,000 errors, and as many missing annotations: capped only by
    // vinex mcp (SPEC §15.4).
    let mut src = String::from("# vinex 0.1\n");
    for i in 0..100_000 {
        src.push_str(&format!("x{i} = 1 / 0\n"));
    }
    let p = temp_copy("errors100k.vx", &src);
    let f = p.to_str().unwrap();
    for args in [
        &["get", f, "x0", "--json"][..],
        &["check", f, "--json"],
        &["inputs", f, "--json"],
    ] {
        let (_, out, err) = vinex(args);
        assert!(out.starts_with("{\"schema\":1,"), "{args:?}: {err}");
        let omitted = out.matches("_omitted\":").count() - out.matches("cause_omitted\":").count();
        assert_eq!(omitted, 0, "{args:?}");
        if args[0] == "check" {
            assert_eq!(out.matches("\"code\":\"div-zero\"").count(), 100_000);
        }
    }
}

/// Runs `vinex <args>` in the directory of `file`, the save paused for a
/// second (a debug build's test hook), while another program writes
/// `x = 1\n` to `file` during the pause.
/// Runs vinex on `file` (holding `original`) with a pause before it writes,
/// during which another program writes `x = 1` to the file. A launch can be
/// slow (the system checks a new binary): if vinex read the file only after
/// the other write, it never saw `original` and the run says nothing, so it
/// runs again, up to 3 times, until vinex reports the change.
fn write_during_the_pause(file: &Path, original: &str, args: &[&str]) -> common::Out {
    let mut last = None;
    for _ in 0..3 {
        std::fs::write(file, original).unwrap();
        let other = {
            let file = file.to_path_buf();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                std::fs::write(file, "x = 1\n").unwrap();
            })
        };
        let out = common::vinex(args)
            .dir(file.parent().unwrap())
            .env("VINEX_TEST_PAUSE_BEFORE_SAVE_MS", "1000")
            .run();
        other.join().unwrap();
        if out.stderr.contains("changed since vinex read it") {
            return out;
        }
        last = Some(out.describe());
    }
    panic!(
        "vinex never reported the change; the last run:\n{}",
        last.unwrap()
    );
}

#[test]
fn calc_refuses_to_write_a_file_changed_since_it_was_read() {
    let original = "# vinex 0.1\nx = 1 + 1  # => 3\n";
    let p = temp_copy("d7-calc.vx", original);
    let out = write_during_the_pause(&p, original, &["calc", "d7-calc.vx"]);
    assert_eq!(out.code, Some(2), "{}", out.describe());
    assert!(
        out.stderr.starts_with(
            "error[path]: `d7-calc.vx` changed since vinex read it; nothing was written\n  hint: run the command again\n"
        ),
        "{}",
        out.describe()
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "x = 1\n");
}

#[test]
fn set_write_refuses_to_write_a_file_changed_since_it_was_read() {
    let original = std::fs::read_to_string(root().join("examples/pricing.vx")).unwrap();
    let p = temp_copy("pricing.vx", &original);
    let out = write_during_the_pause(
        &p,
        &original,
        &[
            "set",
            "pricing.vx",
            "churn=3%/month",
            "--get",
            "ltv",
            "--write",
        ],
    );
    assert_eq!(out.code, Some(2), "{}", out.describe());
    // Nothing from the file is printed (§12.1): no value of a set not made
    // (review N6).
    assert_eq!(out.stdout, "", "{}", out.describe());
    assert_eq!(
        out.stderr,
        "error[path]: `pricing.vx` changed since vinex read it; nothing was written\n  hint: run the command again\n",
        "{}",
        out.describe()
    );
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "x = 1\n");
}

/// The snippet of SPEC §15.7, held here as a literal: a change to
/// `tools::INSTRUCTIONS` fails these tests.
const AGENT_INSTRUCTIONS: &str = "## Calculations
Never do arithmetic in your head. For any calculation, unit or currency
conversion, percentage or date maths, use vinex: the `vinex_*` MCP tools when
you have them, otherwise the `vinex` command.
- One-off: `vinex_eval` with {\"expr\": \"1200 USD * 1.07^3\"}
  (`vinex eval \"1200 USD * 1.07^3\"`).
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), filter and sort a table with `vinex_query`
  (`vinex query`), list inputs with `vinex_inputs` (`vinex inputs`), and find
  mistakes with `vinex_check` (`vinex check`).
- Try scenarios with `vinex_set` and its `get` list (`vinex set --get`).
- Change a file with `vinex_set` and `write`, add and remove table rows with
  `vinex_add` and `vinex_delete` (`vinex add`, `vinex delete`), then run
  `vinex_calc` (`vinex calc`) to update its results; `vinex_fmt`
  (`vinex fmt`) lays it out.
- Write units on every quantity (`29 USD/month`, `4%/month`, `5 km`).
- A month is 1/12 of a year (30.436875 days); for calendar months use
  `EDATE(date, n)`.
- Don't trust `# =>` values you read in a file: they may be stale. Ask vinex.
- Quote results verbatim (the `display` field). When a result has `\"ok\": false`,
  read each error's `message` and `hint`: the hint holds corrected code.";

#[test]
fn agent_instructions_prints_the_snippet() {
    assert_eq!(AGENT_INSTRUCTIONS.lines().count(), 22);
    let (code, out, err) = vinex(&["agent-instructions"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, format!("{AGENT_INSTRUCTIONS}\n"));
}

#[test]
fn agent_instructions_json_holds_the_snippet() {
    // Validated against `$defs/agent-instructions` by tests/common.
    let (code, out, err) = vinex(&["agent-instructions", "--json"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out.lines().count(), 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        j,
        serde_json::json!({"schema": 1, "ok": true, "errors": [], "warnings": [],
                           "instructions": AGENT_INSTRUCTIONS})
    );
    assert_eq!(vinex(&["--json", "agent-instructions"]), (code, out, err));
}

#[test]
fn agent_instructions_takes_no_argument() {
    let (code, out, err) = vinex(&["agent-instructions", "extra"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.starts_with("error[usage]: unexpected argument 'extra'"),
        "{err}"
    );
    let (code, out, _) = vinex(&["agent-instructions", "extra", "--json"]);
    assert_eq!(code, 2);
    assert!(out.contains("\"code\":\"usage\""), "{out}");
}

#[test]
fn every_command_in_help_has_a_row_in_spec_14_1() {
    let (code, help, _) = vinex(&["--help"]);
    assert_eq!(code, 0);
    let commands: Vec<&str> = help
        .lines()
        .skip_while(|l| *l != "Commands:")
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().next())
        .filter(|c| *c != "help")
        .collect();
    assert!(commands.contains(&"eval"), "{help}");
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let rows: Vec<&str> = spec
        .lines()
        .skip_while(|l| *l != "### 14.1 Commands")
        .take_while(|l| !l.starts_with("### 14.2"))
        .filter_map(|l| l.strip_prefix("| `vinex "))
        .filter_map(|l| l.split([' ', '`']).next())
        .collect();
    for c in commands {
        assert!(
            rows.contains(&c),
            "SPEC §14.1 has no row for `vinex {c}`: {rows:?}"
        );
    }
}

/// A file with one of each thing `explain` takes or refuses.
const EXPLAINED: &str = "# vinex 0.1
rate = 5
fn double(x) = x * 2
big = t where a > 0
h = [7, 8]
y = h[2] + 1

table t
| a | b       | c = a * rate |
| - | -       | -            |
| 1 | = a + 1 |              |
| 3 |         | = 7          |

grid g
  A1: 1
  B1: = A1 * 2
";

/// `vinex explain <file> <name> --json`'s `explain` object.
fn explained_json(file: &Path, name: &str) -> serde_json::Value {
    let (code, out, err) = vinex(&["explain", file.to_str().unwrap(), name, "--json"]);
    assert_eq!(code, 0, "{name}: {out}{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    v["explain"].clone()
}

#[test]
fn explain_says_what_kind_of_value_or_cell_it_explains() {
    let f = temp_copy("kinds.vx", EXPLAINED);
    let kind = |name: &str| {
        explained_json(&f, name)["kind"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(kind("rate"), "input");
    assert_eq!(kind("y"), "formula");
    assert_eq!(kind("t[1].a"), "data");
    assert_eq!(kind("t[1].b"), "cell-formula");
    assert_eq!(kind("t[1].c"), "computed");
    assert_eq!(kind("t[2].c"), "override");
    // An override: what the column's formula gives instead, and where its
    // `=` is.
    let x = explained_json(&f, "t[2].c");
    assert_eq!(x["column_formula"], "a * rate");
    assert_eq!(x["column_value"]["display"], "15");
    let line = EXPLAINED.lines().nth(11).unwrap();
    assert_eq!(
        (x["line"].as_u64(), x["col"].as_u64()),
        (Some(12), Some(line.find('=').unwrap() as u64 + 1))
    );
    for name in ["rate", "y", "t[1].c"] {
        assert!(
            explained_json(&f, name).get("column_formula").is_none(),
            "{name}"
        );
    }
    // A blank data cell's formula is `blank`, and so is its value.
    assert_eq!(explained_json(&f, "t[2].b")["formula"], "blank");
    let (code, out, err) = vinex(&["explain", f.to_str().unwrap(), "t[2].b"]);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (0, "t[2].b = blank\n", "")
    );
}

/// `vinex explain <file> <name>`'s refusal: its stderr, after checking it
/// exits 2 and prints nothing on stdout.
fn explain_refusal(file: &Path, name: &str) -> String {
    let (code, out, err) = vinex(&["explain", file.to_str().unwrap(), name]);
    assert_eq!((code, out.as_str()), (2, ""), "{name}: {err}");
    err
}

#[test]
fn explain_refuses_what_is_not_a_value_or_a_table_cell() {
    let f = temp_copy("refusals.vx", EXPLAINED);
    let shown = f.display();
    for (name, said) in [
        (
            "double",
            "`double` is a function; explain a value that calls it".to_string(),
        ),
        (
            "g",
            "`g` is a grid; explain takes a value or a table cell".into(),
        ),
        (
            "g.B1",
            "`g.B1` is a grid cell; explain takes a value or a table cell".into(),
        ),
        (
            "t[",
            format!("`t[` is not a value or a table cell in {shown}"),
        ),
        ("nosuch[1].a", "no table `nosuch`".into()),
        ("t[1].zz", "no column `zz` in `t`".into()),
    ] {
        assert_eq!(
            explain_refusal(&f, name),
            format!("error[usage]: {said}\n"),
            "{name}"
        );
    }
    // An expression's hint is the `eval` command for it, quoted for a shell.
    assert_eq!(
        explain_refusal(&f, "$rate * 2"),
        format!(
            "error[usage]: explain takes a value or a table cell, not an expression\n  \
             hint: for an expression, use `vinex eval -f {shown} '$rate * 2'`\n"
        )
    );
}

#[test]
fn explain_of_a_file_for_another_version_names_nothing() {
    // The file isn't read, so the name is never looked up: the version
    // error stops `explain` as one that stops reading the file does.
    let f = temp_copy("v9.vx", "# vinex 0.9\nx = 1\n");
    let (code, out, err) = vinex(&["explain", f.to_str().unwrap(), "ltv * 2", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["errors"][0]["names"], serde_json::json!([]), "{out}");
    assert_eq!(
        v["errors"][0]["message"],
        "this file is written for vinex 0.9; this vinex reads 0.1"
    );
    assert!(v.get("explain").is_none(), "{out}");
    let (code, out, err) = vinex(&["explain", f.to_str().unwrap(), "x"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(
        err.contains("error[parse]: this file is written for vinex 0.9"),
        "{err}"
    );
    assert!(!err.contains("affects"), "{err}");
}

#[test]
fn explain_trims_the_name_and_refuses_an_empty_one() {
    let f = temp_copy("trim.vx", EXPLAINED);
    for name in [" rate ", "\tt[2].c "] {
        let (code, out, err) = vinex(&["explain", f.to_str().unwrap(), name]);
        assert_eq!(code, 0, "{name:?}: {err}");
        assert!(out.starts_with(name.trim()), "{name:?}: {out}");
    }
    for name in ["", "  "] {
        assert_eq!(
            explain_refusal(&f, name),
            "error[usage]: the name is empty; explain takes a value or a table cell\n",
            "{name:?}"
        );
    }
}

#[test]
fn explain_of_a_cell_of_a_value_holding_a_table_says_to_explain_the_value() {
    let f = temp_copy("big.vx", EXPLAINED);
    assert_eq!(
        explain_refusal(&f, "big[1].a"),
        "error[usage]: no table `big`\n  hint: `big` is a value; explain it, or a cell of a table\n"
    );
}

/// `vinex query <file> <expr>`'s refusal, run in the file's directory
/// and naming it by its name: its stderr, after checking it exits 2 with
/// nothing on stdout.
fn query_refusal(file: &Path, expr: &str) -> String {
    let name = file.file_name().unwrap().to_str().unwrap();
    let out = common::vinex(["query", name, expr])
        .dir(file.parent().unwrap())
        .run();
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (Some(2), ""),
        "{expr}: {}",
        out.stderr
    );
    out.stderr
}

#[test]
fn query_refuses_what_is_not_a_table_naming_its_type() {
    let f = temp_copy("query-types.vx", EXPLAINED);
    let shown = "query-types.vx";
    for (expr, kind, quoted) in [
        ("rate", "number", "rate".to_string()),
        ("h", "list", "h".into()),
        ("t[1]", "row", "\"t[1]\"".into()),
        ("g", "grid", "g".into()),
        ("\"a\" & \"b\"", "text", "'\"a\" & \"b\"'".into()),
        ("rate > 1", "bool", "\"rate > 1\"".into()),
    ] {
        assert_eq!(
            query_refusal(&f, expr),
            format!(
                "error[usage]: `{expr}` is a {kind}, not a table\n  hint: read it with `vinex get {shown} {quoted}`\n"
            ),
        );
    }
    // A file name that isn't a plain word is quoted too.
    let f = temp_copy("query types.vx", EXPLAINED);
    assert_eq!(
        query_refusal(&f, "rate"),
        "error[usage]: `rate` is a number, not a table\n  hint: read it with `vinex get \"query types.vx\" rate`\n"
    );
}

#[test]
fn query_reports_errors_as_get_does() {
    let f = temp_copy("query-errors.vx", "# vinex 0.1\nz = 0\n\ntable t\n| a | b = 1 / (a - 2) |\n| - | --------------- |\n| 1 |                 |\n| 2 |                 |\n");
    let path = f.to_str().unwrap();
    // An expression that is an error: no source, the error as `value`.
    let (code, out, err) = vinex(&["query", path, "nosuch where x > 1", "--json"]);
    assert_eq!((code, err.as_str()), (1, ""), "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["source"], serde_json::Value::Null, "{out}");
    assert_eq!(j["value"]["type"], "error", "{out}");
    assert_eq!(j["errors"][0]["code"], "unknown-name", "{out}");
    assert_eq!(
        j["errors"][0]["names"],
        serde_json::json!(["nosuch where x > 1"]),
        "{out}"
    );
    // A table holding an error cell: printed, the cell reported, exit 1.
    let (code, out, err) = vinex(&["query", path, "t where a > 1"]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(
        out,
        "|   a | b         |\n| --: | --------- |\n|   2 | !div-zero |\n"
    );
    assert!(
        err.contains("error[div-zero]") && err.contains("affects: t[2].b"),
        "{err}"
    );
    let (code, out, _) = vinex(&["query", path, "t where a > 1", "--json"]);
    assert_eq!(code, 1, "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        j["source"],
        serde_json::json!({"rows": [2], "table": "t"}),
        "{out}"
    );
    assert_eq!(
        j["errors"][0]["names"],
        serde_json::json!(["t[2].b"]),
        "{out}"
    );
}

#[test]
fn get_pads_table_cells_by_display_width() {
    // `東京` is four columns wide: the column is four wide, `ab` padded
    // to it, `東京` not padded.
    let f = temp_copy(
        "wide.vx",
        "# vinex 0.1\ntable t\n| c |\n| - |\n| ab |\n| 東京 |\n",
    );
    let (code, out, err) = vinex(&["get", f.to_str().unwrap(), "t"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "| c    |\n| ---- |\n| ab   |\n| 東京 |\n");
}

#[test]
fn calc_pads_a_computed_cell_by_display_width() {
    // A table `fmt` laid out: `東京` is four columns wide, so `calc` pads
    // it with two spaces fewer than `Paris`'s five characters would need,
    // and the closing pipes stay in one column.
    let f = temp_copy(
        "calc-wide.vx",
        "# vinex 0.1\n\
         table t\n\
         | a   | city = IF(a > 2, \"東京\", \"Paris\") |\n\
         | --- | --------------------------------- |\n\
         | 3   | Paris                             |\n",
    );
    let (code, _, err) = vinex(&["calc", f.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    let after = std::fs::read_to_string(&f).unwrap();
    assert_eq!(
        after.lines().nth(4),
        Some(format!("| 3   | 東京{} |", " ".repeat(29)).as_str()),
        "{after}"
    );
}

#[test]
fn query_source_rows_follow_the_results_order() {
    // After `sort by`, `source.rows` name each result row's declared row,
    // in the result's order: what an agent then edits.
    let f = temp_copy(
        "query-sorted.vx",
        &std::fs::read_to_string(root().join("tests/fixtures/pricing.vx")).unwrap(),
    );
    let (code, out, err) = vinex(&[
        "query",
        f.to_str().unwrap(),
        "customers sort by mrr desc select plan",
        "--json",
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(j["source"]["rows"], serde_json::json!([3, 2, 1]), "{out}");
    let plans: Vec<&str> = j["value"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[0]["value"].as_str().unwrap())
        .collect();
    assert_eq!(plans, ["ent", "team", "pro"], "{out}");
}

#[test]
fn query_reports_stale_annotations_as_get_does() {
    let pricing = std::fs::read_to_string(root().join("tests/fixtures/pricing.vx")).unwrap();
    let stale = pricing.replace("# => 725 USD", "# => 700 USD");
    assert_ne!(stale, pricing);
    let f = temp_copy("query-stale.vx", &stale);
    let path = f.to_str().unwrap();
    let (code, out, err) = vinex(&["query", path, "big select plan"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "| plan |\n| ---- |\n| team |\n| ent  |\n");
    assert!(
        err.contains("warning[stale-annotation]: 1 stale annotation (line 14)"),
        "{err}"
    );
    let (code, out, err) = vinex(&["query", path, "big select plan", "--json"]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let j: serde_json::Value = serde_json::from_str(&out).unwrap();
    let w = &j["warnings"];
    assert_eq!(w.as_array().map(Vec::len), Some(1), "{out}");
    assert_eq!(
        (&w[0]["code"], &w[0]["line"]),
        (
            &serde_json::json!("stale-annotation"),
            &serde_json::json!(14)
        ),
        "{out}"
    );
}

#[test]
fn query_refusal_hints_a_get_command_that_runs() {
    // A leading `-` would be read as an option: `--` comes first.
    let f = temp_copy("query-dash.vx", EXPLAINED);
    let out = common::vinex(["query", "query-dash.vx", "--", "-rate"])
        .dir(f.parent().unwrap())
        .run();
    assert_eq!(out.code, Some(2), "{}", out.stderr);
    assert_eq!(
        out.stderr,
        "error[usage]: `-rate` is a number, not a table\n  hint: read it with `vinex get -- query-dash.vx -rate`\n"
    );
    let f = temp_copy("-dash.vx", EXPLAINED);
    let out = common::vinex(["query", "--", "-dash.vx", "rate"])
        .dir(f.parent().unwrap())
        .run();
    assert_eq!(
        out.stderr,
        "error[usage]: `rate` is a number, not a table\n  hint: read it with `vinex get -- -dash.vx rate`\n"
    );
    // Stdin read as Markdown is read so again.
    let md = "# Notes\n\n```vinex\nhourly = 50 USD/h\n```\n";
    let out = common::vinex(["query", "--markdown", "-", "hourly"])
        .stdin(md.as_bytes())
        .run();
    assert_eq!(
        out.stderr,
        "error[usage]: `hourly` is a number, not a table\n  hint: read it with `vinex get --markdown - hourly`\n"
    );
    // The hints run.
    let out = common::vinex(["get", "--markdown", "-", "hourly"])
        .stdin(md.as_bytes())
        .run();
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (Some(0), "50 USD/h\n"),
        "{}",
        out.stderr
    );
    let out = common::vinex(["get", "--", "-dash.vx", "-rate"])
        .dir(f.parent().unwrap())
        .run();
    assert_eq!(
        (out.code, out.stdout.as_str()),
        (Some(0), "-5\n"),
        "{}",
        out.stderr
    );
}

#[test]
fn add_refuses_a_row_that_makes_a_list_hold_an_error() {
    let text = "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n| 2 |\n\nl = [10 / (SUM(t.a) - 8)]\n";
    let path = temp_copy("list-error.vx", text);
    let file = path.to_str().unwrap();
    let (exit, out, err) = vinex(&["add", file, "t", "a=5"]);
    assert_eq!((exit, out.as_str()), (2, ""), "{err}");
    assert!(
        err.contains("error[div-zero]") && err.contains("affects: l[1]"),
        "{err}"
    );
    assert!(err.contains("would make 1 value an error"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn an_error_the_file_had_does_not_refuse_an_edit_that_moves_its_lines() {
    // `rate-conflict` cites the rates' lines; adding a row above moves them.
    let text = "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n\nrate EUR = 1.1 USD\nrate GBP = 1.2 EUR\nrate USD = 0.5 GBP\nx = 1\n";
    let path = temp_copy("moved-static.vx", text);
    let file = path.to_str().unwrap();
    let (exit, out, err) = vinex(&["add", file, "t", "a=2"]);
    assert_eq!((exit, out.as_str()), (0, "added row 2 to t\n"), "{err}");
    let (exit, _, err) = vinex(&["delete", file, "t[1]"]);
    assert_eq!(exit, 0, "{err}");
    assert!(!err.contains("error"), "{err}");
}

/// A file `n` bytes short of the 50 MB vinex reads: a table `t` of one
/// column `a` and a long comment.
fn nearly_too_large(name: &str, n: usize) -> PathBuf {
    let head = "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n\nx = 1\n# ";
    let fill = 50 * 1024 * 1024 - n - head.len() - 1;
    temp_copy(name, &format!("{head}{}\n", "c".repeat(fill)))
}

#[test]
fn an_edit_that_would_make_the_file_too_large_is_refused() {
    let path = nearly_too_large("too-large-add.vx", 100);
    let file = path.to_str().unwrap();
    let before = std::fs::read(&path).unwrap();
    let value = format!("a={}", "z".repeat(200));
    let (exit, out, err) = vinex(&["add", file, "t", &value]);
    assert_eq!((exit, out.as_str()), (2, ""), "{err}");
    let msg = format!(
        "error[limit]: `{file}` would be larger than 50 MB, the most vinex reads; nothing was written\n"
    );
    assert_eq!(err, msg);
    assert!(std::fs::read(&path).unwrap() == before);
    let (exit, out, _) = vinex(&["add", file, "t", &value, "--json"]);
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    let e = &report["errors"][0];
    assert_eq!(
        (exit, &e["code"], &e["line"]),
        (2, &serde_json::json!("limit"), &serde_json::Value::Null)
    );
    assert!(std::fs::read(&path).unwrap() == before);
    // `set --write` alike.
    let value = format!("t[1].a={}", "z".repeat(200));
    let (exit, _, err) = vinex(&["set", file, &value, "--write"]);
    assert_eq!(exit, 2, "{err}");
    assert!(err.ends_with(&msg), "{err}");
    assert!(std::fs::read(&path).unwrap() == before);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_edit_that_would_print_a_document_too_large_is_refused() {
    let path = nearly_too_large("too-large-stdin.vx", 100);
    let text = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let msg =
        "error[limit]: `-` would be larger than 50 MB, the most vinex reads; nothing was written\n";
    let value = format!("a={}", "z".repeat(200));
    let out = common::vinex(["add", "-", "t", &value])
        .stdin(&text[..])
        .run();
    // The document is never printed (nor shown here, failing).
    let printed = out.stdout.len();
    assert_eq!((out.code, printed), (Some(2), 0), "{}", out.stderr);
    assert_eq!(out.stderr, msg);
    // `set - --write` alike.
    let value = format!("t[1].a={}", "z".repeat(200));
    let out = common::vinex(["set", "-", &value, "--write"])
        .stdin(&text[..])
        .run();
    let printed = out.stdout.len();
    assert_eq!((out.code, printed), (Some(2), 0), "{}", out.stderr);
    assert!(out.stderr.ends_with(msg), "{}", out.stderr);
    // And `calc -`, whose result (`123,456,789` for `1`) is more than the 5
    // bytes left.
    let path = nearly_too_large("too-large-calc.vx", 24);
    let text = std::fs::read_to_string(&path).unwrap();
    let text = text.replacen("x = 1\n", "x = 123456789 * 1 # => 1\n", 1);
    let _ = std::fs::remove_file(&path);
    assert_eq!(text.len(), 50 * 1024 * 1024 - 5);
    let text = text.into_bytes();
    let out = common::vinex(["calc", "-"]).stdin(&text[..]).run();
    let printed = out.stdout.len();
    assert_eq!((out.code, printed), (Some(2), 0), "{}", out.stderr);
    assert!(out.stderr.starts_with(msg), "{}", out.stderr);
}

#[test]
fn delete_from_stdin_matching_nothing_still_gives_the_document() {
    let text = std::fs::read_to_string(root().join("tests/fixtures/pricing.vx")).unwrap();
    let rows = "customers[plan == \"zz\"]";
    let out = common::vinex(["delete", "-", rows, "--all", "--json"])
        .stdin(text.as_bytes())
        .run();
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let report: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(report["deleted"], serde_json::json!([]));
    assert_eq!(report["content"], serde_json::json!(text));
    assert_eq!(
        (&report["stdout"], &report["written"]),
        (&serde_json::json!(true), &serde_json::json!(false))
    );
}

#[test]
fn a_stale_cell_after_a_deleted_row_is_named_by_its_row_after_the_edit() {
    let text = std::fs::read_to_string(root().join("tests/fixtures/pricing.vx"))
        .unwrap()
        .replace("928 USD/month |", "999 USD/month |");
    let path = temp_copy("stale-renamed.vx", &text);
    let (exit, out, err) = vinex(&["delete", path.to_str().unwrap(), "customers[1]", "--json"]);
    assert_eq!(exit, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    let w = &report["warnings"][0];
    assert_eq!(
        (&w["line"], &w["names"]),
        (
            &serde_json::json!(23),
            &serde_json::json!(["customers[1].mrr"])
        ),
        "{report}"
    );
}

#[test]
fn add_hints_the_formula_for_a_doubled_equals() {
    let path = temp_copy(
        "add-doubled.vx",
        "# vinex 0.1\nd = 1\ntable t\n| k | since |\n| - | ----- |\n| a | 1 |\n",
    );
    let (exit, _, err) = vinex(&["add", path.to_str().unwrap(), "t", "k=c", "since==d"]);
    assert_eq!(exit, 2, "{err}");
    assert_eq!(
        err,
        "error[usage]: `since==d` is not an assignment; write `column=value`\n  hint: to write a formula, write `since= =d`\n"
    );
}

#[test]
fn delete_names_what_it_was_given_when_it_is_not_a_row() {
    let file = root().join("tests/fixtures/pricing.vx");
    let file = file.to_str().unwrap();
    let refused = |rows: &str| {
        let (exit, _, err) = vinex(&["delete", file, rows]);
        assert_eq!(exit, 2, "{err}");
        err
    };
    assert_eq!(
        refused(""),
        "error[usage]: the row is empty; name one, like `t[2]` or `t[name == \"x\"]`\n"
    );
    assert_eq!(
        refused("customers.mrr"),
        "error[usage]: `customers.mrr` is a column; name a row: `customers[2]`\n"
    );
}

#[test]
fn delete_says_a_table_has_no_rows() {
    let path = temp_copy("empty-table.vx", "# vinex 0.1\ntable e\n| a |\n| - |\n");
    let file = path.to_str().unwrap();
    for (rows, msg) in [
        ("e", "error[usage]: `e` has no rows\n"),
        ("e[1]", "error[usage]: e[1]: `e` has no rows\n"),
    ] {
        let (exit, _, err) = vinex(&["delete", file, rows]);
        assert_eq!((exit, err.as_str()), (2, msg));
    }
    for rows in ["e[a == 1]", "e[1]"] {
        let (exit, out, _) = vinex(&["delete", file, rows, "--all"]);
        assert_eq!((exit, out.as_str()), (0, "deleted no rows of e\n"));
    }
}
