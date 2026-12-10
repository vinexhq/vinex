# Phase 7: Values, blanks, errors and display

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** e4de31d..562c09d (38d713a, ddfd81a, f290e60: display; 1422927, 8747934,
  13eb652, aec1209, b5382bf: errors, blanks, lists, percent hint; 562c09d: milestone close)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §8.2, §9.6, §9.7, §11.2, §12.1 table, §12.2, §14.4)
- src/value.rs (`shown`, `small`, `held_error`, `list_errors`), src/num.rs (`round_scaled`,
  `scientific`), src/eval.rs (argument error/blank checks, `SWITCH`, `XLOOKUP`, `to`, `&`
  with a table, `row_error`/`blank_in_condition`), src/functions.rs (`SEE_ERRORS`,
  `SEE_BLANKS`, `AVERAGE` hint, `xlookup`), src/ops.rs (`lookup_key`, `matches`,
  `blank == blank`, `sort_keys`), src/report.rs (lists in exit code), src/main.rs
  (`shown_errors` for lists), src/ast.rs (`comparison_at`) (modified)
- tests/cli.rs, tests/contract.rs (`PENDING` emptied; case 60 changed) (modified)
- scripts/perf.py, README.md, plans/m3a-language-core.md,
  plans/m3a-language-core/phase-07-values-and-display.md (modified)

## Gates
- [x] `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md`
  at 562c09d: all test binaries pass (lib 302, cli 152, contract, safety, …), clippy and fmt
  clean, `SPEC.md: ok`.
- [x] `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`: clean.
- [x] Intermediate commits 8747934, 13eb652, aec1209 (the ones the notes say were red): clippy
  clean and tests green at each.

## What was tried (debug and release builds; pre-phase = e4de31d in a temporary worktree)
- **Display differential:** 5 seeds × 3,000–4,000 random values (decimals with 1–12 digits
  and exponents −30…30, fractions scaled by 10^±6/7/20/21, runs of nines next to rounding
  boundaries; plain, USD, JPY, BHD, km, USD/kWh, EUR/h, `to %`, `to ‰`, negatives), `calc`
  old vs new. ~3,500 annotations differ; every one is scientific form or the small-value
  rule (old shows 0 or one significant digit). The 5 values that didn't classify at first
  are `0.0984 EUR/h`-style small amounts (old `0.10`). Hand-checked: 0.995, 2.005 USD,
  ±0.005 USD, 0.0049999 USD, 0.09995/0.099949 USD, 9.9995e-7, 9.999995e-7, 999,999.5,
  10^21 − 10^-5, −0 and `0 - 0`, 5.5/1.234/9.996/0.5 JPY, 0.0123/0.00123/0.0015 BHD,
  `0.0009995 to %`, `1e-9 to %`, 10^±10000, `3*10^-10000`, `2^30000`, `1e9999 to %`.
- **Round trip:** every annotation of a 4,000-value file re-read as a literal
  (`IFERROR(<annotation>, 0)`): 1,829/1,834 identical, 5 change form (F4). Scientific forms
  with `%`, `‰`, `USD/kWh`, `3e-10000`, `1e10001%` read back as data cells.
- **JSON:** `display` equals text output on 300 random values; `check`/`calc`/`get`/`eval`
  outputs for every scenario below validate against `schema/v1.json` (`$defs/<command>`,
  Python `jsonschema`, Draft 2020-12).
- **Blanks:** every aggregate given a blank directly, `IF`/`IFS`/`NOT`/`AND`/`OR`/`ROUND`/
  `TEXT`/`DATE`/`TEXTJOIN`/`ROWS`/`FIRST` with a blank, `x ?? 3`, `IFERROR`/`IFNA` of a
  blank, `SWITCH`/`XLOOKUP` with blank keys and candidates, comparisons, `to`, Excel-mode
  grids.
- **Errors:** `COUNT(1, 1/0)`, `COUNTA`, `COUNTBLANK(1/0)`, IS* functions, arity vs error,
  `"a" & [1, [2, [3, 1/0]]]`, `CONCAT`/`TEXTJOIN` of nested lists, `"a" & t`, `& t[2]`,
  `& t.b`, `& [t]`, `sort by` with error and blank cells (one and several keys, filtered
  tables), cause frames through cells and values, lists holding errors in `check`/`get`, DAG
  lists (`fn f(x) = [x, x]` nested 10–60 deep), conditions with blank cells in `.vx`,
  Markdown and function bodies, multi-line and parenthesised conditions.
- **Mutation testing** (temporary worktree): see F6.
- **Timing (release):** 50,000 magnitudes near 10^±9900: 1.14 s text, 2.13 s JSON (as
  claimed). `& L` per row: F1.

## Checklist
- [x] Delivers what the phase file asks for (cases 58–64 pass; `PENDING` empty)
- [ ] TDD compliance — several behaviours have no test that can fail (F6)
- [ ] Matches SPEC.md — §11.2 boundary (F4), §8.2 MEDIAN (F5), §10.2 Excel results (F3)
- [ ] Edge cases — rounding at the scientific switch points (F4), parenthesised and
      multi-line conditions (F2)
- [ ] Errors: right code, location and hint — wrong column named (F1b), invalid hints (F2)
- [ ] No quadratic paths — `&`/`CONCAT` rescans whole lists per call, outside the step
      budget (F1)

## Findings

### F1 — blocker: text from a list rescans every item on every call, outside `--max-steps`
- **Where:** `src/value.rs` `held_error` (called by `to_text_around` for `&`, `CONCAT`,
  `TEXTJOIN`); `src/eval.rs` `concat` charges no work.
- **Scenario:** `L = [1, 1, …]` (1,000,000 items), table of 10,000 rows with computed column
  `s = TEXT(a, "0") & L`, `n = COUNTA(t.s)`. `vinex get amp2.vx n` (release): pre-phase
  **0.65 s**, phase **35 s**. `--max-steps 100000000` doesn't stop it (35 s, exit 0); only
  `--timeout` does. 2,000 rows × 100,000 items: 0.11 s → 0.79 s, so it grows as
  rows × list size. `CONCAT([L])` has the same problem: `work()` counts the outer list's
  1 item, not the 1,000,000 that `held_error` walks.
- **Expected:** the step budget bounds every walk over user data (§14.6). Repeated text of
  the same list shouldn't cost its full size each time.
- **Fix:** cache "holds an error" per list (`Rc` address → `Option<Value>`, valid while the
  list lives) in the evaluator so each list is walked once, **and/or** charge the walked
  item count to `limits::step` (with `self.stop` on overrun) in `concat` and in the
  `CONCAT`/`TEXTJOIN` paths. Add a perf.py case (10,000 rows × `& L`).

### F1b — should-fix: the blank-condition message names a column that isn't blank
- **Where:** `src/eval.rs` `blank_in_condition`: it picks the first side that is a column
  name and never checks which side was blank.
- **Scenario:** table `| r | s |` with rows `EU | EU` and `US | (blank)`;
  `a = t where r == s` → `row 2: \`r\` is blank: comparison with a blank value`, hint
  `where not ISBLANK(r) and r == s`. Row 2's `r` is `US`; `s` is the blank one, and the
  suggested fix still fails. Also `x = blank`, `w1 = t where r == x` → `row 1: \`r\` is
  blank`, but `r` is `EU` and the blank is `x`.
- **Expected:** name the column whose cell is blank in that row (`s`), or give no column
  when the blank isn't a cell of the rows tested (`x`).
- **Fix:** look up `rows.t`'s cell for row `rows.i` in each candidate column and choose the
  blank one; return `None` when neither is blank. Add both scenarios as tests.

### F2 — should-fix: blank-condition hints that are invalid code or still fail
- **Where:** `src/eval.rs` `blank_in_condition`: it uses `ast[pred].span()`, which doesn't
  include a leading or trailing parenthesis, and only defaults the comparison that failed.
- **Scenarios** (table `r` = `EU`, blank, `US`; hint text as printed):
  - `t where not (r == "US")` → `` `where not ISBLANK(r) and (not (r == "US")` ``, default
    `` `where not ((r ?? "") == "US"` ``: unbalanced parentheses.
  - `t where (r ?? "") == "EU" or r == "US"` → `` `where not ISBLANK(r) and (r ?? "") == "EU" or r == "US")` ``
    and `` `where r ?? "") == "EU" or (r ?? "") == "US"` ``: both unparseable.
  - `t where r == "EU" or r == "US"` → default `` `where (r ?? "") == "EU" or r == "US"` ``;
    pasting it gives the same `blank` error for row 2 (`r == "US"` still meets the blank).
  - `t where n > 0 and\n  r == "EU"` (continued line) → the hint shows
    `` `where n > 0 and\u{a}  r == "EU"` ``.
- **Expected:** every hint pastes back as a valid condition that doesn't fail on that row.
- **Fix:** slice the condition from the `where`/`[` keyword's end to the expression's real
  end (or fix the parser so a `Not`/`Bin` span covers its parentheses); replace every
  occurrence of the column in the default form, not just the failing one; collapse
  whitespace runs to one space. Test each scenario by re-checking the file with the hint
  pasted in.

### F3 — should-fix: Excel mode no longer gives Excel's `COUNT`/`COUNTA` results
- **Where:** `src/eval.rs` generic argument check (`SEE_ERRORS` applies in Excel mode).
- **Scenario:** `grid g` with `A1: 5`, `A2: = 1/0`, `B1: = COUNT(A1, A2)`,
  `B2: = COUNTA(A1, A2)`, `B6: = IFERROR(COUNT(A1, A2), "e")`. Pre-phase `1`, `2`, `1`
  (Excel's results: COUNT ignores error references, COUNTA counts them). Now `!div-zero`,
  `!div-zero`, `"e"`. §10.2 promises Excel's results in grids and `excel` tables, and the
  phase's differential didn't list this class. (Outside Excel mode, `COUNT(1, 1/0)` →
  `div-zero` is what §12.2 now says, so that part is consistent.)
- **Fix:** in Excel mode let `COUNT`, `COUNTA` and `COUNTBLANK` see error arguments (count
  them as Excel does), with a grid test. Or, if the deviation is intended, put it in §10.2
  and the deviation list for the human.

### F4 — should-fix: the scientific switch is decided before rounding, so the boundaries aren't idempotent
- **Where:** `src/value.rs` `shown` (`!(SCI_BELOW..SCI_FROM).contains(&e)` on the exact
  value's exponent).
- **Scenarios:** `10^21 - 1/100000` → `1,000,000,000,000,000,000,000` (a 22-digit plain
  number ≥ 10²¹), but `10^21` → `1e21`. `999999999999999999999.999 USD` →
  `1,000,000,000,000,000,000,000 USD`. `0.00000099999999` → `1e-6` and `9.996e-7 USD` →
  `1e-6 USD`, but `1e-6` → `0.000001` (§11.2: "`0.000001` is plain"). In the round-trip
  run, 5 of 1,834 annotations changed form when re-read (`1e-6%` → `0.000001%`).
- **Expected:** §11.2 talks about the *shown* number. Its rounded magnitude decides the form,
  as deviation 7 already does for the small-value rule (`0.09996 USD` → `0.10 USD`).
- **Fix:** after rounding to the digits the plain form would show, recompute the exponent:
  `10^21` after rounding → scientific; a scientific result that rounds to `1e-6` → plain
  `0.000001`. Unit-test `10^21 - 10^-5`, `1e-6 - 1e-14` and `9.996e-7 USD`.

### F5 — should-fix: `MEDIAN` of an even number of percents drops the hint, against the new §8.2
- **Where:** `src/functions.rs` `MEDIAN` (even branch: `add` then `mul` by 1/2 drops the
  hint).
- **Scenario:** `MEDIAN(5%, 10%)` → `0.075`; `MEDIAN(5%, 10%, 20%)` → `10%`;
  `AVERAGE(5%, 10%)` → `7.5%`. §8.2 (written in this phase) lists `MEDIAN` among the
  functions that keep the hint, and the mean of the two middle values is "a mean of them".
  Deviation 8 says `AVERAGE` was "the one listed function breaking it"; that isn't true.
- **Fix:** carry the sum's hint as `AVERAGE` does (`m.hint = s.hint`); test both parities.

### F6 — should-fix: exemptions with no test that can fail (TDD)
- **Where:** `src/functions.rs` `SEE_ERRORS`, `SEE_BLANKS`; `src/eval.rs` `!ctx.excel` guard.
- **Scenario (mutations, full `cargo test` green after each):**
  1. `SEE_ERRORS = ["ISERROR", "ISBLANK"]` (so `ISNUMBER(1/0)` and `ISTEXT(1/0)` become
     `div-zero`): all tests pass.
  2. `COUNTA`, `AVERAGE`, `MEDIAN` removed from `SEE_BLANKS` (`COUNTA(blank, 1)`,
     `AVERAGE(blank, 2)`, `MEDIAN(blank, 3)` become `blank` errors, against §9.7): all tests
     pass.
  3. `if !ctx.excel` → `if true` in the blank-argument check (`LEN(A3)` of a blank grid cell
     becomes a `blank` error in Excel mode): all tests pass.
  (Mutating `ops::matches` to let blank candidates match *is* caught, by the CLI test and the
  SPEC example.)
- **Fix:** add a test per exempt function for both lists (table-driven), and one grid test
  for blank arguments in Excel mode.

### F7 — should-fix: a table cell holding a list with an error passes `check` but fails `get`
- **Where:** `src/report.rs` (only top-level values' lists), `src/main.rs` `shown_errors`
  (a table's cells are tested with `is_error()` only).
- **Scenario:** `table t` `| a | c |`, rows `1 | = [a, 1/a]` and `0 | = [a, 1/a]`.
  `vinex check` → `ok`, exit 0. `vinex get l2.vx t` prints `[0, !div-zero]` with exit 0.
  `vinex get l2.vx 't[2].c'` → exit 1, `affects: t[2].c[2]`. One file gives three answers
  about the same error. §14.4 now says a list holding an error "counts like a table holding
  an error cell", and `get` fails for "a table, row or list holding one".
- **Fix:** run `list_errors` on list-valued cells too (name `t[2].c[2]`) in `analyze` and in
  `shown_errors` for tables and rows. If the design's "top-level" restriction is meant,
  §14.4 should say so and `get t` should still agree with `get t[2].c`.

### F8 — should-fix: deviation 5 drops names that a linear scheme could keep
- **Where:** `src/report.rs`, `src/value.rs` `list_errors` (`skip`, `walked`).
- **Scenario:** `x = [1, LEN(blank)]`, `y = [x]`, `z = [[2, 1/0], x]`,
  `w = IF(true, z, 0)`. `check --json`: `blank` names `["x[2]"]`; `div-zero` names
  `["z[1][2]"]`. `y`, `z` (for `x`'s error) and `w` aren't named, though
  `get y w` lists `y[1][2], w[2][2]` and `w[1][2]`. For scalars, `b = 1/0`, `c = b + 1`
  names `b, c`. The design says check's `names` are complete. The reason given (300,000
  values holding each other) doesn't require dropping them: naming each holding value once,
  with the path up to the shared list (`y[1]`, `w`), costs one name per holder.
- **Fix:** add the holder's name (path to the shared list) instead of skipping it; or keep
  the deviation, but it needs the human's explicit sign-off since it weakens a design
  contract.

### F9 — nit: an error argument beats a wrong argument count only for some built-ins
- **Scenario:** `ABS(1/0, 2)` → `div-zero` at `1:5` (the `1/0`); `LEN("a", 1/0)` →
  `div-zero`; `IFERROR(1/0, 2, 3)` → `arg` "IFERROR takes 2 argument(s), got 3". A wrong
  count is a mistake in the formula itself. Hiding it behind the argument's error sends
  the user to fix the `1/0` first, then shows a second error. Deviation 9 lets an internal
  detail (where the count is checked) decide user-visible behaviour.
- **Fix:** check arity before the generic error/blank checks (an arity table, or a dry
  `ar()` pass).

### F10 — nit: text functions still make text of a table, unlike `&`
- **Scenario:** with `t` holding a `div-zero` cell: `UPPER(t)` → `"TABLE (2 ROWS)"`,
  `LEN(t)` → `14`, while `"a" & t` → `type` "cannot join a table to text". §9.6 says other
  functions that take a table read all of its cells, so `UPPER(t)` should at least surface
  the error. This is older behaviour, but the phase changed the rule next to it.
- **Fix:** make text arguments that are tables a `type` error, as for `&` (or list it for
  M3b).

### F11 — nit: §8.2's "every numeric argument is a percent" isn't what MIN/MAX/MEDIAN/FIRST do
- **Scenario:** `MIN(5%, 1)` → `5%`; `MEDIAN(1, 5%, 10%)` → `10%`. The new §8.2 text says
  the hint is kept only when every numeric argument is a percent. Per-function work belongs
  to M3b's B-N1, but §8.2 now states a rule the code breaks. Note it in the spec (or the
  M3b plan) so the conformance gap is on record.

### F12 — nit: Excel mode changed lookup matching of blank cells without saying so
- **Scenario:** grid with `A3`, `A4` empty: `XLOOKUP(0, A3:A4, A1:A2, "none")` and
  `XLOOKUP("", A3:A4, A1:A2, "none")`: pre-phase `5`, now `"none"`. `ops::matches` skips
  blank candidates in both modes, but §9.7 states the rule only "outside Excel mode". This
  may well be closer to Excel (whose lookups don't match empty cells with `0`/`""`), but
  §10.2 should say it and a grid test should pin it.

### F13 — nit: misplaced doc comment, stale notes
- `src/value.rs:857`: the `/// Text for & concatenation …` lines now sit above `held_error`,
  so `held_error`'s rustdoc starts with them and `to_text` has none.
- Phase notes, "Commits": they say 81e9639, a9ac9e2 and 35badb5 were left red and that there
  was "no history rewriting". The reflog shows the branch was rebased onto e4de31d: those
  SHAs aren't on the branch, and the commits that replace them (8747934, 13eb652, aec1209)
  are green. Update the notes.

### Judged correct
- **Case 60's change:** `t sort by b` is located at `b`'s formula (line 3, col 11) with
  `cause` `[{"kind": "cell", "name": "t[2].b", "line": 6, "col": 7}]`. `eval t[2].b`,
  `LEN(t.b)`, `"a" & t[2]` and `XLOOKUP(t[2].b, …)` locate the same way. That is D1 ("where
  it started", cell frame in `cause`), and the new assertion checks more than the old one.
  No bug hidden.
- The display rewrite matches the old build everywhere outside the two intended classes
  (random differential above). There's no `-0`. JPY/BHD minor units, half-away rounding and
  10^±10000 behave as specified, and JSON `display` agrees with text.

## Resolution

Every fix started from a failing test (or, for F6 and F12, a test shown failing with the
code broken), and each commit is green on its own (gates re-run per commit in a temporary
worktree).

- **F1 (blocker): fixed in c66c6fc.** The first error a shared list holds is remembered per
  list (address, depth and tables around it, with a weak reference so the address isn't
  reused), and every item looked at is counted as a step. Release timings for 10,000 rows
  of `TEXT(a, "0") & L`, `L` 1,000,000 items: 1.03 s pre-phase (2060b1a), 35.3 s at 562c09d,
  1.03 s after. `text_made_from_a_list_counts_its_items_against_max_steps` pins the step
  count (`&`, `CONCAT([L])`, `COUNT`); `scripts/perf.py` enforces `textlist.vx` (3 s ceiling,
  0.66 s).
- **F1b: fixed in 06ba574.** The message names the side whose cell in that row is blank,
  and no column when the blank isn't a cell of the rows tested (`t where r == x`, `x` blank).
- **F2: fixed in 0035f9d.** The hints take the condition with the parentheses its span
  leaves out, on one line (comments dropped, whitespace collapsed); the default form gives
  every reading of the column a default except under `??`. Both hints parse and hold, and
  the test re-runs them.
- **F3: fixed in b52c39d.** In grids and `excel` tables, `COUNT` skips an error argument,
  `COUNTA` counts it and `COUNTBLANK` doesn't, as before the phase and as in Excel; other
  functions return the error. SPEC §10.2, §12.2.
- **F4: fixed in 10a2e74.** The scientific form is decided from the rounded number at the
  two boundary exponents. The test re-reads every shown value (`1e21`, `-1e21`,
  `1e21 USD`, `999,999,999,999,999,999,999.4`, `0.000001`, `0.000001 USD`, `0.000001%`,
  `9.99999e-7`) and checks it displays as itself. SPEC §11.2.
- **F5, F11: fixed in 5104199.** `MEDIAN` keeps the percent for either count; `MIN`, `MAX`
  and `MEDIAN` keep it only when every number they read is a percent (`MIN(5%, 1)` is
  `0.05`, `MEDIAN(1, 5%, 10%)` is `0.1`). §8.2 now separates the aggregates (all numbers
  percent) from functions that change or pick one value (`ABS`, `ROUND`, `FIRST`, `LAST`,
  `XLOOKUP`, `IF`: that value's hint), which is what they do. Deviation 8 rewritten.
- **F6: fixed in aa3d6af.** One case per function in `SEE_ERRORS` and `SEE_BLANKS`, and a
  grid test for blank arguments in Excel mode (`LEN(A3)`, `A3 & "x"`). Each of the 18
  exemptions (4 + 13 + the `!ctx.excel` guard) was removed in turn; the tests failed every
  time.
- **F7: fixed in 1e0c7ab.** `check` looks through lists in table and grid cells, and
  `get` of a table or row through its list cells: `check`, `get t`, `get t[2]` and
  `get t[2].c` all exit 1 naming `t[2].c[2]`; `g.A1[2]` for a grid cell. SPEC §14.4.
- **F8: fixed in a235e83 (perf case 06da09b).** The `skip` set is gone. Each list is still
  looked through once; any other value holding it is named once, by the path to it (`y[1]`,
  `z[2]`, `w`), under the shallowest error the list holds. Naming every holder under every
  error the list holds was tried first: 300 values each holding a 100,000-error list ran
  out of memory (3·10⁷ names). Named once, that file checks in 0.71 s, the same as before,
  and `scripts/perf.py` enforces it (`holders.vx`, 3 s). The review's scenario now gives
  `blank` → `x[2], y[1], z[2]` and `div-zero` → `z[1][2], w`. Deviation 5 withdrawn;
  SPEC §14.4 and design §10 updated.
- **F9: fixed in 7e0b7c7.** The counts of the built-ins that evaluate all their arguments
  are in one table (`functions::arity_of`), checked before any argument is evaluated, as
  `IF` and `IFERROR` already were: `ABS(1/0, 2)`, `LEN("a", 1/0)` and `LEN(blank, 1)` are
  `arg`. Deviation 9 withdrawn; SPEC §12.2. The differential against 562c09d shows only
  this class (5 fuzz-corpus files whose `arg` error was hidden behind another).
- **F10: fixed in bc41e52.** A table where a text function takes text is a `type` error
  ("cannot make text of a table", with `&`'s `TEXTJOIN` hint): `UPPER(t)`, `LEN(t)`,
  `LEFT(t, 2)`, `CONCAT([t])`. `CONCAT` and `TEXTJOIN` still read a table argument's cells.
  SPEC §9.6.
- **F12: fixed in 17addff.** §10.2 says Excel-mode lookups never match an empty cell (a
  blank key or `SWITCH` subject is `0` or `""`); a grid test pins both `XLOOKUP` cases and
  failed with the Excel-mode skip removed.
- **F13: fixed in c66c6fc (doc comment) and f104f54 (notes).** The Commits paragraph cites
  8747934, 13eb652 and aec1209, with no claim about history, and lists the fix commits;
  the notes add the F1 and F8 timings.

Differential, 562c09d vs the fixes (`calc --json` over SPEC.md, README.md, `examples/` and
the `calc`, `document` and `markdown` fuzz corpora, 35,690 inputs): 6 differ, SPEC.md
(the old build computes the new §8.2 examples the old way) and 5 corpus files now
reporting their wrong argument count (F9). No other change.

Gates at 06da09b: `cargo test` (487 tests), clippy (host and `x86_64-pc-windows-msvc`), fmt
and `calc --check SPEC.md` pass; test, clippy, fmt and `calc --check` also pass at each of
c66c6fc..06da09b on its own. `scripts/perf.py --enforce aarch64-apple-darwin`: every case
within its limit. Fuzz, 60 s each: `calc` 15,034 runs, `document` 15,519 runs, no crash,
no timeout.

## Fix re-review (2026-12-10)

- **Reviewer:** same adversarial reviewer agent (Claude Opus 5.5), scoped to `git diff 559bd59..deb3b45`
- **Gates at deb3b45:** `cargo test` (all binaries, 0 failed), clippy, fmt, `calc --check SPEC.md`: pass.

| Finding | Status | What was checked |
|---|---|---|
| F1 (blocker) | **Fixed** | Release, 10,000 rows of `TEXT(a, "0") & L` with `L` = 1,000,000 items: 35 s → **1.23 s** (0.66 s user). `--max-steps` now counts the walk: 500,000 and 1,500,000 stop it with `error[resource]`, 3,000,000 completes; a single `"a" & L` stops at 900,000 and 1,100,000 steps. The cache gives correct per-row results: 700 rows of `"x" & [a, 1/MOD(a, 7)]` → exactly 100 error rows, and nested `[[a], [1/MOD(a, 5)]]` → 140. No stale entries from reused addresses. |
| F1b | Fixed | `t where r == s` (with `s` blank) → "`s` is blank", hint `where r == (s ?? …)`. `t where r == x` (with top-level `x` blank) → no column named, generic hint. |
| F2 | Fixed | Every earlier scenario gives balanced hints that hold: `not (…)`, a leading `(r ?? "") …`, `or` with two readings (both defaulted), and multi-line (collapsed to one line, no `\u{a}`). Also tried: a string literal equal to the column name (`r == "r"`: the literal is untouched), a column that is a prefix of another (`r`/`region`: only `r` is defaulted), a trailing comment, a continued line with a comment, and conditions that short-circuit past the blank (no error). |
| F3 | Fixed | Grid: `COUNT(A1, A2)` = 1, `COUNTA` = 2, `IFERROR(COUNT(…))` = 1, `COUNT(1, 1/0)` = 1 in the grid. Outside Excel mode `COUNT(1, 1/0)` is still `div-zero` (§12.2). |
| F4 | Fixed | Each of the 16 boundary values reads back as itself (`10^21 - 10^-5` → `1e21`, `999…999.999 USD` → `1e21 USD`, `999…999.5` stays plain, `0.00000099999999` → `0.000001`, `9.996e-7 USD` → `0.000001 USD`, `9.9999949e-7` → `9.99999e-7`, negatives, `9999995e15` → `1e22`, percent and per mille). The random round trip (seed 5, 1,834 annotations): **0** change form (was 5). |
| F5, F11 | Fixed | `MEDIAN(5%, 10%)` = 7.5%, `MIN(5%, 1)` = 0.05, `MEDIAN(1, 5%, 10%)` = 0.1. `MAX([5%, 10%])`, `AVERAGE`, `SUM`, `ABS`, `FIRST` and `IF` keep the hint. |
| F6 | Accepted | Mutation evidence is reported by the implementer (all 18 exemptions removed in turn). Not re-run, per the scope. |
| F7 | Fixed | `check l2.vx` fails. `get t`, `get t[2]` and `get t[2].c` all exit 1 with `affects: t[2].c[2]`; `get t[1]` exits 0. A grid cell `A1: = [1, 1/0]` fails `check`. JSON validates against `$defs/check` and `$defs/get`. |
| F8 | Fixed | No false names, no missing holders: `blank` → `x[2], y[1], z[2]`, `div-zero` → `z[1][2], w`. In `l.vx`, `ok`, `y[1]`, `y[2]` and `z[1]` (through `y`) are named. In `h.vx`, `c = [b, a]` → `c[1], c[2]`, `d`, `e[1][1]`, and `f = [1, 2]` isn't named. Each holder is named only under the shallowest (first) error, as SPEC §14.4 now says, so in `check` a holder of `a = [1/0, LEN(blank)]` isn't listed under `blank`; `get` lists both. 300 holders of a 100,000-error list: 0.62 s user, 1.24 s real. |
| F9 | Fixed | The count wins: `ABS(1/0, 2)`, `LEN("a", 1/0)`, `LEN(blank, 1)`, `PI(1/0)`, `ROUND(1.25, 1, 2)` and `XLOOKUP(1/0, [1], [2], 3, 4)` → `arg`. Laziness is intact: `IF(false, LEN("a","b"), 1)` = 1, `IF(true, 1, LEN(…))` = 1, `IFERROR(1, LEN("a","b"))` = 1, `IFERROR(LEN("a","b"), 7)` = 7, `ISERROR(LEN("a","b"))` = true, and the same for `SWITCH`/`IFS`/`XLOOKUP` default arms with a bad count = their chosen value. `arity_of` agrees with every internal `ar(lo, hi)` found by a scan of `functions.rs`. |
| F10 | Fixed | `UPPER(t)`, `LEN(t)`, `LEFT(t, 2)` and `CONCAT([t])` → `type` "cannot make text of a table". `CONCAT(t)` and `TEXTJOIN(",", true, t)` still read the cells (`div-zero`). `ISTEXT(t)` = false, `ROWS(t)` = 2. |
| F12 | Fixed | §10.2 states the rule. Grid `XLOOKUP(0 / "", empty cells, …)` → `"none"`. |
| F13 | Fixed | The doc comment now sits on `to_text`; the notes cite the rebased commits. |

No regressions found in the changed lines.

**Verdict: APPROVE.**
