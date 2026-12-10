# Phase 2: Error text and request errors

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phase 1 gave every command the JSON v1 envelope and `tests/contract.rs` with
every acceptance case in `PENDING`; `tests/common` validates every `--json` run against the
closed overlay of `schema/v1.json`. This phase makes **every command print errors and
warnings in one layout** (SPEC §12.3), adds the `usage`/`limit` request-level codes, fixes
`inputs` (C21), and reports stale annotations as warnings everywhere (C32, C34), with cells
named in `affects` (C35).

Read in the design: **§1.1** "Request-level errors and their codes" and "Which errors",
**§1.2** (the layout, `<expr>`/`<expr N>`, stale summary, `affects`, clap errors,
`annotations-unchecked`), **§1.6** `inputs`, §2 rows C21, C32, C34, C35, §7 cases 6–12.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD, one test at a time; gates green
before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt
--all -- --check`, plus `cargo run -q -- calc --check SPEC.md` and
`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`). Commit body
ends `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare
`git stash`. SPEC changes in the same phase. List user-visible deviations at the end.

### The layout (design §1.2)

```
<file>:<line>:<col>: <severity>[<code>]: <message>
 <line> | <source line>
 <pad>  | <caret under the span>
  hint: <hint>
  affects: <names>
```

Source line and caret omitted without a position; `hint`/`affects` omitted when empty.
Request-level errors: `error[<code>]: <message>` (+ hint). `check` already prints this
layout; `get`, `eval -f` (`name: error[…]` / `--> line 4:7` / `| src`), `eval`
(no location), `set` (`error: …`, no code) and the stale summary (`warning: 1 stale
annotation(s) …`) don't. Command-line expressions are `<expr>` (one) or `<expr N>` (several,
N = position among the requested names); `line`/`col` count within the expression.

In this phase `affects` for `get`/`eval`/`set` names the requested value only
(`affects: total`); the `(through …)` part comes with `cause` in phase 3.

## Tasks

### Task 1: one renderer for every diagnostic
**Files:**
- `src/report.rs` (renderer used by every command; `affects` names cells, at most 20 then
  "and N more")
- `src/main.rs` (`render_expr_error`, `cell_errors_text` replaced; `<expr>`/`<expr N>`)
- `tests/cli.rs` (tests pinning the old `--> line` text updated)
- `SPEC.md` §12.3 (exact gutter: one space, line number, ` | `)

**Acceptance criteria:**
- [x] `vinex get c.vx total` (c.vx: design §1.1) → exit 1, stderr starts with
      `c.vx:4:7: error[div-zero]: division by zero` / ` 4 | ltv = price / churn` /
      `   |       ^^^^^^^^^^^^^` — case 6 (up to the `affects` line)
- [x] `vinex eval "29 USD + 7%"` → `<expr>:1:1: error[unit-mismatch]: …`, ` 1 | 29 USD + 7%`,
      caret, `  hint: to increase by 7%, write  29 USD * (1 + 7%)`; `--json` → `file` null,
      `line` 1, `col` 1; `get c.vx 'a/0' 'b/0'` → `<expr 1>`, `<expr 2>` — case 7
- [x] table `t` with `b = 1 / a` and rows `0`, `0`: `check` prints `affects: t[1].b, t[2].b`
      — case 12

### Task 2: request-level codes
**Files:**
- `src/main.rs` (pre-scan argv for `--json`; clap errors → `error[usage]`; `set` refusals →
  `usage`; CLI values beyond literal limits → `limit` with `file` null; `--help`/`--version`
  untouched)
- `tests/cli.rs`
- `SPEC.md` §12.1 (request-level table: `usage`; `limit` for CLI values), §14.1

**Acceptance criteria:**
- [x] `vinex set p.vx nosuch=1 --json` → exit 2, `errors[0].code == "usage"`; text
      `error[usage]: \`nosuch\` is not a value in p.vx`
- [x] `vinex check --bogus x.vx --json` → exit 2, request-error envelope, code `usage`
- [x] `vinex set p.vx x=1e999999 --json` → exit 2, code `limit`
- [x] `vinex get --help --json` → exit 0, help text — case 8 delivered

### Task 3: `inputs`
**Files:**
- `src/main.rs` (`cmd_inputs`)
- `src/report.rs` (static errors for the whole file)
- `SPEC.md` §14.1, §14.4

**What to implement:** list every input declaration, including those with a static error
(their value is the error: `b = !parse`); report errors and stale annotations; exit 1 and
`ok` false on any error; entries gain `file` and `col`.

**Acceptance criteria:**
- [x] `in.vx` = `# vinex 0.1` / `a = 1 / 0` / `b = = 2` / `c = 3 foo`: `vinex inputs in.vx`
      → exit 1, stdout `a = !div-zero`, `b = !parse`, `c = !unknown-unit`; `--json` → `ok`
      false, 3 errors, 3 inputs — case 9

### Task 4: stale annotations as warnings everywhere
**Files:**
- `src/report.rs` (stale warnings with column and source line; every Markdown block,
  isolated ones included)
- `src/main.rs` (`get`, `eval -f`, `set`, `inputs`: one summary line, at most 20 line
  numbers then "and N more"; JSON one warning per stale annotation;
  `warning[annotations-unchecked]`)
- `SPEC.md` §11.1 (code `stale-annotation`), §12.1 (warnings table)

**Acceptance criteria:**
- [x] `x = 1 + 1  # => 3`; `check --json` → `warnings[0]`: code `stale-annotation`, line 2,
      col 12; `files[0].changes == [{"line": 2, "old": "3", "new": "2"}]` — case 10
- [x] an `.md` with a stale annotation in a `vinex isolated` block: `vinex get st.md a` →
      stderr `warning[stale-annotation]` naming that line, exit 0 — case 11

## Adversarial inputs to time (release; Notes, not assertions)
- `check` on a file with 100,000 stale annotations.
- `get` of one name on the same file: one capped summary line, time vs pre-phase.

## Differential check
Pre-phase vs phase build over SPEC.md, README.md, `examples/` and the fuzz corpora
(`check`, `check --json`, `get` of every top-level name, text and JSON, `calc -`).
Expected differences: diagnostic text layout for `get`/`eval`/`set`/`inputs`, stale
warnings (text and JSON), `affects` naming cells, `inputs` exit codes, `usage`/`limit`
codes. `calc` documents byte-identical.

## Phase acceptance
- [ ] cases 6–12 delivered (6 up to `affects`)
- [ ] gates green; SPEC §11.1, §12.1, §12.3, §14.1, §14.4 updated
- [ ] timings and differential run reported; user-visible deviations listed

## Notes (implementation)

### Task 1: one renderer
- `report::layout` prints every diagnostic; `report::Place` is where it is (a file as given
  or a command-line label, line, column, source line, span). `check` goes through it too.
- `affects:` lists names in order, at most 20, then `and 99,980 more` (grouped digits);
  `check`/`calc` still print it only for two or more names (as before: a single name is
  the declaration at the source line). `get`/`eval`/`set` print it always, except for an
  error that started in the request's own command-line expression (`<expr>` already names
  it): `eval "29 USD + 7%"` has no `affects` line, as in design §1.2.
- `get`/`eval`/`set` text: the errors of a table's cells are grouped by the place they
  started (one diagnostic naming all its cells in `affects`), at most 20 places, then
  `… and N more cells with errors`. JSON keeps one diagnostic per cell (design §1.1).
- **Deviation (user-visible; design silent):** a value given to `set` is labelled
  `<value of churn>` (`<value of t[1].b>` for a cell) in text.
- Files: 7 (process exception) — `tests/evaluator.rs`, `tests/safety.rs` and
  `tests/contract.rs` pinned the old text (`affects 20 cells`, `  | ^`, `error[parse]` at
  the start of stderr) and had to change with it.

### Task 2: request-level codes
- `run` pre-scans the arguments for `--json` and uses `Cli::try_parse_from`: clap's errors
  print `error[usage]: <clap's text>` (its tip and usage lines kept); with `--json`, the
  request-error envelope with clap's first line as the message. Help and version print as
  clap prints them, exit 0.
- `set`'s refusals are `usage` (`arg` is gone from the request-error codes in
  `schema/v1.json`; `usage` joined the `Code` enum and §12.1's request-level table). A
  CLI value beyond the literal limits is `limit` with `line`/`col` in the value (text keeps
  `error[limit]: …` without a place).
- A Markdown file with no shared block prints `error[path]: …` (was `error: …`).
- `tests/common`: `check`/`calc` may print the request-error envelope when every error is
  `usage` (a wrong command line stops them before any file).
- `schema_codes_are_the_codes_spec_lists` dedups §12.1's list: `limit` is in both tables.
- **Deviation (user-visible):** `set --rate "EUR=0 USD"` (a rate that isn't positive) is
  `error[usage]: a rate must be positive` (was `error[domain]`): it is a `--rate` refusal,
  and `domain` isn't a request-level code (the request-error schema refused it).
  `tests/safety.rs` case 15 updated.
- Files: 7 (process exception): `schema/v1.json`, `tests/common/mod.rs`, `tests/safety.rs`
  changed with the codes.

### Task 3: `inputs`
- Exit 1, `ok` false, `file`/`col` and the static errors came in phase 1 (its review). This
  task lists a declaration that doesn't parse (or has a static error in its expression)
  as an input shown as its error, and prints the inputs' own errors in text (after the
  static ones, once per place: `a = 1 / 0` → `in.vx:2:5: error[div-zero]` … `affects: a`).
  All text goes to stderr after the resource check, so running out prints only that.

### Task 4: stale annotations as warnings everywhere
- `report::Change` gained `len` (the `# => …` text, or the cell's text) for the caret.
  `check` prints each stale annotation in the layout: `f.vx:2:12:
  warning[stale-annotation]: \`3\` → \`2\``, source line, caret, hint
  ``run `vinex calc` `` (the JSON hint).
- `main::stale_warnings` serves `get`, `eval -f`, `set` (the file as it is, before the
  assignments) and `inputs`: every block of a Markdown file (the shared namespace, then
  each `isolated` block, evaluated on its own); JSON one warning per annotation; text one
  summary at the first: `N stale annotation(s) (line/lines …)`, at most 20 distinct line
  numbers, the 20th followed by `and N more`; hint ``run `vinex calc <file>` ``. If the
  check runs out of a resource: `warning[annotations-unchecked]: annotations not checked:
  …` (JSON as before).
- `eval -f` and `set` now evaluate the whole file to check its annotations (as `get` did).
- Case 10 was delivered in phase 1 (JSON); case 11 leaves `PENDING` here.

