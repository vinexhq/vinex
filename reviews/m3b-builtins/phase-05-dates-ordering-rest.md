# Phase 5: Dates, text ordering and the rest of the library

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 6f5b9e8..4c705ea (df0dc69 and e25805b phase 4 R1/R2, df705a3, d287b6a,
  4a8882e, edbdb11, 09aedbc, 4c705ea)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §5 ordering bullet, §8.4 `DATE` paragraph, §12.1 `domain`, §13.1
  optional arguments, §13.4 whole-number list and "item 1e30", new §13.5)
- src/functions.rs (modified: `WEEKDAY` type, arity 1–2, `not_whole` negative magnitude)
- src/dates.rs (modified: `weekday_from`)
- src/eval.rs (modified: list index "item", `resolve_index` → `Option`)
- tests/builtins.rs (modified: date/bool stated values, coverage guard, oracle tests,
  cases 38 and 40 out of `PENDING`)
- tests/builtins/dates.vx, logic.vx, tables.vx (new); maths.vx, text.vx, finance.vx,
  lookup.vx (modified)
- scripts/oracle.py (modified: dates, comparisons, lists, logic, `XLOOKUP`, `VALUE`,
  `SIGN`, `EXP`, `LN`, `LOG10`, `PI`), scripts/perf.py (two cases)
- plans/m3b-builtins/phase-05-dates-ordering-rest.md,
  reviews/m3b-builtins/phase-04-numbers-lookups-counts.md

## Gates
- [x] `cargo nextest run` (655 passed) + clippy + fmt + `calc --check SPEC.md` +
      `python3 -I scripts/oracle.py --check tests/builtins/` passed at 4c705ea
      (Windows-target clippy and `git rebase --exec` not re-run by the reviewer)
- [x] JSON: every new error and value (`WEEKDAY` domain/arg, `DATE` domain, the "item"
      index errors, `EXP(-100000)`, bools, astral text comparison) run through
      `common::vinex`, which validates against the closed overlay of `schema/v1.json`:
      all valid
- [x] Differential (debug builds of 6f5b9e8 and 4c705ea, `calc - --json` over SPEC.md,
      README.md, `examples/`, HEAD's `tests/builtins/*.vx`): 3 of 10 inputs differ: SPEC.md
      (the §13.5 `WEEKDAY` example), `dates.vx` (the 9 `WEEKDAY` lines with a type: base
      `arg`), `maths.vx` (R1 messages). This matches the phase file. Fuzz corpora not
      re-run.
- [x] Timings (release, aarch64 laptop): `datecols.vx` 4.6 s (claimed 4.2), `sorttext.vx`
      4.0 s (claimed 3.9). Reviewer's own N×M check: 10,000 table cells each
      `SUM(t.w) + k` and `COUNT(t.e) + k` over the 1,000,000-row `WEEKDAY`/`EDATE` table
      take 4.6 s, so nothing is quadratic. 1,000,000 texts drawn from four values
      (`a A b B`) sort in 2.2 s. An excel-table cell sorting 1,000,000 texts takes 3.6 s.
      The `WEEKDAY` file is `resource` under `--max-steps 5000000`, as claimed.

## Checklist
- [x] Delivers what the phase file asks for: cases 37–40 pass, and `WEEKDAY(…, 1.5)` is
      the hinted `arg`. Per-group mutants were not run (deferred by the human, recorded).
- [ ] TDD compliance: the code changes are small and tested. The characterisation
      pipeline has holes that let a vacuous reference through (F2), and the oracle
      encodes wrong rules that would confirm a regression (F1).
- [ ] Matches SPEC.md: `DATE` parts beyond i64 contradict §8.4 (F4). Several `vinex-rule`
      citations cite sections that don't state the rule (F3).
- [x] Edge cases, dates: `WEEKDAY` all 10 types × 12 dates (both range ends, 1582-10-15,
      1900-02-28/03-01) agree with a Python table built from Microsoft's return-type
      table: 120/120. 6,036 random and edge `DATE`/`EDATE`/`EOMONTH`/`DAYS`/`YEAR`/
      `MONTH`/`DAY` cases (month ends, leap days, 1900/2000/2100, ±130,000 months, years
      −50…10,050, days ±4,000,000) agree with `datetime`: 0 differences.
- [x] Edge cases, ordering: outside Excel mode, code point order holds for `<`, `<=`,
      `sort by` asc and desc. `"" < "a"`, U+FFFF < U+1F600 (UTF-8 byte order, not UTF-16),
      `"é" > "z"`, blanks last both ways, mixed kinds `type`. In Excel mode (grid cells and
      an `excel` table's computed column), comparison and `sort by` are lowercase and
      stable (`apple`/`Apple` keep their order). A top-level `sort by` of an `excel` table
      is vinex mode, which is correct: the expression is outside Excel mode.
- [ ] Errors: the `arg`/`type` split is inconsistent (F5); the `WEEKDAY` type message
      loses digits (F6).
- [x] No panics on user input. Debug build (overflow-checked) with i64::MIN/MAX and 1e30
      in every `DATE`/`EDATE`/`EOMONTH`/`WEEKDAY` slot and in list indexes gives clean
      errors. No nondeterminism found: the guard uses `BTreeMap` and sorted files, and the
      sort is stable.

### Independent reference check (random sample, verified on the live pages 2026-12-10)
`DATE` (2008-01-02, 2009-02-02, 2007-09-02, 2008-02-04, 2007-12-16, `#NUM!` for year
≥ 10000), `WEEKDAY` (5, 4, 3, `#NUM!` for a type outside the table, and the full 1/2/3/
11–17 table), `YEAR` (2023 and 2025; the page's descriptions do say 2008/2010), `EDATE`
(2011-02-15, 2010-12-15, 2011-03-15), `EOMONTH` (2011-02-28, 2010-10-31, `#NUM!` for an
invalid result), `DAYS` (42, 364), `EXP` (2.71828183, 7.3890561), `LN` (4.4543473, 1, 3),
`LOG10` (1.9345, 1, 5), `PI` (3.141592654), `SIGN` (1, 0, −1), `IFS` (58 → F, `#N/A`),
`SWITCH` (four rows), `IFERROR` (6, message), IS functions (`ISBLANK` FALSE, `ISERROR`
TRUE, `ISNUMBER` 4 and 330.92 TRUE, `ISTEXT` TRUE), `XOR` (FALSE ×2). All match. The
author's claim that IFNA and NOT state no textual result is also true. The closed forms
recomputed in Python (`math.log`, `log10`, `exp`, `datetime`) all agree.

## Findings

### F1: should-fix. The oracle encodes rules SPEC §12.2 contradicts, so it would confirm a wrong value
**Where:** `scripts/oracle.py` `xlookup`, `evaluate` (`"list"`), `is_kind`, `PLAIN_NUMBER`.
The oracle evaluates every list item and the `XLOOKUP` fallback eagerly, and raises on an
error anywhere. SPEC §12.2 says `XLOOKUP` evaluates "its fallback only when nothing
matches", "error cells never match", and "errors inside a list … are each function's to
handle". vinex follows the spec; the oracle doesn't:

| Expression | vinex (= SPEC) | oracle |
|---|---|---|
| `XLOOKUP(1, [1], [2], 1/0)` | `2` | `!div-zero` |
| `XLOOKUP(1, [1/0, 1], [2, 3])` | `3` | `!div-zero` |
| `XLOOKUP(2, [1, 2], [1/0, 5])` | `5` | `!div-zero` |
| `IFNA(XLOOKUP(5, [1/0], [1]), 0)` | `0` | `!div-zero` |
| `ISERROR([1/0])` | `false` (a list isn't an error) | `true` |
| `VALUE(".5")` | `0.5` (§9.3: a data cell `.5` is a number) | `!type` |

**Scenario:** a regression that makes `XLOOKUP`'s fallback eager would pass review with
`# ref closed-form = !div-zero` above `x = XLOOKUP(1, [1], [2], 1/0)  # => !div-zero`:
the oracle confirms it and the harness agrees with vinex. That defeats the point of an
independent reference. In each row above the oracle answers with confidence instead of
raising `Unsupported`.
**Fix:** make `XLOOKUP` lazy in its fallback. Represent an error inside a list as an
error value rather than raising: lookups skip error candidates, `XLOOKUP` returns the
error only when it picks that item, and `ISERROR` looks at the list itself. Accept `.5`
as §9.3 does, or raise `Unsupported`. Add each row above to
`the_oracle_computes_logic_lookups_and_the_last_maths`.

### F2: should-fix. The coverage guard accepts a mislabelled or value-free reference
**Where:** `tests/builtins.rs` `coverage_of` (`RefKind::Closed(_) | RefKind::ExcelDoc(..)
=> c.references += 1`) and `references`/`ref_kind`.
Verified in a scratch worktree on copies of `tests/builtins/`:
- **A (wrong citation):** in `maths.vx`, `# ref excel-doc PI: 3.141592654` → `# ref
  excel-doc SIGN: 3.141592654` and PI's closed-form removed. Result: `coverage_of` → `Ok`
  and `check_file(maths.vx)` → `Ok`. An `excel-doc` naming another function's page counts
  as `PI`'s reference. The harness checks only that a `# docs SIGN` line exists, never
  that it is the called function's page.
- **B (no value reference):** PI's two value references removed, and `# ref closed-form =
  !arg` added above `pi_argument = PI(1)`. Result: `coverage_of` → `Ok`, harness `Ok`,
  `oracle.py --check` exit 0. PI then has no reference to any value, only to the arity
  error, and the arity error is already case 36's.
**Fix:** reject an `excel-doc F` whose `F` isn't the case's outermost call, in the
harness so it applies to every file. Count only references on **value** cases towards the
"≥ 1 excel-doc or closed-form" requirement. Add both scenarios as guard tests.

### F3: should-fix. `vinex-rule` citations cite sections that don't state the rule
**Where:** `tests/builtins/tables.vx`, `maths.vx`, `logic.vx`, `dates.vx`. Design §1.6
says a `vinex-rule` cites "the SPEC section that states it", and "behaviour no reference
covers is a vinex rule written in SPEC". For vinex's own built-ins, the rule is the
**only** reference, and several aren't written anywhere:
- `unitof_plain = UNITOF(5)  # => ""` and `unitof_text = UNITOF("a")  # => !arg` cite §8.3.
  §8.3 mentions `UNITOF` only for `6%/year`, and no SPEC text says a plain number gives
  `""` or text gives `arg`.
- `first_empty = FIRST([])  # => !not-found` and `first_empty_table` cite §13.1. No SPEC
  text says this, and §12.1's `not-found` row lists only "Lookup, `FIND` or `t[pred]`".
- `row_outside = row()` and `prev_outside = prev(1)`, both `!arg`, cite §9.5. §9.5 doesn't
  say these are errors outside a computed column.
- `rows_number = ROWS(5)` and `last_number = LAST(5)`, both `!arg`, cite §13.1, which
  doesn't say this.
- `isblank_empty_text` cites §9.7, which doesn't say `""` isn't blank.
- `vinex-rule §5` is cited for `!arg` (`SIGN("a")`, `YEAR(45000)`, `MONTH("…")`,
  `EDATE(40558, 1)`, `DAYS(…, 5)`) and for `!type` (`SUM("a")`, `PRODUCT("a")`,
  `MIN("b", "a")`). §5 states neither code (see F5).
The guard can only check that the section exists: `UNITOF`'s citations re-pointed to
"§4.1 Files" still pass (verified). So these references pin today's behaviour without the
spec defining it.
**Fix:** write the rules into SPEC (a §13.1 note for `FIRST`/`LAST` of nothing →
`not-found`, `ROWS`/`FIRST`/`LAST` of a non-collection → `arg`, `UNITOF` of a plain number
→ `""`; §9.5 for `row()`/`prev()` outside a computed column; §12.1's `not-found` row), and
add `vinex isolated` examples so `calc --check SPEC.md` guards them. Then re-point the
citations.

### F4: should-fix. `DATE` saturates its parts at i64, contradicting §8.4
**Where:** `src/functions.rs` `DATE` via `arg_whole` (saturating), and `dates::date`.
§8.4 says "Whole numbers of any size are accepted as years, months and days". This phase
adds "the range applies to the result".
**Scenario:** `vinex eval "DATE(2000, 1 + 9600000000000000000, 1 - 292194000000000000000)"`
gives `domain`. 9.6e18 months is 2e15 × 400 years, and 2e15 × 146,097 days is
2.92194e20 days, so the result is exactly 2000-01-01, which is what
`scripts/oracle.py` prints. The same holds for `DATE(2000 + 800000000000000000, 1 -
9600000000000000000, 1)`. Only `DATE` can hit this, because its parts can cancel; a single
`EDATE`/`EOMONTH` month count beyond i64 is out of range whatever it is.
**Fix:** reduce the parts exactly (BigInt: whole 4,800-month cycles are 146,097 days
each) before `dates::date`. Alternatively, state in §8.4 that a part beyond ±2^63 is
`domain`. Add the case to `dates.vx` with a closed-form.

### F5: nit (decision for the human). The `arg`/`type` split for wrong-kind arguments
**Where:** `src/functions.rs`, SPEC §12.1 (`type`: "Wrong value type for the operation";
`arg`: "Wrong number or kind of function arguments"). Both definitions fit the same
mistake.
**Scenario:** text where a number is needed gives `arg` for `ABS("a")`, `SIGN("a")`,
`INT("a")`, `EXP("1")`, `SQRT("4")`, `YEAR("2011-04-15")`, `WEEKDAY(d, "2")`, and `type`
for `SUM("a")`, `PRODUCT("a")`, `MIN("b", "a")`, `LOWER(5 USD)`, `VALUE(true)`. A list is
`arg` in `SIGN([1])`, `DATE([2026], 1, 1)` and `EDATE(d, [1])`. An agent branching on
`errors[].code` has to treat both codes as "wrong argument kind". This phase's
characterisation now pins both splits under `vinex-rule §5`. The phase lists this as a
deviation; it needs a recorded rule (for example: `type` for a value an operation can't
take, `arg` only for arity and option values) before 0.1 freezes the codes.

### F6: nit. The `WEEKDAY` type message shows the type as displayed, losing digits
**Where:** `src/functions.rs` `WEEKDAY` (`crate::value::display(&args[1], …)`).
**Scenario:** `WEEKDAY(2026-12-10, 12345678901234567890123)` gives "found 1.23457e22",
and `WEEKDAY(2026-12-10, 400%)` gives "found 400%". The whole-number `arg` path
(`not_whole`) and the index message write the value exactly ("found 1.5",
"item 9223372036854775807").
**Fix:** write the whole number's digits (as the index message does, `i.to_string()`
inside i64, the exact integer beyond).

### F7: nit. Excel-mode text order is lowercase code point, not Excel's collation
**Where:** `src/ops.rs` `compare`/`sort_keys` (Excel mode); SPEC §5's new bullet and §10.2.
**Scenario:** grid cells `= "~" < "a"`, `= "é" < "f"` and `= "ß" < "t"` are all `false`.
Excel puts punctuation before letters and collates accents, so it gives TRUE for each.
The §5 bullet describes the implementation accurately, but §10.2 promises "imported
formulas give Excel's results". The design (§1.6) already names "collation of accented
text" as a `vinex-rule §13.6` "unverified against Excel" case.
**Fix:** in phase 6, add these as §13.6 unverified cases.

### F8: nit. The year ≥ 10000 side of the result-range rule isn't characterised
**Where:** `tests/builtins/dates.vx`.
**Scenario:** `DATE(10000, -1, 1)` is `9999-11-01` and `DATE(-1, 25, 1)` is `0001-01-01`.
Microsoft's `DATE` page says a year "less than 0 or … 10000 or greater" is `#NUM!`. The
year < 1 side has a case (`date_year_zero`); the ≥ 10000 and negative-year sides, where
vinex knowingly differs from Excel, don't.
**Fix:** add `vinex-rule §8.4` cases for both, and list the difference with §13.6 when it
is written.

### F9: nit. `scripts/perf.py` new cases
**Where:** `scripts/perf.py` `date_columns`, `text_sort`.
**Scenario:** `date_columns`'s docstring says the dates are "spread over 0001…9999", but
the generator spans 2000-01-01…~9939. In `sorttext.vx`, `first = FIRST(s sort by
name).name` and `last = LAST(s sort by name desc).name` both return the minimum ("AAA"),
and the expected output is `None`. So "sorted both ways" checks no ordering, and a broken
descending sort would go unnoticed.
**Fix:** correct the docstring. Make `last` read the maximum (for example `FIRST(s sort by
name desc)`) and state the expected output.

## Verdict
**CHANGES REQUESTED.** No blockers: the date arithmetic, `WEEKDAY`'s table and text
ordering are correct on every probe, the timings hold, and the Microsoft references are
faithful. F1–F4 are should-fix. The characterisation machinery this phase finishes can
confirm or accept a wrong value (F1, F2), the vinex-own built-ins' rules aren't in the
spec (F3), and `DATE` contradicts a sentence this phase wrote (F4).

## Resolution

All findings fixed, each with a reproducing test first (F7 is a plan note; F9 is checked
by running `perf.py`). Commits c3da96c..69d6b9e; `cargo nextest run` 661 passed, clippy
(host and `x86_64-pc-windows-msvc`), fmt, `calc --check SPEC.md` and
`oracle.py --check tests/builtins/` green on every commit from df0dc69 to 69d6b9e
(`git rebase --exec`; the gate script now fails on a failed test, with `pipefail`). Release
`perf.py --enforce aarch64-apple-darwin`: every case within its limit (sorttext 3.80 s,
datecols 3.62 s).

- [x] **F1** (c3da96c): the oracle holds an error inside a list as a value; `XLOOKUP`
  evaluates its fallback only when nothing matches and skips error candidates;
  `ISERROR` of a list is `false`; `VALUE(".5")` is `1/2` per §9.3 (text the oracle can't
  classify is `Unsupported`). Every row of the finding's table is in
  `the_oracle_computes_logic_lookups_and_the_last_maths`.
- [x] **F2** (8c49cfe): an `excel-doc F` reference on a case whose outermost call isn't
  `F` fails ("an excel-doc PI reference on a case that calls SIGN"); the guard counts
  `closed-form`/`excel-doc` references only on value cases, so an arity-error reference
  can't be a function's only one. The CONCAT page's `&` example became a plain comment.
- [x] **F3** (a0dac0d): SPEC now states every rule cited: §13.1 notes for `ROWS`/`FIRST`/
  `LAST` (`not-found` when empty, `type` otherwise), `UNITOF` of a plain number, `NUMBER`,
  `IF` without a false value, `IFNA`, `VALUE`'s sign and spaces (with an isolated
  example); §9.5 `row()`/`prev()` outside a computed column; §9.7 `ISBLANK("")`;
  §12.1's `not-found` row; §8.3 `SIGN` of a quantity and `NUMBER` across dimensions; §5
  prefix order, ordering across kinds and bool arguments to `IFS`/`AND`/`OR`/`XOR`/
  `NOT`. Citations moved to the section that states them (wrong-kind cases to §12.1,
  `SWITCH`/`XLOOKUP` matching to §12.2, `ROUNDBANK` to §8.1). The guard counts a
  `vinex-rule` for one of vinex's own built-ins only when its section names the
  function: the finding's §4.1 scenario now fails
  (`a_vinex_rule_for_a_vinex_built_in_cites_a_section_that_names_it`).
- [x] **F4** (6107587): `DATE` reads its parts as big integers and computes the result
  exactly, so `DATE(2000, 1 + 9.6e18, 1 − 2.92194e20)` is `2000-01-01`.
- [x] **F5** (f977281, decided): a built-in argument of the wrong kind is `type` (`ABS("a")`,
  `SIGN("a")`, `YEAR(45000)`, `ROUND(1, true)`, `ROWS(5)`, `LAST(5)`, a bool row index);
  `arg` stays for the argument count and a value's form. §12.1's `type` and `arg` rows say
  so; listed under Deviations.
- [x] **F6** (8029960): the `WEEKDAY` type is read exactly and shown in full ("found
  1000000000000000000000000000000" for `1e30`).
- [x] **F7** (61e641b): left to phase 6 as asked; its Task 5 now characterises
  `"~" < "a"`, `"é" < "f"`, `"ß" < "t"` as `vinex-rule §13.6` unverified cases, and the
  §13.6 draft lists them.
- [x] **F8** (f2c3979): `date_year_past` (`DATE(10000, -1, 1)` → `9999-11-01`) and
  `date_year_negative` (`DATE(-1, 25, 1)` → `0001-01-01`) cite §8.4, which now states the
  rule. In Excel mode a year below 0 or from 10000 is `domain` ("Excel's DATE takes a year
  from 0 to 9999, found 10000"), Microsoft's documented `#NUM!`; §10.2 names it. Phase 6
  keeps only the +1900.
- [x] **F9** (69d6b9e): the docstring gives the real span (2000–9939); `sorttext.vx` holds
  a known least and greatest text, `last` reads `FIRST(s sort by name desc)`, and the case
  states `first = "A"` / `last = "éééééééééééééé"`.
