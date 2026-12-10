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
- [x] `vinex eval '$5'`, `'5 $'`, `'¥5'` → exit 1, `parse` at the symbol with the
      currency-symbol message — case 20
- [x] `vinex eval '"a\qb"'` → `parse` at 1:3 "unknown escape"; `1__2`, `1_`, `1._5` →
      `parse` "invalid number" — case 21
- [x] `x = 2026-02-29` → `parse` at 2:5 (guard) — case 16

### Task 2: continuation (D7)
**Files:** `src/doc.rs` (`continuation`), `src/util.rs`, `tests/cli.rs`, `SPEC.md` (§4.5)
**Acceptance criteria:**
- [x] `a = SUM(1, 2` / blank / `b = 10` / `c = b * 2` → `check`: exactly one error, `parse`
      "unclosed `(`" at 2:8; `get c` → `20` — case 18
- [x] `l = [` / `  1,` / blank / `  2` / `]` → `[1, 2]`; `g =` / `    1` / blank /
      `    + 2` → `3`, `check` ok; `x = (1 +` / `# note` / `2` / `)` → `3`, `check` ok —
      case 19

### Task 3: pragma
**Files:** `src/doc.rs` (`is_pragma`, pragma handling), `src/report.rs`, `src/markdown.rs`,
`tests/cli.rs`, `SPEC.md` (§4.1)
**Acceptance criteria:**
- [x] `# vinex 0.2` / `x = 1` and `# My model` / `# vinex 0.2` / `x = 1` → `check` exit 1,
      `parse` at 1:1 and 2:1; `calc` leaves both byte-identical — case 23
- [x] `# My model` / `# vinex 0.1` / `x = 1` → `warning[pragma]` at 2:1, `calc` inserts
      nothing; two blank lines then `# vinex 0.1` → no warning; a `.md` whose shared block
      starts `# vinex 0.2` → `parse` there, block not evaluated — case 24

### Task 4: declarations, names and duplicates
**Files:** `src/doc.rs`, `src/units.rs` (duplicate codes, rate display), `src/resolve.rs`
(calls to rejected functions), `tests/cli.rs`, `SPEC.md` (§4.3, §6.2, §6.3, §12.1)
**Acceptance criteria:**
- [x] `unit table`; a column `and`; `fn h(true) = 1`; `fn g(x y) = x` → `parse` at the word
      — case 22
- [x] `table sales-2026` / `| a |` / `| 1 |` → `parse` at 2:7 — case 25
- [x] `unit dozen = 12` / `unit dozen = 13` → `duplicate-name` at 3:6, hint naming line 2;
      `rate EUR = 1.08 USD` / `rate EUR = 1.10 USD` → message shows `1.08 USD`; the same
      rate twice → ok — case 26
- [x] `fn f(a a) = a` / `r = f(1, 2)` → `r` is the `duplicate-name` error — case 30

### Task 5: table operators in arguments, `select` duplicates, static columns
**Files:** `src/parser.rs`, `src/resolve.rs`, `src/eval.rs` (static `ref` wins at reading),
`tests/cli.rs`, `SPEC.md` (§9.6, §12.1 known shapes, §12.2, Appendix A `args`)
**Acceptance criteria:**
- [x] A12's file (`t` with `a`, `b`; `n = 2`; `y = ROWS(t sort by a desc, n)`;
      `z = IF(true, t select a, b)`) → `y`: `error[arg]` "ROWS takes 1 argument(s), got 2"
      at 7:5; `z`: columns `["a"]` — case 17
- [x] `x = t select plan, plan` → `duplicate-name` at the second `plan` — case 27
- [x] `items` (`name`, `qty`); `a = IF(false, SUM(items.qtty), 1)` and the `sort by` /
      `select` forms → `check` exit 1, static `ref` at the column, hint `qty`; `get a` → `1`;
      `b = IFERROR(SUM(items.qtty), 0)` → `get b` → `!ref`, exit 1 — case 28

### Task 6: `set` argument parsing
**Files:** `src/main.rs`, `tests/cli.rs`, `SPEC.md` (§14.1)
**Acceptance criteria:**
- [x] `vinex set examples/pricing.vx --get ltv churn=3%/month` → `ltv = 966.67 USD    (was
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
- [x] cases 16–30 delivered
- [x] gates green; SPEC §4.1, §4.3, §4.4, §4.5, §6.2, §6.3, §9.6, §12.1, §12.2, §14.1,
      Appendix A updated
- [x] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)

### Commits
`fa67d72` lexical rules · `25ec923` continuation (D7) · `93139c1` pragma · `b146f4c` names,
parameters, duplicates · `b50914c` arguments, `select` twice · `89e8d48` static `ref` ·
`328303a` `set` parsing · `f6301f3` indented comment lines (found by the differential run) ·
`39cf70f` `grid:x` panic (found by the document fuzz target).

### Task notes
- **Task 1.** Currency: `$` before a digit, whitespace or the end, and every `Sc` character
  (table of Unicode 18.0 ranges in `lexer.rs`, U+20C1 included). Unknown escape: message
  ``unknown escape `\q` `` (a control or invisible character after `\` is named by code
  point), hint listing the escapes. `_` is checked in `num::parse_decimal_parts`, so it holds
  wherever a number is read (data cells, `VALUE()`, CLI values); the lexer keeps `1._5` one
  number token. Parser hint: "`_` goes only between two digits: `1_000`".
- **Task 2.** `Builder::continuation` implements D7 for values, `fn`, and now `unit`/`rate`
  (`units_and_rates` reads the joined text; errors stay on the first line). "unclosed `(`"
  comes from the parser: an error at the end of the input inside a bracket becomes
  "unclosed `(`"/`[` at the innermost open bracket, hint "close it with `)`".
- **Task 3.** `Builder::version` runs first; a refused file keeps only its `parse` error
  (`Doc::refused`), and `Evaluator::value_by_name`, `eval_text` and `set` answer every
  request with it (`set` doesn't apply or write anything). Markdown: per block.
- **Task 4.** Files: 6 (process exception): the call path of a rejected function is
  `functions::not_provided` (`Doc::rejected_fns`, by upper-case name). Duplicate units and
  rates: `Registry::define`/`add_rate` return `duplicate-name`, `doc.rs` adds the place
  and the first line.
- **Task 5.** Type change: `Node::Sort`/`Node::Select` carry each column's span (ast,
  parser, eval, resolve). Static `ref` is found by `resolve.rs` (`missing_columns`, over the
  §12.1 known shapes; `shape()` now follows `t[i]`/`t[pred]` and makes `select` known only
  over a known shape). Winning at reading: `ErrInfo::wins`; the evaluator looks a missing
  column up in `resolve::static_refs` (computed once per evaluator, on the first missing
  column; per command-line expression for those) and returns that error, which taints like
  `unknown-name`. `report.rs` merges the static and evaluated diagnostic by code.
- **Task 6.** `--get` is a plain repeatable option. `usage` errors now print their hint in
  text too.

### Deviations
User-visible (design silent or design text adjusted):
1. **Case 30 is written `fn f(a, a) = a`**: the design's `fn f(a a)` is now the comma error
   (its own A22 rule), so its expected `duplicate-name` needs the comma. Test-only.
2. **An indented comment line at the top level is a comment** (was "unexpected indentation"
   after a blank line; before D7 it was swallowed by the declaration above). Needed because
   D7 drops trailing comment lines from a declaration. SPEC §4.5.
3. `\` + an invisible character in text (§4.4 used to say "`\` + U+200B is U+200B") is now
   "unknown escape" like any other: the sentence was removed from §4.4.
4. **`select` over a shape that isn't known is no longer known** (D13 is normative): in
   `(f(t) select a) where b > 0`, `b` is resolved as over any unknown table.
5. ~~"this file" in a Markdown block~~: after the review (N9) a Markdown block says "this
   block is written for vinex 0.2".
6. Static `ref` wording: "no column `qtty` in `items`" names the table or value written at
   the root (`in \`v\`` for `v.qtty`); over a `select` there is no "in …" and, with no close
   column, the hint is "the columns are a, b" (first 20).
7. Static `ref` errors also win in command-line expressions (`get f.vx 'IFERROR(items.qtty, 0)'`).
8. `# vinex ....` (no digit after `vinex`) is no longer a version line (the old check took
   any run of digits and dots), so it warns "missing version line". The misplaced warning has
   the hint "move `# vinex 0.1` to the first line"; a malformed one "put other text on a
   comment line of its own".
9. `table`/`grid` followed by a space and anything but `=` is a block (`table 2026` is
   `parse` at `2026`, "`2026` is not a valid table name", hint "a name is letters, digits
   and `_`, and doesn't start with a digit"); `grid:x` is not.
10. A function rejected for clashing with a built-in (`fn abs`) still lets `abs(…)` call the
    built-in; only names that are no built-in get the declaration's error.
11. ~~Duplicate units reported at the earlier line~~: withdrawn after the review (S7):
    the later line in file order is the error, the first applies.
12. `fn g(x y)`: "expected `,` or `)` after the parameter `x`".

### Differential check (pre-phase `0834e35` vs `f6301f3`, release; `39cf70f` only changes `table:`/`grid:` glued to a symbol)
61,047 inputs: SPEC.md, README.md, `examples/`, and **every** file of the six fuzz corpora
(`markdown` as `.md`, the others as `.vx`), each run with `check --json` and `calc -`
(stdout, stderr, exit). 4,667 inputs differ (after `f6301f3`; 4,719 before it). Every one
falls in an expected class:

| Class | Inputs |
|---|---:|
| currency symbol (A30) | 748 |
| unclosed bracket error (D7) | 524 |
| malformed version line (S12) | 510 |
| unknown escape (A31) | 450 |
| static `ref` (N4) | 381 |
| differing duplicate unit/rate (A36) | 244 |
| invalid table/grid name (A21) | 152 |
| parameters without commas (A22) | 129 |
| misplaced `# vinex 0.1` (A44; all Markdown, mutated isolated blocks) | 80 |
| other version (A15) | 46 |
| misplaced `_` (A32) | 14 |
| continuation only (D7): lines with an open bracket now stop at the next declaration, or column-0 lines join | 995 |
| continuation only (D7): blank then indented lines join the declaration above | 597 |
| continuation only (D7): `unit`/`rate` declarations continue | 74 |
| indented comment lines are comments (deviation 2) | 55 |
| a first line `# vinex …` with no digit is no longer a version line | 8 |
| `select` of an unknown shape (deviation 4) | 2 |
| SPEC.md (the pre-phase build disagrees with the new §4.5 example) | 1 |

(An input is counted under each new-rule message it gains; inputs with none were classed by
their shape and spot-checked.) No `calc` output changed without `check` changing; `check`
exit codes changed for 50 inputs: 29 now fail (new rules), 21 now pass (indented comments,
SPEC.md). No timeouts, no crash. Not compared: `get` of every name, `eval`/`set` text.

**Noise check.** SPEC, README, `examples/`: 0 hits for every rule. Corpus files gaining each
error (design §6 in brackets; §6 counted triggers in an instrumented build, this counts new
diagnostics): unknown escape 450 [458]; parameters without commas 129 [100]; keyword unit
name 0 [3]; reserved column/parameter 0 [0]; misplaced pragma 80 [0, all Markdown isolated
blocks with a comment line first]; other or malformed version 556 [904]; `_` 14; currency
symbol 748; blank lines in brackets: unchanged (they continued before and do now).

### Timings (release, Apple M-series; `check`, 2 runs each, pre-phase → phase)

| Shape | before | after |
|---|---|---|
| unclosed `(` on line 2, then 10 MB of declarations (1.1 M) | 0.73 s / 162 MB, 1 error (whole file swallowed) | 1.63–1.66 s / 969 MB, 1 error (stops at line 3; the 1.1 M declarations are read and evaluated) |
| unclosed `(` on line 2, then 10 MB of column-0 `+ 1` lines | 3.20–3.21 s / 737 MB | 3.30 s / 737–741 MB, 1 error |
| missing `)` then 100,000 declarations | 0.11 s / 30 MB | 0.22–0.23 s / 143 MB, 1 error |
| 10 MB of indented lines separated by blank lines | 3.46–3.52 s / 2,276 MB, 1,165,085 errors | 2.67 s / 585 MB, ok (one declaration) |
| 100,000 declarations | 0.40 s / 198 MB | 0.40–0.41 s / 198 MB |
| 100,000 `SUM(items.col)`, half unknown columns | 0.63–0.64 s / 271 MB, 50,000 errors | 0.77 s / 294 MB, 50,000 errors |
| 100,000 `IFERROR(SUM(items.qtty), 0)` | 0.57–0.58 s / 214 MB, ok | 1.28–1.29 s / 411 MB, 100,000 static errors |
| same file, `get r99999` / `get` of 14,286 names `--json` | 0.59 s / 0.61 s | 0.87 s / 0.94 s (one static pass) |

All linear. `scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every case
within its limit.

**Fuzz** (75 s each): lexer 1.5 M runs, expr 54 k, calc 22 k — clean. document found a panic
(`grid:x`, fixed in `39cf70f`), then 23 k runs clean; calc re-run 35 k runs clean.

### After the review (`639a3e6`..`21e50ca`)
Fixes for B1, S1–S7, N1–N6, N9 (see the review's Resolution). User-visible changes beyond the
notes above:
- An indented line that starts a declaration (`name =`, `fn`/`unit`/`rate`/`table`/`grid` and a
  name) or starts with `=` ends the declaration above and is "unexpected indentation".
- An indented `# =>` line after a declaration is now a comment (N8): `calc` writes the
  annotation on the code line and leaves the old line as a comment.
- New warning `ambiguous-select` (S4): a bare column name read as the next argument after a
  `select`/`sort by` list in arguments. 0 hits in SPEC/README/examples and the corpora.
- A quoted data cell with an unknown or malformed escape is a `parse` error (S5).
- Duplicate units: the later line in file order is the error and the first applies (S7);
  duplicate rates are shown as first written (S6).
- `set --rate` on a refused file exits 1 (request `--rate EUR`); "a second version line";
  "this block is written for vinex 0.2" in Markdown.
- `unit`/`rate` followed by something other than a name (`rate% EUR = …`, `rate (`) is read as
  a value declaration ("expected `name = expression`"), no longer skipped in silence.
- Not fixed: N7 (a unit named like another unit's plural) belongs to phase 6 (D11).
