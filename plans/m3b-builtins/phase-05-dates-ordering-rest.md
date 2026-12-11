# Phase 5: Dates, text ordering and the rest of the library

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phase 1 delivered the E2E test `tests/builtins.rs` (undelivered cases in `PENDING`), the
characterisation harness over `tests/builtins/*.vx` (reference comments
`# ref closed-form = <value>`, `# ref excel-doc <FUNCTION>: <value>`,
`# vinex-rule §N: <text>`) and `scripts/oracle.py`. Phases 2–4 did finance, text, and
numbers, lookups and counts (including the shared whole-number check: a fraction where a
whole number is needed is `arg` with a `ROUNDDOWN` hint, decision D3).

This phase:
- writes the **`DATE` year rule** outside Excel mode (B3, B-S19): the year is the year
  (proleptic Gregorian, as every vinex date), and the 0001–9999 range applies to the
  **result** — today's values, now specified (`DATE(26, 1, 1)` is `0026-01-01`,
  `DATE(0, 13, 1)` `0001-01-01`). Excel mode's rule (years 0–1899 add 1900) is phase 6;
- adds **`WEEKDAY`'s type argument** (B-S8; today `WEEKDAY(d, 2)` is an arity error);
- writes **text ordering** outside Excel mode (B-S17): Unicode code point, case-sensitive,
  as §5's case-sensitive `==` implies (today's behaviour);
- **characterises every built-in not yet covered** and turns on the **coverage guard**
  (case 40), which requires a reference for every Excel-named built-in.

**Depends on:** phases 1, 2 and 4 (the whole-number check is used by `WEEKDAY`'s type and
`DATE`). Phase 3 only for the text built-ins the guard counts.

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
- SPEC in the same phase; remove each delivered case from `PENDING` in its commit.
- No panics on user input.
- **N × M timing rule** (`policies.md`): code that walks a collection is timed on many
  readers of one large value (10,000 cells reading a 1,000,000-item list or a whole
  column); per-item work counts towards `--max-steps`. Timings are Notes, not assertions.
- **"Seen failing"** for characterisation of code not changed:
  `cargo mutants -f src/functions.rs --re 'dates|logic' --test-tool nextest`; survivors
  are review findings.
- List user-visible deviations at the end of the phase.

## The rules this phase implements (SPEC text)

### SPEC §8.4 — after the range paragraph, add

> `DATE(year, month, day)` takes the year as written: `DATE(26, 1, 1)` is `0026-01-01`.
> Months and days overflow into the next or previous year or month, as in Excel
> (`DATE(2026, 13, 1)` is `2027-01-01`, `DATE(2026, 2, 29)` is `2026-03-01`,
> `DATE(2026, 0, 0)` is `2025-11-30`), and the range applies to the result:
> `DATE(0, 13, 1)` is `0001-01-01`, `DATE(0, 1, 1)` is a `domain` error. In Excel mode a
> year from 0 to 1899 adds 1900, as Excel does ([§10.2](#102-excel-mode)).

### SPEC §5 — after the text comparison bullet, add

> - Text orders by Unicode code point, case-sensitive like `==`, in `<`, `>`, `sort by`,
>   `MIN` and `MAX`: `"Zebra" < "apple"` is `true`. A case-insensitive `<` would disagree
>   with `==`, and collations depend on versioned tables. For another order, sort by a
>   computed column (`key = LOWER(name)`). Excel mode compares the lowercase text
>   ([§10.2](#102-excel-mode)).

### SPEC §13.5 Dates (new section)

> ### 13.5 Date functions
>
> - `DATE`: [§8.4](#84-dates). Its parts are whole numbers
>   ([§13.4](#134-numbers-lookups-and-counts)).
> - `WEEKDAY(date, [type])` with Excel's types: `1` (the default) Sunday = 1 … Saturday
>   = 7; `2` Monday = 1 … Sunday = 7; `3` Monday = 0 … Sunday = 6; `11`–`17` Monday,
>   Tuesday … Sunday = 1. Any other type is `domain` (Excel's `#NUM!`).
> - `EDATE(date, months)` and `EOMONTH(date, months)` move by calendar months (the day is
>   clamped to the month's last day; `EOMONTH` gives the last day); `months` is a whole
>   number.
> - `YEAR`, `MONTH`, `DAY` read a date's parts; `DAYS(end, start)` is `end − start`
>   ([§13.1](#131-functions)).
>
> ```vinex isolated
> # vinex 0.1
> early  = DATE(26, 1, 1)               # => 0026-01-01
> wrap   = DATE(2026, 13, 1)            # => 2027-01-01
> monday = WEEKDAY(2026-12-10, 2)       # => 4
> ```

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 37 | `DATE(26, 1, 1)`; `DATE(0, 13, 1)`; `DATE(2026, 13, 1)`; `DATE(2026, 2, 29)`; `DATE(2026, 0, 0)`; `DATE(10000, 1, 1)`; `DATE(0, 1, 1)` | `0026-01-01`; `0001-01-01`; `2027-01-01`; `2026-03-01`; `2025-11-30`; `domain` ×2 |
| 38 | `WEEKDAY(2026-12-10)`; `WEEKDAY(2026-12-10, 2)`; `WEEKDAY(2026-12-10, 3)`; `WEEKDAY(2026-12-10, 16)`; `WEEKDAY(2026-12-10, 4)` | `5`; `4`; `3`; `6`; `domain` (2026-12-10 is a Thursday) |
| 39 | `"a" < "B"`; `"Zebra" < "apple"`; table `n` with column `name` rows `apple`, `Zebra`, `banana`; `get` of `(n sort by name).name` | `false`; `true`; `["Zebra", "apple", "banana"]` |
| 40 | coverage guard over `tests/builtins/*.vx` | see task 4 |

Cases 37 and 39 likely pass on the base build (phase 1 recorded which); if so they are
guards and only the SPEC text is new.

## Characterisation (`tests/builtins/dates.vx`, `tests/builtins/logic.vx`, `maths.vx`)

Built-ins covered here: `IF IFS SWITCH IFERROR IFNA NOT ISBLANK ISERROR ISNUMBER ISTEXT`
(`logic.vx`); `DATE YEAR MONTH DAY WEEKDAY EDATE EOMONTH DAYS` (`dates.vx`); `SIGN SQRT
EXP LN LOG10 PI` (`maths.vx`); `ROWS FIRST LAST prev row` (`logic.vx` or a `tables.vx`).
Each gets a value case and an error case.
- `excel-doc` (cite the `support.microsoft.com` page in a `# docs` line; verify each value
  on the page when writing the file): `DATE(2008, 1, 2)` → 2008-01-02,
  `DATE(2008, 14, 2)` → 2009-02-02, `DATE(2008, 1, 35)` → 2008-02-04;
  `WEEKDAY(2008-02-14)` → 5, `WEEKDAY(2008-02-14, 2)` → 4, `WEEKDAY(2008-02-14, 3)` → 3;
  `EDATE(2011-01-15, 1)` → 2011-02-15, `EDATE(2011-01-15, -1)` → 2010-12-15;
  `EOMONTH(2011-01-01, 1)` → 2011-02-28, `EOMONTH(2011-01-01, -3)` → 2010-10-31;
  `DAYS(2021-03-15, 2021-02-01)` → 42 (vinex: `42 days`); `SIGN(10)` → 1,
  `SIGN(4 - 4)` → 0, `SIGN(-0.00001)` → −1; `IFS`, `SWITCH`, `IFERROR`, `IFNA` page
  examples.
- `closed-form`: extend `scripts/oracle.py` with the date functions (Python `datetime`
  for the proleptic Gregorian calendar, which covers 0001–9999) and `SIGN`; `SQRT`, `EXP`,
  `LN`, `LOG10`, `PI` as `closed-form ~1e-12` (`decimal` at 50 digits).
- `vinex-rule`: `§8.4` (year as written, range on the result), `§13.5`, `§5` (ordering);
  for vinex's own built-ins `ROWS`, `FIRST`, `LAST`, `prev`, `row` the SPEC section that
  defines each (look it up: §9.x for tables).

## Tasks

### Task 1: `DATE` written; `WEEKDAY` types
**Files:**
- `src/functions.rs` (modified: `WEEKDAY` with an optional type; `arity_of` 1–2)
- `SPEC.md` (modified: §8.4 paragraph; §13.5 new)
- `tests/builtins/dates.vx` (new)
- `tests/builtins.rs` (modified: `PENDING`)
- `scripts/oracle.py` (modified: dates)

**Acceptance criteria:**
- [x] cases 37, 38 pass (38 leaves `PENDING`)
- [x] `vinex eval "WEEKDAY(2026-12-10, 1.5)"` → `arg` with the `ROUNDDOWN` hint

### Task 2: Text ordering written
**Files:**
- `SPEC.md` (modified: §5 bullet)
- `tests/builtins/logic.vx` (new: ordering cases citing `vinex-rule §5`)
- `tests/builtins.rs` (modified: `PENDING` if 39 was pending)

**Acceptance criteria:**
- [x] case 39 passes; `cargo run -q -- calc --check SPEC.md` passes

### Task 3: Characterise the rest of the library
**Files:**
- `tests/builtins/logic.vx` (modified)
- `tests/builtins/dates.vx` (modified)
- `tests/builtins/maths.vx` (modified)
- `scripts/oracle.py` (modified)

**Acceptance criteria:**
- [x] every built-in listed above has a value case and an error case, with the
      references listed; `cargo nextest run characterisation` and `oracle.py --check` pass
- [ ] `cargo mutants -f src/functions.rs --re 'dates|logic'` run; survivors either killed
      by a new case or listed in the review — **not run**: mutation testing is deferred
      to phase 7 until the human decides (as in phase 4)

### Task 4: The coverage guard
**Files:**
- `tests/builtins.rs` (modified: case 40; `PENDING`)

**What to implement:** for every `tests/builtins/*.vx`, collect for each built-in name the
cases whose expression's outermost call is that built-in, split into value cases and
error cases (annotation `!code`), and the references above them. Check:
- every Excel-named built-in in `vinex::functions::BUILTINS` (all but `NUMBER`, `UNITOF`,
  `ROWS`, `FIRST`, `LAST`, `PREV`, `ROW`) has ≥ 1 value case, ≥ 1 error case, and ≥ 1
  `excel-doc` or `closed-form` reference;
- `NUMBER`, `UNITOF`, `ROWS`, `FIRST`, `LAST`, `prev`, `row` have ≥ 1 value case, ≥ 1
  error case and a `vinex-rule` citation;
- every `vinex-rule §N` names a SPEC heading that exists.
Failures list every missing item (not only the first).

**Acceptance criteria:**
- [x] case 40 passes and leaves `PENDING`
- [x] removing the only reference of one built-in from a copy of the files fails the
      guard naming that built-in

## Timings (release; Notes, not assertions)

- **N × M:** `WEEKDAY`, `EDATE`, `EOMONTH` over a 1,000,000-row date column, read by
  10,000 cells (`SUM` of a computed column, or 10,000 cells each `COUNT(t.d)`); per-item
  work counted towards `--max-steps`.
- `sort by` a 1,000,000-row text column (unchanged behaviour; recorded as the baseline).

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/`, `tests/builtins/` and the
fuzz corpora. Expected class: `WEEKDAY` with a type (arity `arg` → value or `domain`).
Nothing else (the year and ordering rules keep today's values).

## Phase acceptance
- [x] cases 37–40 delivered
- [x] full gate green on every commit (`git rebase --exec`)
- [x] SPEC §5, §8.4, §13.5 updated; `calc --check SPEC.md` passes
- [ ] per-group mutants run; survivors listed in the review — not run: deferred to
      phase 7 until the human decides
- [ ] review in `reviews/m3b-builtins/phase-05-dates-ordering-rest.md`, blockers and
      should-fix resolved; timings, differential and deviations reported

## Notes (implementation)

### Before task 1: phase 4 re-review R1 and R2

One fix commit (`df0dc69`) with tests, resolution recorded in the phase 4 review: a
negative fraction where a whole number is needed is shown as a decimal ("found -1.5",
it was "-3/2"); a list index out of range says "item 5 is out of range (1 to 2)"
(it said "row") and writes a number beyond `i64` without grouping. SPEC §13.4's
example says "item 1e30".

### Task 1

- `WEEKDAY(date, [type])`: `dates::weekday_from(days, start)` counts days since the
  last `start` (0 Monday … 6 Sunday); each type is a start and a base (1: Sunday, 1;
  2: Monday, 1; 3: Monday, 0; 11–17: Monday … Sunday, 1). The type is read with
  `arg_whole`, so a fraction is `arg` with the hint wrapping the argument as written.
  Any other type is `domain` "WEEKDAY's type must be 1, 2, 3 or 11 to 17, found 4"
  (the number as displayed, without grouping: "found 100000", "found 1e30"). Excel
  mode reads the type the same way until phase 6.
- Case 37 already passed (phase 1); 38 leaves `PENDING`. Case 36's own arity table now
  has `WEEKDAY` 1–2.
- SPEC: §8.4's `DATE` paragraph **without** the plan's last sentence ("In Excel mode a
  year from 0 to 1899 adds 1900"): today's Excel mode doesn't, and phase 6 writes it
  with §10.2, as phase 4 left its Excel-mode clauses. §13.5 is new (with the
  `WEEKDAY` message), §13.4's whole-number list gains `WEEKDAY`'s type, §13.1's
  optional arguments `WEEKDAY(date, [type])`, §12.1's `domain` the `WEEKDAY` type.
- **Harness:** a stated value may be a date (`# ref closed-form = 2011-02-15`, `# ref
  excel-doc EDATE: 2011-02-15`), compared with the JSON `value` of a `date`
  (`the_harness_compares_a_date`, red first). **Oracle:** `DATE` (months and days
  roll over; the range on the result; years shifted by 400-year cycles of 146,097 days
  so Python's `datetime` covers year 0 and below), `WEEKDAY` (from `isoweekday`),
  `EDATE`, `EOMONTH`, `DAYS` (in `day`), `YEAR`, `MONTH`, `DAY`, and date references
  in `--check` (`the_oracle_computes_dates`, `the_oracle_checks_a_date_reference`).
- Microsoft's `DATE` and `WEEKDAY` pages (fetched 2026-12-10): every value the plan cites
  is on them, as are `DATE(2008, -3, 2)` and `DATE(2008, 1, -15)`, `#NUM!` for a year
  of 10000 or more, and `#NUM!` for a `WEEKDAY` type out of the table. `DATE(108, 1, 2)`
  (Excel 2008-01-02) is a `vinex-rule §8.4` case: vinex gives `0108-01-02`.

### Task 2

- Case 39 already passed (phase 1): no code change; it and `logic.vx` guard today's
  order. Rust compares `str` by UTF-8 bytes, which is code point order (`"é" > "z"`,
  U+1F600 after U+FFFF are cases).
- SPEC §5's bullet names `<`, `>`, `<=`, `>=` and `sort by`, **not `MIN` and `MAX`**
  as the plan wrote: they refuse text (`type` "MIN needs numbers or dates, found
  text"), so the bullet says so. Excel mode's lowercase comparison is today's (§10.2).
- `tests/builtins/logic.vx` (new): 10 `vinex-rule §5` cases, including `sort by` and the
  lowercase-key recipe, and `MIN` of text.

### Task 3

- **Microsoft's pages** (fetched 2026-12-10, `support.microsoft.com/en-us/excel/functions/<name>-function`;
  `ISBLANK`…`ISTEXT` share `is-functions`). Verified and used as `excel-doc`: every
  value the plan cites (`DATE`, `WEEKDAY`, `EDATE`, `EOMONTH`, `DAYS` 42, `SIGN`), plus
  `EDATE(…, 2)`, `DAYS` 364, `YEAR` 2023/2025 (the page's descriptions say 2008 and
  2010, its results and cells 2023 and 2025), `MONTH` 4, `DAY` 15, `EXP` 2.71828183 and
  7.3890561, `LN` 4.4543473, 1 and 3, `LOG10` 1.9345, 1 and 5, `PI` 3.141592654, `IFS`'s
  58 grade ("F") and `#N/A`, `SWITCH`'s four rows (the `WEEKDAY(A2)` one is left out:
  `A2 = 2` is Excel's serial 2, read through the 1900 leap-year bug), `IFERROR`'s 6
  and message, the IS functions' `ISBLANK("Gold")`, `ISERROR(#REF!)` (written
  `ISERROR([1][2])`), `ISNUMBER(4)`, `ISNUMBER(330.92)`, `ISTEXT("Region1")`,
  `EOMONTH`'s `#NUM!` past the range, and the two `XOR` examples (now with
  `excel-doc` bool references). **No value on the page** (images only, or a
  description): `IF`, `IFNA`, `NOT`, `AND`, `OR` — closed-form only.
- **Harness:** a stated value may be a bool (`# ref closed-form = true`), compared
  with the JSON `value` of a `bool` (`the_harness_compares_a_bool`, red first);
  dates and bools share one `Literal` kind.
- **Oracle** (`the_oracle_computes_logic_lookups_and_the_last_maths`,
  `the_oracle_checks_a_bool_reference`, both red first): comparisons (`==`, `!=`, `<`,
  `>`, `<=`, `>=`; text by code point, a unit beside a plain number `unit-mismatch`,
  other kinds `type`), list literals, bools; lazy `IF`, `IFS`, `SWITCH`, `IFERROR`,
  `IFNA` and the IS functions (which look at an error); `AND`/`OR`/`XOR` over bools
  and lists, `NOT`, `XLOOKUP` over lists (same lengths, first match, fallback),
  `VALUE` of plain numeric text (grouping, percent), `SIGN`, and `EXP`, `LN`, `LOG10`,
  `PI` at 50 digits (`PI` from its 50-decimal constant). It caught two wrong values I
  wrote (`LN(2.7182818)` and `EDATE(2023-02-28, 12)`).
  `the_oracle_refuses_an_expression_outside_its_subset` now uses `ROWS([1, 2])`
  (`SIGN` is in the subset).
- **Cases:** `logic.vx` gains the logic functions (47 cases); `dates.vx` `YEAR`,
  `MONTH`, `DAY`, `EDATE`, `EOMONTH`, `DAYS` (26); `maths.vx` `SIGN`, `EXP`, `LN`,
  `LOG10`, `PI`, `NUMBER`, `UNITOF` and an error case for `SUM`, `PRODUCT`, `MAX`,
  `ABS`, `ROUNDUP`, `ROUNDDOWN`, `INT`, `COUNT`, `COUNTA`, `COUNTBLANK`; `text.vx` the
  `LOWER`/`PROPER`/`TRIM` errors and closed-forms for `VALUE`; `finance.vx` a `PV`
  error; `lookup.vx` closed-forms for `XLOOKUP`; `tables.vx` (new) `ROWS`, `FIRST`,
  `LAST`, `prev` and `row`. `prev` and `row` work only in a computed column, so their
  value cases are `tables.vx`'s `flows` columns (`n = row()`, `previous = prev(amount)`,
  `two_back = prev(amount, 2)`), whose cells `calc --check` recomputes (a wrong cell
  is "would change"); their error cases are top-level calls (`arg`).
- `vinex-rule` sections: `prev`, `row` §9.5 (row functions); `ROWS`, `FIRST`, `LAST`
  §9.6 and §13.1; `NUMBER`, `UNITOF` §8.3.
- Files: nine (seven `.vx`, the oracle, the harness's tests), over the cap: the
  built-ins missing an error case live in the files of their groups.

### Task 4

- `coverage_of(dir)` (case 40 calls it on `tests/builtins/`): a case is a top-level
  declaration with a `# =>` annotation whose formula is one call (`outermost_call`:
  the name, then its matching `)` at the end, text literals skipped), or a table's
  computed column whose formula is one call: a value case when a cell shows a value,
  an error case when one shows an error (`calc --check` recomputes the cells). That is
  how `prev` and `row`, which work only in a computed column, get value cases. Names
  are compared in upper case (`prev`, `row` are reported in lower case).
- References count for the declaration they precede. Excel-named built-ins need an
  `excel-doc` or `closed-form` reference; `NUMBER`, `UNITOF`, `ROWS`, `FIRST`, `LAST`,
  `prev`, `row` a `vinex-rule` citation. Every `vinex-rule §N` must name a SPEC heading.
  Every failure is listed ("PI: no excel-doc or closed-form reference", "prev: no
  value case", "<file>:<line>: SPEC.md has no section §99.9").
- Tests: `the_coverage_guard_names_a_built_in_without_a_reference` (a copy of the files
  without `PI`'s two references; red on a stub), and
  `the_coverage_guard_reads_computed_columns_and_lists_every_failure` (`prev`'s columns
  replaced, a rule citing §99.9; seen failing with `row: no value case` when the
  column reading is switched off).


### Timings (release, aarch64-apple-darwin, 10-core laptop)

Files generated in a private directory: 1,000,000 dates spread over 2000…9940.

- Reading the 1,000,000-date table alone (`COUNT(t.d)`): 1.3 s.
- One computed column each: `WEEKDAY(d, 2)` then `SUM`: 2.6 s; `EDATE(d, 1)` then
  `COUNT`: 2.0 s; `EOMONTH(d, -1)` then `COUNT`: 2.0 s; all three columns: 4.0 s. Each
  row's call is counted: the `WEEKDAY` file is `resource` under `--max-steps 5000000`.
- **N × M:** 10,000 cells each `COUNT(t.w) + k` over the `WEEKDAY` column: 2.1 s (the
  count is row-invariant, computed once). 1,000 cells each `COUNT(t.w, k)` (a count
  per row over the 1,000,000-row column): 3.9 s, phase 4's in-place count; 10,000 of
  them is the `countmany` class (10^10 steps, `resource` at the default budget). The
  date built-ins add no per-reader work: each column is computed once.
- `sort by` a 1,000,000-row text column (3–12 letters, `é` included), both ways
  (`FIRST(s sort by name)`, `LAST(s sort by name desc)`): 3.9 s, the baseline
  (behaviour unchanged).
- `scripts/perf.py` gains two enforced cases, `datecols.vx` (the three columns,
  4.2 s, ceiling 10 s) and `sorttext.vx` (the sort both ways, 3.9 s, ceiling 10 s).
  `python3 scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every
  case within its limit.

### Differential (release builds of `6f5b9e8` and `09aedbc`, `calc - --json`)

Every input through both builds: SPEC.md and README.md (as Markdown), `examples/`,
HEAD's `tests/builtins/*.vx`, the `calc`, `document` and `markdown` corpora whole, and
the `eval`, `expr` and `lexer` corpora through `eval --json` (66,375 inputs; 56,224
run, the rest not UTF-8 text, empty, or holding a NUL, so not an expression).
**18 differ**, each in an expected class:

- SPEC.md: the new §13.5 example's `WEEKDAY(2026-12-10, 2)` (base: `arg` "WEEKDAY
  takes 1 argument(s), got 2").
- `dates.vx` (new): the `WEEKDAY` lines with a type (base: the same `arg`; HEAD: values,
  `domain` for types 4 and 0, the hinted `arg` for 1.5). `maths.vx`: two negative
  fractions, "found -1/2" → "found -0.5" (R1).
- Fuzz: 13 `expr` inputs index a list out of range, "row 288 is out of range (1 to 1)"
  → "item 288 …" (R2); one `expr` and two `document` inputs pass a negative fraction as
  `ROUND`'s digits, "found -186627443909291/62500000000" → "found -2986.039102548656"
  (R1).
- README.md, `examples/`, `logic.vx`, `tables.vx` and the other characterisation files
  are identical: the year rule and the text order keep today's values.

### Deviations

For the human: every user-visible change this phase makes beyond the signed-off design
text, and where the phase stops short of it.

User-visible:
- **`WEEKDAY`'s type message** (the plan left it open): `domain` "WEEKDAY's type must
  be 1, 2, 3 or 11 to 17, found 4" (the number in full, without grouping or rounding: review F6). A
  fractional type is `arg` with the `ROUNDDOWN` hint, as every whole-number argument.
  Excel mode reads the type the same way until phase 6.
- **SPEC §8.4 leaves out** the plan's Excel-mode sentence ("a year from 0 to 1899 adds
  1900"): today's Excel mode takes the year as written, and phase 6 writes the rule
  with §10.2 (as phase 4 left its Excel-mode clauses).
- **SPEC §5's ordering bullet doesn't name `MIN` and `MAX`**: they refuse text (`type`
  "MIN needs numbers or dates, found text"), so the bullet says so instead; it names
  `<`, `>`, `<=`, `>=` and `sort by`.
- **Phase 4 re-review fixes:** a negative fraction where a whole number is needed is
  shown as a decimal ("found -1.5", was "-3/2"); a list index out of range names an
  item ("item 5 is out of range (1 to 2)", was "row 5") and a number beyond `i64`
  is written without grouping.
- **A built-in argument of the wrong kind is `type`** (review F5, decided): text, a bool
  or a date where a number is needed (`ABS("a")`, `ROUND(1, true)`), a number or text
  where a date is needed (`YEAR(45000)`), a value that isn't a table or list
  (`ROWS(5)`, `LAST(5)`), `XLOOKUP` without two lists, and a bool as a row index
  (`t[flag]`) were `arg`. `arg` stays for the wrong number of arguments and for a
  value's form (a fraction where a whole number is needed, a timing flag, a range).
  SPEC §12.1's `type` and `arg` rows say so.
- **Excel mode refuses a `DATE` year below 0 or from 10000** (review F8, as Microsoft's
  `DATE` page documents `#NUM!`): `domain` "Excel's DATE takes a year from 0 to 9999,
  found 10000", ahead of phase 6. Outside Excel mode only the result's range counts
  (`DATE(10000, -1, 1)` is `9999-11-01`, `DATE(-1, 25, 1)` is `0001-01-01`), written in
  §8.4; §10.2 names the Excel-mode rule.

Internal:
- Task 3 touched nine files (seven `.vx`, the oracle, the harness's tests), over the
  per-task cap.
- The harness and the oracle read date and bool references; the oracle computes the
  date functions, comparisons, lists, the logic functions, `XLOOKUP`, `VALUE`, `SIGN`,
  `EXP`, `LN`, `LOG10` and `PI`.
- The coverage guard counts a table's computed column as a case (how `prev` and `row`
  get value cases); `tests/builtins/tables.vx` is new.
- Mutation testing not run (deferred to phase 7 pending the human's decision).
