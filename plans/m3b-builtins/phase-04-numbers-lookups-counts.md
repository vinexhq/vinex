# Phase 4: Numbers, lookups and counts

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phase 1 delivered the E2E test `tests/builtins.rs` (undelivered cases in `PENDING`), the
characterisation harness over `tests/builtins/*.vx` (reference comments
`# ref closed-form = <value>`, `# ref excel-doc <FUNCTION>: <value>`,
`# vinex-rule §N: <text>`) and `scripts/oracle.py`. Phase 2 split
`Evaluator::builtin_inner` into per-group methods and added `.cargo/mutants.toml`.
Phase 3 did text.

This phase covers maths, lookups and counts:
- `MOD` with units (B-S11; today `MOD(10 USD, 3)` is `unit-mismatch`);
- **`FLOOR` and `CEILING`**, listed in SPEC §13.1 but missing (today `unknown-name`);
- fractional whole-number arguments, **decided D3 (a)**: `arg` with a `ROUNDDOWN` hint
  outside Excel mode (B-S7; today `LEFT("abc", 1.9)` is `arg` without a hint, undocumented
  outside dates);
- `XLOOKUP` lists of different lengths (B-S6; today truncated: `XLOOKUP(1, [1, 2], [3])`
  is `3`);
- `COUNT` counts dates (B-S10); empty inputs (B-N3); `CONCAT()` was phase 3;
- empty `AND`/`OR`/`XOR`, **decided D2 (b)**: `true`, `false`, `false` outside Excel mode
  (today's values, now written), `arg` in Excel mode (phase 6);
- `0^0` written: `1` outside Excel mode (unchanged), `domain` in Excel mode (phase 6)
  (B-S20);
- the percent hint per function (B-N1), messages with `%/month`, `UNITOF` of a percent
  per time, the comparison hint (B-N2);
- a test for every arity-table entry (N3: five entries can be deleted today without a
  test failing).

**Depends on:** phases 1–2 (harness, oracle, dispatch split, mutants config). Independent
of phase 3.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply: strict TDD, one test at a time.
- **Each TDD cycle**: `cargo nextest run <filter>`.
- **Before every commit**, the full gate:

  ```bash
  cargo nextest run && cargo clippy --all-targets -- -D warnings \
    && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings \
    && python3 scripts/oracle.py --check tests/builtins/
  ```

  Before review: `git rebase --exec '<the gate>' <phase base>`.
- Commits `<type>(<scope>): …`, configured identity, trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push. No bare
  `git stash`.
- SPEC in the same phase; remove each delivered case from `PENDING` in its commit. Each
  entry of an exemption list (`SEE_ERRORS`, `SEE_BLANKS`, `EXCEL_COUNTS`, `SHAPE_ONLY`)
  touched gets its own case, seen failing by removing the entry.
- No panics on user input.
- **N × M timing rule** (`policies.md`): code that walks a collection is timed on many
  readers of one large value (10,000 cells reading a 1,000,000-item list or a whole
  column); per-item work counts towards `--max-steps`. Timings are Notes, not assertions.
- **"Seen failing"** for characterisation of code not changed:
  `cargo mutants -f src/functions.rs --re 'maths|lookups|logic' --test-tool nextest`;
  survivors are review findings.
- List user-visible deviations at the end of the phase.

## The rules this phase implements (SPEC text)

### SPEC §8.4 — replace "Whole numbers of any size are accepted as years, months and days; only a fraction is an `arg` error."

> Whole numbers of any size are accepted as years, months and days; a fraction is an
> `arg` error. The same holds for every built-in argument that must be a whole number
> ([§13.4](#134-numbers-lookups-and-counts)).

### SPEC §8.3 unit algebra rule 5 — append

> `MOD`, `FLOOR` and `CEILING` keep their first argument's unit; the second is in a
> compatible unit (converted, first unit wins) or plain, taken in the first's unit
> (`MOD(10 USD, 3)` is `1 USD`).

### SPEC §8.2 — replace the sentence listing who keeps the hint

> The hint is kept by `+`/`-` between two percent values, by `to %`; by `SUM`, `MIN`,
> `MAX`, `AVERAGE` and `MEDIAN` when every number they read is a percent
> (`MIN(5%, 1)` is `0.05`); by the functions that change or pick one value, which keep
> that value's hint: `ABS`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`, `FLOOR`
> and `CEILING` (the first argument's), `FIRST`, `LAST`, `XLOOKUP`, `IF`, `IFS`,
> `SWITCH`, `IFERROR`, `IFNA`, `VALUE`; and by `MOD` when both arguments are percents.
> Every other operation drops it (`PRODUCT(10%, 20%)` is `0.02`).

### SPEC §13.4 Numbers, lookups and counts (new section)

> ### 13.4 Numbers, lookups and counts
>
> - **Whole-number arguments.** `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK` digits,
>   `LEFT`/`RIGHT`/`MID` lengths and start, `FIND` start, `SUBSTITUTE` instance, `DATE`'s
>   parts, `EDATE`/`EOMONTH` months, `WEEKDAY`'s type and `prev(col, k)` must be whole
>   numbers. Outside Excel mode a fraction is `arg`: "the length must be a whole number,
>   found 1.9", hint "round it first: `ROUNDDOWN(1.9)` (toward zero, as Excel does) or
>   `ROUND(1.9)`". In Excel mode it is truncated toward zero, as Excel does.
> - `MOD(a, b) = a − b·FLOOR(a/b)`: the result has the divisor's sign (`MOD(-3, 2)` is
>   `1`, `MOD(3, -2)` is `-1`); `b = 0` is `div-zero`. Units: [§8.3](#83-units) rule 5; a
>   plain `a` with a unit `b`, other dimensions and two currencies are `unit-mismatch`.
>   Exact within [§8.1](#81-exact-arithmetic)'s range (Excel fails from a quotient of
>   2²⁷); a quotient beyond 10^±10000 is `limit`.
> - `FLOOR(x, s) = s·⌊x/s⌋` and `CEILING(x, s) = s·⌈x/s⌉`, both arguments required:
>   `FLOOR(-2.5, -2)` is `-2`, `FLOOR(-2.5, 2)` `-4`, `CEILING(-2.5, -2)` `-4`,
>   `CEILING(-2.5, 2)` `-2`. A positive `x` with a negative `s` is `domain`.
>   `CEILING(x, 0)` is `0`, as Excel; `FLOOR(x, 0)` is `div-zero` (Excel's `#DIV/0!`).
>   Units as `MOD`.
> - `0^0` and `POWER(0, 0)` are `1` (Excel mode: `domain`, Excel's `#NUM!`);
>   `POWER(0, -1)` is `div-zero`.
> - **Counts.** `COUNT` counts numbers (any unit) and dates; `COUNTA` every value but
>   blanks (an error inside a list too); `COUNTBLANK` blanks.
> - `XLOOKUP`'s lookup and return lists must have the same length, else `arg` naming
>   both lengths.
> - **Empty inputs.** `SUM` is `0`, `PRODUCT` `1`, `MIN` and `MAX` `0` (as Excel);
>   `AVERAGE` is `div-zero`; `MEDIAN` is `domain` (Excel `#NUM!`); `LOG(x, 1)` is
>   `div-zero` (Excel `#DIV/0!`). `AND`, `OR`, `XOR` with no `true`/`false` value are
>   `true`, `false`, `false` outside Excel mode (a filter that matches nothing), and
>   `arg` in Excel mode (Excel's `#VALUE!`).
> - **Excel's error values** map to vinex codes: `#DIV/0!` → `div-zero`, `#N/A` →
>   `not-found`, `#NUM!` → `domain`, `#VALUE!` → `type` or `arg`, `#REF!` → `ref`,
>   `#NAME?` → `unknown-name`.
>
> ```vinex isolated
> # vinex 0.1
> change = MOD(10 USD, 3)            # => 1 USD
> price  = FLOOR(12.34 USD, 0.05)    # => 12.30 USD
> up     = CEILING(-2.5, 2)          # => -2
> none   = AND([])                   # => true
> ```

### Messages (B-N2)

- A percent per time is written `%/month` in every message: `4%/month + 1%` →
  "cannot add %/month and a dimensionless percent", hint "to add percentage points per
  month, write `4%/month + 1%/month`" (today "month^-1 …", hint `4%/month * (1 + 1%)`);
  `6%/year to %` → "cannot convert %/year to %", hint "to a monthly rate: `to %/month`".
- `UNITOF(6%/year)` is `"%/year"` (today `"year^-1"`), so `NUMBER(x, UNITOF(x))` is `6`.
- Comparing different currencies hints `to` the left side's currency, as `+` does:
  `25 EUR > 1 USD` → hint containing `to EUR`.

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 24 | `MOD(10 USD, 3)`, `MOD(-3, 2)`, `MOD(3, -2)`, `MOD(25%, 10%)`, `MOD(1 h, 25 min)` | `1 USD`, `1`, `-1`, `5%`, `0.166667 h` |
| 25 | `MOD(10, 3 USD)`; file `rate EUR = 1.1 USD` / `x = MOD(10 USD, 3 EUR)`; `MOD(5, 0)` | `unit-mismatch` ×2; `div-zero` |
| 26 | `FLOOR(3.7, 2)`, `FLOOR(-2.5, -2)`, `FLOOR(-2.5, 2)`, `FLOOR(1.58, 0.1)`, `FLOOR(0.234, 0.01)`, `CEILING(2.5, 1)`, `CEILING(-2.5, -2)`, `CEILING(-2.5, 2)`, `CEILING(1.5, 0.1)`, `CEILING(0.234, 0.01)` (Microsoft's documented examples) | `2`, `-2`, `-4`, `1.5`, `0.23`, `3`, `-4`, `-2`, `1.5`, `0.24` |
| 27 | `FLOOR(2.5, -2)`; `CEILING(2.5, -2)`; `FLOOR(5, 0)`; `CEILING(5, 0)`; `FLOOR(12.34 USD, 0.05)`; `CEILING(12.34 USD, 0.05 USD)`; `FLOOR(12.5%, 1%)`; `FLOOR(5 USD, 1 m)`; `FLOOR(5)` | `domain` ×2; `div-zero`; `0`; `12.30 USD`; `12.35 USD`; `12%`; `unit-mismatch`; `arg` |
| 28 | file `fn floor(x, s) = x - MOD(x, s)` / `y = floor(7, 2)`; `check` | exit 1, `duplicate-name` at the function's name |
| 29 | `0^0`; `POWER(0, 0)`; `POWER(0, -1)` | `1`; `1`; `div-zero` (passes today: a guard, not pending) |
| 30 | `LEFT("abc", 1.9)`; `ROUND(1.5, 1.5)`; `EDATE(2026-01-31, 1.5)`; `DATE(2026, 1.5, 1)` | `arg` ×4, each message "… must be a whole number, found …", hint contains `ROUNDDOWN` |
| 31 | `XLOOKUP(1, [1, 2], [3])`; `XLOOKUP(2, [1, 2], [3, 4])` | `arg`, message names both lengths (2 and 1); `4` |
| 32 | `COUNT([2026-01-01, 1])`; `COUNT(["a", true, 1, 2 USD])`; `COUNTA([1, 1/0])`; `COUNTBLANK(["", blank])` | `2`; `2`; `2`; `1` |
| 33 | `MEDIAN([])`; `LOG(8, 1)`; `AVERAGE([])`; `MIN([])`; `AND([])`; `OR([])`; `XOR([])` | `domain`; `div-zero`; `div-zero`; `0`; `true`; `false`; `false` |
| 34 | `INT(15.5%)`, `ROUND(15%, 1)`, `CEILING(12.5%, 1%)`, `AVERAGE(5%, 10%)`, `MEDIAN(1, 5%, 10%)`, `PRODUCT(10%, 20%)`, `SQRT(4%)`, `FIRST([5%, 1])` | `0%`, `20%`, `13%`, `7.5%`, `0.1`, `0.02`, `0.2`, `5%` |
| 35 | `4%/month + 1%`; `6%/year to %`; `UNITOF(6%/year)`; `NUMBER(6%/year, UNITOF(6%/year))`; `25 EUR > 1 USD` (no rate declared) | `unit-mismatch`, message contains `%/month`, hint contains `4%/month + 1%/month`; `unit-mismatch`, message contains `%/year`, hint contains `to %/month`; `"%/year"`; `6`; exit 1, hint contains `to EUR` |
| 36 | every entry of `functions::arity_of`, generated: a call with min − 1 arguments, and, when the maximum is finite, with max + 1 | `arg` "… takes …, got …" each (N3) |

## Characterisation (`tests/builtins/maths.vx`, `tests/builtins/lookup.vx`) and oracle

`maths.vx`: `SUM PRODUCT MIN MAX ABS ROUND ROUNDUP ROUNDDOWN ROUNDBANK INT MOD POWER FLOOR
CEILING LOG COUNT COUNTA COUNTBLANK AVERAGE MEDIAN AND OR XOR NUMBER UNITOF`; `lookup.vx`:
`XLOOKUP`. Each gets value and error cases.
- `excel-doc` from Microsoft's pages (cite URLs in `# docs` lines): case 26's ten
  `FLOOR`/`CEILING` examples; `FLOOR(2.5, -2)` → `#NUM!` (`!domain`); `MOD(3, 2)` → 1,
  `MOD(-3, 2)` → 1, `MOD(3, -2)` → −1, `MOD(-3, -2)` → −1; `ROUND(2.15, 1)` → 2.2,
  `ROUND(-1.475, 2)` → −1.48, `ROUND(21.5, -1)` → 20; `ROUNDUP(3.2, 0)` → 4;
  `ROUNDDOWN(3.14159, 3)` → 3.141; `INT(-8.9)` → −9; `MEDIAN(1, 2, 3, 4, 5, 6)` → 3.5;
  `COUNTBLANK` counting a cell holding `""` (the page says so; used in phase 6). Verify
  each against its page when writing the file.
- `closed-form`: extend `scripts/oracle.py` with the maths functions on literals
  (`fractions`; `ROUNDBANK` with Python's half-even `round`; `MOD`/`FLOOR`/`CEILING` with
  units as rule 5), so unit cases (`MOD(10 USD, 3)`, `FLOOR(12.34 USD, 0.05)`) are
  recomputed. `SQRT`, `LN`, `EXP`, `LOG` use `closed-form ~1e-12` with `decimal` at 50
  digits.
- `vinex-rule §13.4` for the whole-number `arg`, `CEILING`/`FLOOR` with 0 (a §13.6 entry
  from phase 6; Excel's page doesn't document significance 0 for `FLOOR`), empty
  `AND`/`OR`/`XOR`; `vinex-rule §13.1` for `NUMBER`, `UNITOF`.

## Tasks

### Task 1: The shared whole-number check (D3)
**Files:**
- `src/functions.rs` (modified: `whole(v, what)` returns the `arg` with message and hint;
  every whole-number argument uses it)
- `src/eval.rs` (modified: `prev(col, k)`)
- `SPEC.md` (modified: §8.4 sentence; §13.4 "Whole-number arguments")
- `tests/builtins/maths.vx` (new)
- `tests/builtins.rs` (modified: `PENDING`)

**Acceptance criteria:**
- [x] case 30 passes and leaves `PENDING`
- [x] `vinex eval 'LEFT("abc", 1.9)'` → `arg` "the length must be a whole number, found
      1.9", hint "round it first: `ROUNDDOWN(1.9)` (toward zero, as Excel does) or
      `ROUND(1.9)`"

### Task 2: `MOD` units, `FLOOR`, `CEILING`
**Files:**
- `src/functions.rs` (modified: `MOD`; new `FLOOR`, `CEILING` in `BUILTINS`, `arity_of`
  (2, 2) and the maths group)
- `SPEC.md` (modified: §8.3 rule 5; §13.4 `MOD`, `FLOOR`/`CEILING` bullets)
- `tests/builtins/maths.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)
- `scripts/oracle.py` (modified: `MOD`, `FLOOR`, `CEILING`)

**Acceptance criteria:**
- [x] cases 24, 25, 26, 27, 28 pass and leave `PENDING` (25 already passed: a guard)
- [x] `vinex eval "MOD(1e9999, 1e-9999)"` returns a value or `limit` within 1 s (release)

### Task 3: Counts, `XLOOKUP` length, empty inputs
**Files:**
- `src/functions.rs` (modified: `COUNT` dates, `MEDIAN([])`, `LOG(x, 1)`)
- `src/eval.rs` (modified: `XLOOKUP` length check before reading items)
- `SPEC.md` (modified: §13.4 counts, `XLOOKUP`, empty inputs, error mapping, `0^0`, the
  isolated example)
- `tests/builtins/lookup.vx` (new)
- `tests/builtins.rs` (modified: `PENDING`)

**Acceptance criteria:**
- [x] cases 31, 32, 33 pass and leave `PENDING`; case 29 still passes
- [x] `XLOOKUP` with mismatched 1,000,000-item lists fails without reading an item
      (unit test counting steps)

### Task 4: Percent hints and messages
**Files:**
- `src/functions.rs` (modified: hint per function; `UNITOF`)
- `src/units.rs` (modified: `%/month` in unit text of messages)
- `src/ops.rs` (modified: the `+` and comparison hints)
- `SPEC.md` (modified: §8.2)
- `tests/builtins.rs` (modified: `PENDING`)

**Acceptance criteria:**
- [x] cases 34, 35 pass and leave `PENDING` (34 left it in task 2)
- [x] `cargo run -q -- calc --check SPEC.md` passes (the §8.2 example unchanged)

### Task 5: Every arity entry tested; per-group mutants
**Files:**
- `tests/builtins.rs` (modified: case 36 generated from `vinex::functions::arity_of` and
  `BUILTINS`)
- `tests/builtins/maths.vx`, `tests/builtins/lookup.vx` (modified: cases for survivors)

**Acceptance criteria:**
- [x] case 36 passes and leaves `PENDING` (or is not pending, if it passed on the base);
      deleting any one `arity_of` entry makes it fail naming that function
- [ ] `cargo mutants -f src/functions.rs --re 'maths|lookups|logic'` run; result in Notes
      (deferred to phase 7 pending the human's decision)

## Timings (release; Notes, not assertions)

- `MOD`, `FLOOR`, `CEILING` with quotients near 10^±20000 (`MOD(1e9999, 1e-9999)`): a
  value or `limit` within 1 s.
- **N × M:** 10,000 cells each `COUNT` of a 1,000,000-row date column; 10,000 cells each
  `XLOOKUP(k, col, col2)` over 1,000,000-row columns (one with mismatched lengths: no
  item read); per-item work counted towards `--max-steps`.

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/`, `tests/builtins/` and the
fuzz corpora. Expected classes: `MOD` with a plain divisor; `FLOOR`/`CEILING`
(`unknown-name` → values; `fn floor`/`fn ceiling` → `duplicate-name`); `COUNT` with
dates; `XLOOKUP` length `arg`; `MEDIAN([])` `arg` → `domain`; `LOG(x, 1)` `domain` →
`div-zero`; whole-number `arg` messages and hints; percent hints; message text. Arity
errors unchanged. Everything else identical.

## Phase acceptance
- [x] cases 24–36 delivered (29 a guard)
- [x] full gate green on every commit (`git rebase --exec`)
- [x] SPEC §8.2, §8.3, §8.4, §13.4 updated; `calc --check SPEC.md` passes
- [ ] per-group mutants run; survivors listed in the review (deferred to phase 7
      pending the human's decision)
- [ ] review in `reviews/m3b-builtins/phase-04-numbers-lookups-counts.md`, blockers and
      should-fix resolved; timings, differential and deviations reported

## Notes (implementation)

### Before task 1: phase 3 re-review nits

R1–R3 of `reviews/m3b-builtins/phase-03-text.md`'s fix re-review, one commit with tests
(resolution recorded there): a quoted text shown whole keeps its closing quote and a cut
never splits an escape (R2); a format that isn't text hints `"yyyy-mm-dd"` for a date
(R3, SPEC §13.3); `FIND` with a needle longer than the text left returns `not-found`
before building a searcher (R1: 1,000 rows 6.9 s → 0.6 s; perf case `findneedle.vx`).

### Task 1

- `whole(v, what, reg)` (`src/functions.rs`, now `pub(crate)`) gives the hinted `arg`
  for a plain fraction: "the length must be a whole number, found 1.9", hint "round it
  first: `ROUNDDOWN(1.9)` (toward zero, as Excel does) or `ROUND(1.9)`". The message
  shows the number as displayed (`found 1,234,567.5`), the hint without grouping commas,
  so it pastes (`a_text_hint_pasted_gives_a_value` pastes `LEFT`, `ROUND` and `DATE`
  cases). Every whole-number argument already went through `whole` (`at_least` too);
  `prev(col, k)` used `ops::as_int` and now uses `whole`, so a lag of any size is
  accepted (`prev(a, 1e30)` is blank before the first row; it was `arg`). Tests
  `a_fraction_where_a_whole_number_is_needed_is_an_arg_error_with_a_hint`,
  `a_fractional_prev_lag_is_an_arg_error_with_a_hint` (red first),
  `a_prev_lag_of_any_size_reads_before_the_first_row` (seen failing on `as_int`).
- A quantity, a bool or text where a whole number is needed keeps its message
  ("… must be a whole number, found number"); only fractions get the hint.
- **SPEC §13.4 leaves out Excel mode and `WEEKDAY`'s type for now.** Excel mode gives the
  same hinted `arg` until phase 6 makes it truncate (phase 6 writes that sentence with
  §10.2); `WEEKDAY` takes one argument until phase 5 adds its type, which will use
  `whole`.
- `tests/cli.rs`'s `date_functions_with_huge_whole_numbers_are_out_of_range` expected
  the old message; it now says "found 1.5". So task 1 touched six files (also
  `src/eval.rs`'s tests).
- `tests/builtins/maths.vx` starts with 11 `vinex-rule §13.4` cases.

### Task 2

- `MOD`, `FLOOR` and `CEILING` share `in_unit_of` (§8.3 rule 5: a plain second argument
  is taken in the first's unit; a compatible unit converts, with the `convention`
  warning where calendar and fixed time meet; anything else is `unit-mismatch` "MOD
  cannot mix USD and EUR", with finance's hint `to USD` when a rate is declared — the
  check is now `converts_by_rate`, shared with finance) and `rounded_quotient` (⌊a/b⌋ or
  ⌈a/b⌉; a quotient above 10^10000 in size is `limit`; one below 10^-10000 is rounded
  by its sign without being built, so `MOD(-1e-9999, 1e9999)` is exact). The old `MOD`
  went through `ops::add` and failed on a plain divisor; dividing by zero is checked
  first (the first version panicked on `MOD(5, 0)`: test `mod_by_zero_is_div_zero`).
- Messages: "MOD with a divisor of 0 divides by zero", "FLOOR with a significance of 0
  divides by zero", "FLOOR of a positive number needs a positive significance" (the
  design's text), the same for `CEILING`.
- Hints: `MOD` keeps a percent when both arguments are percents (`Hint::join`, as `+`:
  per mille with per mille stays per mille); `FLOOR`/`CEILING` keep the first
  argument's. So **case 34 passed here** (it was pending only for `CEILING`) and leaves
  `PENDING` in this task, not task 4.
- SPEC writes "a quotient above 10^10000 in size is `limit`" (the plan: "beyond
  10^±10000"): a tiny quotient has an exact, in-range result, so it isn't refused.
- **Harness:** an `excel-doc` reference may state an Excel error value (`# ref
  excel-doc FLOOR: #NUM!`), checked against the vinex codes of §13.4's mapping
  (`#VALUE!` is `type` or `arg`); an unknown one is unreadable. Test
  `the_harness_maps_a_documented_excel_error_to_its_codes` (red first). §13.4's
  mapping sentence is written in task 3.
- **Oracle:** `MOD`, `FLOOR`, `CEILING` (rule 5 with time conversions; other units must
  match), `ROUND`/`ROUNDUP`/`ROUNDDOWN` (half away, away, toward zero), `ROUNDBANK`
  (Python's half-even `round`), `INT`, `ABS`, `POWER` (exact for a whole exponent;
  `decimal` at 50 digits otherwise), `SQRT`, `LOG` (50 digits), and `SUM`, `PRODUCT`,
  `MIN`, `MAX`, `AVERAGE`, `MEDIAN` of numbers written directly (one unit). It caught
  three wrong fractions I wrote in `maths.vx`. `the_oracle_refuses_an_expression_outside_its_subset`
  now uses `SIGN(-4)`. Test `the_oracle_computes_mod_floor_and_ceiling_with_units`
  (fails on the old oracle).
- **Microsoft's pages** (fetched 2026-12-10, `support.microsoft.com/en-us/excel/functions/<name>-function`):
  every value the plan cites is on its page, except `FLOOR(-2.5, 2)` and
  `CEILING(2.5, -2)` (not examples there: closed-form and `vinex-rule`), and the pages
  say nothing about significance 0. `MEDIAN`, `MIN`, `MAX`, `AVERAGE` and `PRODUCT`
  give ranges; their cells are written as literals. 97 cases in `maths.vx`.
- Timings (release): `MOD(1e9999, 1e-9999)` `limit` and `FLOOR(1e9999, 1e-9999)`
  `limit` in under 0.01 s; `MOD(1e-9999, 1e9999)`, `CEILING(-1e-9999, 1e9999)` values,
  instant.
- Files: six (also the harness test file's oracle test, already listed, and
  `src/functions.rs`'s finance helper extraction) — over the cap by the harness change.

### Task 3

- `COUNT` counts dates (`Value::Date`), in both modes. `MEDIAN` of no values is
  `domain`; `LOG(x, 1)` is `div-zero` "LOG to base 1 divides by zero (LN(1) is 0)"; a
  base of 0 or less keeps "LOG needs a positive base other than 1" (`domain`).
- `XLOOKUP`'s length check is `functions::xlookup_lengths`, called in `src/eval.rs`
  before the call's work is counted (so no item is read or counted): "XLOOKUP's lookup
  list has 2 items and its return list 1" ("1 item" in the singular). Test
  `xlookup_lists_of_different_lengths_fail_before_any_item_is_read`: two 50,000-item
  lists fit a 150,000-step budget, an `XLOOKUP` over equal lists runs out of it, one
  over lists of 50,000 and 49,999 doesn't (red before the check moved). The fallback is
  never used for lists of different lengths.
- Empty `AND`/`OR`/`XOR` (`true`, `false`, `false`) were already today's values: SPEC
  writes them, `maths.vx` pins them. SPEC §13.4 says "Excel gives `#VALUE!`" and leaves
  the Excel-mode rule (`arg`) to phase 6, as for the other Excel-mode clauses.
  `COUNTBLANK("")` in Excel mode is phase 6 too.
- `tests/evaluator.rs` M1b case 9c looked up `[1]` in `[1, v40]` (lists of 1 and 2
  items, now `arg`); it is `[1, 2]` now, keeping what it tests (the shared list read
  once). So task 3 touched seven files (also `tests/builtins/maths.vx`).
- `lookup.vx`: 10 `vinex-rule` cases (Microsoft's `XLOOKUP` page shows results as
  images and doesn't cover sizes). `maths.vx` gains the documented `COUNT`, `COUNTA`
  and `COUNTBLANK` examples (ranges written as lists, a date cell as a date: `COUNT`
  3 and 4, `COUNTA` 5, `COUNTBLANK` 2), `MIN`/`MAX` of nothing (the pages say "If the
  arguments contain no numbers, MIN returns 0"), the empty inputs and `XOR`'s page
  examples (bools: annotation only, the harness has no bool reference).

### Task 4

- The per-function hint rule was already today's behaviour, apart from `MOD`, `FLOOR`
  and `CEILING` (task 2): case 34 needed only `CEILING`. SPEC §8.2 now lists every
  function; `maths.vx` has a `vinex-rule §8.2` case per function (kept: `ABS`, the
  four roundings, `INT`, `FLOOR`, `CEILING`, `FIRST`, `LAST`, `IF`, `IFS`, `SWITCH`,
  `IFERROR`, `IFNA`, `VALUE`, `SUM`/`MIN`/`AVERAGE`/`MEDIAN` of percents, `MOD` of two;
  dropped: `PRODUCT`, `POWER`, `SQRT`, `SIGN`, `LOG`, `NUMBER`, `COUNT`, mixed
  aggregates), `XLOOKUP` in `lookup.vx`.
- `ops::unit_text(n, reg)`: a value's unit as written, `%/month` for a percent (or per
  mille) per time, used by `describe_unit` (`+`, `-`, comparisons, `to`, `MOD`), by
  `UNITOF` and by the messages that named `n.unit` raw (`plain_arg`, `SQRT`, the
  character functions' `type` and its `NUMBER` hint, finance's rate, period, payment and
  amount messages, a date plus a quantity). Tests
  `messages_name_a_percent_per_time_as_written`,
  `every_message_names_a_percent_per_time_as_written`,
  `a_percent_per_time_in_a_character_function_is_named_as_written`,
  `unitof_a_percent_per_time_is_written_as_one`. `a_rate_per_a_unit_other_than_time_is_not_a_rate`
  now expects "found %/kg" (it was `kg^-1`).
- `+`/`-` of a percent per time and a plain percent: hint "to add percentage points per
  month, write `4%/month + 1%/month`" ("subtract … `6%/year - 5‰/year`"); the code is in
  backticks. `price + 7%` keeps its hint, unchanged.
- `x to %` (or `‰`) of a rate per one time unit: hint "to a monthly rate: `to %/month`",
  or "to a yearly rate: `to %/year`" when `x` is per month. Only for a single time unit
  to the power −1; other mismatches keep no hint.
- A comparison of two currencies hints "convert one side with `to EUR`" (the left
  side's), shared with `+` in `ops::mismatch`. `MIN`, `MAX`, `MEDIAN`, sorts and
  `XLOOKUP` compare the same way, so they give the hint too. SPEC §8.5 says so.
- Files: also `src/eval.rs` (the `+` hint lives in the evaluator, which knows the
  source text) and `tests/builtins/maths.vx`: seven files.

### Task 5

- Case 36 was not pending (it passed on the base) but didn't do what N3 asks: it read
  its calls from `arity_of`, so a deleted entry was skipped. Now every name in
  `BUILTINS` must have an `arity_of` entry unless it is evaluated lazily (`IF`, `IFS`,
  `SWITCH`, `IFERROR`, `IFNA`, `XLOOKUP`, `PREV`), else "ABS has no entry in
  functions::arity_of" (seen: deleting `ABS`'s entry fails the case with that
  message). The lazy ones' counts are checked with written calls (`IF(true)`,
  `IF(true, 1, 2, 3)`, `SWITCH(1, 1)`, `IFERROR`/`IFNA` with 1 and 3, `XLOOKUP` with 2
  and 5, `IFS` with an odd count). `PREV` counts are the row functions' and are left out.
- **Mutation testing not run in this phase**, as the coordinator asked: the human is
  deciding whether per-phase mutation runs stay, and phase 7 covers it. So the
  "survivors" files change (`maths.vx`, `lookup.vx` cases for survivors) is not made.

### Timings (release, aarch64-apple-darwin, 10-core laptop)

- `MOD(1e9999, 1e-9999)` and `FLOOR(1e9999, 1e-9999)`: `limit`, under 0.01 s;
  `MOD(-1e-9999, 1e9999)`, `CEILING(-1e-9999, 1e9999)`: values, instant.
- **N × M**, 10,000 cells reading a 1,000,000-row table (`d` dates, `a`, `b`; a 33 MB
  file):
  - `COUNT(t.d) + k`: 3.1 s, the count computed once (row-invariant).
  - `COUNT(t.d, k)`, a count per row: `resource` at the default 10^10 steps after
    41.5 s (each count is 1,000,000 steps; about 4 ns a step).
  - `XLOOKUP(k, t.a, t.b)`, found early: `resource` after 7.4 s (each call counts
    2,000,000 steps, its two lists).
  - `XLOOKUP(999990 + MOD(k, 10), t.a, t.b)`, found near the end: `resource` after
    173 s (17 ns a step: each call compares 1,000,000 keys for its 2,000,000 steps;
    within the ~90 ns a step the budget assumes).
  - `IFERROR(XLOOKUP(k, t.a, [k]), 0)`, lists of different lengths: 2.3 s, all of it
    reading the file; no item read.
- `MATCH` and `COUNTIF` aren't vinex built-ins (`COUNTIF` is listed in §13.1 but not
  provided); `COUNT` of a filtered table per row is the `COUNT(t.d, k)` shape above.
- `scripts/perf.py` gains two enforced cases: `xlookuplengths.vx` (10,000 cells,
  lists of 1,000,000 and 1 items; 1.7 s, ceiling 15 s; reading the lists, it would run
  out of steps) and `xlookupmany.vx` (1,000 cells each finding a key near the end of
  a 100,000-row column; 3.3 s, ceiling 15 s). `python3 scripts/perf.py
  target/release/vinex --enforce aarch64-apple-darwin`: every case within its limit
  (66 s).


### Differential (release builds of 0003e88 and f95478f, `calc --json`)

- `SPEC.md`, `README.md` (as Markdown), `examples/pricing.vx`: identical, both at the
  base's text and at HEAD's, apart from HEAD's new §13.4 example, where the base gives
  `MOD(10 USD, 3)` `unit-mismatch`, `FLOOR`/`CEILING` `unknown-name` and a `COUNT` with
  a date 1 (HEAD: 2): the phase's new behaviour.
- `tests/builtins/finance.vx`, `text.vx`: identical. `maths.vx`, `lookup.vx` (new): the
  base differs only in the expected classes — `FLOOR`/`CEILING` `unknown-name`; `MOD`
  with a plain divisor (`unit-mismatch`), of percents (`0.05` → `5%`), of a tiny
  quotient (`limit` → `true`); `COUNT` with dates (2 → 3, 3 → 4); `MEDIAN([])` `arg` →
  `domain`; `LOG(8, 1)` `domain` → `div-zero`; `UNITOF(6%/year)` `"year^-1"` →
  `"%/year"` (so `NUMBER(6%/year, UNITOF(6%/year))` 0.06 → 6); `XLOOKUP` lists of
  different lengths (values → `arg`).
- Fuzz corpora `calc`, `eval`, `document` (33,215 inputs naming a changed function, a
  unit or a currency) and `markdown` (4,934): 4 differ, the same input twice in two
  corpora each: `ROUND(x, -1683.8404)`'s message gains "found -1,683.8404" and the
  `ROUNDDOWN`/`ROUND` hint (whole-number messages, expected). `lexer` and `expr` hold
  expressions, not documents, and weren't run.

### Deviations

For the human: every user-visible change this phase makes beyond the signed-off design
text, and where the phase stops short of it.

User-visible:
- **`prev(col, k)`** accepts a lag of any size (it now uses the whole-number check):
  `prev(a, 1e30)` is blank before the first row (it was `arg`).
- **Quotient limit**: only a quotient above 10^10000 in size is `limit` (the plan:
  "beyond 10^±10000"); a tiny one has an exact result, so `MOD(-1e-9999, 1e9999)` is a
  value (it was `limit`).
- **SPEC §13.4** leaves out the Excel-mode clauses (truncating whole numbers, `arg` for
  an empty `AND`/`OR`/`XOR`, `COUNTBLANK("")`) for phase 6, and `WEEKDAY`'s type for
  phase 5.
- **Messages**: "MOD cannot mix USD and EUR" (also `FLOOR`/`CEILING`), with the hint
  `to USD` when a rate converts; "LOG to base 1 divides by zero (LN(1) is 0)";
  "XLOOKUP's lookup list has 2 items and its return list 1".
- **Comparison currency hint** ("convert one side with `to EUR`") shows wherever two
  currencies are compared: `<`, `==`, and also `MIN`, `MAX`, `MEDIAN`, sorts, `XLOOKUP`.
- **`x to %`** of a rate per time hints "to a monthly rate: `to %/month`", or "to a
  yearly rate: `to %/year`" when `x` is per month.
- **Percentage points** hint puts its code in backticks: "to add percentage points per
  month, write `4%/month + 1%/month`".
- **A percent per time** is written `%/month` in every message and by `UNITOF`, so
  `NUMBER(6%/year, UNITOF(6%/year))` is `6` (it was `0.06`, the unit being `year^-1`);
  finance's rate message says "found %/kg" (it was `kg^-1`).
- **`TEXT`**'s hint for a format that isn't text suggests `"yyyy-mm-dd"` when `x` is a
  date (`"0.00"` otherwise).
- **Case 34** (percent hint per function) left `PENDING` in task 2, not task 4: only
  `CEILING` was missing.
- **Harness**: an `excel-doc` reference may state an Excel error (`# ref excel-doc
  FLOOR: #NUM!`), checked against §13.4's mapping.
- `FLOOR(-2.5, 2)` and `CEILING(2.5, -2)` aren't examples on Microsoft's pages:
  closed-form and `vinex-rule §13.4`.

Internal:
- Tasks 1–4 touched 6–7 files each (test expectations elsewhere that the new messages
  changed: `tests/cli.rs`, `tests/evaluator.rs` 9c, finance's `%/kg`), over the cap.
- `converts_by_rate` extracted from finance's money check and shared with `MOD`.
- The oracle now covers the scalar maths functions (`MOD`, `FLOOR`, `CEILING`, the
  roundings, `INT`, `ABS`, `POWER`, `SQRT`, `LOG`, the aggregates of literals).
- Mutation testing deferred to phase 7 pending the human's decision.
