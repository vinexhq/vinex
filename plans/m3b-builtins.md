# M3b — Built-in semantics

- **Status:** draft 1, for adversarial design review
- **Date:** 2026-12-10
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M3b (release criteria "every built-in has
  characterisation tests" and "mutation testing"; §6 row for §10.2 / §4.3 `TRUE`/`FALSE`)
- **Audit findings owned** (`plans/prototype-audit.md`, M3b section; scenarios in
  `plans/prototype-audit/area-b.md`): B3 (the `DATE` year rule; the range was done in M1a),
  B12, B13, B-S1, B-S2, B-S3, B-S6 (length check only), B-S7, B-S8, B-S9, B-S10, B-S11,
  B-S12, B-S16, B-S17, B-S19, B-S20, B-N1, B-N2, B-N3, B-N7, B-N9 — 22 items
- **Carried over from M3a** (`plans/m3a-language-core.md` §4, §10, and its phase reviews):
  per-function percent-hint characterisation (B-N1); the `XLOOKUP` length check; Excel-mode
  blank arguments (`ABS(A3)` of an empty grid cell is a `blank` error, Excel gives 0); the
  rate loop that agrees only through values beyond 10^±10000 (phase 6 review N1)
- **Found while writing this design** (verified on `4db0429`): **N1** finance functions
  convert currencies through declared rates (`rate EUR = 1.1 USD`,
  `PMT(5%, 10, 100 USD, 10 EUR)` → `-13.83 USD`), against §8.5; **N2** `CONCAT()` takes no
  arguments and returns `""` (it is missing from the arity table); **N3** the arity table's
  entries for `ROUND…`/`LOG`/`LEFT`/`RIGHT`, `MID`/`SUBSTITUTE`/`DATE`, `PMT`/`PV`/`FV`,
  the aggregates and `NPV` have no test that fails when they are deleted (mutation POC, §6)
- **Roadmap items owned:** characterisation tests for every existing built-in; `FLOOR` and
  `CEILING` (listed in §13.1, missing); `TRUE`/`FALSE` in Excel mode; the mutation-testing
  job and its recorded survivors
- **Verified against:** `4db0429` (this branch's base), debug build, 2026-12-10
- **Decision numbering:** `D1`–`D5` are this design's (§9); the roadmap's are written
  "roadmap D5", M3a's "M3a D2"

## Goal

1. **Every built-in means one thing, written down.** Each existing built-in has a rule in
   SPEC §13 for its units, blanks, errors, percent hint and edge cases, and where it
   differs from Excel the difference is listed (new §13.6), so nothing differs by accident.
2. **Every built-in is characterised.** Each has value cases and error cases checked
   against an independent reference, in files a second implementation can reuse.
3. **Finance with units is right.** `FV(6%/year, 10 years, -100 USD/month)` is
   `15,816.95 USD`; no finance result has a nonsense unit; currencies never convert
   implicitly.
4. **Excel mode gives Excel's results** for the coercions §10.2 promises, including
   `TRUE`/`FALSE`, date serials and blanks as `0`/`""` in every built-in.
5. **Tests that can fail.** Mutation testing runs on a schedule; every survivor in
   `src/functions.rs` is killed or recorded as equivalent, the rest are recorded.

Message and hint wording below is illustrative (roadmap §2); codes, values, display text and
exit codes are the contract.

## 1. Surface

### 1.1 Finance with units (B12, B-S1, B-S2, B-S3, N1)

The rate's time unit is **the period**; every other argument is brought to it.

```console
$ vinex eval "FV(6%/year, 10 years, -100 USD/month)"
15,816.95 USD
$ vinex eval "FV(6%/year to %/month, 10 years, -100 USD/month)"
16,387.93 USD
$ vinex eval "PV(6%/year, 10 years, -100 USD/month)"
8,832.10 USD
$ vinex eval "FV(6%/year, 10 years, -100)"
1,318.0795
$ vinex eval "FV(0.5%/month, 12 months, -100 USD)"
1,233.56 USD
$ vinex eval "PMT(0.5%/month, 360 months, 300000 USD, 0, 1)"
-1,789.70 USD/month
$ vinex eval "PMT(0.5%/month, 360, 300000)"
-1,798.6516 month^-1
```

Today these give `1,318.08 USD` (the monthly payment read as yearly, 12× too small),
`736.01 USD`, `1,318.0795 years`, `1,233.56 USD*month`, and
`unit-mismatch: cannot convert a plain number to USD` for the Excel-style `0`.

The first line is the roadmap's acceptance value: a payment per month with a yearly rate is
`1,200 USD` per year, compounded yearly, as Excel's `FV(6%, 10, -1200)`. For monthly
compounding, give the rate a monthly period (second line); §13.2 says so next to the rule.

Errors:

```console
$ vinex eval "PMT(5%, 30, 100, 0, 2)"
<expr>:1:1: error[arg]: the payment timing must be 0 (end of period) or 1 (start of period), found 2
$ vinex eval "PMT(0.5%/month, 360, 300000 USD/month)"
<expr>:1:1: error[arg]: the present value must be an amount, found USD/month
  hint: an amount has no period: write `300000 USD`
$ vinex eval "FV(5%, 10, -100 USD/month)"
<expr>:1:1: error[arg]: a payment per time needs a rate with a period
  hint: give the rate a period: `5%/month`
$ vinex eval "PMT(5%, 10, 100 USD, 10)"
<expr>:1:1: error[unit-mismatch]: the future value is a plain number, the present value is in USD
  hint: write `10 USD`
```

With `rate EUR = 1.1 USD` declared, `PMT(5%, 10, 100 USD, 10 EUR)` is `unit-mismatch`
("PMT cannot mix USD and EUR", hint "convert one of them with `to USD` first"), not
`-13.83 USD` (N1). The source line and caret of each error are as M3a's §12.3 layout prints
them (SPEC §12.3); they are omitted above.

### 1.2 Text on raw values (B13, B-S8, B-S9, B-S12, B-N7)

Character functions read a value's **raw text**, never its display:

```console
$ vinex eval "LEN(1234567)"
7
$ vinex eval 'LEFT(1234.5, 2)'
"12"
$ vinex eval 'FIND(5, 12345)'
5
$ vinex eval 'SUBSTITUTE(1234, 2, 9)'
"1934"
$ vinex eval 'LEN(1/3)'
36
$ vinex eval 'LEN(5 USD)'
<expr>:1:1: error[type]: LEN takes text, found a quantity in USD
  hint: for its digits use `TEXT(x, "0.00")`; for the number, `NUMBER(x, "USD")`
$ vinex eval '"a" & 1234567'
"a1,234,567"
```

Today: `9`, `"1,"`, `6`, `"1,934"`, `8`, `5`. `&`, `CONCAT` and `TEXTJOIN` keep building
labels from display text (§11.2, unchanged).

Excel's text rules:

```console
$ vinex eval "PROPER(\"hello-world o'neil 2-way\")"
"Hello-World O'Neil 2-Way"
$ vinex eval 'TRIM("  a \t b  ")'
"a \t b"
$ vinex eval 'SUBSTITUTE("a-b-c", "-", "+", 2)'
"a-b+c"
$ vinex eval 'FIND("b", "abcb", 3)'
4
$ vinex eval 'TEXT(5, "000.0")'
"005.0"
$ vinex eval 'TEXT(2026-03-05, "dddd d mmmm yyyy")'
"Thursday 5 March 2026"
$ vinex eval 'MID("abcdef", 0, 2)'
<expr>:1:1: error[arg]: the start must be 1 or more, found 0
$ vinex eval 'TEXT(5, "0.0 USD")'
<expr>:1:1: error[arg]: unsupported TEXT format "0.0 USD"
  hint: supported: 0, #, #,##0, 0.00, 0.0#, 0%, and dates such as yyyy-mm-dd or d mmm yyyy
```

### 1.3 Maths, lookups and counts (B-S6, B-S7, B-S10, B-S11, B-S20, B-N1, B-N2, B-N3)

```console
$ vinex eval "MOD(10 USD, 3)"
1 USD
$ vinex eval "MOD(25%, 10%)"
5%
$ vinex eval "FLOOR(12.34 USD, 0.05)"
12.30 USD
$ vinex eval "CEILING(-2.5, 2)"
-2
$ vinex eval "FLOOR(2.5, -2)"
<expr>:1:1: error[domain]: FLOOR of a positive number needs a positive significance
$ vinex eval "COUNT([2026-01-01, 1])"
2
$ vinex eval "XLOOKUP(1, [1, 2], [3])"
<expr>:1:1: error[arg]: XLOOKUP's lookup list has 2 items and its return list 1
$ vinex eval 'LEFT("abc", 1.9)'
<expr>:1:1: error[arg]: the length must be a whole number, found 1.9
  hint: round it first: `INT(1.9)` or `ROUND(1.9)`
$ vinex eval "UNITOF(6%/year)"
"%/year"
$ vinex eval "4%/month + 1%"
<expr>:1:1: error[unit-mismatch]: cannot add %/month and a dimensionless percent
  hint: to add percentage points per month, write `4%/month + 1%/month`
```

Today: `unit-mismatch`, `0.05`, `unknown-name` (×3), `1`, `3`, `arg` (same), `"year^-1"`,
"cannot add month^-1 …" with the hint `4%/month * (1 + 1%)`.

### 1.4 Dates and text ordering (B3, B-S17, B-S19)

```console
$ vinex eval "DATE(26, 1, 1)"
0026-01-01
$ vinex eval "WEEKDAY(2026-12-10, 2)"
4
$ vinex eval '"Zebra" < "apple"'
true
```

Outside Excel mode, `DATE`'s year is the year (proleptic, as every vinex date is) and text
orders by code point, as §5's case-sensitive `==` already implies (D2). Both are now
written in SPEC; Excel mode keeps Excel's rules (§1.5).

### 1.5 Excel mode (B-S16, B-N9, roadmap §6 `TRUE`/`FALSE`)

With `x.vx`:

```vinex skip
# vinex 0.1
grid g
  A1: 5
  A3: true
  A4: "5"
  A5: 2026-01-01
  A6: TRUE
  B1: = ABS(A9)
  B2: = MIN(A4, 3)
  B3: = SUM(A1:A5)
  B4: = A5 > 40000
  B5: = IF("TRUE", 1, 2)
  B6: = "x" & 1/3
  B7: = DATE(26, 1, 1)
  B8: = TRUE + 1
  B9: = A9 >= ""
```

```console
$ vinex get x.vx g.B1 g.B2 g.B3 g.B4 g.B5 g.B6 g.B7 g.B8 g.B9 g.A6
g.B1 = 0
g.B2 = 3
g.B3 = 46,028
g.B4 = true
g.B5 = 1
g.B6 = "x0.333333333333333"
g.B7 = 1926-01-01
g.B8 = 2
g.B9 = true
g.A6 = true
```

Today: `!blank`, `!type`, `!type`, `false` (dates compared as days since 1970), `!type`,
`"x0.3333"`, `0026-01-01`, `!unknown-name`, `false`, `"TRUE"` (text).

### 1.6 Characterisation files and the reference oracle (D4)

Every built-in is characterised in **`tests/builtins/<group>.vx`** (`finance`, `text`,
`maths`, `lookup`, `logic`, `dates`, `excel`), ordinary vinex files whose annotations are
the expected display, with a reference comment above each case that has one:

```vinex skip
# vinex 0.1
# Characterisation: finance (SPEC §13.2). References: closed form from
# scripts/oracle.py (exact fractions), Microsoft's function documentation.

# ref excel-doc FV: 2581.40
# ref closed-form: 2643357055037623453414407/1024000000000000000000
fv_doc = FV(0.06/12, 10, -200, -500, 1)  # => 2,581.4034

# ref closed-form: 15816.953931
roadmap = FV(6%/year, 10 years, -100 USD/month)  # => 15,816.95 USD

# deviation §13.6: Excel treats a non-zero type as 1
type_two = PMT(5%, 30, 100, 0, 2)  # => !arg
```

- `tests/builtins.rs` runs `calc --check` on every file (the annotations are the expected
  values) and checks every reference: a `closed-form` fraction must equal the value's JSON
  `fraction` exactly; a decimal reference must equal the JSON `value` rounded to the
  reference's decimals (half away from zero); a `deviation §N` line must name a section that
  lists that difference. A guard case checks that every name in `functions::BUILTINS`
  appears in a characterisation file with at least one value case and one error case.
- **References** (D4): exact fractions from `scripts/oracle.py`, a closed-form
  implementation in Python `fractions` written from Excel's published formulas, not from
  vinex's code (run by the implementer, output checked in; no test runs Python); the
  results printed in Microsoft's function documentation (`excel-doc`); and, for the Excel
  facts the documentation doesn't state, a one-off check by the human in Excel (`excel`,
  with the Excel version and date in the file header). LibreOffice isn't used: it is not on
  GitHub's runners or the development machine (§6), and its results differ from Excel's in
  the corners that matter here.
- These files are the seed of the M12 conformance suite (`tests/conformance/`); M12 moves
  them, M3b doesn't.

### 1.7 Mutation testing

- `.cargo/mutants.toml` limits `cargo-mutants` to `src/functions.rs`, `src/ops.rs`,
  `src/units.rs` and `src/num.rs` (roadmap §3), with the timeout multiplier and the
  output directory outside the tree.
- `.github/workflows/mutants.yml`: a weekly scheduled job and `workflow_dispatch`, sharded
  (`--shard k/N`, N chosen in phase 6 so each shard stays under 60 minutes on
  `ubuntu-latest`), recording each shard's duration in the job summary. Not on every PR (a
  full run is hours, §6).
- Phase reviews run it locally on the phase's diff (`cargo mutants --in-diff`, time-boxed
  to 30 minutes), so survivors in new code are found while the phase is open.
- **`mutants/KNOWN.md`** records every survivor of the last full run: mutant, status
  (`equivalent` with the reason, or `open` with the milestone that owns it) and the run's
  date, commit and duration. At the end of M3b no survivor in `src/functions.rs` is
  `open`; survivors elsewhere are recorded for M8 and M12 (roadmap §3: all resolved at M12).

### 1.8 Per-function rules (the answers to the audit's spec questions)

| Question (findings) | Rule |
|---------------------|------|
| Finance with units (B12, B-S1, B-S2, B-S3, N1) | §13.2 below: the rate's time unit is the period; a time `nper` and a per-time payment convert to it; `pv`/`fv` are amounts; one money unit, currencies never converted, a plain `0` fits any unit; results are the money unit (`FV`, `PV`, `NPV`) or the money unit per period (`PMT`); `type` is 0 or 1. |
| What text functions see (B13) | Character functions (`LEN LEFT RIGHT MID FIND SUBSTITUTE UPPER LOWER PROPER TRIM`) read raw text: a plain number (also with `%` or `‰`) is its canonical decimal, the JSON `value` of §14.3 (no grouping, 34 significant digits, scientific outside 10⁻⁶…10³⁴); a date `YYYY-MM-DD`; a bool `true`/`false`. A quantity with a unit is `type` (D5). `&`, `CONCAT`, `TEXTJOIN` keep display text (§11.2). In Excel mode: Excel's General format (§1.5). |
| `TEXT` (B-S9) | Numeric formats: `[#,][#…][0…][.[0…][#…]][%]` with at least one `0` or `#`: `,` anywhere in the integer part groups thousands; `0`s set the minimum integer digits and decimals, `#`s optional decimals; a trailing `.` with no decimals prints the point (`TEXT(5, "0.")` is `"5."`); `%` multiplies by 100. Rounded half away from zero; a value that rounds to zero keeps its sign as Excel does (`TEXT(-0.4, "0")` is `"-0"`, `excel` reference). A quantity is formatted in its own unit, the unit not written. Date formats: the tokens `yyyy yy mmmm mmm mm m dddd ddd dd d` separated by `-`, `/`, `.`, `,` or spaces; English names; `m`/`mm` are months (vinex has no times). Anything else: `arg`, listing the supported forms. Text or bool as `x`: `type` ("TEXT formats a number or a date"); in Excel mode, text that reads as a number is formatted and other text returned unchanged, as Excel does. |
| `VALUE` | Text is parsed as a data cell (§9.3; `VALUE("(5)")` is `type`); a number or date is returned unchanged (`VALUE(1/3)` is `1/3`, exact); a bool is `type`. |
| What `LEN` counts (B-N7) | Unicode code points, in both modes, for every character function (`LEN("👍🏽")` is 2; Excel counts UTF-16 units, 4; listed in §13.6). Grapheme clusters were rejected: their boundaries change between Unicode versions, which would make the frozen 0.1 contract depend on a table. |
| Excel's text rules (B-S8) | `PROPER` capitalises a letter that follows a non-letter (`O'Neil`, `2-Way`) and lowercases the rest; `TRIM` removes leading and trailing U+0020 and collapses inner runs of U+0020 to one, leaving tabs; `LEFT`/`RIGHT` length ≥ 0, `MID` start ≥ 1 and length ≥ 0, else `arg`; `SUBSTITUTE(t, old, new, [instance])`: empty `old` returns `t`, `instance` ≥ 1 replaces that occurrence only; `FIND(needle, hay, [start])`: case-sensitive, `start` from 1 to `LEN(hay) + 1` else `arg`, an empty needle gives `start`, no match is `not-found`. |
| `MOD` signs and units (B-S11) | `MOD(a, b) = a − b·FLOOR(a/b)`: the sign of the divisor (`MOD(-3, 2)` 1, `MOD(3, -2)` −1), `b = 0` `div-zero`. The result is in `a`'s unit; `b` is in a compatible unit (converted, first unit wins) or plain, taken in `a`'s unit (`MOD(10 USD, 3)` is `1 USD`); a plain `a` with a unit `b`, other dimensions and other currencies are `unit-mismatch`. Exact for any quotient (Excel gives `#NUM!` from 2²⁷, §13.6). |
| `FLOOR`, `CEILING` (roadmap) | `FLOOR(x, s) = s·⌊x/s⌋`, `CEILING(x, s) = s·⌈x/s⌉`, which gives every example in Excel's documentation (`FLOOR(-2.5, -2)` −2, `FLOOR(-2.5, 2)` −4, `CEILING(-2.5, -2)` −4, `CEILING(-2.5, 2)` −2). `x > 0` with `s < 0` is `domain`. `s = 0`: `FLOOR` `div-zero`, `CEILING` `0` (Excel's results; `excel` references, §5). Units as `MOD`'s second argument (`FLOOR(12.34 USD, 0.05)` is `12.30 USD`). Two arguments, both required, as in Excel. |
| `0^0` (B-S20) | D3: `1` for `^` and `POWER` outside Excel mode (the finance power `(1 + r)^0` relies on it); `domain` in Excel mode, Excel's `#NUM!`. |
| Fractional whole-number arguments (B-S7) | D1: outside Excel mode a fraction where a whole number is needed (`ROUND…` digits, `LEFT`/`RIGHT`/`MID` lengths and start, `FIND` start, `SUBSTITUTE` instance, `DATE`, `EDATE`/`EOMONTH` months, `WEEKDAY` type, `prev(col, k)`) is `arg` with a rounding hint; in Excel mode it is truncated toward zero, as Excel does. |
| Lookups and counts (B-S6, B-S10) | `XLOOKUP`'s lookup and return lists must have the same length, else `arg`. `COUNT` counts numbers (any unit) and dates; `COUNTA` everything but blanks (an error inside a list too, as Excel); `COUNTBLANK` blanks (Excel mode: also `""`). |
| Empty inputs and Excel's error values (B-N3) | `SUM` 0, `PRODUCT` 1, `MIN`/`MAX` 0 (Excel); `AVERAGE` `div-zero`; `MEDIAN` `domain` (Excel `#NUM!`); `AND`/`OR`/`XOR` with no `true`/`false` value `arg` (Excel `#VALUE!`); `LOG(x, 1)` `div-zero` (Excel `#DIV/0!`); `CONCAT()` `arg`. `FIND` with no match stays `not-found`, so `IFNA` catches it (Excel `#VALUE!`; §13.6). |
| Percent hint (B-N1) | §8.2's rule, per function: kept when every number read is a percent by `SUM`, `MIN`, `MAX`, `AVERAGE`, `MEDIAN`; the value's own hint kept by `ABS`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`, `FLOOR`, `CEILING` (the first argument's), `FIRST`, `LAST`, `XLOOKUP`, `IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, `VALUE`; `MOD` keeps it when both arguments are percents; every other built-in drops it (`PRODUCT`, `POWER`, `SQRT`, `SIGN`, `EXP`, `LN`, `LOG`, `LOG10`, `NPV`, `PMT`, `PV`, `FV`, `NUMBER`, the counts). |
| Messages (B-N2) | A percent per time is written `%/month` in every message (`cannot add %/month and …`, `cannot convert %/year to %`), with hints `4%/month + 1%/month` and `to %/month`; `UNITOF(6%/year)` is `"%/year"`, so `NUMBER(x, UNITOF(x))` is `6`; comparing different currencies hints `to` the left side's currency, as `+` does (`25 EUR > 1 USD`: `to EUR`). |
| `DATE` and the year (B3, B-S19) | Outside Excel mode the year is the year: `DATE(26, 1, 1)` is `0026-01-01`, years from 1 to 9999, `domain` outside (§8.4 already). Months and days overflow as in Excel (`DATE(2026, 13, 1)` is `2027-01-01`, `DATE(2026, 2, 29)` `2026-03-01`). In Excel mode, Excel's rule: years 0–1899 add 1900, so `DATE(26, 1, 1)` is `1926-01-01`. |
| `WEEKDAY` type (B-S8) | `WEEKDAY(d, [type])` with Excel's types 1 (Sunday = 1, the default), 2 (Monday = 1), 3 (Monday = 0), 11–17 (Monday … Sunday = 1); others `domain` (Excel `#NUM!`). |
| Text ordering (B-S17) | D2: outside Excel mode `<`, `sort by`, `MIN`/`MAX` of text (none today) and `MEDIAN` keys order text by Unicode code point, case-sensitive like `==` (`"Zebra" < "apple"`); for a case-insensitive order, sort by a computed `LOWER(name)` column. In Excel mode, by the lowercase text, then code point (an approximation of Excel's collation; accents and punctuation may order differently, §13.6). |
| Excel-mode coercions (B-S16, B-N9, roadmap §6) | §10.2 table below, applied to every built-in argument by what the parameter takes. `TRUE`/`FALSE` in any letter case are the booleans in Excel-mode formulas and cells (`$TRUE` reaches a top-level value of that name). Dates are serial numbers counted from 1899-12-30 (Excel's from 1900-03-01; 1900-01-01 … 1900-02-28 are one less than Excel's, which counts a 29 February 1900 that never was; §13.6). |

**Excel-mode argument coercion** (SPEC §10.2, new table):

| Parameter takes | blank | bool | text | date | number |
|-----------------|-------|------|------|------|--------|
| a number | `0` | `1` / `0` | read as a data cell (`"5"` → 5), else `type` | its serial | — |
| text | `""` | `"TRUE"` / `"FALSE"` | — | its serial, General | General format |
| a date | serial 0 (`1899-12-30`) | `type` | read as a data cell (`"2026-01-01"`), else `type` | — | the date with that serial |
| a condition | `false` | — | `"TRUE"`/`"FALSE"` in any case, else `type` | `true` | non-zero is `true` |

Ranges and lists keep §10.2's rule: aggregates skip text and booleans inside them and
count dates as their serials (`SUM(A1:A5)` above: 5 + 46,023). **General format:** at most
15 significant digits, rounded half away from zero, no trailing zeros or point, no
grouping (`1/3` → `0.333333333333333`, `1234567` → `1234567`); the magnitudes where it
switches to `1.23456789012346E+17` form are pinned in phase 5 (§5).

## 2. Findings

Status checked by running each audit scenario against `4db0429`. Phases: §8.

| ID | Today | Resolution | Phase |
|----|-------|------------|------:|
| B3 | partly (M1a: range, `domain` outside it): `DATE(26, 1, 1)` → `0026-01-01`, unspecified | year rule written: proleptic outside Excel mode, Excel's 0–1899 rule in it (§1.4, §1.5) | 4, 5 |
| B12 | open: `FV(6%/year, 10 years, -100 USD/month)` → `1,318.08 USD` | payment converted to the rate's period | 1 |
| B13 | open: `LEN(1234567)` → `9`, `FIND(5, 12345)` → `6`, `VALUE(1/3)` exact `333333/1000000` | raw text (§1.2); `VALUE` of a number is that number | 2 |
| B-S1 | open: `1,318.0795 years`, `USD*month`, `USD/month^2` | finance unit rules (§13.2) | 1 |
| B-S2 | open: `fv = 0` with a currency → `unit-mismatch` | a plain `0` goes with any unit | 1 |
| B-S3 | open: `PMT(5%, 30, 100, 0, 2)` → `-5.9138` | `type` is 0 or 1, else `arg` (Excel mode: non-zero is 1) | 1, 5 |
| B-S6 | partly (M3a: errors and blanks in keys): lists of different length truncated | `arg`; match/search modes and a table as return array stay M8 | 3 |
| B-S7 | open: `LEFT("abc", 1.9)` → `arg` without a hint, undocumented | D1: `arg` with a rounding hint outside Excel mode, documented; truncated in Excel mode | 3, 5 |
| B-S8 | open (every bullet) | Excel's `PROPER`, `TRIM`, `LEFT`/`MID` bounds, empty `SUBSTITUTE` pattern; `SUBSTITUTE` instance, `FIND` start, `WEEKDAY` type added | 2, 4 |
| B-S9 | partly (M3a: `TEXT(1/0, …)` is `div-zero`): `TEXT(5, "00")` → `"5"` etc. | a format grammar implemented exactly, `arg` outside it; `type` for text and booleans | 2 |
| B-S10 | partly (M3a: errors in `COUNT` arguments settled in §12.2): dates not counted | `COUNT` counts dates | 3 |
| B-S11 | open: `MOD(10 USD, 3)` → `unit-mismatch` | a plain divisor is taken in the dividend's unit | 3 |
| B-S12 | done (M3a: data cells are literals, `VALUE("(5)")` → `type`) | regression case | 2 |
| B-S16 | open (every bullet; M3a phase 7 restored Excel's `COUNT` of errors) | Excel-mode coercions for every built-in argument; serials; blank vs `""` | 5 |
| B-S17 | open: code-point order, unspecified | D2: code points outside Excel mode, written in §5; Excel mode case-insensitive | 4 |
| B-S19 | partly (as B3) | as B3 | 4, 5 |
| B-S20 | open: `0^0` → `1`, unspecified | `1` outside Excel mode, `domain` in it (D3) | 3, 5 |
| B-N1 | partly (M3a phase 7: aggregates keep a percent only when every number is one) | the hint rule per function (§1.8), one case per function | 3 |
| B-N2 | partly (M3a/M1a: quarter `EDATE` hint, `LN(10^-400)`, out-of-range dates) | `%/month` in messages, `to %` hint, `UNITOF`, comparison hint | 3 |
| B-N3 | open | `MEDIAN([])` `domain`, `LOG(x, 1)` `div-zero`, `AND`/`OR`/`XOR` of no booleans `arg`, `CONCAT()` `arg` (N2); `FIND` no match stays `not-found` (§13.6) | 2, 3 |
| B-N7 | open: code points, unspecified | code points, written in §13.3 | 2 |
| B-N9 | open: `IF("TRUE", 1, 2)` in a grid → `type` | `"TRUE"`/`"FALSE"` text are conditions in Excel mode | 5 |
| M3a: `ABS(A3)` | open: `blank` error in Excel mode | blank is `0`/`""` for every built-in argument in Excel mode (§1.5) | 5 |
| M3a phase 6 N1 | rate loop through values beyond 10^±10000 is `rate-conflict`, documented in §8.5 | out of scope (§4) | — |
| N1 (new) | finance converts currencies through rates | `unit-mismatch`, never implicit | 1 |
| N2 (new) | `CONCAT()` → `""` | `arg` | 2 |
| N3 (new) | five arity-table entries untested | a count case per entry (§1.7) | 3, 6 |

**Totals:** 22 audit items owned — **1 done** (B-S12), **7 partly done**, **14 open**; plus
4 carried over from M3a (one left out of scope) and 3 new. None rejected.

## 3. Spec changes

| Section | Change |
|---------|--------|
| §4.3 | `TRUE`/`FALSE`, any case, are booleans in Excel mode; `$TRUE` for a top-level value |
| §5 | Text orders by code point outside Excel mode (D2) |
| §8.2 | The hint list completed per function (§1.8) |
| §8.4 | `DATE`'s year rule in both modes; "only a fraction is an `arg` error" extended to every whole-number argument (D1), with the hint |
| §8.3 unit algebra 5 | `MOD`, `FLOOR`, `CEILING`: plain second argument in the first's unit |
| §9.3 | Excel-mode cells: `TRUE`/`FALSE` in any case are booleans |
| §10.2 | The coercion table; date serials (epoch and the 1900 difference); General format; `DATE` year rule; whole numbers truncated; `0^0` `domain`; `COUNTBLANK` counts `""`; `type` non-zero is 1; `ISNUMBER(date)` `true`; `TEXT` of text; `IF("TRUE", …)` |
| §12.1 | No new codes. `domain` gains `FLOOR`/`CEILING` signs and `WEEKDAY` types; `arg` the finance timing and amount rules |
| §13.1 | `FLOOR`, `CEILING` move from "listed" to implemented; `TEXT` note replaced by §13.3; `VALUE` note extended (numbers and dates unchanged); optional arguments `FIND(…, start)`, `SUBSTITUTE(…, instance)`, `WEEKDAY(d, type)` |
| §13.2 | Rewritten: the finance unit rules (§1.8) and the monthly-compounding note, isolated example extended (§1.1's `saved`, `monthly`, `due`) |
| §13.3 new | Text: raw text, code points, Excel's text rules, `TEXT` grammar, `VALUE` |
| §13.4 new | Numbers, lookups and counts: `MOD`, `FLOOR`, `CEILING`, `0^0`, whole-number arguments, empty inputs, counts, `XLOOKUP` lengths, the error-value mapping (`#DIV/0!` → `div-zero`, `#N/A` → `not-found`, `#NUM!` → `domain`, `#VALUE!` → `type` or `arg`, `#REF!` → `ref`, `#NAME?` → `unknown-name`) |
| §13.5 new | Dates: `DATE`, `WEEKDAY` types, `EDATE`/`EOMONTH`, `DAYS` |
| §13.6 new | **Differences from Excel**, exhaustive (below); characterisation files cite its entries |

**§13.6 Differences from Excel** (draft text; outside Excel mode unless marked):
exact arithmetic instead of 15-digit floating point (§8.1); no implicit conversion (§5) and
blanks as errors (§9.7); errors in arguments (§12.2); a fraction where a whole number is
needed is `arg` (D1); `DATE` years 0–1899 are those years; text compares and orders by code
point, case-sensitive (D2); `0^0` is 1 (D3); `MOD` exact for any quotient; a quantity in a
character function is `type` (D5); `TEXT` of text is `type`; finance `type` other than 0
or 1 is `arg`; `ISNUMBER(date)` is `false`; `&`, `CONCAT`, `TEXTJOIN` use display text.
**Both modes:** character functions count code points; `FIND` with no match is
`not-found`; dates before 1900-03-01 have serials one less than Excel's; Excel-mode text
order approximates Excel's collation; month and day names are English.

### Breaking changes

**Values in existing files** (pre-v1, `policies.md`; PR description lists them):
- `FV`/`PV` with a per-time payment differing from the rate's period change value (12× for
  monthly payments with a yearly rate); finance results lose units like `years`,
  `USD*month`, `USD/month^2`; `PMT`/`PV`/`FV` with a `type` other than 0/1, a per-time
  `pv`/`fv` or a mix of currencies become errors.
- Character functions on numbers change value (`LEN(1234567)` 9 → 7); on quantities with a
  unit they become `type` errors; `PROPER`, `TRIM`, `SUBSTITUTE("abc", "", …)` change
  value; negative lengths and `MID` start 0 become `arg`.
- `TEXT` with codes outside the grammar becomes `arg`; `TEXT(5, "00")` and friends change.
- `COUNT` counts dates; `MEDIAN([])` `arg` → `domain`; `LOG(x, 1)` `domain` → `div-zero`;
  `AND([])`, `OR([])`, `XOR([])`, `CONCAT()` become `arg`.
- Messages with `month^-1`; `UNITOF` of a percent per time.
- **Excel mode** (unstable in 0.1): blanks, booleans, numeric text and dates coerce in
  every built-in; `TRUE` is a boolean; dates compare as serials; `&` uses General format;
  `DATE(26, …)` is 1926; `0^0` is `domain`; fractions truncate.

**Not changed:** JSON shapes and CLI; display rules; `&`/`CONCAT`/`TEXTJOIN` text.

## 4. Non-goals

- **Missing built-ins** (`SEARCH`, `REPLACE`, `CHOOSE`, the statistics, conditional
  aggregates and solvers, ~45 in all) and `XLOOKUP` match and search modes and a table as
  return array (B-S6's rest): M8. M3b only adds `FLOOR` and `CEILING`, which the roadmap
  names. The §13.2 rules are written so M8's `NPER` (a count of periods, in the period
  unit when the rate has one) and `RATE` follow them; M8 writes their text.
- **Precision** of irrational results and solvers (M8); characterisation compares
  irrationals at 15 significant digits until then.
- **Locale**: English month and day names, no `TEXT` sections (`;`), colours, conditions,
  literal text, times or fractions in format codes.
- **Collation** (UCA): version-dependent; rejected for the frozen contract (D2).
- **Display** of years (`YEAR(d)` shows `2,026`): a display-rule question (§11.2, §17.3
  "display formats"), not a built-in one.
- **The rate loop through values beyond 10^±10000** (M3a phase 6 N1): it needs a product
  of rates to pass the 10^±10000 bound, so no real rate table reaches it; §8.5 already
  documents it, and fixing it needs unbounded intermediate arithmetic, which M8's
  precision work may provide. No action in M3b.
- **Mutation survivors outside `src/functions.rs`**: recorded, not killed (M8, M12).
- **Excel's 1900 leap-year bug**: not reproduced (§13.6).

## 5. Unknowns

| Unknown | Resolution |
|---------|------------|
| Excel facts Microsoft's documentation doesn't state: General format's switch to `E+` form (both ends), `FLOOR(x, 0)` / `CEILING(x, 0)`, `TEXT(-0.4, "0")`, `PMT(…, 2)`, `COUNTBLANK("")`, `IF("TRUE", …)`, `ISNUMBER` of a date, collation of a handful of mixed-case and accented pairs | Phase 5 writes them, about 25 formulas, into the phase file as one sheet to paste; **the human runs it once in Excel** (a manual check, `workflow.md`'s human gates) and the results become `excel` references. Until then those cases carry the values above, marked `# ref unverified`, and the harness lists them; the phase doesn't wait |
| `cargo-mutants` duration on CI | POC (§6): about 5.6 hours of work for the four files on a 10-core laptop. Phase 6 measures one shard on `ubuntu-latest` and sets N |
| Equivalent mutants | Phase 6 classifies survivors in `src/functions.rs`, time-boxed; each `equivalent` entry has a one-line reason a reviewer can check |
| Slow tests slowing every mutant | Phase 6 measures whether excluding the timing-heavy safety cases (17 s) from mutant runs (`cargo mutants -- --skip …`) loses kills; kept only if it doesn't |
| Corpus noise of the new errors | Each phase's differential run (§6, §8) counts the new `arg`/`unit-mismatch`/`type` errors and lists them in the phase report |

## 6. POC results

**Findings verification.** Every audit scenario run against `4db0429`; results in §2.
Besides the audit: N1, N2, N3 (above); `VALUE("(5)")` already `type` (B-S12 done by M3a);
`LN(10^-400)` and the quarter `EDATE` hint already fixed (B-N2 partly).

**Reference oracle.** *Question:* can tests check every built-in against Excel's results
offline and deterministically, without LibreOffice? *Tried:* (1) LibreOffice: not installed
here, and not in GitHub's `ubuntu-24.04` runner image (image `20261129.29.1`'s software
list); a pinned version would need a container image in CI. (2) A closed form in Python
`fractions` (`/private/tmp`, written from Excel's published formulas for `FV`, `PV`, `PMT`,
`NPV`), on the examples of Microsoft's documentation: `FV(0.06/12, 10, -200, -500, 1)`
2,581.403374, `FV(0.12/12, 12, -1000)` 12,682.503013, `FV(0.11/12, 35, -2000, 0, 1)`
82,846.246372, `PMT(0.08/12, 10, 10000)` −1,037.032089 (and −1,030.164327 with type 1),
`PV(0.08/12, 240, 500)` −59,777.145851, `NPV(10%, -10000, 3000, 4200, 6800)` 1,188.443412
— each matches the documented value at the documented 2 decimals. (3) vinex's JSON
`fraction` for the first: `2643357055037623453414407/1024000000000000000000`, **equal** to
the Python fraction. *Learned:* for integer period counts, finance results are exact
rationals in vinex, so an independent closed form checks them exactly, not to a tolerance;
documentation examples anchor the closed form to Excel. Facts no document states go to a
one-off human check in Excel (§5). LibreOffice adds nothing these don't, and would bring a
container and a second, slightly different spreadsheet into CI. (D4.)

**Mutation testing.** *Question:* how long does `cargo-mutants` take on the four files, and
does it find anything? *Tried:* `cargo-mutants` 27.1.0, installed under `/private/tmp`;
`--list` counts **1,335 mutants**: `src/functions.rs` 254, `src/ops.rs` 167,
`src/units.rs` 230, `src/num.rs` 684. One shard of `src/functions.rs` (`--shard 0/20`,
13 mutants, `-j 3`, debug, 10-core laptop): 6.7 minutes including the baseline
(17 s build, 99 s tests); caught mutants 13–30 s each (cargo stops at the first failing
test binary), missed ones 65–107 s (the whole suite). **5 of 13 missed**: deleting the
arity-table entries for `ROUND…`/`LOG`/`LEFT`/`RIGHT`, `MID`/`SUBSTITUTE`/`DATE`,
`PMT`/`PV`/`FV`, the aggregates and `NPV` fails no test (N3). *Learned:* a full run is about
1,335 × 45 s / 3 ≈ 5.6 hours locally, so a scheduled, sharded CI job, not a PR gate;
reviews run `--in-diff` on the phase diff; and the tool already finds real gaps in
exactly the code this milestone characterises.

**Noise checks** (text scan; the differential runs measure exactly). Calls in SPEC, README
and `examples/`: `PMT` (§13.2, README), `FV` (§13.2 prose), `LEN` of text and blanks,
`MIN`/`MEDIAN` of percents (§8.2), `TEXT(1/0, …)`, `COUNT`/`COUNTA` in prose, `XLOOKUP` of
text keys, `ROUND` digit cases (§8.1), Excel-mode grids with numbers only (§10.1). **None
of them changes value** under this design; every phase still runs `calc --check` on all
three. Fuzz corpora (66,365 files): `ROUND` 2,250 files, `PMT` 1,206 (42 with 5
arguments), `LEN` 211 (7 of a number literal), `EDATE` 71, `NPV` 28, `0^0` 16 — mostly
mutated fragments, so the counts say how often a rule fires on noisy input, not how much
real work breaks.

**Differential plan.** Each phase review runs the pre-phase and phase builds over SPEC,
README, `examples/`, `tests/builtins/` and the fuzz corpora (`check --json`, `get` of every
top-level name, `calc` to stdout), and every difference must fall in a class the phase
lists:

| Phase | Expected classes |
|------:|------------------|
| 1 | finance values with a per-time payment; finance units (`years`, `USD*month`, `/month^2` gone); new `arg` (timing, per-time amounts, per-time payment with a plain rate) and `unit-mismatch` (mixed currencies, plain non-zero with a currency) |
| 2 | character functions on numbers; `type` for quantities; `PROPER`/`TRIM`/`SUBSTITUTE` values; new `arg` (negative lengths, `MID` start, `FIND` start, unsupported `TEXT`); `TEXT` values; `CONCAT()` |
| 3 | `MOD` with a plain divisor; `FLOOR`/`CEILING` (`unknown-name` → values); `COUNT` with dates; `XLOOKUP` length `arg`; `MEDIAN([])`, `LOG(x, 1)`, empty `AND`/`OR`/`XOR` codes; percent hints; message text |
| 4 | `WEEKDAY` with a type (`arg` → value); nothing else (the year and ordering rules keep today's values) |
| 5 | Excel-mode cells only: coercions, serials, General format, `TRUE`, year rule, truncation, `0^0` |
| 6 | none (tests and CI only) |

## 7. E2E acceptance test

`tests/builtins.rs`, written in full in phase 1 with a `PENDING` list, as `tests/contract.rs`
(a pending case must still fail; a phase that makes one pass removes it; no case asserts a
time). Files are inline; each starts with `# vinex 0.1`. `eval` and single-name `get` print
the bare value; `get` of several names prints `name = value` lines. An error case expects
exit 1 and the code; the message where it is given.

| # | Ph | Input | Expected |
|---|---:|-------|----------|
| 1 | 1 | `eval "FV(6%/year, 10 years, -100 USD/month)"` (roadmap) | `15,816.95 USD`, exit 0, no warnings |
| 2 | 1 | `eval "PV(6%/year, 10 years, -100 USD/month)"`; `eval "FV(6%/year to %/month, 10 years, -100 USD/month)"` | `8,832.10 USD`; `16,387.93 USD` |
| 3 | 1 | `eval "FV(6%/year, 10 years, -100)"`; `eval "FV(0.5%/month, 12 months, -100 USD)"`; `eval "PMT(0.5%/month, 360, 300000)"` | `1,318.0795`; `1,233.56 USD`; `-1,798.6516 month^-1` |
| 4 | 1 | `eval "PMT(0.5%/month, 360 months, 300000 USD, 0, 1)"`; `eval "PMT(6%/year to %/month, 30 years, 300000 USD)" --json` | `-1,789.70 USD/month`; display `-1,798.65 USD/month`, `warnings` `[]` |
| 5 | 1 | `eval "PMT(5%, 30, 100, 0, 2)"`; `eval "PMT(5%, 30, 100, 0, 1)"` | `arg` "the payment timing must be 0 (end of period) or 1 (start of period), found 2"; `-6.1954` |
| 6 | 1 | `eval "PMT(0.5%/month, 360, 300000 USD/month)"`; `eval "FV(5%, 10, -100 USD/month)"` | `arg`, hint containing `300000 USD`; `arg`, hint containing `5%/month` |
| 7 | 1 | `rate EUR = 1.1 USD` / `a = PMT(5%, 10, 100 USD, 10 EUR)` / `b = PMT(5%, 10, 100 USD, 10)` / `c = PMT(5%, 10, 100 USD, 0)`; `get a b c` | `a`, `b`: `unit-mismatch` (b's hint `10 USD`); `c = -12.95 USD`; exit 1 |
| 8 | 1 | `eval "FV(0.06/12, 10, -200, -500, 1)" --json`; `NPV(10%, -10000, 3000, 4200, 6800)`; `PV(0.08/12, 240, 500)`; `PMT(0.08/12, 10, 10000)` | `fraction` `"2643357055037623453414407/1024000000000000000000"`, display `2,581.4034`; `1,188.4434`; `-59,777.1459`; `-1,037.0321` |
| 9 | 1 | the harness on `tests/builtins/finance.vx`, then on a copy with one `closed-form` reference off by 1 in its last digit | passes; fails naming the case and both values |
| 10 | 2 | `eval` of `LEN(1234567)` (roadmap), `LEFT(1234.5, 2)`, `FIND(5, 12345)`, `SUBSTITUTE(1234, 2, 9)`, `UPPER(5)` | `7`; `"12"`; `5`; `"1934"`; `"5"` |
| 11 | 2 | `LEN(1/3)`, `LEN(10%)`, `LEN(true)`, `LEN(2026-01-05)`; `VALUE(1/3) --json` | `36`, `3`, `4`, `10`; `fraction` `"1/3"`, `exact` true |
| 12 | 2 | `LEN(5 USD)`; `eval '"a" & 1234567'` | `type`, hint containing `NUMBER(x, "USD")`; `"a1,234,567"` |
| 13 | 2 | `PROPER("hello-world o'neil 2-way")`; `TRIM("  a \t b  ")`; `SUBSTITUTE("abc", "", "x")`; `FIND("", "abc")` | `"Hello-World O'Neil 2-Way"`; `"a \t b"`; `"abc"`; `1` |
| 14 | 2 | `LEFT("abc", -1)`; `MID("abcdef", 0, 2)`; `MID("abcdef", 2, -1)`; `FIND("b", "abc", 5)`; `SUBSTITUTE("a-b", "-", "+", 0)` | `arg` ×5 |
| 15 | 2 | `FIND("b", "abcb", 3)`; `SUBSTITUTE("a-b-c", "-", "+", 2)`; `FIND("a", "b")` | `4`; `"a-b+c"`; `not-found` |
| 16 | 2 | `TEXT(5, "00")`, `TEXT(5, "000.0")`, `TEXT(5, "0.0#")`, `TEXT(0, "#")`, `TEXT(5, "0.")`, `TEXT(1234.567, "#,##0.00")`, `TEXT(-2.5, "0")`, `TEXT(0.125, "0.0%")`, `TEXT(5 USD, "0.00")` | `"05"`, `"005.0"`, `"5.0"`, `""`, `"5."`, `"1,234.57"`, `"-3"`, `"12.5%"`, `"5.00"` |
| 17 | 2 | `TEXT(2026-03-05, "dddd d mmmm yyyy")`; `TEXT(2026-03-05, "dd/mm/yy")`; `TEXT(2026-03-05, "mmm yyyy")` | `"Thursday 5 March 2026"`; `"05/03/26"`; `"Mar 2026"` |
| 18 | 2 | `TEXT(5, "0.0 USD")`; `TEXT("abc", "0")`; `TEXT(true, "0")` | `arg` "unsupported TEXT format"; `type` ×2 |
| 19 | 2 | `VALUE("(5)")`; `VALUE("1,234.5")`; `VALUE(true)` | `type`; `1,234.5`; `type` |
| 20 | 2 | `LEN("👍🏽")`; `CONCAT()` | `2`; `arg` "CONCAT takes at least 1 argument(s), got 0" |
| 21 | 3 | `MOD(10 USD, 3)`, `MOD(-3, 2)`, `MOD(3, -2)`, `MOD(25%, 10%)`, `MOD(1 h, 25 min)` | `1 USD`, `1`, `-1`, `5%`, `0.166667 h` |
| 22 | 3 | `MOD(10, 3 USD)`; `rate EUR = 1.1 USD`, `MOD(10 USD, 3 EUR)`; `MOD(5, 0)` | `unit-mismatch` ×2; `div-zero` |
| 23 | 3 | `FLOOR(3.7, 2)`, `FLOOR(-2.5, -2)`, `FLOOR(-2.5, 2)`, `FLOOR(1.58, 0.1)`, `FLOOR(0.234, 0.01)`, `CEILING(2.5, 1)`, `CEILING(-2.5, -2)`, `CEILING(-2.5, 2)`, `CEILING(1.5, 0.1)`, `CEILING(0.234, 0.01)` (Excel's documentation) | `2`, `-2`, `-4`, `1.5`, `0.23`, `3`, `-4`, `-2`, `1.5`, `0.24` |
| 24 | 3 | `FLOOR(2.5, -2)`; `CEILING(2.5, -2)`; `FLOOR(5, 0)`; `CEILING(5, 0)`; `FLOOR(12.34 USD, 0.05)`; `CEILING(12.34 USD, 0.05 USD)`; `FLOOR(12.5%, 1%)`; `FLOOR(5 USD, 1 m)`; `FLOOR(5)` | `domain` ×2; `div-zero`; `0`; `12.30 USD`; `12.35 USD`; `12%`; `unit-mismatch`; `arg` |
| 25 | 3 | `0^0`; `POWER(0, 0)`; `POWER(0, -1)` | `1`; `1`; `div-zero` |
| 26 | 3 | `LEFT("abc", 1.9)`; `ROUND(1.5, 1.5)`; `EDATE(2026-01-31, 1.5)`; `DATE(2026, 1.5, 1)` | `arg` ×4, each "… must be a whole number, found …" with a hint naming `INT` |
| 27 | 3 | `XLOOKUP(1, [1, 2], [3])`; `XLOOKUP(2, [1, 2], [3, 4])` | `arg` naming both lengths; `4` |
| 28 | 3 | `COUNT([2026-01-01, 1])`; `COUNT(["a", true, 1, 2 USD])`; `COUNTA([1, 1/0])`; `COUNTBLANK(["", blank])` | `2`; `2`; `2`; `1` |
| 29 | 3 | `MEDIAN([])`; `LOG(8, 1)`; `AND([])`; `OR([])`; `XOR([])`; `AVERAGE([])`; `MIN([])` | `domain`; `div-zero`; `arg` ×3; `div-zero`; `0` |
| 30 | 3 | `INT(15.5%)`, `ROUND(15%, 1)`, `CEILING(12.5%, 1%)`, `AVERAGE(5%, 10%)`, `MEDIAN(1, 5%, 10%)`, `PRODUCT(10%, 20%)`, `SQRT(4%)`, `FIRST([5%, 1])` | `0%`, `20%`, `13%`, `7.5%`, `0.1`, `0.02`, `0.2`, `5%` |
| 31 | 3 | `4%/month + 1%`; `6%/year to %`; `UNITOF(6%/year)`; `NUMBER(6%/year, UNITOF(6%/year))`; `25 EUR > 1 USD` | message with `%/month`, hint `4%/month + 1%/month`; message with `%/year`, hint `to %/month`; `"%/year"`; `6`; hint `to EUR` |
| 32 | 3 | every arity-table entry: one call with one argument too many (`ROUND(1, 2, 3)`, `MID("a", 1)`, `PMT(1, 2)`, `SUM()`, `NPV(1)`, …, generated from `functions::arity_of`) | `arg` "… takes …, got …" each (N3) |
| 33 | 4 | `DATE(26, 1, 1)`; `DATE(2026, 13, 1)`; `DATE(2026, 2, 29)`; `DATE(2026, 0, 0)`; `DATE(10000, 1, 1)`; `DATE(0, 1, 1)` | `0026-01-01`; `2027-01-01`; `2026-03-01`; `2025-11-30`; `domain` ×2 |
| 34 | 4 | `WEEKDAY(2026-12-10)`; `WEEKDAY(2026-12-10, 2)`; `WEEKDAY(2026-12-10, 3)`; `WEEKDAY(2026-12-10, 16)`; `WEEKDAY(2026-12-10, 4)` | `5`; `4`; `3`; `6`; `domain` |
| 35 | 4 | `"a" < "B"`; `"Zebra" < "apple"`; table `n` with `apple`, `Zebra`, `banana`; `get` of `(n sort by name).name` | `false`; `true`; `["Zebra", "apple", "banana"]` |
| 36 | 4 | coverage guard over `tests/builtins/*.vx` | every name in `functions::BUILTINS` (with `FLOOR`, `CEILING`) has a value case and an error case; every `deviation §N` names an existing §13.6 entry |
| 37 | 5 | `x.vx` (§1.5): `get` of `g.B1` … `g.B9`, `g.A6` | exactly §1.5's output, exit 0 |
| 38 | 5 | grid with `A5: 2026-01-01`, `A9` empty: `= ROUND(A9, 0)`, `= MOD(A9, 2)`, `= LEN(A9)`, `= UPPER(A9)`, `= A5 * 1`, `= YEAR(45000)`, `= COUNT(A1:A5)` with `A1: 5` | `0`, `0`, `0`, `""`, `46,023`, `2,023`, `2` |
| 39 | 5 | grid: `= LEFT("abc", 1.9)`, `= EDATE(A5, 1.5)`, `= 0^0`, `= POWER(A9, 0)`, `= PMT(5%, 30, 100, 0, 2)`, `= IF("yes", 1, 2)`, `= LEN(1/3)`, `= "x" & 1234567` | `"a"`, `2026-02-01`, `domain` ×2, `-6.1954`, `type`, `17`, `"x1234567"` |
| 40 | 5 | top level of the same file: `y = TRUE`; `z = ISNUMBER(2026-01-01)`; grid `= ISNUMBER(A5)` | `unknown-name`, hint "did you mean `true`?"; `false`; `true` |
| 41 | 5 | `table t excel` with `a` `TRUE`, `"5"`, empty and `c = a + 1` | `c`: `2`, `6`, `1` |
| 42 | 6 | `.cargo/mutants.toml`, `.github/workflows/mutants.yml`, `mutants/KNOWN.md` | the config names the four files; the workflow has a `schedule` and runs `cargo mutants --shard`; every `KNOWN.md` row parses, and none for `src/functions.rs` is `open` |
| 43 | all | SPEC.md, README.md, `examples/` | `calc --check` passes; no diagnostic other than those the phase lists |

## 8. Phases

Every phase: strict TDD; SPEC updated in the same phase; the cases it delivers leave
`PENDING`; its functions get their characterisation file (or section of one), each case
seen failing, and each exemption-list entry its own failing-then-passing case (M3a
retrospective). **Every commit green** (`git rebase --exec` over the phase). **Differential
run** as in §6. **Timings** with release builds in `scripts/perf.py` or the phase report,
never as assertions, including the **N × M shape** (`policies.md`: many readers of one
large value), with per-item work counted towards `--max-steps`. **Mutation check:** the
reviewer runs `cargo mutants --in-diff` on the phase diff for `src/functions.rs` and
`src/ops.rs` (30 minutes at most) and reports survivors as findings.

### Phase 1 — Finance with units, and the characterisation harness

The thinnest end-to-end path: the roadmap's `FV` case. `tests/builtins.rs` with every case
`PENDING`; the harness (`calc --check` of `tests/builtins/*.vx`, reference checks);
`scripts/oracle.py` (closed forms for `FV`, `PV`, `PMT`, `NPV`); `tests/builtins/finance.vx`;
`.cargo/mutants.toml` (so later reviews can run `--in-diff`). B12, B-S1, B-S2, B-S3, N1;
`NPV` units. SPEC §13.2. Acceptance: cases 1–9.
Shapes: `PMT(5%, 1000000, 100)` and `FV` with a 10⁹-period `nper` (the power of §8.1);
10,000 cells each `NPV(r, L)` with `L` a 100,000-item list (N × M: finishes or fails with
`resource`, never hangs; steps counted per item).

### Phase 2 — Text on raw values, and `TEXT`

B13 (raw text, D5), B-S8 (`PROPER`, `TRIM`, bounds, empty pattern, `FIND` start,
`SUBSTITUTE` instance), B-S9 (`TEXT` grammar), B-S12 (regression), B-N7, N2, `VALUE` of
numbers and dates. SPEC §13.1 notes, §13.3. `tests/builtins/text.vx`. Acceptance: cases
10–20.
Shapes: `LEN`, `FIND`, `SUBSTITUTE` and `PROPER` of a 10,000,000-character text; 10,000
cells each `FIND(k, big)` with `big` 1,000,000 characters (N × M); `LEN` of 50,000 numbers
near 10^±10000 (canonical text, never 10,000 digits); `TEXT(1e9999, "0")` (10,000 digits,
within the text limit, linear).

### Phase 3 — Numbers, lookups and counts

B-S11 (`MOD`), `FLOOR`, `CEILING`, B-S20 (D3, outside Excel mode), B-S7 (D1, outside Excel
mode), B-S6 (length), B-S10, B-N3 (rest), B-N1, B-N2, N3 (arity cases). SPEC §8.2, §8.3
(unit algebra 5), §13.4. `tests/builtins/maths.vx`, `lookup.vx`. Acceptance: cases 21–32.
Shapes: `MOD`, `FLOOR`, `CEILING` with quotients near 10^±20000 (`MOD(1e9999, 1e-9999)`:
a value or `limit` within 1 s); `COUNT` over a 1,000,000-row date column read by 10,000
cells (N × M, served by the range cache or counted as steps); `XLOOKUP` with mismatched
1,000,000-item lists (the length check reads no item).

### Phase 4 — Dates, ordering and the rest of the library

B3/B-S19 outside Excel mode (written, today's values), `WEEKDAY` types, B-S17 (D2,
written), and characterisation of every built-in not yet covered: `IF`, `IFS`, `SWITCH`,
`IFERROR`, `IFNA`, `AND`, `OR`, `NOT`, `XOR`, `ISBLANK`, `ISERROR`, `ISNUMBER`, `ISTEXT`,
`YEAR`, `MONTH`, `DAY`, `EDATE`, `EOMONTH`, `DAYS`, `ROWS`, `FIRST`, `LAST`, `prev`, `row`,
`SIGN`, `EXP`, `LN`, `LOG10`, `PI`, `SQRT`, `NUMBER`. SPEC §5, §8.4, §13.5.
`tests/builtins/dates.vx`, `logic.vx`. Acceptance: cases 33–36.
Shapes: `WEEKDAY`, `EDATE`, `EOMONTH` over a 1,000,000-row column; `sort by` a
1,000,000-row text column (unchanged, recorded as the baseline).

### Phase 5 — Excel mode

B-S16, B-N9, the `ABS(A3)` item, `TRUE`/`FALSE` (formulas and cells), date serials in
arithmetic, comparisons and functions, General format in `&`, `CONCAT`, `TEXTJOIN` and the
character functions, the `DATE` year rule, truncation (D1), `0^0` (D3), `type` non-zero,
`COUNTBLANK("")`, `ISNUMBER(date)`, `TEXT` of text. The Excel check sheet for the human
(§5). SPEC §4.3, §9.3, §10.2, §13.6. `tests/builtins/excel.vx`. Acceptance: cases 37–41.
Shapes: a 100,000-cell grid chain `= A{n-1} & ""` (General formatting, linear); `SUM(A:A)`
over 1,000,000 dates; 10,000 cells each comparing a date with each cell of a 100,000-cell
column (N × M, `COUNT`-style).

### Phase 6 — Mutation testing

`.github/workflows/mutants.yml` (scheduled, sharded, durations in the job summary); a
full run; every survivor in `src/functions.rs` killed (a characterisation case that fails
with the mutant) or recorded `equivalent` with a reason; survivors in `src/ops.rs`,
`src/units.rs`, `src/num.rs` recorded `open` with their owner (M8 or M12) in
`mutants/KNOWN.md`; README (milestone status, `FLOOR`/`CEILING`, characterisation and
mutation testing). Acceptance: case 42, and 43 for the whole milestone.
Shapes: the full run's duration per shard, recorded in `KNOWN.md` and the phase report.

## 9. Decisions for the human

### Real choices (each with a recommendation)

| # | Decision | Options | Recommendation |
|---|----------|---------|----------------|
| D1 | A fraction where a whole number is needed (`LEFT("abc", 1.9)`, `EDATE(d, 1.5)`) | (a) truncate, as Excel; (b) `arg` error with a rounding hint, truncate only in Excel mode | **(b)**: a fraction there is almost always a scale or unit slip (`EDATE(start, term / 12)`); vinex already refuses it today and §8.4 says so for dates; Excel mode keeps Excel's results |
| D2 | Text order outside Excel mode (`"Zebra" < "apple"`, `sort by name`) | (a) code point, case-sensitive, as `==`; (b) case-insensitive first; (c) Unicode collation | **(a)**, written down: deterministic, consistent with case-sensitive `==`, no version-dependent tables; `LOWER` in a computed column for the other order. Excel mode: case-insensitive |
| D3 | `0^0` and `POWER(0, 0)` | (a) `1` everywhere; (b) `domain` everywhere (Excel `#NUM!`); (c) `1`, but `domain` in Excel mode | **(c)**: the maths convention vinex's finance already relies on (`(1 + r)^0`), Excel's result where Excel's results are promised |
| D4 | Reference oracle for characterisation tests | (a) LibreOffice at a pinned version, in a CI container; (b) checked-in references: exact closed forms (Python `fractions`), Microsoft's documented examples, and a one-off human check in Excel for the rest | **(b)**: offline and deterministic, exact for finance (POC: vinex's fraction equals the closed form), anchored to Excel itself; LibreOffice is on neither CI nor this machine and differs from Excel in the corners tested. Costs you ~25 formulas in Excel once, in phase 5 |
| D5 | A quantity with a unit given to a character function (`LEN(5 USD)`) | (a) `type` error, hints `TEXT`/`NUMBER`; (b) its number (`"5"`); (c) its display (`"5 USD"`) | **(a)**: §5's no implicit conversion; (b) silently drops the unit and (c) makes positions depend on display rules. Plain numbers and percents read their raw value (`LEN(1234567)` = 7) |

### Straightforward fixes (done as described unless you object)

- Finance: the roadmap's `15,816.95 USD` rule (payment converted to the rate's period,
  monthly compounding with `to %/month`); units of results; plain `0` with a currency;
  `type` 0/1; currencies never converted (N1).
- Text: raw text for plain numbers, dates and booleans; `&`/`CONCAT`/`TEXTJOIN` keep display;
  code points (B-N7); Excel's `PROPER`, `TRIM`, bounds, `SUBSTITUTE`/`FIND`/`WEEKDAY`
  optional arguments; the `TEXT` grammar; `VALUE` of a number unchanged.
- `MOD` units; `FLOOR`/`CEILING` as Excel's documentation; `COUNT` counts dates; `XLOOKUP`
  lengths; Excel's error codes for empty inputs (`FIND` keeps `not-found`); the percent
  hint list; `%/month` in messages.
- `DATE`: proleptic years outside Excel mode, Excel's 0–1899 rule in it.
- Excel mode: the coercion table, serials from 1899-12-30, General format, `TRUE`/`FALSE`.
- Mutation testing: weekly sharded CI job, `--in-diff` in reviews, `mutants/KNOWN.md`;
  M3b clears `src/functions.rs`, the other three files are recorded for M8/M12.
- Out of scope: the rate loop beyond 10^±10000 (§4).

## 10. Built-in inventory

Every built-in in `src/functions.rs` (`BUILTINS`, plus the two this milestone adds). **Arity
today**: `functions::arity_of`, or the evaluator's own check (`IF`, `IFS`, `SWITCH`,
`IFERROR`, `IFNA`, `XLOOKUP`, `prev`); `CONCAT` has none (N2). **Refs today**: calls in
`tests/*.rs` / in SPEC's `vinex isolated` blocks / in `#[cfg(test)]` unit tests, counted
on `4db0429` — a reference, not a characterisation (no built-in has one today). **Phase**:
where it gets its characterisation and fixes (5 = Excel-mode cases as well).

| Built-in | Arity today | Refs today | Phase |
|----------|-------------|-----------:|------:|
| `PMT` | 3–5 | 12 / 1 / 0 | 1, 5 |
| `PV` | 3–5 | 3 / 0 / 0 | 1 |
| `FV` | 3–5 | 3 / 0 / 0 | 1 |
| `NPV` | 2+ | 3 / 0 / 0 | 1 |
| `CONCAT` | any (0+) | 5 / 0 / 4 | 2, 5 |
| `TEXTJOIN` | 3+ | 3 / 0 / 3 | 2, 5 |
| `LEN` | 1 | 12 / 2 / 13 | 2, 5 |
| `LEFT` | 1–2 | 1 / 0 / 0 | 2, 5 |
| `RIGHT` | 1–2 | 0 / 0 / 0 | 2 |
| `MID` | 3 | 0 / 0 / 0 | 2 |
| `UPPER` | 1 | 1 / 0 / 1 | 2, 5 |
| `LOWER` | 1 | 0 / 0 / 0 | 2 |
| `PROPER` | 1 | 0 / 0 / 0 | 2 |
| `TRIM` | 1 | 0 / 0 / 0 | 2 |
| `SUBSTITUTE` | 3 (→ 3–4) | 0 / 0 / 2 | 2 |
| `FIND` | 2 (→ 2–3) | 0 / 0 / 0 | 2 |
| `TEXT` | 2 | 2 / 1 / 0 | 2, 5 |
| `VALUE` | 1 | 3 / 0 / 0 | 2 |
| `SUM` | 1+ | 31 / 11 / 36 | 3, 5 |
| `PRODUCT` | 1+ | 1 / 0 / 0 | 3 |
| `MIN` | 1+ | 3 / 3 / 0 | 3, 5 |
| `MAX` | 1+ | 8 / 0 / 0 | 3, 5 |
| `ABS` | 1 | 2 / 0 / 1 | 3, 5 |
| `ROUND` | 1–2 | 4 / 4 / 0 | 3, 5 |
| `ROUNDUP` | 1–2 | 0 / 0 / 0 | 3 |
| `ROUNDDOWN` | 1–2 | 0 / 0 / 0 | 3 |
| `ROUNDBANK` | 1–2 | 0 / 0 / 0 | 3 |
| `INT` | 1 | 0 / 0 / 0 | 3 |
| `MOD` | 2 | 2 / 0 / 0 | 3, 5 |
| `POWER` | 2 | 0 / 0 / 0 | 3, 5 |
| `FLOOR` (new) | — (2) | — | 3 |
| `CEILING` (new) | — (2) | — | 3 |
| `LOG` | 1–2 | 1 / 0 / 0 | 3 |
| `COUNT` | 1+ | 10 / 0 / 4 | 3, 5 |
| `COUNTA` | 1+ | 2 / 0 / 1 | 3 |
| `COUNTBLANK` | 1+ | 3 / 0 / 1 | 3, 5 |
| `AVERAGE` | 1+ | 3 / 0 / 0 | 3 |
| `MEDIAN` | 1+ | 6 / 1 / 0 | 3 |
| `XLOOKUP` | 3–4 | 14 / 2 / 3 | 3 |
| `NUMBER` | 2 | 0 / 0 / 0 | 3 |
| `UNITOF` | 1 | 0 / 0 / 0 | 3 |
| `SIGN` | 1 | 0 / 0 / 0 | 4 |
| `SQRT` | 1 | 3 / 1 / 0 | 4 |
| `EXP` | 1 | 3 / 0 / 0 | 4 |
| `LN` | 1 | 3 / 0 / 0 | 4 |
| `LOG10` | 1 | 1 / 0 / 0 | 4 |
| `PI` | 0 | 1 / 0 / 0 | 4 |
| `IF` | 2–3 | 25 / 2 / 19 | 4, 5 |
| `IFS` | 2+, even | 2 / 0 / 0 | 4 |
| `SWITCH` | 3+ | 13 / 1 / 0 | 4 |
| `AND` | 1+ | 1 / 0 / 1 | 3, 4 |
| `OR` | 1+ | 0 / 0 / 0 | 3, 4 |
| `NOT` | 1 | 1 / 0 / 0 | 4 |
| `XOR` | 1+ | 0 / 0 / 0 | 3, 4 |
| `IFERROR` | 2 | 20 / 3 / 22 | 4 |
| `IFNA` | 2 | 4 / 0 / 1 | 4 |
| `ISBLANK` | 1 | 8 / 2 / 5 | 4 |
| `ISERROR` | 1 | 4 / 2 / 6 | 4 |
| `ISNUMBER` | 1 | 5 / 0 / 1 | 4, 5 |
| `ISTEXT` | 1 | 2 / 0 / 0 | 4 |
| `DATE` | 3 | 6 / 0 / 0 | 4, 5 |
| `YEAR` | 1 | 2 / 0 / 0 | 4, 5 |
| `MONTH` | 1 | 0 / 0 / 0 | 4 |
| `DAY` | 1 | 0 / 0 / 0 | 4 |
| `WEEKDAY` | 1 (→ 1–2) | 0 / 0 / 0 | 4 |
| `EDATE` | 2 | 5 / 0 / 2 | 4, 5 |
| `EOMONTH` | 2 | 1 / 0 / 0 | 4 |
| `DAYS` | 2 | 1 / 0 / 0 | 4 |
| `ROWS` | 1 | 16 / 7 / 51 | 4 |
| `FIRST` | 1 | 0 / 0 / 5 | 4 |
| `LAST` | 1 | 0 / 0 / 1 | 4 |
| `prev` | 1–2 | 9 / 2 / 18 | 4 |
| `row` | 0 | 10 / 1 / 37 | 4 |

72 built-ins today (70 Excel-named plus `prev` and `row`), 74 after M3b. 19 have no call
in any test or isolated example (`SIGN`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`,
`POWER`, `OR`, `XOR`, `RIGHT`, `MID`, `LOWER`, `PROPER`, `TRIM`, `FIND`, `MONTH`, `DAY`,
`WEEKDAY`, `NUMBER`, `UNITOF`), and 3 more only in unit tests (`SUBSTITUTE`, `FIRST`,
`LAST`).
