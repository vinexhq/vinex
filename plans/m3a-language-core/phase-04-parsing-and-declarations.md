# Phase 4: Lexing, parsing and declarations

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phases 1–3 delivered the output contract (JSON v1, §12.3 text, `cause`). This
phase fixes how files are lexed and parsed and how declarations are checked: audit findings
A12, A15, A17, A21, A22, A30, A31, A32, A35, A36, A40, A44, B-N4, the M1b review note N4,
and C31 (`set` argument parsing). Scenarios: `plans/prototype-audit/area-a.md` (A…),
`area-b.md` (B-N4), `area-c.md` (C31).

Read in the design: **§1.4** rows "Table operators inside function arguments", "Blank lines
inside continuation (D7)", "Pragma position", "User functions shadowing built-ins", and the
second table's rows "Column names (D13)" and "Lexical details"; **§1.6** `set`; §2 rows for
the findings above; §3 rows §4.1, §4.3, §4.4, §4.5, §6.2, §6.3, §9.6, §12.1, §12.2, §14.1,
Appendix A; §6 noise rows; §7 cases 16–30.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD; gates green before every commit:
`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`,
`cargo run -q -- calc --check SPEC.md`, `cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings`). Commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. SPEC in the same phase. List
user-visible deviations at the end.

### Rules this phase implements (from design §1.4, signed off)

- **A12 (D-none):** inside call arguments and `[ … ]` lists, `,` ends a `sort by` or
  `select` list. `IF(c, t select a, b)` = `IF(c, (t select a), b)`; parenthesise to select
  several columns in an argument.
- **D7 continuation**, for value, `fn`, `unit` and `rate` declarations only: a declaration
  continues onto each following line that is blank, indented, or (while `(`/`[` is open) at
  column 0 — unless that line starts a declaration (`name =` not followed by `=`, or
  `table`/`grid`/`fn`/`unit`/`rate`/`import` followed by a name) or a `##` heading.
  Trailing blank and comment lines aren't part of it; column-0 `)`, `]`, `# comment` inside
  an open bracket continue. A bracket still open where it ends is `parse` "unclosed `(`" at
  the bracket. Tables end at the first line not starting with `|` at column 0; grids at the
  first non-blank, non-indented line (unchanged).
- **Pragma (A15, A44, S12):** the pragma is the first non-blank line (after a BOM). On that
  line, `# vinex` followed by text starting with a digit must be exactly `N.N` (trailing
  spaces allowed), else malformed (`parse`). A version other than 0.1 is `parse` at its
  line ("this file is written for vinex 0.2; this vinex reads 0.1"); nothing is evaluated
  or written; `get`/`eval -f`/`set` exit 1 with each requested value that error. A later
  line of the leading comment block counts only when exactly `# vinex N.N`: another version
  is refused the same way; `0.1` warns `pragma` ("the version line must come first") and
  `calc` inserts no second one. Markdown: no pragma needed; a `# vinex X.Y` first line of a
  `vinex` block is that namespace's pragma.
- **Lexical:** `$` before a digit, a space or the end, and any Unicode `Sc` character (`¥`,
  `₹`, `₩`…) → `parse` "currency symbols are not supported; use ISO codes such as USD".
  An escape not in `\" \\ \n \t \|` or `\u{…}` → `parse` "unknown escape". `_` only between
  digits; `1_`, `1__2`, `1_.5`, `1._5` → `parse` "invalid number".
- **Names:** unit names may not be contextual keywords (`table grid fn import unit rate to
  where sort by asc desc select limit`); columns and parameters may not be reserved words
  (`and or not true false blank`); table and grid names must be identifiers (`parse` at the
  name); parameters need commas; a call to a function rejected at its declaration gets that
  declaration's error (no "unknown function `F`").
- **Duplicates (A36):** differing duplicate `unit`/`rate` declarations are `duplicate-name`
  at the name, rates shown as display (`1.08 USD`), hint naming the first line; identical
  duplicates stay allowed (§6.5). `select` naming a column twice is `duplicate-name`.
- **Static column check (N4, D13):** a column name after `.`, `sort by` or `select` on a
  **known shape** is checked without evaluating: static `ref` ("no column `qtty` in
  `items`", hint `qty`), also in untaken branches, and it **wins at the point of reading**
  like `unknown-name` (`IFERROR(SUM(items.qtty), 0)` is `!ref` in `get`). Known shapes,
  normative and exhaustive: a declared table; a name whose formula is a known shape;
  `where`/`sort by`/`limit`/`select` of a known shape; its rows `t[i]`/`t[pred]`. Nothing
  else. A missing column found only when evaluating stays catchable `ref`.
- **`set` (C31, D10):** `--get` takes one value per flag, repeatable, and accepts what `get`
  accepts; an assignment splits at its first `=` outside strings and brackets that isn't
  part of `==`, `!=`, `<=`, `>=`; `t[1].b==5` is refused (`usage`) with the hint
  "to write an override, write `t[1].b= =5`". §14.1 synopsis `[--get name]…`.

## Tasks

### Task 1: lexical rules
**Files:** `src/lexer.rs`, `src/num.rs`, `tests/cli.rs`, `SPEC.md` (§4.4)
**Acceptance criteria:**
- [ ] `vinex eval '$5'`, `'5 $'`, `'¥5'` → exit 1, `parse` at the symbol with the
      currency-symbol message — case 20
- [ ] `vinex eval '"a\qb"'` → `parse` at 1:3 "unknown escape"; `1__2`, `1_`, `1._5` →
      `parse` "invalid number" — case 21
- [ ] `x = 2026-02-29` → `parse` at 2:5 (guard) — case 16

### Task 2: continuation (D7)
**Files:** `src/doc.rs` (`continuation`), `src/util.rs`, `tests/cli.rs`, `SPEC.md` (§4.5)
**Acceptance criteria:**
- [ ] `a = SUM(1, 2` / blank / `b = 10` / `c = b * 2` → `check`: exactly one error, `parse`
      "unclosed `(`" at 2:8; `get c` → `20` — case 18
- [ ] `l = [` / `  1,` / blank / `  2` / `]` → `[1, 2]`; `g =` / `    1` / blank /
      `    + 2` → `3`, `check` ok; `x = (1 +` / `# note` / `2` / `)` → `3`, `check` ok —
      case 19

### Task 3: pragma
**Files:** `src/doc.rs` (`is_pragma`, pragma handling), `src/report.rs`, `src/markdown.rs`,
`tests/cli.rs`, `SPEC.md` (§4.1)
**Acceptance criteria:**
- [ ] `# vinex 0.2` / `x = 1` and `# My model` / `# vinex 0.2` / `x = 1` → `check` exit 1,
      `parse` at 1:1 and 2:1; `calc` leaves both byte-identical — case 23
- [ ] `# My model` / `# vinex 0.1` / `x = 1` → `warning[pragma]` at 2:1, `calc` inserts
      nothing; two blank lines then `# vinex 0.1` → no warning; a `.md` whose shared block
      starts `# vinex 0.2` → `parse` there, block not evaluated — case 24

### Task 4: declarations, names and duplicates
**Files:** `src/doc.rs`, `src/units.rs` (duplicate codes, rate display), `src/resolve.rs`
(calls to rejected functions), `tests/cli.rs`, `SPEC.md` (§4.3, §6.2, §6.3, §12.1)
**Acceptance criteria:**
- [ ] `unit table`; a column `and`; `fn h(true) = 1`; `fn g(x y) = x` → `parse` at the word
      — case 22
- [ ] `table sales-2026` / `| a |` / `| 1 |` → `parse` at 2:7 — case 25
- [ ] `unit dozen = 12` / `unit dozen = 13` → `duplicate-name` at 3:6, hint naming line 2;
      `rate EUR = 1.08 USD` / `rate EUR = 1.10 USD` → message shows `1.08 USD`; the same
      rate twice → ok — case 26
- [ ] `fn f(a a) = a` / `r = f(1, 2)` → `r` is the `duplicate-name` error — case 30

### Task 5: table operators in arguments, `select` duplicates, static columns
**Files:** `src/parser.rs`, `src/resolve.rs`, `src/eval.rs` (static `ref` wins at reading),
`tests/cli.rs`, `SPEC.md` (§9.6, §12.1 known shapes, §12.2, Appendix A `args`)
**Acceptance criteria:**
- [ ] A12's file (`t` with `a`, `b`; `n = 2`; `y = ROWS(t sort by a desc, n)`;
      `z = IF(true, t select a, b)`) → `y`: `error[arg]` "ROWS takes 1 argument(s), got 2"
      at 7:5; `z`: columns `["a"]` — case 17
- [ ] `x = t select plan, plan` → `duplicate-name` at the second `plan` — case 27
- [ ] `items` (`name`, `qty`); `a = IF(false, SUM(items.qtty), 1)` and the `sort by` /
      `select` forms → `check` exit 1, static `ref` at the column, hint `qty`; `get a` → `1`;
      `b = IFERROR(SUM(items.qtty), 0)` → `get b` → `!ref`, exit 1 — case 28

### Task 6: `set` argument parsing
**Files:** `src/main.rs`, `tests/cli.rs`, `SPEC.md` (§14.1)
**Acceptance criteria:**
- [ ] `vinex set examples/pricing.vx --get ltv churn=3%/month` → `ltv = 966.67 USD    (was
      725 USD)`; `set examples/pricing.vx churn=3%/month --get 'ltv * 2'` →
      `ltv * 2 = 1,933.33 USD    (was 1,450 USD)`; `set f.vx 't[k == "a=b"].v=5'` sets the
      cell; `set f.vx 't[1].b==5'` → exit 2, `usage`, hint with `= =5` — case 29

## Adversarial inputs to time (release; Notes, not assertions)
- An unclosed `(` on line 2 of a 10 MB file (one error, linear time).
- A 10 MB file of indented continuation lines separated by blank lines.
- 100,000 declarations; 100,000 `items.col` references to known and unknown columns.

## Noise check
Re-run the §6 noise checks for this phase's rules on the implementation (unknown escapes,
`_`, pragma, parameters without commas, keyword unit names, reserved columns/parameters,
blank lines in brackets) over SPEC.md, README.md, `examples/` and the fuzz corpora; SPEC,
README and examples must have 0 hits; report corpus counts against §6's.

## Differential check
Pre-phase vs phase build over the same inputs (`check --json`, `get` of every top-level
name, `calc -`). Expected classes: the new errors above; continuation changes (indented
lines after blank lines join; unclosed brackets stop at the next declaration); `set --get`
parsing. Everything else unchanged.

## Phase acceptance
- [ ] cases 16–30 delivered
- [ ] gates green; SPEC §4.1, §4.3, §4.4, §4.5, §6.2, §6.3, §9.6, §12.1, §12.2, §14.1,
      Appendix A updated
- [ ] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)
