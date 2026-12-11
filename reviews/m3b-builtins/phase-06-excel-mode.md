# Phase 6: Excel mode

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 2b77418..96e50c3 (2b77418, 12024c9, 97a75d1, 6bb2006, 5e30879, 96e50c3;
  base 7e6e9b6)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §4.3, §7.1 `&`, §8.4, §9.3, §10.2 rewritten with the coercion
  table and an isolated grid example, §13.2, §13.3, §13.4, new §13.6 with an isolated
  example)
- src/functions.rs (modified: `Takes`/`takes`/`excel_arg` coercion step,
  `REFERENCE_RULE`, `AND`/`OR`/`XOR`, `COUNT`, `COUNTBLANK`, `MIN`/`MAX`, `POWER`,
  `ISNUMBER`, `DATE` +1900, `TEXT` in Excel mode, `serial_date`, `excel_part`)
- src/eval.rs (modified: `TRUE`/`FALSE` names, `is_reference`, `&` in General format)
- src/ops.rs (modified: `serial`, `excel_pow`, date/number comparison, blank comparisons,
  date conditions)
- src/num.rs (modified: `general`, `sig_half_away`), src/value.rs (`excel_text`),
  src/doc.rs (`excel_literal`, `literal_cell`'s `excel`), src/resolve.rs (`Place.excel`,
  `TRUE` hint), src/dates.rs (`SERIAL_0`), src/main.rs (`set` passes `table.excel`)
- tests/builtins.rs (grid cases in the harness, four oracle tests, `PENDING` = `["46"]`),
  tests/builtins/excel.vx (new), tests/builtins/dates.vx
- scripts/oracle.py (Excel mode), scripts/perf.py (four cases),
  plans/m3b-builtins/phase-06-excel-mode.md

## Gates
- [x] `cargo nextest run` (698 passed) + `cargo clippy --all-targets -- -D warnings` +
      `cargo fmt --all -- --check` + `cargo run -q -- calc --check SPEC.md` +
      `python3 -I scripts/oracle.py --check tests/builtins/` passed at 96e50c3.
      The reviewer did not re-run the Windows-target clippy or `git rebase --exec`.
- [x] Sweep: every built-in, at each arity and in each argument position, given a blank
      cell, a bool reference, `TRUE`, a numeric-text reference, `"5"`, a date, `1.5`,
      `-1.5` and `"x"` in a grid (2,106 cells, `calc`). There were no panics and no
      `blank` errors. Every non-`type` error was inspected; the wrong results are below
      (F1, F4, F6, F8).
- [x] Leaks: top-level `DATE(26, 1, 1)`, `0^0`, `"x" & 1234567`, `TRUE`, `LEN(g.A5)` and
      user functions called from a grid (`fn f(x) = x + 1` with `"5"`; `fn tt(x) =
      IF(x, …)` with `"TRUE"`) keep the strict rules. A top-level `sort by`/`where` over
      an `excel` table stays strict too. Nothing leaks outside grids and `excel` table
      rows.
- [x] Timings (release, aarch64 laptop), N×M with distinct formulas so nothing is
      shared:

      | Case | Phase | Base 7e6e9b6 |
      |------|-------|--------------|
      | 10,000 × `SUM(A1:A100000, -k)`, numbers | 5.8 s | – |
      | 10,000 × `MAX(A1:A100000, -k)`, numbers | 31.8 s | ~30 s (phase notes) |
      | 10,000 × `AND(A1:A100000, k)`, booleans | 50.4 s | 48.6 s |
      | 10,000 × `IF(ISTEXT(A1), k, 0)`, `A1` a 1,000,000-char text | 0.85 s | – |

      The same text case at top level takes 1.2 s. With `--max-steps 100000000`, the
      `AND` and `MAX` files stop with `annotations-unchecked` in 5.0 s and 3.3 s, so their
      per-item work is counted.

## Checklist
- [x] Delivers what the phase file asks for: cases 41–45 pass, and `PENDING` is
      `["46"]`. Mutants were deferred by the human and not run.
- [ ] TDD compliance: each commit carries its tests, and the notes record seen-failing
      runs for the harness, the oracle and each `REFERENCE_RULE` entry. Spot check: with
      `MEDIAN` or `PRODUCT` removed from the list, `excel_mode_aggregates_skip_…` fails.
      But the blanket coercion step shipped without a test over `NPV`, and it changed
      `NPV`'s result (F1).
- [ ] Matches SPEC.md / Microsoft's documentation: `NPV` contradicts Microsoft's page (F1).
      §13.4 hands `PRODUCT`'s empty result to §13.6, which never settles it (F4).
- [x] Edge cases: General format (0, ±, 10¹⁵ boundary, 10⁻⁹ boundary, 1E+400, `SQRT(2)`
      → `1.4142135623731`, percents); numeric text (`" 5 "`, `"+5"`, `".5"`,
      `"1,000"`, `"50%"`, `"1E3"`); serial bounds (`YEAR(2958465)`,
      `YEAR(2958466)`, `YEAR(-1)`); truncation of negative fractions; `DATE(-0.5, …)`;
      lowercase comparison of `"É" == "é"`; case-insensitive `XLOOKUP`/`SWITCH` and
      case-sensitive `FIND`/`SUBSTITUTE`; `COUNT`/`COUNTA` over errors.
- [x] Errors: `0^0` `domain`, `AND(A9)` `arg`, a negative serial `domain`, `"x"` as a date
      `type`. Each has the right code, and its message says what happened.
- [x] No panics on user input. No quadratic paths, though the constant factors are high
      (F5).

## Findings

### F1 — blocker: `NPV` now counts a blank cell as a 0 cash flow, and counts bools from references
- **Where:** src/functions.rs `takes` (`"NPV"` → `Takes::Number` for every argument) and
  `REFERENCE_RULE` (no `NPV`); SPEC §10.2's reference rule and §13.6.
- **Scenario:** grid `A1: 100`, `A6: 100`, `A9` empty:
  `= NPV(10%, A1, A9, A6)` → **166.0406** in this phase. The base build gives **173.5537**.
  Microsoft's NPV page says: "Arguments that are empty cells, logical values, or text
  representations of numbers, error values, or text that cannot be translated into
  numbers are ignored", and in an array or reference "Empty cells, logical values, text,
  or error values … are ignored". So Excel gives 173.5537. The coercion step turns
  the blank into `0` before `NPV` reads it, which shifts every later cash flow by one
  period. This is a silent wrong number in a financial function, introduced by this
  phase, and no test or characterisation case covers it. The same applies to a bool from
  a reference: with `A3: true`, `= NPV(10%, A1, A3, A6)` → 166.867 (Excel: 173.5537, A3
  ignored). That part predates the phase, but it falls under the rule this phase writes.
  `NPV(10%, A1:A6)` is right (173.5537).
- **Fix:** make `NPV`'s values `Takes::Any`, put `NPV` in `REFERENCE_RULE`, and have its
  values skip blanks, plus bools and text that come from a reference. Add `NPV` to §10.2's
  reference-rule list, add `excel.vx` cases citing `excel-doc NPV`, and add a unit test
  for the blank.

### F2 — should-fix: a blank cell's `YEAR` feeds `DATE` and lands in 3799
- **Where:** §10.2 serial 0 = 1899-12-30, combined with `DATE`'s +1900 (src/functions.rs
  `"DATE"`); §13.6 lists only `YEAR(A9)` = 1899.
- **Scenario:** grid with `A9` empty: `= DATE(YEAR(A9), MONTH(A9) + 1, 1)` →
  **3800-01-01**, and `= DATE(YEAR(A9), 1, 1)` → **3799-01-01**. Excel gives 1900-02-01
  and 1900-01-01, because `YEAR(0)` is 1900, `MONTH(0)` 1 and `DAY(0)` 0. "Next month of
  a date cell" is a common imported pattern. With the date cell left empty, the result is
  off by 1,900 years, not one day, and §13.6 doesn't warn about it.
- **Fix:** preferably have Excel mode's `YEAR`/`MONTH`/`DAY` of serial 0 give Excel's
  1900/1/0. At least list the knock-on effect in §13.6 and characterise it.

### F3 — should-fix: two `closed-form` references back a value that Excel doesn't give
- **Where:** tests/builtins/excel.vx `c.B9` (`YEAR(A9)`, `# ref closed-form = 1899`) and
  `c.B10` (`YEAR(TRUE)`, `= 1899`); tests/builtins.rs
  `the_oracle_computes_excel_mode_serials` (`YEAR(A9)` = 1899).
- **Scenario:** §13.6 says that Excel gives 1900 for both. The oracle's `SERIAL_0 =
  1899-12-30` copies vinex's own choice, so the "closed-form" reference just restates
  the implementation. It isn't independent evidence, and it hides a documented difference
  behind a reference that looks verified. If vinex switched to Excel's 1900 (F2's fix),
  the oracle would report the correct value as a failure.
- **Fix:** cite `vinex-rule §13.6` on both cases (Excel: 1900). Keep `closed-form` for
  serials ≥ 61, where the two calendars agree.

### F4 — should-fix: `PRODUCT` with no numbers is `1` in Excel mode, and §13.6 doesn't list it
- **Where:** SPEC §13.4 ("Excel mode follows this rule until §13.6 settles it") and §13.6,
  which claims to be exhaustive ("Built-ins match Excel unless listed here").
- **Scenario:** grid `A3: true`: `= PRODUCT(A3)` → `1`, and `= PRODUCT(A9)` → `1`.
  Excel and LibreOffice return 0 when `PRODUCT` finds no number. Microsoft's PRODUCT page
  only says that "Empty cells, logical values, and text in the array or reference are
  ignored". §13.4 hands the question to §13.6, and §13.6 is silent.
- **Fix:** list it under §13.6's "undocumented" entries, with a `vinex-rule §13.6`
  characterisation case, or return `0` in Excel mode.

### F5 — should-fix: `AND`/`OR`/`XOR` over a large range weren't timed in the N×M shape
- **Where:** plans/m3b-builtins/phase-06-excel-mode.md "Timings" (the `exceland.vx` case
  is 10,000 rows × 1 cell), scripts/perf.py.
- **Scenario:** 10,000 grid cells each `= AND(A1:A100000, k)` over boolean cells take
  **50.4 s**. The same shape with `MAX` takes 31.8 s, and with `SUM` 5.8 s. `AND`
  copies every item (`flatten(args.to_vec())`), as `MAX` does. This is not a regression:
  the base build takes 48.6 s.
- **Judgement on the known 30 s `MAX` (and this 50 s `AND`):** acceptable under
  policies.md for this phase, and not a blocker. The work is linear in the
  N × M items. Every item counts a step (5.0 s and 3.3 s to `resource` at 10⁸ steps),
  and at 30–50 ns per item it stays inside the ~100 ns per step the budget assumes, so
  `--max-steps` still bounds the time. It is a 5–9× constant factor over `SUM`, though,
  and the phase's notes report only `MAX`.
- **Fix:** add an `AND` N×M perf case, and record a follow-up so that `MIN`/`MAX`/
  `MEDIAN` and `AND`/`OR`/`XOR` read in place, as `SUM` and `COUNT` do.

### F6 — nit: `TEXT`'s format argument doesn't follow §10.2's blank rule
- **Scenario:** grid: `= TEXT(1, A9)` → `!type`. §10.2 says blanks are `""` "in every
  built-in argument", and Excel's `TEXT(1, "")` is `""`. Here `TEXT(1, "")` is `arg`.
- **Fix:** give `TEXT`'s format parameter `Takes::Text`, or list the exception in §13.6.

### F7 — nit: values that Excel would pass as references are converted as given values
- **Scenario:** grid `A3: true`: `= SUM(IF(TRUE, A3, 0))` → `1`. Excel's `IF` returns the
  reference, so Excel gives 0. In an `excel` table with `a` = `TRUE` in row 1,
  `p = SUM(prev(a))` in row 2 → `1`, where the cell above would be skipped.
  `SUM(t[1].a)` from a grid behaves the same way. `ROWS(A1)` of a single cell is `type`
  (Excel 1). That one predates the phase.
- **Fix:** list "a reference is a reference only by syntax" in §13.6.

### F8 — nit: `EDATE`'s invalid start and the `excel-doc` citation for `x.B6`
- **Scenario:** `= EDATE(-1, 1)` → `domain`. Microsoft's EDATE page says "If start_date
  is not a valid date, EDATE returns the #VALUE! error value" (→ `type`/`arg`). `x.B6`
  cites `excel-doc EDATE: 2011-02-15` for `EDATE(A2, 1.5)`, but the page's example is
  `EDATE(A2,1)`. The value is derived from the page's truncation remark, and the
  citation should say so.
- **Fix:** list the negative-serial `domain` under §13.6's undocumented entries, and
  reword the citation.

### F9 — nit: three doc comments were split from their functions
- **Where:** src/eval.rs:3332 (`work`'s doc now sits on `excel_scalar_text`, and `work`
  has none), src/value.rs:1068 (`to_text`'s doc is merged into `excel_text`'s),
  src/functions.rs:2250 (`text_format`'s doc is merged into `excel_text_format`'s).
- **Scenario:** `cargo doc` shows `excel_text` as "Text for `&` concatenation: numbers
  use display rules…", which is the opposite of what it does.
- **Fix:** move each new function's doc block below the old one's function.

### F10 — nit: the oracle reads every formula cell as blank
- **Where:** scripts/oracle.py: `cells` records only literal cells, and `evaluate`
  returns `EXCEL.get(name, BLANK)`.
- **Scenario:** grid `A1: = 2`, `# ref closed-form = 3`, `B1: = A1 + 1`: the oracle
  computes 1 and reports "stated 3, oracle 1". The reference is correct, so this is a
  false failure.
- **Fix:** raise `Unsupported` when a reference reads a formula cell.

### F11 — nit: the `excel` table half of the reference rule has no SPEC example
- **Scenario:** `calc --check SPEC.md` checks §10.2's grid example, but no isolated SPEC
  example shows `SUM(a)` in an `excel` table skipping `TRUE`, `COUNT(TRUE, "5")` = 2 or
  `COUNTBLANK` counting `""`. Only unit tests and E2E case 45 cover them.
- **Fix:** add an isolated `table … excel` example to §10.2.

**Verdict: CHANGES REQUESTED** (1 blocker, 4 should-fix, 6 nits).

## Resolution

Fixes e05fc75..a2e8ebd, one commit per finding, each green on its own (`git rebase
--exec` with the full gate: nextest, clippy, fmt, `calc --check SPEC.md`, Windows
clippy, oracle). 704 tests. `scripts/perf.py --enforce aarch64-apple-darwin`: every
case within its limit. Microsoft's NPV, PRODUCT, TEXT, YEAR/MONTH/DAY, date-systems,
1900-leap-year, EDATE and EOMONTH pages were read on 2026-12-11.

- **F1 (blocker): fixed in e05fc75.** Microsoft's NPV page ignores empty cells, logical
  values and text "representations of numbers" given directly too, not only in a
  reference, so in Excel mode NPV's values skip blanks, booleans and text wherever they
  come from (rather than joining the reference rule). Unit test
  `excel_mode_npv_counts_only_numbers` (seen failing: 166.0406), pinning 173.5537 for
  `NPV(10%, A1, A9, A6)`, `NPV(10%, A1, A3, A6)`, `NPV(10%, A1:A6)` and
  `NPV(10%, 100, TRUE, "5", 100)`. `excel.vx` grid `p`: the page's first example in
  its cells (`excel-doc NPV: 1188.44`) and three closed-form cases (21000/121) that the
  oracle recomputes with the same rule (seen failing with the oracle's rule removed).
  SPEC §10.2 (bullet, argument-coercion paragraph, grid example B16) and §13.6: errors
  among NPV's values are still returned (the page says ignored). vinex has no other
  cash-flow built-in (no IRR, MIRR, XNPV or XIRR).
- **F2: fixed in 5ef3598.** Excel mode's `YEAR`, `MONTH` and `DAY` of a serial from 0 to
  60 read Excel's calendar: serial 1 is 1900-01-01 (YEAR/MONTH/DAY pages), 60 its 29
  February (the leap-year page), and serial 0 is 1900-01-00, which no page documents
  (§13.6 lists `DAY` 0 as a vinex rule). `DATE(YEAR(A9), MONTH(A9) + 1, 1)` is
  1900-02-01. A real date keeps its own parts (`DAY(1900-01-01)` is 1). Unit test
  `excel_mode_date_parts_of_a_serial_before_march_1900_are_excels` (seen failing:
  1,899); E2E case 42's `YEAR(A9)` is 1,900 and the design doc says so. Other built-ins
  still read such a serial as vinex's date (`EDATE(A9, 1)` is 1900-01-30), in §13.6.
- **F3: fixed in a04986c (before F2).** The oracle derives Excel's 1900 calendar from
  Microsoft's pages instead of vinex's 1899-12-30: serials count from 1900-01-01 = 1
  with the 29 February, and date parts of serials 0–60 follow it.
  `the_oracle_computes_excel_mode_serials` now states 1900, 0, 29 and 3 (seen failing:
  1899, 30, 28). In that commit `c.B9`/`c.B10` cited §13.6. After F2, `YEAR(TRUE)` is a
  closed-form 1900 that the oracle computes independently, and serial-0 cases
  (`YEAR(A9)`, `DAY(A9)`, the F2 scenario) cite `vinex-rule §13.6`.
- **F4: settled in b1a7984.** Microsoft's PRODUCT page doesn't say what Excel gives
  with no number, so the empty product stays `1` in Excel mode. §13.4 no longer defers;
  §13.6 lists it with Excel's reported `0` as unverified. `excel.vx` `r.B16` (seen
  failing stated as 0) and §13.6's example `B4` pin it.
- **F5: fixed in f1fd418.** `MIN`/`MAX` and `AND`/`OR`/`XOR` walk a range in place
  (`each_item`, which `each_number` now uses too; `flatten` is gone), and
  `AND`/`OR`/`XOR` format their error label once per call, not per item. `MEDIAN` keeps
  one list of its numbers and selects the middle in place in linear time;
  mixed units keep the sort. `ops::compare` compares two numbers of one unit directly.
  Laptop, release:

  | Case | Before | After (perf.py) | Ceiling |
  |------|--------|-----------------|---------|
  | 10,000 × `MAX` over 100,000 numbers | 25.7 s | 12.14 s | 30 s |
  | 10,000 × `MAX` over 100,000 text/booleans | 12.4 s | 2.72 s | 7 s |
  | 10,000 × `OR` over 100,000 booleans | 46.6 s | 5.57 s | 12 s |
  | 1,000 × `MEDIAN` over 100,000 distinct numbers | 35.0 s | 2.72 s | 8 s |

  Each still stops with `resource` at `--max-steps 100000000`. Unit test
  `the_median_is_the_middle_of_values_in_any_order`, covering unsorted, even and
  mixed-unit inputs, was seen failing with the selection broken (`min_by` for
  `max_by`).
- **F6: fixed in 8f9b616.** `TEXT`'s format takes text in Excel mode (blank `""`, a
  number its General format: `TEXT(1.5, 0)` is `"2"`), and an empty format makes `""`
  (§13.6, undocumented). Unit test `excel_mode_text_reads_a_blank_format_as_empty_text`
  (seen failing: `!type`); `excel.vx` `t.B17`, `t.B18`.
- **F7: documented in 4c50901.** Passing references through `IF`, `prev` or a row lookup
  isn't cheap, so §13.6 states that a reference is one only by syntax, with a checked
  case (`SUM(IF(TRUE, A3, 0))` is 1, Excel 0) and `ROWS(A1)` `type` (Excel 1).
  `excel.vx` `r.B17` was seen failing stated as 0.
- **F8: fixed in 54f3a98.** In Excel mode `EDATE`'s start that isn't a valid date is
  `type`, the code SPEC maps `#VALUE!` to and the 0.2 importer compares with cached
  `#VALUE!`. `EOMONTH`'s page gives `#NUM!`, so it stays `domain`. Unit test
  `excel_mode_edate_of_an_invalid_start_is_type_as_excels_value_error` (seen failing:
  `!domain`). `excel.vx` `x.B14` (`excel-doc EDATE: #VALUE!`, seen failing with the
  mapping disabled) and `x.B15` (`excel-doc EOMONTH: #NUM!`). `x.B6` now has a
  closed-form reference, and the grid's comment quotes the truncation remark it comes
  from. §13.6 lists the negative serial's `domain` as undocumented except for
  `EOMONTH`.
- **F9: fixed in ee02034.** The three doc comments are back on `work`, `to_text` and
  `text_format`. A doc comment can't have a failing test; checked with `cargo doc`.
- **F10: fixed in 8bc313c.** The oracle reads a grid's cells before checking it and
  evaluates a formula cell when a case reads it; a cycle is `Unsupported`. A cell
  written below the case is read too. Test
  `the_oracle_evaluates_the_formula_cells_a_grid_case_reads` (seen failing: "oracle 1"
  for the reviewer's scenario).
- **F11: fixed in a2e8ebd.** §10.2 has an isolated `table t excel` example: `SUM(a, b)`
  skips `TRUE` and `""` read from the row, `SUM(TRUE, b)` counts the given `TRUE`,
  `COUNT(TRUE, "5")` is 2 and `COUNTBLANK(b)` counts `""`. `calc --check SPEC.md` was
  seen failing with a wrong cell.

**New user-visible deviations** (also in the phase file's Deviations, items 12–17):
NPV skips given booleans and numeric text too (Microsoft's page); `YEAR`/`MONTH`/`DAY`
of serials 0–60 read Excel's calendar (`YEAR(A9)` is 1900, E2E case 42 changed);
`PRODUCT` of no number stays 1 (unverified); `TEXT`'s empty format is `""`; `EDATE`'s
invalid start is `type`; references are references only by syntax.

## Fix re-review

- **Reviewer:** fresh agent (Claude Opus 5.5), scoped fix re-review
- **Commits:** e05fc75..a2e8ebd
- **Date:** 2026-12-11

**Verdict: no blockers.** Every finding F1–F11 is resolved; one new nit.

Checked by running each finding's scenario through the debug binary (`vinex calc`
on files under /private/tmp), plus `calc --check SPEC.md` (passes) and
`oracle.py --check tests/builtins/` (passes):

- **F1:** `NPV(10%, A1, A9, A6)`, `NPV(10%, A1, A3, A6)` (A3 true), `NPV(10%, A1:A6)`,
  `NPV(10%, 100, TRUE, "5", 100)` and `NPV(10%, [100, TRUE, 100])` are all 173.5537. A date
  is its serial, an error (`A2: = 1/0`, given or in a range) still propagates, and
  `NPV(10%, A9)` is 0, as it was before the phase.
- **F2/F3:** `YEAR`/`MONTH`/`DAY(A9)` are 1900/1/0, and `DATE(YEAR(A9), MONTH(A9) + 1, 1)` is
  1900-02-01. The boundaries hold: `DAY(0.99)` 0, `DAY(31.5)` 31, `MONTH(59)`/`DAY(59)` 2/28,
  `DAY(60.9)` 29, `DAY(61)`/`MONTH(61)` 1/3, `DAY(" 60 ")` 29, `DAY(FALSE)` 0, `DAY(50%)` 0.
  The fall-through paths are unchanged: `DAY(-0.5)` is `domain`, `DAY("abc")` `type`,
  `DAY(5 kg)` `type`, `DAY(1e300)` `domain`, `DAY(<error cell>)` the error. The oracle
  now derives the 1900 calendar from Microsoft's pages, not from vinex.
- **F4, F7, F8, F11:** the §13.6 entries and the SPEC examples are present and checked.
  `EDATE(-1, 1)` is `type`, `EOMONTH(-1, 0)` is `domain`, and an error start stays its own
  error.
- **F5:** with errors inside the range, `AND`/`OR`/`MAX`/`MIN`/`MEDIAN` return the first
  error. Empty input behaves as before: `AND([])` true, `OR([])`/`XOR([])` false,
  `MAX([])` 0, and `AND(A9:A9)`/`OR(A4, A9)` are `arg` in a grid. `MEDIAN` gives the same
  values on the one-unit path (even/odd counts, percent, `5 kg, 3 kg, 4000 g, 1 kg` =
  3.5 kg) and on the mixed-unit path (`MEDIAN([1 kg, 2 lb])` = 2.1023 lb, `1, 2, 2 kg` is
  `unit-mismatch`). The `compare` same-unit fast path is order-equivalent. `--max-steps 1000`
  stops `AND`/`MAX`/`MEDIAN` over 20,000 cells with `resource`; 100,000 is enough. The
  long F5 perf run was not repeated.
- **F6:** `TEXT(1, A9)` and `TEXT("abc", "")` are `""`, `TEXT(1.5, 0)` is `"2"`, and
  `TEXT(1/0, "")` / `TEXT(1, <error cell>)` keep the error.
- **F9:** the three doc comments sit on their own functions again.
- **F10:** the oracle on a scratch file computes `A1: = 2`, `B1: = A1 + 1` as 3 (no false
  failure).

### New findings

**N1 — nit: the split calendar breaks a date's round trip before 1900-03-01, and §13.6
states the offset backwards.**
- **Scenario:** grid `A7: 1900-01-15`, `B1: = DAY(A7 * 1)` → **16**. It was 15 before
  F2's fix, and Excel gives 15: the oracle, now on Excel's calendar, computes 15 for this
  expression. `A7 * 1` is vinex's serial 16, and `DAY(16)` now reads Excel's calendar,
  which gives 16. `DAY(A7)` is still 15. The new §13.6 bullet says "a date before
  1900-03-01 is one less than Excel's serial", but vinex's serial of 1900-01-15 is 16 and
  Excel's is 15, so vinex's is one **more**. (§10.2's older "its serials 1–60 are one more
  than vinex's" is just as ambiguous.)
- **Impact:** only dates in January and February 1900, so it is a nit. But a reader can't
  tell from §13.6 which way the offset runs, and it doesn't warn that `DAY`/`MONTH`/`YEAR`
  of such a date's serial are now a day late.
- **Fix:** reword §13.6, e.g. "vinex's serial of a date before 1900-03-01 is one more
  than Excel's, so `DAY(A7 * 1)` with `A7: 1900-01-15` is 16 (Excel 15)", and add it as a
  `vinex-rule §13.6` case.

### N1 resolution
- **N1: fixed in 3d2d02e.** Rather than documenting the offset, Excel mode's serials now
  follow Excel's calendar both ways (1900-01-01 is 1, 1900-03-01 is 61, serial 0 is
  1899-12-31 and 60 is 1900-02-28 as dates), so `DAY(A7 * 1)` with `A7: 1900-01-15` is
  15 and `EDATE(A9, 1)` is 1900-01-31, as Excel. `WEEKDAY` before 1900-03-01 gives
  Excel's weekday (a day early), keeping `WEEKDAY(A9)` 7. Unit tests
  `excel_mode_a_date_before_march_1900_keeps_its_day_through_its_serial` (seen failing:
  16) and `excel_mode_weekday_before_march_1900_is_excels` (seen failing: 1);
  `excel.vx` `s.B7`, `s.B8` with closed-form references (the oracle dates serials 1–59
  on Excel's calendar too). §13.6's bullet is rewritten, with the offset the right way
  round. It now lists what remains: `WEEKDAY(60)` is 3 (Excel 4), and a date moved by
  days, or two dates' difference, counts real days across the 29 February.
