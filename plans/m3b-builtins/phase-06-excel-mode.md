# Phase 6: Excel mode

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phases 1–5 delivered the E2E test `tests/builtins.rs` (undelivered cases in `PENDING`),
the characterisation harness over `tests/builtins/*.vx` (reference comments
`# ref closed-form = <value>`, `# ref excel-doc <FUNCTION>: <value>`,
`# vinex-rule §N: <text>`), `scripts/oracle.py`, the coverage guard, and every built-in's
rules **outside** Excel mode: finance (§13.2), text (§13.3: character functions read a
plain number's canonical text; quantities, dates, booleans are `type`), numbers, lookups
and counts (§13.4: whole-number arguments `arg` with a `ROUNDDOWN` hint, `0^0` = 1, empty
`AND`/`OR`/`XOR` `true`/`false`/`false`), dates (§13.5), text order by code point (§5).

**Excel mode** (grids and `table … excel`, SPEC §10.2) promises Excel's results. This
phase makes every built-in keep that promise for the coercions §10.2 lists, and adds what
it doesn't list yet: `TRUE`/`FALSE` (roadmap §6), blanks as `0`/`""` in **every**
built-in argument (today `ABS(A9)` of an empty cell is a `blank` error), booleans,
numeric text and dates as serials, Excel's **reference rule** for aggregates, General
format, the `DATE` year rule, truncation of fractions, `0^0` `domain`, and the rest.
It also writes SPEC **§13.6 Differences from Excel**, the exhaustive list.

Audit findings: B-S16 (every bullet), B-N9 (`IF("TRUE", 1, 2)` is `type` today), B3/B-S19
Excel-mode year rule; the M3a carry-over `ABS(A3)` of a blank cell.

Today, with the grid of case 41: `ABS(A9)` → `!blank`, `MAX(A4, 3)` → `!type`,
`SUM(A1:A5)` → `!type`, `A5 > 40000` → `false` (dates compared as days since 1970),
`IF("TRUE", 1, 2)` → `!type`, `"x" & 1/3` → `"x0.333333"`, `DATE(26, 1, 1)` →
`0026-01-01`, `TRUE + 1` → `!unknown-name`, `A9 >= ""` → `false`, `SUM(A3)` → `1`,
`SUM(TRUE, 1)` → `!unknown-name`, `"A" < "a"` → `false`, a cell `A6: TRUE` → `"TRUE"`
(text). Excel mode is unstable in 0.1; its undocumented corners are verified by 0.2's
importer against Excel's cached values (roadmap §2, amended §3).

**Depends on:** phase 3 (the canonical-text path General format extends), phase 4
(`FLOOR`, `CEILING`, the whole-number check, `0^0`, empty `AND`/`OR`/`XOR`), phase 5
(`DATE`, `WEEKDAY`, the coverage guard).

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
  exemption-list entry touched (`SEE_ERRORS`, `SEE_BLANKS`, `EXCEL_COUNTS`) gets its own
  case, seen failing by removing the entry.
- No panics on user input.
- **N × M timing rule** (`policies.md`): code that walks a collection is timed on many
  readers of one large value (10,000 cells reading a 1,000,000-item list or a whole
  column); per-item work counts towards `--max-steps`. Timings are Notes, not assertions.
- **"Seen failing"** for unchanged code: `cargo mutants -f src/ops.rs --in-diff <diff>`
  and `cargo mutants -f src/functions.rs --in-diff <diff>` on the phase's changes;
  survivors are review findings.
- List user-visible deviations at the end of the phase.

## The rules this phase implements (SPEC text)

### SPEC §4.3 — add to the keywords

> In Excel mode (grids and `excel` tables) `TRUE` and `FALSE`, in any letter case, are
> the booleans in formulas; `$TRUE` reaches a top-level value of that name. Outside
> Excel mode `TRUE` is an ordinary name (an undeclared `TRUE` is `unknown-name` with the
> hint "did you mean `true`?").

### SPEC §9.3 — Excel-mode data cells

> In a grid or an `excel` table, a cell `TRUE` or `FALSE` (any letter case, unquoted) is
> a boolean.

### SPEC §10.2 — replace the bullet list with

> - blanks are `0` in arithmetic and `""` in text, in operators and in every built-in
>   argument (`ABS(A9)` of an empty cell is `0`)
> - `TRUE` and `FALSE` (any case) are booleans ([§4.3](#43-identifiers-and-keywords)),
>   `1`/`0` in arithmetic; numbers are true when non-zero in conditions, and the text
>   `"TRUE"`/`"FALSE"` (any case) too (`IF("TRUE", 1, 2)` is `1`; other text is `type`)
> - text that reads as a number is converted in arithmetic (`"5" + 1 = 6`)
> - **dates are serial numbers**, counted in days from 1899-12-30 (`2026-01-01` is
>   46023): in arithmetic (date ± number → date, date − date → plain number), in
>   comparisons with numbers (`A5 > 40000`), and as function arguments; they display as
>   dates. Excel counts a 29 February 1900 that never existed, so its serials 1–60 are
>   one more than vinex's and its serial 0 is "1900-01-00" ([§13.6](#136-differences-from-excel))
> - text comparison compares the lowercase text (`"A" < "a"` is `false`,
>   `"a" == "A"` is `true`); `sort by` is stable, so equal keys keep their order
> - **argument coercion**: each built-in argument converts by what the parameter takes
>   (table below)
> - **the reference rule**: `SUM`, `PRODUCT`, `AVERAGE`, `MEDIAN`, `MIN`, `MAX` and
>   `COUNT` skip text and booleans that come from a **reference** — a cell reference or
>   range, or in an `excel` table a column read in its row — and convert them only when
>   given directly, as a literal or a computed value: with `A3: true` and `A4: "5"`,
>   `SUM(A3)` is `0`, `MAX(A4, 3)` is `3`, `SUM(TRUE, 1)` is `2`. `AND`, `OR` and `XOR`
>   read booleans and numbers (non-zero is true) from references and skip only text and
>   blanks there: `AND(A3)` is `true`. Ranges count dates as their serials
> - `COUNT` skips error arguments, `COUNTA` counts them and `COUNTBLANK` doesn't, as Excel
>   does (`COUNT(A1, A2)` with `A2` an error is `1`); `COUNTBLANK` counts cells holding
>   `""` too; other functions return the first error ([§12.2](#122-semantics))
> - lookups never match an empty cell *(unchanged text)*
> - `&`, `CONCAT`, `TEXTJOIN` and the character functions format numbers with Excel's
>   **General format**: at most 15 significant digits, rounded half away from zero, no
>   trailing zeros or point, no grouping (`"x" & 1/3` is `"x0.333333333333333"`,
>   `"x" & 1234567` is `"x1234567"`, `LEN(1/3)` is `17`); scientific
>   (`1.23456789012346E+17`, `1E-10`) when the rounded magnitude is at least 10¹⁵ or
>   below 10⁻⁹. Booleans are `"TRUE"`/`"FALSE"`, dates their serial. A quantity with a
>   unit in a character function is `type`
> - `TEXT` of a date with a number format is its serial (`TEXT(A5, "0")` is
>   `"46023"`), of a number with a date format the date of that serial; numeric text is
>   formatted, other text returned unchanged
> - `DATE`'s year from 0 to 1899 adds 1900 (`DATE(26, 1, 1)` is `1926-01-01`); below 0 or
>   above 9999 is `domain`
> - a fraction where a whole number is needed is truncated toward zero
>   (`LEFT("abc", 1.9)` is `"a"`, `EDATE(d, 1.5)` moves one month)
> - `0^0` and `POWER(0, 0)` are `domain` (Excel's `#NUM!`); the finance `type` is `1`
>   when non-zero; `ISNUMBER(date)` is `true`; `AND`, `OR`, `XOR` with no logical value
>   are `arg`
> - `INDEX`, `MATCH`, `OFFSET`, `INDIRECT` … *(unchanged text)*
>
> **Argument coercion in Excel mode:**
>
> | Parameter takes | blank | bool | text | date | number |
> |-----------------|-------|------|------|------|--------|
> | a number | `0` | `1` / `0` | read as a data cell (`"5"` → 5), else `type` | its serial | — |
> | text | `""` | `"TRUE"` / `"FALSE"` | — | its serial, General | General format |
> | a date | serial 0 (`1899-12-30`) | serial 1 / 0 | read as a data cell (`"2026-01-01"`), else `type` | — | the date with that serial |
> | a condition | `false` | — | `"TRUE"`/`"FALSE"` in any case, else `type` | `true` | non-zero is `true` |

### SPEC §13.6 Differences from Excel (new section)

> ### 13.6 Differences from Excel
>
> Built-ins match Excel unless listed here. Characterisation files cite these entries.
>
> **Outside Excel mode:**
> - exact arithmetic instead of 15-digit floating point ([§8.1](#81-exact-arithmetic));
> - no implicit conversion ([§5](#5-values-and-types)) except a plain number's canonical
>   text in character functions, so a bool, a date or a quantity there is `type` (Excel:
>   `LEFT(TRUE, 1)` is `"T"`; `LEN` of a date counts its serial);
> - blanks are errors where a value is needed ([§9.7](#97-blank-handling)); errors in
>   arguments ([§12.2](#122-semantics));
> - a fraction where a whole number is needed is `arg` (Excel truncates);
> - `DATE` years 0–1899 are those years (Excel adds 1900); a year below 0 or from 10000
>   counts only through the result's range (`DATE(10000, -1, 1)` is `9999-11-01`; Excel
>   `#NUM!`);
> - text compares and orders by code point, case-sensitive (Excel: case-insensitive);
> - `0^0` is `1` (Excel `#NUM!`);
> - `MOD` is exact within §8.1's range (Excel fails from a quotient of 2²⁷);
> - `TEXT` of text is `type`; the finance `type` other than 0 or 1 is `arg`;
>   `ISNUMBER(date)` is `false`;
> - `&`, `CONCAT`, `TEXTJOIN` use display text (Excel: General format);
> - `AND`, `OR`, `XOR` with no logical value are `true`, `false`, `false` (Excel
>   `#VALUE!`);
> - finance arguments carry units and periods ([§13.2](#132-finance-functions-and-units)).
>
> **In both modes:**
> - character functions count code points (Excel: UTF-16 units; `LEN("👍🏽")` is 2, not 4);
> - `FIND` with no match is `not-found` (Excel `#VALUE!`), so `IFNA` catches it;
> - serials before 1900-03-01 differ by one (Excel's 29 February 1900); serial 0 is
>   1899-12-30, so `YEAR(A9)` of an empty cell is 1899 (Excel 1900) and `DAY(A9)` 30
>   (Excel 0); `YEAR(TRUE)` is 1899 (Excel 1900);
> - text order may differ from Excel's collation for punctuation and accented letters:
>   Excel mode compares the lowercase text by code point, so `"~" < "a"`, `"é" < "f"` and
>   `"ß" < "t"` are `false` (Excel's collation: TRUE, unverified);
> - month and day names are English.
>
> **Vinex rules where Excel's result is undocumented** (unverified until the 0.2
> importer checks them against Excel's cached values):
> - `FLOOR(x, 0)` is `div-zero`;
> - `TEXT` of a negative value that rounds to zero prints no sign;
> - General format switches to scientific at 10¹⁵ and below 10⁻⁹;
> - the finance `type` in Excel mode: non-zero is `1` (as LibreOffice);
> - `IF("TRUE", …)` accepts the text as a condition.

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 41 | `x.vx` (below): `get x.vx g.B1 g.B2 g.B3 g.B4 g.B5 g.B6 g.B7 g.B8 g.B9 g.B10 g.B11 g.B12 g.A6` | exactly the output below, exit 0 |
| 42 | grid `A1: 5`, `A3: true`, `A4: "5"`, `A5: 2026-01-01`, `A9` empty; formulas `= ROUND(A9, 0)`, `= MOD(A9, 2)`, `= LEN(A9)`, `= UPPER(A9)`, `= A5 * 1`, `= YEAR(45000)`, `= COUNT(A1:A5)`, `= MAX(A3, 0)`, `= YEAR(A9)`, `= AND(A3)`, `= OR(A1:A4)`, `= AND(A3, A4, A9)` | `0`, `0`, `0`, `""`, `46,023`, `2,023`, `2`, `0`, `1,899`, `true`, `true`, `true` |
| 43 | grid (as 42): `= LEFT("abc", 1.9)`, `= EDATE(A5, 1.5)`, `= 0^0`, `= POWER(A9, 0)`, `= PMT(5%, 30, 100, 0, 2)`, `= IF("yes", 1, 2)`, `= LEN(1/3)`, `= "x" & 1234567`, `= TEXT(A5, "0")` | `"a"`, `2026-02-01`, `domain` ×2, `-6.1954`, `type`, `17`, `"x1234567"`, `"46023"` |
| 44 | top level `y = TRUE`; `z = ISNUMBER(2026-01-01)`; grid `= ISNUMBER(A5)`; grid `= "a" == "A"` | `unknown-name`, hint contains "did you mean `true`?"; `false`; `true`; `true` |
| 45 | `table t excel` with column `a` rows `TRUE`, `"5"`, empty, and computed `c = a + 1`, `s = SUM(a)`, `ok = AND(a)` | `c`: `2`, `6`, `1`; `s` in row 1 `0` (a column read in its row is a reference); `ok` in row 1 `true` |

`x.vx` (use SPEC §10.1's exact grid syntax; keep the cells and formulas):

```vinex skip
# vinex 0.1
grid g
  A1: 5
  A3: true
  A4: "5"
  A5: 2026-01-01
  A6: TRUE
  B1: = ABS(A9)
  B2: = MAX(A4, 3)
  B3: = SUM(A1:A5)
  B4: = A5 > 40000
  B5: = IF("TRUE", 1, 2)
  B6: = "x" & 1/3
  B7: = DATE(26, 1, 1)
  B8: = TRUE + 1
  B9: = A9 >= ""
  B10: = SUM(A3)
  B11: = SUM(TRUE, 1)
  B12: = "A" < "a"
```

```text
g.B1 = 0
g.B2 = 3
g.B3 = 46,028
g.B4 = true
g.B5 = 1
g.B6 = "x0.333333333333333"
g.B7 = 1926-01-01
g.B8 = 2
g.B9 = true
g.B10 = 0
g.B11 = 2
g.B12 = false
g.A6 = true
```

(`B3`: 5 + 46,023; `A3` and `A4` are skipped in the range.)

## Characterisation (`tests/builtins/excel.vx`) and oracle

A grid (or several) exercising, per built-in group, the coercion table, the reference
rule, serials, General format, the year rule, truncation, `0^0`, `type` non-zero,
`COUNTBLANK("")`, `ISNUMBER(date)`, `IF("TRUE")`, `TRUE`/`FALSE`. References:
- `excel-doc` where Microsoft documents it: `SUM`/`MAX`/`AVERAGE` pages ("If an argument
  is an array or reference, only numbers in that array or reference are used"); `AND`/`OR`
  pages ("If an array or reference argument contains text or empty cells, those values
  are ignored"); `COUNTBLANK` (cells with `""` are counted); `DATE` (year 0–1899 adds
  1900: `DATE(108, 1, 2)` → 2008-01-02); `CEILING.PRECISE`'s zero significance (for
  `CEILING(x, 0)` → 0); `0^0`/`POWER(0, 0)` → `#NUM!` on the `POWER` page if stated,
  otherwise `vinex-rule §13.6`. Cite each URL in a `# docs` line; verify each when
  writing the file.
- `closed-form`: serial arithmetic (`datetime` from 1899-12-30) and General format (a
  Python implementation of the rule above) in `scripts/oracle.py`.
- `vinex-rule §13.6` for the undocumented corners listed there.

## Tasks

### Task 1: `TRUE`/`FALSE` in Excel mode
**Files:**
- `src/eval.rs` (modified: in Excel mode an unresolved `TRUE`/`FALSE`, any case, is the
  boolean; `$TRUE` reaches a top-level value)
- `src/doc.rs` (modified: Excel-mode data cells `TRUE`/`FALSE` are booleans)
- `SPEC.md` (modified: §4.3, §9.3)
- `tests/builtins/excel.vx` (new)
- `tests/builtins.rs` (modified)

**Acceptance criteria:**
- [x] grid `= TRUE + 1` → `2`; cell `A6: TRUE` → `true`; top-level `y = TRUE` →
      `unknown-name` with hint "did you mean `true`?"
- [x] a grid formula `= $TRUE` with a top-level `TRUE = 5` → `5`

### Task 2: The coercion table (blanks, booleans, numeric text, dates)
**Files:**
- `src/functions.rs` (modified: per-parameter coercion in Excel mode)
- `src/ops.rs` (modified: `excel_num`, serials)
- `src/eval.rs` (modified: the generic blank-argument check in Excel mode)
- `SPEC.md` (modified: §10.2 blanks, coercion table, serials)
- `tests/builtins/excel.vx` (modified)

**Acceptance criteria:**
- [x] grid `= ABS(A9)` → `0`, `= ROUND(A9, 0)` → `0`, `= LEN(A9)` → `0`, `= UPPER(A9)` →
      `""`, `= A5 * 1` → `46,023`, `= YEAR(45000)` → `2,023`, `= YEAR(A9)` → `1,899`
- [x] grid `= A5 > 40000` → `true`

### Task 3: The reference rule; `AND`/`OR`/`XOR`; `COUNTBLANK`
**Files:**
- `src/eval.rs` (modified: mark each argument as reference or direct, by its syntax: a
  cell reference, a range, or in an `excel` table a column name read in its row)
- `src/functions.rs` (modified: aggregates skip text/bool from references; `AND`/`OR`/
  `XOR` skip only text and blanks from references; empty logical input `arg` in Excel
  mode; `COUNTBLANK` counts `""`)
- `SPEC.md` (modified: §10.2 reference rule, counts)
- `tests/builtins/excel.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**Acceptance criteria:**
- [x] cases 42 and 45 pass and leave `PENDING`
- [x] grid `= SUM(A3)` → `0`, `= SUM(TRUE, 1)` → `2`, `= MAX(A4, 3)` → `3`,
      `= AND(A9)` (only a blank) → `arg`

### Task 4: General format, serials in text, `TEXT` in Excel mode, comparisons
**Files:**
- `src/value.rs` (modified: General format)
- `src/ops.rs` (modified: `&` in Excel mode; date vs number comparison by serial)
- `src/functions.rs` (modified: `CONCAT`, `TEXTJOIN`, character functions, `TEXT`)
- `SPEC.md` (modified: §10.2 General format, `TEXT`, comparison)
- `tests/builtins/excel.vx` (modified)

**Acceptance criteria:**
- [x] grid `= "x" & 1/3` → `"x0.333333333333333"`, `= "x" & 1234567` → `"x1234567"`,
      `= LEN(1/3)` → `17`, `= "x" & 10^17 * 1.23456789012346` →
      `"x1.23456789012346E+17"`, `= "x" & 10^-10` → `"x1E-10"`, `= TEXT(A5, "0")` →
      `"46023"`, `= "A" < "a"` → `false`, `= "a" == "A"` → `true`

### Task 5: Excel's numeric rules and §13.6
**Files:**
- `src/functions.rs` (modified: `DATE` +1900, truncation instead of `arg`, finance `type`
  non-zero, `ISNUMBER(date)`, `IF` text conditions)
- `src/ops.rs` (modified: `0^0` `domain` in Excel mode)
- `SPEC.md` (modified: §10.2 remaining bullets; §13.6 new)
- `tests/builtins/excel.vx` (modified; its undocumented corners cite `vinex-rule §13.6`)
- `tests/builtins.rs` (modified: `PENDING`)

Citations in the other files (`§13.2`–`§13.5`, `§5`, `§8.4`) stay valid and are not
renamed.

Excel-mode text order (phase 5 review F7): characterise grid cells `= "~" < "a"`,
`= "é" < "f"` and `= "ß" < "t"` (each `false`) in `tests/builtins/excel.vx`, citing
`vinex-rule §13.6` as unverified against Excel's collation.

Already delivered in phase 5 (review F8): in Excel mode a `DATE` year below 0 or from
10000 is `domain` ("Excel's DATE takes a year from 0 to 9999, found 10000"), in §8.4 and
§10.2. This task adds only the +1900 for years 0–1899, and lists `date_year_past` and
`date_year_negative` (`tests/builtins/dates.vx`) under §13.6.

**Acceptance criteria:**
- [x] cases 41, 43, 44 pass and leave `PENDING`
- [x] `cargo run -q -- calc --check SPEC.md` passes; the coverage guard (case 40) passes

## Timings (release; Notes, not assertions)

- A 100,000-cell grid chain `= A{n-1} & ""` (General formatting, linear).
- `SUM(A1:A1000000)` over 1,000,000 date cells (serials).
- **N × M:** 10,000 cells each `MAX(A1:A100000)` over a column of text and booleans (the
  reference rule skipping cells); 10,000 rows of an `excel` table each `AND(a)`; per-item
  work counted towards `--max-steps`.

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/`, `tests/builtins/` and the
fuzz corpora. Expected classes, **Excel-mode cells only**: coercions (blanks, booleans,
numeric text, dates), the reference rule, serial comparisons, General format, `TRUE`/
`FALSE`, the year rule, truncation, `0^0`, finance `type`, `COUNTBLANK("")`,
`ISNUMBER(date)`, `IF("TRUE")`. Nothing outside grids and `excel` tables changes.

## Phase acceptance
- [x] cases 41–45 delivered
- [x] full gate green on every commit (`git rebase --exec`, from 2b77418 to the perf commit)
- [x] SPEC §4.3, §9.3, §10.2, §13.6 updated; `calc --check SPEC.md` passes
- [ ] mutants on the phase diff run; survivors listed in the review — **deferred**:
      mutation testing (cargo-mutants) is on hold until the human decides; not run
- [ ] review in `reviews/m3b-builtins/phase-06-excel-mode.md`, blockers and should-fix
      resolved; timings, differential and deviations reported

## Notes (implementation)

### Task 1

- In Excel mode a name `TRUE`/`FALSE` (any case) is the boolean **before** any other
  lookup, so a top-level `TRUE = 5` is reached only as `$TRUE` (as a cell-shaped name,
  §10.1). The static resolver knows them too (its `Place` gained `excel`: grids and
  `excel` tables' rows). Outside Excel mode every `unknown-name` for `TRUE`/`FALSE` in
  another case has the hint "did you mean `true`?" (resolve's `unknown_name`, which
  the evaluator's unknown names use as well).
- Data cells: grids and `excel` tables read `TRUE`/`FALSE` (any case, unquoted) as
  booleans, except in a `: text` column (§9.3's text-column rule); `vinex set` reads a
  cell back the same way (`literal_cell` takes the table's `excel`).
- **Harness:** a grid cell is a case (`g.B1`); a grid's references are indented with
  its cells (a line at column 0 would end the grid). `tests/builtins.rs`
  (`the_harness_reads_a_grid_cell_as_a_case`) and `scripts/oracle.py`
  (`the_oracle_checks_a_reference_in_a_grid`), both red first.
- SPEC: §4.3 (after the reserved words), §9.3, §10.2's `TRUE` bullet and a first
  isolated grid example.

### Task 2

- One conversion step before any Excel-mode built-in runs (`builtin_inner`): each
  argument converts by what its parameter takes (`takes(name, i)`: a number, a date,
  or anything, which the built-in reads itself). The aggregates, counts and
  `AND`/`OR`/`XOR` read their own arguments (task 3); text parameters already read a
  blank as `""` (task 4 adds the General format).
- Serials: `dates::SERIAL_0` (1899-12-30 in days since 1970) and `ops::serial`.
  `ops::excel_num` reads a date, and text that reads as a date, as its serial; in
  arithmetic a date stays a date only when moved by a number (or in `date − date`,
  a number), anywhere else it is its serial (`A5 * 1`, `-A5`, `46100 - A5`).
  `==` and `<` compare a date with a number by its serial. The aggregates read dates
  as serials in Excel mode (outside it `SUM` of a date stays `type`).
- A number where a date is needed is the date of that serial, its fraction a time of
  the day (floored); a negative one is `domain` ("a date serial must be 0 or more,
  found -1", Excel's `#NUM!`), one past 9999-12-31 the range `domain`. Text reads as a
  data cell (a date, or a number's serial), else `type` "cannot use text "x" as a
  date".
- The coercion table lists "—" for the cells task 4 and 5 fill (bools, dates and
  numbers as text; text and dates as conditions).
- **Oracle:** Excel mode for a grid's closed-form references: its literal cells,
  `TRUE`/`FALSE`, serials in operators and comparisons, numbers where a date is needed
  and the reverse (`the_oracle_computes_excel_mode_serials`, seen failing with the
  grid's cells switched off). `excel.vx` gains grids `c` (coercion, 15 cases) and `s`
  (serials, 6).

### Task 3

- The evaluator marks references by syntax (`is_reference`): a range, a cell-shaped
  name in a grid, `other.B2`, or in an `excel` table a column of the row being
  computed. For the built-ins of `functions::REFERENCE_RULE` (`SUM`, `PRODUCT`,
  `AVERAGE`, `MEDIAN`, `MIN`, `MAX`, `COUNT`, `AND`, `OR`, `XOR`) a value read from a
  reference becomes a one-cell range (a one-item list) after the error check, so
  the error order of §12.2 is unchanged and the functions' existing "inside a
  range" rule applies. Each entry was seen failing by removing it (`XOR` needed
  `XOR(A4, A3)`, text from a reference, to fail).
- `MIN`/`MAX` convert given text and bools (`MAX("5", 3)` is `5`); `COUNT` counts
  given bools and numeric text; `AND`/`OR`/`XOR` read a date in a range as its serial,
  skip text and blanks there, and with no logical value are `arg` "AND was given no
  logical value (Excel's #VALUE!)". `COUNTBLANK` counts `""` in Excel mode.
- **Microsoft's pages** (fetched 2026-12-10): `MAX` ("Empty cells, logical values, or
  text in the array or reference are ignored"; "Logical values and text
  representations of numbers that you type directly into the list of arguments are
  counted"; 27 and 30), `COUNT` (the same rule; 3 and 4 over its date, 19, 22.24,
  TRUE, #DIV/0! data), `COUNTBLANK` (`""` counted; 2), `AND`/`OR` (text and empty
  cells ignored; no logical value `#VALUE!`), `AVERAGE` (11 and 10). Not used:
  `SUM`'s page has no remarks on references; `AVERAGE`'s page says given logical
  values and numeric text "are not counted", which contradicts its own reference
  sentence and `MAX`'s and `COUNT`'s (vinex converts them, as §10.2 says; a 0.2
  importer check); `COUNT`'s `=COUNT(A5:A6)` example gives 1 over `TRUE` and
  `#DIV/0!`, against its remarks.
- `excel.vx` gains grids `r` (the reference rule, 15 cases), `m`, `n`, `k`
  (Microsoft's `MAX`, `AVERAGE`, `COUNT`, `COUNTBLANK` examples).

### Task 4

- `num::general` (Excel's General format; it shares `scientific`'s half-away
  rounding, now `sig_half_away`) and `value::excel_text`: a plain number in General
  format, `TRUE`/`FALSE`, a date's serial, a blank `""`. Used by `&` in Excel mode, the
  coercion step's new text kind (character functions' text, `CONCAT`'s and
  `TEXTJOIN`'s parts and separator) and `CONCAT`/`TEXTJOIN`'s range items.
  `raw_text_arg` lost its `excel` flag: a bool or a date there is always `type` now
  (Excel mode converted it first). The phase-3 test that read a bool and a date "as
  shown" (`LEN(true)` 4, `LEN(2026-01-05)` 10) now reads them as Excel writes them
  (`LEN(A5)` 5, `LEFT(A3, 1)` `"T"`).
- A quantity with a unit stays `type` in a character function and is written as
  displayed by `&`, `CONCAT` and `TEXTJOIN` (Excel has no units; SPEC §10.2 says so).
- `TEXT` in Excel mode (`excel_text_format`): a blank is 0; text reads as a data cell
  (a number or a date is formatted, other text returned unchanged); a date with a
  number format is its serial, a plain number with a date format the date of that
  serial (negative: `domain`). A bool stays `type`, as §13.3 says "in every mode".
- Comparisons: a blank beside text or a bool is `""` or `FALSE` (`A9 >= ""` is
  `true`); beside a number it was already 0. Text already compared in lowercase;
  the stable sort is now a test (`A,a,b,B`).
- SPEC: §10.2 (comparison, General format, `TEXT`, the table's text row), §7.1's `&`,
  §13.3. **Oracle:** `&`, General format, text parameters, lowercase and blank
  comparisons (`the_oracle_writes_excel_mode_numbers_in_general_format`, seen failing
  with the scientific threshold moved). `excel.vx` gains grid `t` (16 cases).

### Task 5

- `DATE` in Excel mode adds 1900 to a year from 0 to 1899 (`DATE(108, 1, 2)` is
  2008-01-02, Microsoft's example); the phase-5 `domain` below 0 and from 10000 stays.
- Truncation: a parameter that takes a whole number (`takes` → `Whole`: `LEFT`'s count,
  `ROUND`'s digits, `EDATE`'s months, `DATE`'s parts, …) truncates toward zero in
  Excel mode (`EDATE`: "If months is not an integer, it is truncated"). Only built-in
  arguments: `prev`'s lag, a list index and `limit` keep `arg`.
- `0^0` (the operator and `POWER`) is `domain` "0^0 is Excel's #NUM!" (`ops::excel_pow`);
  Microsoft's `POWER` page says nothing about it, so it cites §13.6.
- Finance `type` (`Takes::Timing`): any non-zero number is 1. `ISNUMBER` of a date is
  `true`. A condition reads text `TRUE`/`FALSE` (any case) as the bool and a date as
  true when its serial is non-zero (other text stays `type`).
- SPEC: §10.2's remaining bullets (year, truncation, `0^0`, finance `type`, `ISNUMBER`)
  and its isolated grid example, §8.4, §13.2, §13.4, and the new §13.6 with its lists
  (outside Excel mode, both modes, undocumented) and an isolated example.
- **Oracle:** `EXCEL_WHOLES` and the `DATE` year rule
  (`the_oracle_applies_excel_modes_date_year_and_truncation`, seen failing). `excel.vx`
  gains grids `x` (numeric rules) and `o` (text order, F7: `"~" < "a"`, `"é" < "f"`,
  `"ß" < "t"`, each `false`, citing `vinex-rule §13.6` as unverified against Excel's
  collation); `dates.vx` cites §13.6 on `date_early`, `date_year_past` and
  `date_year_negative`. `PENDING` is now `["46"]` (phase 7).

## Timings and differential (results)

- `scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin` (laptop,
  2026-12-10): every case within its limit. New cases: `exceltext.vx` 0.19 s (100,000-cell
  `& ""` chain), `excelserials.vx` 1.47 s (`SUM` over 1,000,000 date cells),
  `excelmax.vx` 12.37 s (10,000 cells each `MAX(A1:A100000, -k)` over text and booleans,
  1e9 items within the default step budget), `exceland.vx` 0.02 s (10,000 `excel`-table
  rows each `AND(a)`). Each `MAX` reader has its own `-k`: with identical formulas the
  evaluator shares one result and the case took 0.13 s, measuring nothing. `MAX` over
  a numeric column of the same shape takes 29.6 s before this phase and 30.8 s after
  (its `flatten` copies and compares each item): not a regression, but `MAX`/`MIN`
  reading in place, as `SUM` and `COUNT` do since phase 4, is a follow-up.
- Review F5 (laptop, release, 1e9 items unless said): `MIN`/`MAX` and `AND`/`OR`/`XOR`
  read in place (`each_item`), `ops::compare` compares two numbers of one unit
  directly, and `MEDIAN` selects its middle in place from its one list of numbers.
  10,000 × `MAX` over 100,000 numbers 25.7 → 11.6 s; over text and booleans 12.4 →
  2.7 s; 10,000 × `OR` over 100,000 booleans 46.6 → 4.5 s; 1,000 × `MEDIAN` over
  100,000 distinct numbers 35.0 → 3.0 s (1e8). Each still stops with `resource` at
  `--max-steps 100000000`. perf.py cases `excelmaxnum.vx`, `excelor.vx`,
  `excelmedian.vx`.
- Differential, pre-phase (7e6e9b6) vs phase release builds, `calc` on a copy of each
  of 66,376 files (SPEC.md, README.md, `examples/`, `tests/builtins/`, every fuzz
  corpus; exit code, stdout, stderr and the file written): 2 differ, SPEC.md and
  `tests/builtins/excel.vx`, only in grid cells (§10.2's example and §13.6's grid; its
  top-level `DATE(26, 1, 1)` and `0^0` are unchanged). Nothing outside grids and
  `excel` tables changed.

## Deviations (user-visible, for the human)

Choices the phase text left open or that depart from it, each picked as the most
consistent with SPEC and Microsoft's documentation:

1. In Excel mode `TRUE`/`FALSE` (any case) win over a top-level value of that name, which
   a formula reaches as `$TRUE`.
2. A date used as a condition (`IF(A5, …)`) is true when its serial is non-zero; the
   coercion table had `true` for every date.
3. A negative number where a date is needed is `domain` ("a date serial must be 0 or
   more, found -1", Excel's `#NUM!`).
4. Truncation toward zero applies only to built-in arguments; `prev`'s lag, a list index
   and `limit` keep `arg` for a fraction.
5. `TEXT` of a boolean stays `type` (§13.3, "in every mode") and `VALUE` of an empty
   cell is `type`; both are listed under §13.6's undocumented differences.
6. A quantity with a unit is written as displayed by `&`, `CONCAT` and `TEXTJOIN` (and
   stays `type` in a character function); Excel has no units.
7. `AVERAGE` converts a given boolean or numeric text, as `SUM`, `MAX` and `COUNT` do,
   although Microsoft's `AVERAGE` page says they are not counted (its page contradicts
   itself; §13.6 lists it as unverified).
8. A fraction of a day added to a date is `type` (dates have no time of day, §13.6).
9. A blank compared with text or a boolean is `""` or `FALSE` (`A9 >= ""` is `true`).
10. `COUNT(TRUE, "5")` is 2: given booleans and numeric text are counted (`COUNT`'s
    remarks), not its `=COUNT(A5:A6)` example's 1.
11. In `tests/builtins/excel.vx` a grid's reference comments are indented with its cells
    (a line at column 0 ends the grid), and the harness and oracle read them so.

### From the review (F1–F11)

12. `NPV` in Excel mode counts only numbers: blanks, booleans and text are skipped,
    given or from a reference, as Microsoft's `NPV` page says (`NPV(10%, A1, A9, A6)`
    with `A9` empty is `173.5537`). An error among its values is still returned
    (§13.6; the page says error values are ignored).
13. `YEAR`, `MONTH` and `DAY` of a serial from 0 to 60 read Excel's calendar: serial 1
    is 1900-01-01, 60 its 29 February, serial 0 is 1900-01-00, so `YEAR(A9)` of an
    empty cell is `1900` (E2E case 42 and the design doc updated), `DAY(A9)` `0`, and
    `DATE(YEAR(A9), MONTH(A9) + 1, 1)` `1900-02-01`. Other built-ins still read such a
    serial as vinex's date (`EDATE(A9, 1)` is `1900-01-30`; §13.6).
14. `PRODUCT` given no number stays `1` in Excel mode; Microsoft's page doesn't say, and
    §13.6 lists Excel's reported `0` as unverified.
15. `TEXT`'s format takes text in Excel mode: a blank is `""`, a number its General
    format (`TEXT(1.5, 0)` is `"2"`), and an empty format makes `""` (§13.6).
16. `EDATE`'s invalid start (a negative serial) is `type`, as its page gives `#VALUE!`;
    `EOMONTH`'s stays `domain` (`#NUM!`).
17. A reference is one only by syntax: `SUM(IF(TRUE, A3, 0))` with `A3: true` is `1`
    (Excel `0`), as are a value through `prev` or `t[1].a` (§13.6).
18. Fix re-review N1: Excel mode's serials follow Excel's calendar both ways, so a date
    before 1900-03-01 keeps its day through its serial (`DAY(A7 * 1)` with
    `A7: 1900-01-15` is `15`; 1900-01-01 is serial 1). Serial 0 is 1899-12-31 as a date
    (`EDATE(A9, 1)` is `1900-01-31`, as Excel), serial 60 is 1900-02-28, `WEEKDAY`
    before 1900-03-01 is Excel's (a day early); `WEEKDAY(60)` is 3 (Excel 4), and days
    across the 29 February are real days (§13.6).
