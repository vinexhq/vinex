# M3b — Built-in semantics

- **Status:** signed off 2026-12-10 (draft 3) with D1 (b), D2 (b), D3 (a) as recommended;
  roadmap §3 amended per D1. Design review round 1 (2 blockers, 12 should-fix, 14 nits)
  and its re-review (R1–R7) are answered in `reviews/m3b-builtins/design.md`
- **Date:** 2026-12-10
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M3b (release criteria "every built-in has
  characterisation tests" and "mutation testing"; §6 row for §10.2 / §4.3 `TRUE`/`FALSE`).
  D1 proposes an amendment to the first criterion's wording (§9).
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
  arguments and returns `""` (missing from the arity table); **N3** the arity table's
  entries for `ROUND…`/`LOG`/`LEFT`/`RIGHT`, `MID`/`SUBSTITUTE`/`DATE`, `PMT`/`PV`/`FV`,
  the aggregates and `NPV` have no test that fails when they are deleted (mutation POC, §6)
- **Roadmap items owned:** characterisation tests for every existing built-in; `FLOOR` and
  `CEILING` (listed in §13.1, missing); `TRUE`/`FALSE` in Excel mode; the mutation-testing
  job and its recorded survivors
- **Verified against:** `4db0429` (this branch's base), debug build, 2026-12-10; draft 2's
  new values recomputed with Python `fractions` (§6)
- **Decision numbering:** `D1`–`D3` are this design's (§9; draft 1's D1 is D3 again, its
  D2–D5 were folded into rules the spec or Excel settles, or replaced). The roadmap's are written "roadmap
  D5", M3a's "M3a D2"

## Goal

1. **Every built-in means one thing, written down.** Each existing built-in has a rule in
   SPEC §13 for its units, blanks, errors, percent hint and edge cases, and where it
   differs from Excel the difference is listed (new §13.6), so nothing differs by accident.
2. **Every built-in is characterised** against an independent reference that CI can
   re-check or a reviewer can look up, in files a second implementation can reuse.
3. **Finance with units gives the right money.** `FV(6%/year, 10 years, -100 USD/month)`
   is `15,816.95 USD` and `FV(0.5%/month, 30 years, -12000 USD/year)` is
   `977,189.38 USD`; no finance result has a nonsense unit; currencies never convert
   implicitly.
4. **Excel mode gives Excel's results** for the coercions §10.2 promises, including
   `TRUE`/`FALSE`, date serials, blanks as `0`/`""`, and references versus literals.
5. **Tests that can fail.** Mutation testing runs on a schedule and fails on a survivor
   nobody recorded; every survivor in `src/functions.rs` is killed or excluded as
   equivalent, the rest are recorded.

Message and hint wording below is illustrative (roadmap §2); codes, values, display text and
exit codes are the contract.

## 1. Surface

### 1.1 Finance with units (B12, B-S1, B-S2, B-S3, N1)

**The model.** The rate's time unit is **the period**: interest is added at the end of
each period. A payment earns interest from the first period end at or after the moment it
is paid. Every finance rule below follows from that one sentence and Excel's formulas.

```console
$ vinex eval "FV(6%/year, 10 years, -100 USD/month)"
15,816.95 USD
$ vinex eval "FV(0.5%/month, 30 years, -12000 USD/year)"
977,189.38 USD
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

Today the first gives `1,318.08 USD` (the monthly payment taken as yearly, 12× too
small), the second `12,054,180.51 USD` (the yearly payment taken as monthly), `PV`
`736.01 USD`, the plain `FV` `1,318.0795 years`, the next `1,233.56 USD*month`, and the
`PMT` with `0, 1` `unit-mismatch: cannot convert a plain number to USD`; the third and
the last already agree.

**A payment per time** (`pmt` of `FV` and `PV`, a value of `NPV`) whose period `Q` differs
from the rate's period `P`:

- **`Q` shorter than `P`** (monthly payments, yearly rate): the payments of each period are
  summed and earn interest from the period's end, which is converting the unit:
  `-100 USD/month` is `-1,200 USD/year`, so the first line is Excel's
  `FV(6%, 10, -1200)`. This is the roadmap's acceptance value. A non-whole ratio works the
  same way (`-100 USD/week` with a `%/month` rate is `-434.8125 USD/month`, and warns
  `convention`). Only `type` 0 is allowed: under the model a payment made anywhere inside a
  period earns from that period's end, so `type` 1 would give exactly `type` 0's value and
  silently ignore the argument; it is `arg` instead, with the hint "give the rate the
  payment's period: `6%/year to %/month`". For monthly compounding,
  that conversion is also the answer (third line).
- **`Q` longer than `P`** (yearly payments, monthly rate): each payment is paid at the end
  of its own period and earns interest from then on. With `k = Q/P` periods per payment,
  `n` periods and `N = n/k` payments, this is Excel's formula at the rate per payment
  period `R = (1 + r)^k − 1`:

  `FV = −(pv·(1 + r)^n + pmt·(1 + R·type)·((1 + r)^n − 1) / R)`
  `PV = −(fv + pmt·(1 + R·type)·((1 + r)^n − 1) / R) / (1 + r)^n`

  For `FV(0.5%/month, 30 years, -12000 USD/year)`: `k = 12`, `n = 360`, `N = 30`,
  `R = 1.005^12 − 1`, `FV = 12000 · (1.005^360 − 1) / (1.005^12 − 1)` =
  **977,189.3769…** (exact rational, 804-digit numerator and 798-digit denominator;
  equal to the sum of the 30 payments
  `Σ 12000 · 1.005^(360 − 12j)`, j = 1…30, computed separately). `type` 1 pays at the
  start of each payment period: `× (1 + R)`, giving 1,037,460.28 USD. `k` and `N` must be
  whole numbers; otherwise `arg` ("30.5 years is not a whole number of yearly payments";
  "a month is not a whole number of weeks"). `R` is exact, so results stay exact whenever
  `n` is whole.

  **When `R = 0`** the formulas are 0/0, so, as Excel's own zero-rate branch, each payment
  is simply added: `FV = −(pv·(1 + r)^n + pmt·N)` and `PV = −(fv + pmt·N) / (1 + r)^n`;
  `type` makes no difference. The test is on `R`, not `r`, so it also covers a rate of
  −200% with an even `k` (`(1 + r)^k = 1`); for `r = 0` it is `−(pv + pmt·N)`. The count is
  the number of payments `N`, not of periods `n`: `FV(0%/month, 30 years, -12000 USD/year)`
  is `360,000 USD` (30 × 12,000), where reusing today's zero-rate branch with `n = 360`
  would give `4,320,000 USD`.
- `Q = P` is Excel's formula unchanged (`k = 1`, `R = r`, `N = n`), its zero-rate branch
  included.

Draft 1 converted the longer direction too, which gave 1,004,515.04 USD for the 30-year
case: 2.8% too much, because it moved each payment's cash into the months before it was
paid (review B1).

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
$ vinex eval "FV(6%/year, 10 years, -100 USD/month, 0, 1)"
<expr>:1:1: error[arg]: payments at the start of each month need a monthly rate
  hint: give the rate the payment's period: `6%/year to %/month`
$ vinex eval "PMT(5%, 10, 100 USD, 10)"
<expr>:1:1: error[unit-mismatch]: the future value is a plain number, the present value is in USD
  hint: write `10 USD`
```

With `rate EUR = 1.1 USD` declared, `PMT(5%, 10, 100 USD, 10 EUR)` is `unit-mismatch`
("PMT cannot mix USD and EUR", hint "convert one of them with `to USD` first"), not
`-13.83 USD` (N1). The source line and caret of each error are as SPEC §12.3 prints them;
they are omitted above.

**Units, by dimension** (S5). Let `T` be the time dimension.
- An **amount** has a unit whose `T` exponent is 0: currencies, plain numbers, `kg`,
  `USD/seat`. A value **per time** has `T` exponent −1 (`USD/month`, `seat/year`). Other
  `T` exponents are `arg`.
- `pv` and `fv` are amounts. `pmt` and `NPV` values are amounts (taken per period) or per
  time (converted as above). A per-time value with a dimensionless rate is `arg`.
- The money of one call (`pv`, `fv`, `pmt` after removing its period; every `NPV` value)
  has **one unit** of any dimension: compatible units convert to the first given (`km`,
  `m`); currencies never convert (§8.5). A plain `0` goes with any unit; another plain
  number beside a quantity is `unit-mismatch`.
- **Results:** `FV`, `PV` and `NPV` are amounts in that unit (`USD`, `USD/seat`, `kg`,
  plain). `PMT` is that unit per period when the rate has one (`USD/month`, `month^-1` for
  plain money) and the unit alone otherwise.
- `NPV(5%/month, 100 USD/month)` is `95.24 USD` (today `95.24 USD/month`); a value per a
  period longer than the rate's (`NPV(5%/month, 100 USD/year)`) is `arg`: each `NPV`
  value is one period's cash flow.
- Converting a payment or value between calendar and fixed time (`USD/week` with a
  `%/month` rate) warns `convention` (§8.3 rule 6 gains it).

### 1.2 Text on raw values (B13, B-S8, B-S9, B-S12, B-N7)

Character functions read a **plain number's canonical text**, never its display — the one
exception to §5's "no implicit conversion" the roadmap asks for (`LEN(1234567)` → 7):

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
$ vinex eval 'LEN(true)'
<expr>:1:1: error[type]: LEN takes text, found bool
  hint: write the text you mean: `IF(x, "yes", "no")`
$ vinex eval '"a" & 1234567'
"a1,234,567"
```

Today: `9`, `"1,"`, `6`, `"1,934"`, `8`, `5`, `4`. Dates are a `type` error like booleans
(hint `TEXT(d, "yyyy-mm-dd")`). `&`, `CONCAT` and `TEXTJOIN` keep building labels from
display text (§11.2), so `LEN("" & 1234567)` is 9 while `LEN(1234567)` is 7; §13.3 shows
both (B13's `CONCAT` bullet is rejected, §2).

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
$ vinex eval 'TEXT(5, "0.##")'
"5."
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
  hint: round it first: `ROUNDDOWN(1.9)` (toward zero, as Excel does) or `ROUND(1.9)`
$ vinex eval "UNITOF(6%/year)"
"%/year"
$ vinex eval "4%/month + 1%"
<expr>:1:1: error[unit-mismatch]: cannot add %/month and a dimensionless percent
  hint: to add percentage points per month, write `4%/month + 1%/month`
```

Today: `unit-mismatch`, `0.05`, `unknown-name` (×3), `1`, `3`, `arg` (no hint),
`"year^-1"`, "cannot add month^-1 …" with the hint `4%/month * (1 + 1%)`.

### 1.4 Dates and text ordering (B3, B-S17, B-S19)

```console
$ vinex eval "DATE(26, 1, 1)"
0026-01-01
$ vinex eval "DATE(0, 13, 1)"
0001-01-01
$ vinex eval "WEEKDAY(2026-12-10, 2)"
4
$ vinex eval '"Zebra" < "apple"'
true
```

Outside Excel mode, `DATE`'s year is the year (proleptic, as every vinex date is; the range
applies to the result) and text orders by code point, as §5's case-sensitive `==` implies.
Both are written in SPEC now; Excel mode keeps Excel's rules (§1.5).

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

```console
$ vinex get x.vx g.B1 g.B2 g.B3 g.B4 g.B5 g.B6 g.B7 g.B8 g.B9 g.B10 g.B11 g.B12 g.A6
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

Today: `!blank`, `!type`, `!type`, `false` (dates compared as days since 1970), `!type`,
`"x0.333333"`, `0026-01-01`, `!unknown-name`, `false`, `1`, `!unknown-name`, `false`,
`"TRUE"` (text).

`B2`, `B10` and `B11` are Excel's **reference rule** (S2): an aggregate skips text and
booleans in a cell reference or range, and converts them only when written directly
(Microsoft's `SUM`/`MAX` documentation: "If an argument is an array or reference, only
numbers in that array or reference are used"). `B12` keeps today's case-insensitive `<`.

### 1.6 Characterisation files and references (D1)

Every built-in is characterised in **`tests/builtins/<group>.vx`** (`finance`, `text`,
`maths`, `lookup`, `logic`, `dates`, `excel`): ordinary vinex files whose annotations are
the expected display, with reference comments above the cases that have one:

```vinex skip
# vinex 0.1
# Characterisation: finance (SPEC §13.2).
# docs FV https://support.microsoft.com/office/fv-function-2eef9f44-a084-4c61-bdd8-4fe4bb1b71b3

# ref excel-doc FV: 2581.40
# ref closed-form = 2643357055037623453414407/1024000000000000000000
fv_doc = FV(0.06/12, 10, -200, -500, 1)  # => 2,581.4034

# ref closed-form = 977189.37694430820 USD
yearly = FV(0.5%/month, 30 years, -12000 USD/year)  # => 977,189.38 USD

# ref closed-form = 436775.6968964 USD
weekly = FV(0.5%/month, 30 years, -100 USD/week)  # => 436,775.70 USD

# ref closed-form = !arg
half = FV(0.5%/month, 30.5 years, -12000 USD/year)  # => !arg

# vinex-rule §13.6: Excel treats a non-zero type as 1
type_two = PMT(5%, 30, 100, 0, 2)  # => !arg
```

**Reference kinds:**
- `closed-form = <value>` — `scripts/oracle.py` computes the **expression on the next
  line, as written, units included**. It parses a small subset of vinex (built-in calls on
  literals: numbers, `%`, `%/P`, quantities `x UNIT` and `x UNIT/P`, durations
  `n years|months|weeks|days`, dates, `to`) and **derives the periods itself**: `P`, `Q`,
  `k`, `n`, `N`, the payment conversions and the `type` and whole-count rules of §1.1,
  with SPEC §8.3's time factors (a year is 365.2425 days, a month a twelfth of it, a week
  7 days). Expressions outside the subset are an oracle error, so a `closed-form`
  reference can't be stated for a call the oracle can't read (R3). It is a closed-form
  implementation in Python's standard library (`fractions` for exact results, `decimal` at
  50 digits for irrational ones, `datetime` for dates), written from Excel's published
  formulas and SPEC, not from vinex's code. `<value>` is a fraction (compared exactly with
  the JSON `fraction`), a decimal (the JSON `value` rounded half away from zero to its
  decimals), with the unit the oracle derives (compared with the JSON `unit`), `!<code>`
  for the period and unit errors the oracle derives too, or, tagged
  `closed-form ~1e-12 =`, an irrational value compared with relative tolerance 10⁻¹² until
  M8's precision contract (S6). All finance cases with units (E2E 3–5, 9, 11) use it.
- `excel-doc <FUNCTION>: <value>` — a result printed in Microsoft's documentation of that
  function, at the printed precision; the file header gives the page (`# docs`).
- `vinex-rule §N` — no external reference: a behaviour vinex defines, citing the SPEC
  section that states it (a §13.6 entry where Excel differs or doesn't document it).

**Checks:**
- `tests/builtins.rs` runs `calc --check --json` on every file and asserts each
  `files[].changes` is empty (the exit code can't show staleness: every file has error
  cases, N8); then checks every `closed-form` and `excel-doc` value against the JSON, and
  every `vinex-rule §N` against a section that exists. It runs in `cargo test`, so on
  Linux, macOS and Windows in CI.
- **`scripts/oracle.py --check tests/builtins/`** recomputes every `closed-form`
  expression and fails on any difference from the stated value, so a value copied from
  vinex's output is caught (S7), and so is a period rule that vinex and the stated value
  share but the oracle derives differently (a 30-day month gives 430,506.45 USD for the
  weekly line, R3). The oracle's independence is a review matter, not a CI one: it is
  reviewed against Excel's formulas and SPEC, never against `src/`. It is a CI step on Linux (Python 3 is preinstalled on the runners; standard
  library only), not a cargo test.
- **Coverage guard** (S8): every Excel-named built-in has a value case, an error case, and
  at least one `excel-doc` or `closed-form` reference; vinex's own built-ins (`ROUNDBANK`
  has a closed form) — `NUMBER`, `UNITOF`, `ROWS`, `FIRST`, `LAST`, `prev`, `row` — need a
  value and an error case and cite their SPEC section.
- Character functions of inexact values (`LEN(SQRT(2))`) are not characterised until M8
  (their text changes with the 34-digit contract and may differ by OS, N9).

These files are the seed of the M12 conformance suite (`tests/conformance/`); M12 moves
them, M3b doesn't.

**Excel-mode results Excel doesn't document** (General format's switch to `E` form,
`FLOOR` with significance 0, `PMT` timing 2, `IF("TRUE", …)`, collation of
accented text) are `vinex-rule §13.6` cases listed as "unverified against Excel". Excel
mode is unstable in 0.1 until 0.2's importer checks it against Excel's cached values
(roadmap §2), which is where they get verified. No human check in Excel is needed (D1).

### 1.7 Mutation testing

- `.cargo/mutants.toml` limits `cargo-mutants` to `src/functions.rs`, `src/ops.rs`,
  `src/units.rs` and `src/num.rs` (roadmap §3), uses `test_tool = "nextest"` (the local
  gate runner since `051d07f`), and lists equivalent mutants in `exclude_re`, each with a
  comment giving the reason (S10).
- **`mutants/KNOWN.md`** records the survivors that aren't equivalent, keyed without line
  or column numbers: file, function, mutation text, the mutated source line's text
  (trimmed) and its occurrence index among identical lines of that function, plus the owning milestone (M8 or M12) and the date, commit and duration of
  the run. `scripts/mutants.py` normalises a run's `missed.txt` to those keys and compares.
- `.github/workflows/mutants.yml`: weekly `schedule` and `workflow_dispatch`, sharded
  (`--shard k/N`, N set in phase 7 so each shard stays under 60 minutes on
  `ubuntu-latest`), durations in the job summary. **The job fails on a survivor that is
  neither excluded nor in `KNOWN.md`**, so a new gap is never silent. It is not a PR gate
  (a full run is hours, §6).
- **Per phase:** `src/functions.rs`'s dispatch is split in phase 2 into one function per
  group (`finance`, `text`, `maths`, `lookups`, `dates`, `logic`; internal, no behaviour
  change), so a phase runs the mutants of its own built-ins:
  `cargo mutants -f src/functions.rs --re '<group>'` (and `--in-diff` for code it
  changed). For characterisation-only cases, "seen failing" (`tdd.md`) is shown by those
  mutants being caught: survivors are review findings (S9).
- At the end of M3b no survivor in `src/functions.rs` is in `KNOWN.md`; survivors in the
  other three files are recorded for M8 and M12 (roadmap §3: all resolved at M12).

### 1.8 Per-function rules (the answers to the audit's spec questions)

| Question (findings) | Rule |
|---------------------|------|
| Finance with units (B12, B-S1, B-S2, B-S3, N1) | §1.1: the period model; amounts and per-time values by dimension; one money unit, currencies never converted, a plain `0` fits any unit; results; `type` is 0 or 1 (Excel mode: non-zero is 1). |
| What text functions see (B13) | Character functions (`LEN LEFT RIGHT MID FIND SUBSTITUTE UPPER LOWER PROPER TRIM`) read a plain number (also with `%` or `‰`) as its canonical decimal, the JSON `value` of §14.3 (no grouping, up to 34 significant digits, scientific outside 10⁻⁶…10³⁴). A quantity with a unit, a date or a bool is `type`, in both modes for quantities (S3: §5's rule, with the one exception the roadmap names). `&`, `CONCAT`, `TEXTJOIN` keep display text (§11.2). Excel mode: General format for numbers, `TRUE`/`FALSE` for booleans, a date's serial in General. The text of an inexact number changes with M8's 34-digit contract (§13.3 says so). |
| `TEXT` (B-S9, S4) | **Numbers:** the format is `int [ "." frac ] [ "%" ]`. `int` is `#`s then `0`s, with `,` allowed between two placeholders, which turns on thousands grouping (`#,##0`, `0,000`); a `,` at either end of `int` is `arg` (Excel's scaling comma, not supported). `frac` is `0`s then `#`s. `0`s set the minimum digits, `#`s the optional decimals; at least one placeholder in all. Rounded half away from zero to the maximum decimals. With a `.` in the format the point is always printed (`TEXT(5, "0.##")` and `TEXT(5, "0.")` are `"5."`, as Excel). With no `0` in `int`, an integer part of 0 prints nothing (`TEXT(0, "#")` is `""`, `TEXT(0.5, "#.00")` `".50"`). A negative value whose printed digits are all zero prints no sign (`TEXT(-0.4, "0")` is `"0"`; Excel's result is undocumented, §13.6). `%` multiplies by 100. A quantity is formatted in its own unit, the unit not written. **Dates:** the tokens `yyyy yy mmmm mmm mm m dddd ddd dd d`, matched case-insensitively as Excel does (`YYYY-MM-DD` works), separated by `-`, `/`, `.`, `,` or spaces; English names; `m`/`mm` are months (vinex has no times). **Mismatches** outside Excel mode: a date format for a number, or a number format for a date, text or a bool as `x`, are `type` with a hint (`TEXT(d, "yyyy-mm-dd")`). In Excel mode a date with a number format is its serial (`TEXT(2026-03-05, "0")` is `"46086"`), a number with a date format the date of that serial, numeric text is formatted and other text returned unchanged. Anything else: `arg`, listing the supported forms. |
| `VALUE` | Text is parsed as a data cell (§9.3; `VALUE("(5)")` is `type`); a number or date is returned unchanged (`VALUE(1/3)` is `1/3`, exact, so `VALUE(1/3) * 3` is `1`; today `0.999999`); a bool is `type`. |
| What `LEN` counts (B-N7) | Unicode code points, in both modes, for every character function (`LEN("👍🏽")` is 2; Excel counts UTF-16 units, 4; §13.6). Grapheme clusters were rejected: their boundaries change between Unicode versions, which would make the frozen 0.1 contract depend on a table. |
| Excel's text rules (B-S8) | `PROPER` capitalises a letter that follows a non-letter (`O'Neil`, `2-Way`) and lowercases the rest; `TRIM` removes leading and trailing U+0020 and collapses inner runs of U+0020 to one, leaving tabs; `LEFT`/`RIGHT` length ≥ 0, `MID` start ≥ 1 and length ≥ 0, else `arg`; `SUBSTITUTE(t, old, new, [instance])`: empty `old` returns `t`, `instance` ≥ 1 replaces that occurrence only; `FIND(needle, hay, [start])`: case-sensitive, `start` from 1 to `LEN(hay) + 1` else `arg`, an empty needle gives `start`, no match is `not-found`. |
| `MOD` signs and units (B-S11) | `MOD(a, b) = a − b·FLOOR(a/b)`: the sign of the divisor (`MOD(-3, 2)` 1, `MOD(3, -2)` −1), `b = 0` `div-zero`. The result is in `a`'s unit; `b` is in a compatible unit (converted, first unit wins) or plain, taken in `a`'s unit (`MOD(10 USD, 3)` is `1 USD`); a plain `a` with a unit `b`, other dimensions and other currencies are `unit-mismatch`. Exact within §8.1's range (Excel gives `#NUM!` from a quotient of 2²⁷, §13.6); a quotient beyond 10^±10000 is `limit`. |
| `FLOOR`, `CEILING` (roadmap) | `FLOOR(x, s) = s·⌊x/s⌋`, `CEILING(x, s) = s·⌈x/s⌉`, which gives every example in Excel's documentation (`FLOOR(-2.5, -2)` −2, `FLOOR(-2.5, 2)` −4, `CEILING(-2.5, -2)` −4, `CEILING(-2.5, 2)` −2). `x > 0` with `s < 0` is `domain` (documented for `FLOOR`). `CEILING(x, 0)` is `0` (in `x`'s unit), as Excel: Microsoft documents a zero result for a
zero significance on `CEILING.PRECISE` and `CEILING.MATH`, and Excel's `CEILING` gives it
too. `FLOOR(x, 0)` is `div-zero`, Excel's reported `#DIV/0!` (its page doesn't document it,
so it is a §13.6 entry, unverified until 0.2). Units as `MOD`'s second argument (`FLOOR(12.34 USD, 0.05)` is `12.30 USD`). Two arguments, both required. Adding them as built-ins makes a user function named `floor` or `Ceiling` a `duplicate-name` (M2's rule). |
| `0^0` (B-S20) | `1` for `^` and `POWER` outside Excel mode (unchanged: the mathematical convention, as Rust, Python and IEEE `pow` give); `domain` in Excel mode, Excel's `#NUM!`, because §10.2 promises Excel's results there. |
| Fractional whole-number arguments (B-S7) | **D3.** Recommended: outside Excel mode a fraction where a whole number is needed (`ROUND…` digits, `LEFT`/`RIGHT`/`MID` lengths and start, `FIND` start, `SUBSTITUTE` instance, `DATE`, `EDATE`/`EOMONTH` months, `WEEKDAY` type, `prev(col, k)`) is `arg` with the hint `ROUNDDOWN(x)` (toward zero, as Excel truncates) or `ROUND(x)`, extending §8.4's rule for a date's parts to every built-in. In Excel mode it is truncated toward zero, as Excel does (either option). |
| Lookups and counts (B-S6, B-S10) | `XLOOKUP`'s lookup and return lists must have the same length, else `arg`. `COUNT` counts numbers (any unit) and dates; `COUNTA` everything but blanks (an error inside a list too, as Excel); `COUNTBLANK` blanks (Excel mode: also cells holding `""`, as Microsoft documents). |
| Empty inputs and Excel's error values (B-N3) | `SUM` 0, `PRODUCT` 1, `MIN`/`MAX` 0 (Excel); `AVERAGE` `div-zero`; `MEDIAN` `domain` (Excel `#NUM!`); `LOG(x, 1)` `div-zero` (Excel `#DIV/0!`); `CONCAT()` `arg`. `AND`/`OR`/`XOR` with no `true`/`false` value: **D2**. `FIND` with no match stays `not-found`, so `IFNA` catches it (Excel `#VALUE!`; §13.6). |
| Percent hint (B-N1) | §8.2's rule, per function: kept when every number read is a percent by `SUM`, `MIN`, `MAX`, `AVERAGE`, `MEDIAN`; the value's own hint kept by `ABS`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`, `FLOOR`, `CEILING` (the first argument's), `FIRST`, `LAST`, `XLOOKUP`, `IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, `VALUE`; `MOD` keeps it when both arguments are percents; every other built-in drops it (`PRODUCT`, `POWER`, `SQRT`, `SIGN`, `EXP`, `LN`, `LOG`, `LOG10`, `NPV`, `PMT`, `PV`, `FV`, `NUMBER`, the counts). |
| Messages (B-N2) | A percent per time is written `%/month` in every message (`cannot add %/month and …`, `cannot convert %/year to %`), with hints `4%/month + 1%/month` and `to %/month`; `UNITOF(6%/year)` is `"%/year"`, so `NUMBER(x, UNITOF(x))` is `6`; comparing different currencies hints `to` the left side's currency, as `+` does (`25 EUR > 1 USD`: `to EUR`). |
| `DATE` and the year (B3, B-S19, N14) | Outside Excel mode the year is the year; the 0001–9999 range applies to the **result**, not the year argument: `DATE(26, 1, 1)` is `0026-01-01`, `DATE(0, 13, 1)` is `0001-01-01`, `DATE(0, 1, 1)` is `domain`. Months and days overflow as in Excel (`DATE(2026, 13, 1)` is `2027-01-01`, `DATE(2026, 2, 29)` `2026-03-01`). In Excel mode, Excel's rule: a year argument from 0 to 1899 adds 1900 (`DATE(26, 1, 1)` is `1926-01-01`), below 0 or above 9999 is `domain`. |
| `WEEKDAY` type (B-S8) | `WEEKDAY(d, [type])` with Excel's types 1 (Sunday = 1, the default), 2 (Monday = 1), 3 (Monday = 0), 11–17 (Monday … Sunday = 1); others `domain` (Excel `#NUM!`). |
| Text ordering (B-S17, S1) | Outside Excel mode, `<`, `>`, `sort by` and `MIN`/`MAX` order text by Unicode code point, case-sensitive like `==` (`"Zebra" < "apple"`): a case-insensitive `<` would disagree with `==`, and collations depend on versioned tables. For another order, sort by a computed `LOWER(name)` column. **Excel mode (§10.2, unchanged):** `<` and `==` compare the lowercase text, so `"A" < "a"` is `false` and `"a" == "A"` `true`; `sort by` is stable, so equal keys keep table order. Accented letters may order differently from Excel's collation (§13.6). |
| Excel-mode coercions (B-S16, B-N9, S2, roadmap §6) | The table below, applied to every built-in argument by what the parameter takes, except that **aggregates** (`SUM`, `PRODUCT`, `AVERAGE`, `MEDIAN`, `MIN`, `MAX`, `COUNT`) **skip text and booleans that come from a reference** (a grid cell or range, or in a `table … excel` a column read in its row) and convert them only when given directly (a literal or a computed value), as Excel documents. **`AND`, `OR`, `XOR`** read booleans and numbers (non-zero is `true`) from references and **skip only text and blanks** there, as Microsoft documents ("If an array or reference argument contains text or empty cells, those values are ignored"): `AND(A3)` with `A3: true` is `true`. `TRUE`/`FALSE` in any letter case are the booleans in Excel-mode formulas and cells (`$TRUE` reaches a top-level value of that name). Dates are serial numbers on Excel's calendar (1900-01-01 is 1, 1900-03-01 is 61). |

**Excel-mode argument coercion** (SPEC §10.2, new table):

| Parameter takes | blank | bool | text | date | number |
|-----------------|-------|------|------|------|--------|
| a number | `0` | `1` / `0` | read as a data cell (`"5"` → 5), else `type` | its serial | — |
| text | `""` | `"TRUE"` / `"FALSE"` | — | its serial, General | General format |
| a date | serial 0 (`1899-12-31`) | serial 1 / 0 | read as a data cell (`"2026-01-01"`), else `type` | — | the date with that serial |
| a condition | `false` | — | `"TRUE"`/`"FALSE"` in any case, else `type` | `true` | non-zero is `true` |

Ranges and lists keep §10.2's rule: aggregates skip text and booleans inside them and count
dates as their serials (`SUM(A1:A5)` above: 5 + 46,023). A quantity with a unit in a
character function is `type` in Excel mode too. **General format** (a vinex rule; Excel's
thresholds aren't documented, §13.6): at most 15 significant digits, rounded half away from
zero, no trailing zeros or point, no grouping (`1/3` → `0.333333333333333`, `1234567` →
`1234567`); scientific form (`1.23456789012346E+17`, `1E-10`) when the rounded magnitude
is at least 10¹⁵ or below 10⁻⁹.

**Serials before 1900-03-01** (N1): Excel counts a 29 February 1900 that never was, and
its serial 0 is "1900-01-00". Excel mode's serials follow Excel's calendar both ways (phase
6 review F2 and N1): 1900-01-01 is 1, 1900-03-01 is 61, serial 60 is 1900-02-28 as a date
and serial 0 1899-12-31. `YEAR`, `MONTH` and `DAY` of serials 0 and 60 give Excel's parts
(`YEAR(A9)` of an empty cell is 1900, `DAY(A9)` 0, so `DATE(YEAR(A9), MONTH(A9) + 1, 1)`
is 1900-02-01), and `WEEKDAY` before 1900-03-01 Excel's weekday. §13.6 lists what
remains: `WEEKDAY(60)`, and real days across the 29 February.

## 2. Findings

Status checked by running each audit scenario against `4db0429`. Phases: §8.

| ID | Today | Resolution | Phase |
|----|-------|------------|------:|
| B3 | partly (M1a: range, `domain` outside it): `DATE(26, 1, 1)` → `0026-01-01`, unspecified | year rule written: proleptic outside Excel mode, the range on the result; Excel's 0–1899 rule in Excel mode | 5, 6 |
| B12 | open: `FV(6%/year, 10 years, -100 USD/month)` → `1,318.08 USD` | the period model (§1.1): shorter payment periods summed | 1 |
| B13 | open: `LEN(1234567)` → `9`, `FIND(5, 12345)` → `6`, `VALUE(1/3)` exact `333333/1000000` | plain numbers' canonical text (§1.2); `VALUE` of a number is that number. **The `CONCAT("a", 1/3)` bullet is rejected:** `&`/`CONCAT`/`TEXTJOIN` build labels from display text by §11.2 (M3a), so `LEN("" & 1234567)` stays 9, shown in §13.3 | 3 |
| B-S1 | open: `1,318.0795 years`, `USD*month`, `USD/month^2` | finance unit rules (§1.1) | 2 |
| B-S2 | open: `fv = 0` with a currency → `unit-mismatch` | a plain `0` goes with any unit | 2 |
| B-S3 | open: `PMT(5%, 30, 100, 0, 2)` → `-5.9138` | `type` is 0 or 1, else `arg` (Excel mode: non-zero is 1) | 2, 6 |
| B-S6 | partly (M3a: errors and blanks in keys): lists of different length truncated | `arg`; match/search modes and a table as return array stay M8 | 4 |
| B-S7 | open: `LEFT("abc", 1.9)` → `arg` without a hint, undocumented for non-date functions | D3 (recommended: §8.4's date rule for every whole-number argument, with a `ROUNDDOWN` hint); truncated in Excel mode | 4, 6 |
| B-S8 | open (every bullet) | Excel's `PROPER`, `TRIM`, bounds, empty `SUBSTITUTE` pattern; `SUBSTITUTE` instance, `FIND` start, `WEEKDAY` type added | 3, 5 |
| B-S9 | partly (M3a: `TEXT(1/0, …)` is `div-zero`): `TEXT(5, "00")` → `"5"` etc. | the `TEXT` grammar (§1.8) implemented exactly, `arg` outside it; `type` for kind mismatches | 3 |
| B-S10 | partly (M3a: errors in `COUNT` arguments settled in §12.2): dates not counted | `COUNT` counts dates | 4 |
| B-S11 | open: `MOD(10 USD, 3)` → `unit-mismatch` | a plain divisor is taken in the dividend's unit | 4 |
| B-S12 | done (M3a: data cells are literals, `VALUE("(5)")` → `type`) | regression case | 3 |
| B-S16 | open (every bullet; M3a phase 7 restored Excel's `COUNT` of errors). **The audit's `MAX(A3, 0)` → `1` is corrected to `0`:** a cell reference's boolean is skipped by aggregates (Excel's documentation; review S2) | Excel-mode coercions with the reference rule; serials; blank vs `""` | 6 |
| B-S17 | open: code-point order, unspecified | written in §5 (outside Excel mode); Excel mode unchanged | 5 |
| B-S19 | partly (as B3) | as B3 | 5, 6 |
| B-S20 | open: `0^0` → `1`, unspecified | `1` outside Excel mode, `domain` in it | 4, 6 |
| B-N1 | partly (M3a phase 7: aggregates keep a percent only when every number is one) | the hint rule per function (§1.8), one case per function | 4 |
| B-N2 | partly (M3a/M1a: quarter `EDATE` hint, `LN(10^-400)`, out-of-range dates) | `%/month` in messages, `to %` hint, `UNITOF`, comparison hint | 4 |
| B-N3 | open | `MEDIAN([])` `domain`, `LOG(x, 1)` `div-zero`, `CONCAT()` `arg` (N2); empty `AND`/`OR`/`XOR` per D2; `FIND` no match stays `not-found` (§13.6) | 3, 4 |
| B-N7 | open: code points, unspecified | code points, written in §13.3 | 3 |
| B-N9 | open: `IF("TRUE", 1, 2)` in a grid → `type` | `"TRUE"`/`"FALSE"` text are conditions in Excel mode | 6 |
| M3a: `ABS(A3)` | open: `blank` error in Excel mode | blank is `0`/`""` for every built-in argument in Excel mode (§1.5) | 6 |
| M3a phase 6 N1 | rate loop through values beyond 10^±10000 is `rate-conflict`, documented in §8.5 | out of scope (§4) | — |
| N1 (new) | finance converts currencies through rates | `unit-mismatch`, never implicit | 2 |
| N2 (new) | `CONCAT()` → `""` | `arg` | 3 |
| N3 (new) | five arity-table entries untested | a count case per entry (min − 1 and max + 1) | 4, 7 |

**Totals:** 22 audit items owned — **1 done** (B-S12), **7 partly done**, **14 open**; plus
4 carried over from M3a (one left out of scope) and 3 new. One sub-bullet rejected (B13's
`CONCAT`); one audit expectation corrected (B-S16's `MAX(A3, 0)`).

## 3. Spec changes

| Section | Change |
|---------|--------|
| §4.3 | `TRUE`/`FALSE`, any case, are booleans in Excel mode; `$TRUE` for a top-level value |
| §5 | Two additions: character functions read a plain number's canonical text (the one exception to "no implicit conversion"; quantities, dates and booleans stay `type`); text orders by code point outside Excel mode |
| §8.2 | The hint list completed per function (§1.8) |
| §8.3 unit algebra 5 | `MOD`, `FLOOR`, `CEILING`: a plain second argument is in the first's unit |
| §8.3 unit algebra 6 | "finance period arguments" becomes "finance period arguments, payments and `NPV` values" (`USD/week` with a `%/month` rate warns) |
| §8.4 | `DATE`'s year rule in both modes, the range on the result; per D3 (recommended), "only a fraction is an `arg` error" extended to every whole-number argument, with the `ROUNDDOWN` hint |
| §9.3 | Excel-mode cells: `TRUE`/`FALSE` in any case are booleans |
| §10.2 | The coercion table; the reference rule for aggregates (replacing "convert direct arguments"); date serials from 1899-12-30 and the 1900 difference; General format; `DATE` year rule; whole numbers truncated; `0^0` `domain`; `COUNTBLANK` counts `""`; `type` non-zero is 1; `ISNUMBER(date)` `true`; `TEXT` in Excel mode; `IF("TRUE", …)`; text comparison unchanged |
| §12.1 | No new codes. `domain` gains `FLOOR`/`CEILING` signs and `WEEKDAY` types; `arg` the finance timing, period and amount rules |
| §13.1 | `FLOOR`, `CEILING` implemented; `TEXT` note replaced by §13.3; `VALUE` note extended (numbers and dates unchanged); optional arguments `FIND(…, start)`, `SUBSTITUTE(…, instance)`, `WEEKDAY(d, type)` |
| §13.2 | Rewritten: the period model with both directions and the `R = (1 + r)^k − 1` formula, `type` with a converted payment, amounts and per-time values by dimension, one money unit, results, `NPV` values; the isolated example below |
| §13.3 new | Text: canonical text of plain numbers (and that inexact ones change in M8), code points, Excel's text rules, the `TEXT` grammar, `VALUE`, the `&` versus `LEN` example |
| §13.4 new | Numbers, lookups and counts: `MOD`, `FLOOR`, `CEILING`, `0^0`, whole-number arguments, empty inputs, counts, `XLOOKUP` lengths, the error-value mapping (`#DIV/0!` → `div-zero`, `#N/A` → `not-found`, `#NUM!` → `domain`, `#VALUE!` → `type` or `arg`, `#REF!` → `ref`, `#NAME?` → `unknown-name`) |
| §13.5 new | Dates: `DATE`, `WEEKDAY` types, `EDATE`/`EOMONTH`, `DAYS` |
| §13.6 new | **Differences from Excel**, exhaustive (below); characterisation files cite its entries |
| §14.6 | The text-length limit's list of text-making functions gains `TEXT` and the character functions' canonical text (N10) |

**§13.2's isolated example** (replaces today's):

```vinex isolated
# vinex 0.1
loan    = 300_000 USD
payment = PMT(6%/year to %/month, 30 years, loan)          # => -1,798.65 USD/month
due     = PMT(0.5%/month, 360 months, loan, 0, 1)          # => -1,789.70 USD/month
saved   = FV(6%/year, 10 years, -100 USD/month)            # => 15,816.95 USD
monthly = FV(6%/year to %/month, 10 years, -100 USD/month) # => 16,387.93 USD
yearly  = FV(0.5%/month, 30 years, -12000 USD/year)        # => 977,189.38 USD
```

**§13.6 Differences from Excel** (draft text). *Outside Excel mode:* exact arithmetic
instead of 15-digit floating point (§8.1); no implicit conversion (§5) except a plain
number's canonical text in character functions, so a bool, date or quantity there is
`type` (Excel: `LEFT(TRUE, 1)` is `"T"`, `LEN` of a date counts its serial); blanks as
errors (§9.7); errors in arguments (§12.2); a fraction where a whole number is needed is
`arg` (per D3); `DATE` years 0–1899 are those years; text compares and orders by code point,
case-sensitive; `0^0` is 1; `MOD` exact within §8.1's range; `TEXT` of text is `type`;
finance `type` other than 0 or 1 is `arg`; `ISNUMBER(date)` is `false`; `&`, `CONCAT`,
`TEXTJOIN` use display text; empty `AND`/`OR`/`XOR` per D2. *Both modes:* character
functions count code points; `FIND` with no match is `not-found`; serials before
1900-03-01 differ (above); text order approximates Excel's collation for accented letters;
month and day names are English. *Vinex rules where Excel's result is undocumented
(unverified until 0.2's importer):* `FLOOR` with significance 0 (`div-zero`);
`TEXT` of a negative value that rounds to zero (no sign); General format's `E`
thresholds; `PMT` timing other than 0/1 in Excel mode (non-zero is 1, as LibreOffice);
`IF("TRUE", …)` accepted in Excel mode.

### Breaking changes

**Values in existing files** (pre-v1, `policies.md`; the PR description lists them):
- Finance: `FV`/`PV` with a payment per a period other than the rate's change value (12×
  for monthly payments with a yearly rate; yearly payments with a monthly rate follow the
  period model); finance results lose units like `years`, `USD*month`, `USD/month^2`;
  `NPV` of per-time values loses the `/month`; a `type` other than 0/1, a per-time
  `pv`/`fv`, a mix of currencies, `type` 1 with a shorter payment period, and a non-whole
  number of payments become errors.
- Text: character functions on numbers change value (`LEN(1234567)` 9 → 7); on
  quantities, dates and booleans they become `type` errors (`LEN(true)` 4 → `type`);
  `PROPER`, `TRIM`, `SUBSTITUTE("abc", "", …)` change value; negative lengths and `MID`
  start 0 become `arg`; `VALUE` of a number becomes exact (`VALUE(1/3) * 3`: `0.999999`
  → `1`); `CONCAT()` becomes `arg`.
- `TEXT`: codes outside the grammar become `arg`; `TEXT(5, "00")` and friends change;
  `TEXT("abc", "0")` goes from `arg` to `type`.
- Lookups and counts: `XLOOKUP(1, [1, 2], [3])` goes from `3` to `arg`; `COUNT` counts
  dates; `MEDIAN([])` `arg` → `domain`; `LOG(x, 1)` `domain` → `div-zero`; empty
  `AND`/`OR`/`XOR` per D2.
- **New built-ins:** a file declaring `fn floor(…)` or `fn Ceiling(…)` becomes a
  `duplicate-name` error (`check` exits 1), and its calls reach the new built-in, with
  its arity and semantics, until the function is renamed.
- Messages with `month^-1`; `UNITOF` of a percent per time.
- **Excel mode** (unstable in 0.1): blanks, booleans, numeric text and dates coerce in
  every built-in, with the reference rule for aggregates; `TRUE` is a boolean; dates
  compare as serials; `&` uses General format; `DATE(26, …)` is 1926; `0^0` is `domain`;
  fractions truncate.

**Not changed:** JSON shapes and CLI; display rules; `&`/`CONCAT`/`TEXTJOIN` text;
Excel-mode text comparison.

## 4. Non-goals

- **Missing built-ins** (`SEARCH`, `REPLACE`, `CHOOSE`, the statistics, conditional
  aggregates and solvers, ~45 in all) and `XLOOKUP` match and search modes and a table as
  return array (B-S6's rest): M8. M3b only adds `FLOOR` and `CEILING`, which the roadmap
  names. The §13.2 model is written so M8's `NPER` (a count of periods, in the period unit
  when the rate has one) and `RATE` follow it; M8 writes their text.
- **Precision** of irrational results and solvers (M8); characterisation compares
  irrationals with a relative tolerance of 10⁻¹² until then.
- **Locale**: English month and day names, no `TEXT` sections (`;`), colours, conditions,
  literal text, scaling commas, times or fractions in format codes.
- **Collation** (UCA): version-dependent; rejected for the frozen contract.
- **Display** of years (`YEAR(d)` shows `2,026`): a display-rule question (§11.2, §17.3
  "display formats"), not a built-in one.
- **The rate loop through values beyond 10^±10000** (M3a phase 6 N1): it needs a product
  of rates to pass the 10^±10000 bound, so no real rate table reaches it; §8.5 already
  documents it, and fixing it needs unbounded intermediate arithmetic, which M8's
  precision work may provide. No action in M3b.
- **Mutation survivors outside `src/functions.rs`**: recorded, not killed (M8, M12).
- **Excel's 1900 leap-year bug**: not reproduced (§13.6).
- **Verifying undocumented Excel-mode corners against Excel**: 0.2's importer (roadmap §2).

## 5. Unknowns

| Unknown | Resolution |
|---------|------------|
| `cargo-mutants` duration on CI | POC (§6): about 5.6 hours of work for the four files on a 10-core laptop with `cargo test`; nextest should cut the missed-mutant time (the full suite runs in 23 s instead of 55 s locally). Phase 7 measures one shard on `ubuntu-latest` and sets N |
| Equivalent mutants | Phase 7 classifies survivors in `src/functions.rs`, time-boxed; each `exclude_re` entry has a one-line reason a reviewer can check |
| Slow tests slowing every mutant | Phase 7 measures whether skipping the timing-heavy safety cases in mutant runs loses kills; kept only if it doesn't |
| Microsoft documentation coverage | Phase 1 checks that every Excel-named built-in's page has at least one example usable as `excel-doc` (the guard of §1.6 enforces it); a built-in without one gets a `closed-form` reference instead |
| Corpus noise of the new errors | Each phase's differential run (§6, §8) counts the new `arg`/`unit-mismatch`/`type` errors and lists them in the phase report |

## 6. POC results

**Findings verification.** Every audit scenario run against `4db0429`; results in §2.
Besides the audit: N1, N2, N3 (above); `VALUE("(5)")` already `type` (B-S12 done by M3a);
`LN(10^-400)` and the quarter `EDATE` hint already fixed (B-N2 partly). Draft 2 re-ran the
Excel-mode cases: `SUM(A3)` is 1 today, `MAX(A4, 3)` and `MAX(A3, 0)` are `type`,
`"A" < "a"` is `false` and `"a" == "A"` `true` in a grid; `NPV(5%/month, 100 USD/month)`
is `95.24 USD/month`.

**References.** *Question:* can tests check every built-in against Excel's results
offline and deterministically? *Tried:* (1) LibreOffice: not installed here, and not in
GitHub's `ubuntu-24.04` runner image (image `20261129.29.1`'s software list); a pinned
version would need a container image in CI. (2) A closed form in Python `fractions`,
written from Excel's published formulas, on the examples of Microsoft's documentation:
`FV(0.06/12, 10, -200, -500, 1)` 2,581.403374, `FV(0.12/12, 12, -1000)` 12,682.503013,
`FV(0.11/12, 35, -2000, 0, 1)` 82,846.246372, `PMT(0.08/12, 10, 10000)` −1,037.032089
(−1,030.164327 with type 1), `PV(0.08/12, 240, 500)` −59,777.145851,
`NPV(10%, -10000, 3000, 4200, 6800)` 1,188.443412 — each matches the documented value at
its 2 decimals. (3) vinex's JSON `fraction` for the first,
`2643357055037623453414407/1024000000000000000000`, **equals** the Python fraction.
(4) Draft 2: the period model's `FV(0.5%/month, 30 years, -12000 USD/year)` from the
`R = (1 + r)^k − 1` formula equals, as an exact fraction, the sum of the 30 discounted
payments computed one by one (977,189.37694…); `type` 1 likewise (1,037,460.27949…);
`k = 1` reproduces Excel's `FV(0.5%, 120, -100)` exactly. *Learned:* for whole period
counts, finance results are exact rationals in vinex, so an independent closed form
checks them exactly; documentation examples anchor the closed forms to Excel; re-running
the closed forms in CI makes the references re-checkable. LibreOffice adds nothing these
don't, and Excel-mode corners nobody documents are left to 0.2's importer, as roadmap §2
already plans. (D1.)

**Mutation testing.** *Question:* how long does `cargo-mutants` take on the four files, and
does it find anything? *Tried:* `cargo-mutants` 27.1.0, installed under `/private/tmp`;
`--list` counts **1,335 mutants**: `src/functions.rs` 254, `src/ops.rs` 167,
`src/units.rs` 230, `src/num.rs` 684. One shard of `src/functions.rs` (`--shard 0/20`,
13 mutants, `-j 3`, `cargo test`, debug, 10-core laptop): 6.7 minutes including the
baseline (17 s build, 99 s tests); caught mutants 13–30 s each (cargo stops at the first
failing test binary), missed ones 65–107 s (the whole suite). **5 of 13 missed**:
deleting the arity-table entries for `ROUND…`/`LOG`/`LEFT`/`RIGHT`,
`MID`/`SUBSTITUTE`/`DATE`, `PMT`/`PV`/`FV`, the aggregates and `NPV` fails no test (N3).
*Learned:* a full run is about 1,335 × 45 s / 3 ≈ 5.6 hours locally, so a scheduled,
sharded CI job, not a PR gate; the dispatch in `builtin_inner` is one function, so
per-phase runs need it split by group (§1.7); the tool already finds real gaps in exactly
the code this milestone characterises.

**Noise checks** (text scan; the differential runs measure exactly). Calls in SPEC, README
and `examples/`: `PMT` (§13.2, README), `FV` (§13.2 prose), `LEN` of text and blanks,
`MIN`/`MEDIAN` of percents (§8.2), `TEXT(1/0, …)`, `COUNT`/`COUNTA` in prose, `XLOOKUP` of
text keys, `ROUND` digit cases (§8.1), Excel-mode grids with numbers only (§10.1). **None
of them changes value** under this design (§13.2's example grows by design); every phase
runs `calc --check` on all three. Fuzz corpora (66,365 files): `ROUND` 2,250 files, `PMT`
1,206 (42 with 5 arguments), `LEN` 211 (7 of a number literal), `EDATE` 71, `NPV` 28,
`0^0` 16 — mostly mutated fragments, so the counts say how often a rule fires on noisy
input, not how much real work breaks.

**Differential plan.** Each phase review runs the pre-phase and phase builds over SPEC,
README, `examples/`, `tests/builtins/` and the fuzz corpora (`check --json`, `get` of every
top-level name, `calc` to stdout), and every difference must fall in a class the phase
lists:

| Phase | Expected classes |
|------:|------------------|
| 1 | `FV`/`PV` with a payment per a shorter period than the rate's |
| 2 | the period model's longer direction; finance units (`years`, `USD*month`, `/month^2`, `NPV`'s `/month` gone); new `arg` (timing, per-time amounts, per-time payment with a plain rate, `type` 1 with a shorter payment period, non-whole payment counts) and `unit-mismatch` (mixed currencies, plain non-zero with a quantity); `convention` warnings on payment conversions |
| 3 | character functions on numbers; `type` for quantities, dates, booleans; `PROPER`/`TRIM`/`SUBSTITUTE` values; new `arg` (negative lengths, `MID` start, `FIND` start, unsupported `TEXT`, `CONCAT()`); `TEXT` values and `arg` → `type`; `VALUE` of numbers exact |
| 4 | `MOD` with a plain divisor; `FLOOR`/`CEILING` (`unknown-name` → values, `fn floor` → `duplicate-name`); `COUNT` with dates; `XLOOKUP` length `arg`; `MEDIAN([])`, `LOG(x, 1)`, empty `AND`/`OR`/`XOR` codes; percent hints; message text; arity errors unchanged |
| 5 | `WEEKDAY` with a type (`arg` → value); nothing else (the year and ordering rules keep today's values) |
| 6 | Excel-mode cells only: coercions, the reference rule, serials, General format, `TRUE`, year rule, truncation, `0^0` |
| 7 | none (tests and CI only) |

## 7. E2E acceptance test

`tests/builtins.rs`, written in full in phase 1 with a `PENDING` list, as `tests/contract.rs`
(a pending case must still fail; a phase that makes one pass removes it; no case asserts a
time). Files are inline; each starts with `# vinex 0.1`. `eval` and single-name `get` print
the bare value; `get` of several names prints `name = value` lines. An error case expects
exit 1 and the code; the message where it is given.

| # | Ph | Input | Expected |
|---|---:|-------|----------|
| 1 | 1 | `eval "FV(6%/year, 10 years, -100 USD/month)"` (roadmap) | `15,816.95 USD`, exit 0, no warnings |
| 2 | 1 | the harness and `scripts/oracle.py --check` on `tests/builtins/finance.vx`; then on a copy whose one `closed-form` value is off by 1 in its last digit; then `oracle.py --check` on a fixture `FV(0.5%/month, 30 years, -100 USD/week)` stating `430506.4467654 USD` (a 30-day month) | pass; the harness fails naming the case and both values; `oracle.py --check` fails, naming the case, `436775.6968964 USD` and the stated value |
| 3 | 2 | `PV(6%/year, 10 years, -100 USD/month)`; `FV(6%/year to %/month, 10 years, -100 USD/month)`; `FV(0.5%/month, 30 years, -100 USD/week) --json` | `8,832.10 USD`; `16,387.93 USD`; `436,775.70 USD` with one `convention` warning |
| 4 | 2 | `FV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 1 year, -1200 USD/year)`; `FV(0.5%/month, 30 years, -12000 USD/year, 0, 1)`; `PV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 360, -12000 USD/year)` | `977,189.38 USD`; `1,200 USD`; `1,037,460.28 USD`; `162,254.41 USD`; `977,189.38 USD` |
| 4a | 2 | `FV(0%/month, 30 years, -12000 USD/year)`; `FV(0%/month, 30 years, -12000 USD/year, 0, 1)`; `PV(0%/month, 30 years, -12000 USD/year)`; `FV(0%, 10, -100)` | `360,000 USD` ×3; `1,000` (no `div-zero`) |
| 5 | 2 | `FV(0.5%/month, 30.5 years, -12000 USD/year)`; `FV(1%/week, 1 year, -100 USD/month)`; `FV(6%/year, 10 years, -100 USD/month, 0, 1)` | `arg` ×3 (not a whole number of payments; a month isn't a whole number of weeks; hint `6%/year to %/month`) |
| 6 | 2 | `FV(6%/year, 10 years, -100)`; `FV(0.5%/month, 12 months, -100 USD)`; `PMT(0.5%/month, 360, 300000)` | `1,318.0795`; `1,233.56 USD`; `-1,798.6516 month^-1` |
| 7 | 2 | `PMT(0.5%/month, 360 months, 300000 USD, 0, 1)`; `PMT(6%/year to %/month, 30 years, 300000 USD) --json` | `-1,789.70 USD/month`; display `-1,798.65 USD/month`, `warnings` `[]` |
| 8 | 2 | `PMT(5%, 30, 100, 0, 2)`; `PMT(5%, 30, 100, 0, 1)` | `arg` "the payment timing must be 0 (end of period) or 1 (start of period), found 2"; `-6.1954` |
| 9 | 2 | `PMT(0.5%/month, 360, 300000 USD/month)`; `FV(5%, 10, -100 USD/month)`; `PMT(5%, 10, 100 USD/seat)` with `unit seat`; `FV(5%, 10, -100 kg)`; `FV(5%, 10, -100 USD/month^2)` | `arg`, hint containing `300000 USD`; `arg`, hint containing `5%/month`; `-12.95 USD/seat`; `1,257.7893 kg`; `arg` |
| 10 | 2 | `rate EUR = 1.1 USD` / `a = PMT(5%, 10, 100 USD, 10 EUR)` / `b = PMT(5%, 10, 100 USD, 10)` / `c = PMT(5%, 10, 100 USD, 0)`; `get a b c` | `a`, `b`: `unit-mismatch` (b's hint `10 USD`); `c = -12.95 USD`; exit 1 |
| 11 | 2 | `NPV(5%/month, 100 USD/month)`; `NPV(5%, 100 USD/month)`; `NPV(5%/month, 100 USD/year)` | `95.24 USD`; `arg` ×2 |
| 12 | 2 | `eval "FV(0.06/12, 10, -200, -500, 1)" --json`; `NPV(10%, -10000, 3000, 4200, 6800)`; `PV(0.08/12, 240, 500)`; `PMT(0.08/12, 10, 10000)` | `fraction` `"2643357055037623453414407/1024000000000000000000"`, display `2,581.4034`; `1,188.4434`; `-59,777.1459`; `-1,037.0321` |
| 13 | 3 | `LEN(1234567)` (roadmap), `LEFT(1234.5, 2)`, `FIND(5, 12345)`, `SUBSTITUTE(1234, 2, 9)`, `UPPER(5)` | `7`; `"12"`; `5`; `"1934"`; `"5"` |
| 14 | 3 | `LEN(1/3)`, `LEN(10%)`; `VALUE(1/3) --json`; `VALUE(1/3) * 3` | `36`, `3`; `fraction` `"1/3"`, `exact` true; `1` |
| 15 | 3 | `LEN(5 USD)`; `LEN(true)`; `LEN(2026-01-05)`; `'"a" & 1234567'`; `'LEN("" & 1234567)'` | `type`, hint containing `NUMBER(x, "USD")`; `type`; `type`, hint containing `yyyy-mm-dd`; `"a1,234,567"`; `9` |
| 16 | 3 | `PROPER("hello-world o'neil 2-way")`; `TRIM("  a \t b  ")`; `SUBSTITUTE("abc", "", "x")`; `FIND("", "abc")` | `"Hello-World O'Neil 2-Way"`; `"a \t b"`; `"abc"`; `1` |
| 17 | 3 | `LEFT("abc", -1)`; `MID("abcdef", 0, 2)`; `MID("abcdef", 2, -1)`; `FIND("b", "abc", 5)`; `SUBSTITUTE("a-b", "-", "+", 0)` | `arg` ×5 |
| 18 | 3 | `FIND("b", "abcb", 3)`; `SUBSTITUTE("a-b-c", "-", "+", 2)`; `FIND("a", "b")` | `4`; `"a-b+c"`; `not-found` |
| 19 | 3 | `TEXT(5, "00")`, `TEXT(5, "000.0")`, `TEXT(5, "0.0#")`, `TEXT(0, "#")`, `TEXT(5, "0.")`, `TEXT(5, "0.##")`, `TEXT(1234.567, "#,##0.00")`, `TEXT(1234567, "0,000")`, `TEXT(-2.5, "0")`, `TEXT(-0.4, "0")`, `TEXT(0.125, "0.0%")`, `TEXT(5 USD, "0.00")` | `"05"`, `"005.0"`, `"5.0"`, `""`, `"5."`, `"5."`, `"1,234.57"`, `"1,234,567"`, `"-3"`, `"0"`, `"12.5%"`, `"5.00"` |
| 20 | 3 | `TEXT(2026-03-05, "dddd d mmmm yyyy")`; `TEXT(2026-03-05, "dd/mm/yy")`; `TEXT(2026-03-05, "YYYY-MM-DD")`; `TEXT(2026-03-05, "mmm yyyy")` | `"Thursday 5 March 2026"`; `"05/03/26"`; `"2026-03-05"`; `"Mar 2026"` |
| 21 | 3 | `TEXT(5, "0.0 USD")`; `TEXT(1234, "#,##0,")`; `TEXT("abc", "0")`; `TEXT(true, "0")`; `TEXT(5, "yyyy-mm-dd")`; `TEXT(2026-03-05, "0")` | `arg` ×2; `type` ×4 |
| 22 | 3 | `VALUE("(5)")`; `VALUE("1,234.5")`; `VALUE(true)` | `type`; `1,234.5`; `type` |
| 23 | 3 | `LEN("👍🏽")`; `CONCAT()` | `2`; `arg` "CONCAT takes at least 1 argument(s), got 0" |
| 24 | 4 | `MOD(10 USD, 3)`, `MOD(-3, 2)`, `MOD(3, -2)`, `MOD(25%, 10%)`, `MOD(1 h, 25 min)` | `1 USD`, `1`, `-1`, `5%`, `0.166667 h` |
| 25 | 4 | `MOD(10, 3 USD)`; `rate EUR = 1.1 USD`, `MOD(10 USD, 3 EUR)`; `MOD(5, 0)` | `unit-mismatch` ×2; `div-zero` |
| 26 | 4 | `FLOOR(3.7, 2)`, `FLOOR(-2.5, -2)`, `FLOOR(-2.5, 2)`, `FLOOR(1.58, 0.1)`, `FLOOR(0.234, 0.01)`, `CEILING(2.5, 1)`, `CEILING(-2.5, -2)`, `CEILING(-2.5, 2)`, `CEILING(1.5, 0.1)`, `CEILING(0.234, 0.01)` (Excel's documentation) | `2`, `-2`, `-4`, `1.5`, `0.23`, `3`, `-4`, `-2`, `1.5`, `0.24` |
| 27 | 4 | `FLOOR(2.5, -2)`; `CEILING(2.5, -2)`; `FLOOR(5, 0)`; `CEILING(5, 0)`; `FLOOR(12.34 USD, 0.05)`; `CEILING(12.34 USD, 0.05 USD)`; `FLOOR(12.5%, 1%)`; `FLOOR(5 USD, 1 m)`; `FLOOR(5)` | `domain` ×2; `div-zero`; `0`; `12.30 USD`; `12.35 USD`; `12%`; `unit-mismatch`; `arg` |
| 28 | 4 | `fn floor(x, s) = x - MOD(x, s)` / `y = floor(7, 2)`; `check` | exit 1, `duplicate-name` at the function's name |
| 29 | 4 | `0^0`; `POWER(0, 0)`; `POWER(0, -1)` | `1`; `1`; `div-zero` |
| 30 | 4 | `LEFT("abc", 1.9)`; `ROUND(1.5, 1.5)`; `EDATE(2026-01-31, 1.5)`; `DATE(2026, 1.5, 1)` | per D3 — recommended (a): `arg` ×4, each "… must be a whole number, found …" with a hint naming `ROUNDDOWN`; (b): `"a"`, `1.5`, `2026-02-28`, `2026-01-01` |
| 31 | 4 | `XLOOKUP(1, [1, 2], [3])`; `XLOOKUP(2, [1, 2], [3, 4])` | `arg` naming both lengths; `4` |
| 32 | 4 | `COUNT([2026-01-01, 1])`; `COUNT(["a", true, 1, 2 USD])`; `COUNTA([1, 1/0])`; `COUNTBLANK(["", blank])` | `2`; `2`; `2`; `1` |
| 33 | 4 | `MEDIAN([])`; `LOG(8, 1)`; `AVERAGE([])`; `MIN([])`; `AND([])`; `OR([])`; `XOR([])` | `domain`; `div-zero`; `div-zero`; `0`; and per D2 (recommended: `true`, `false`, `false`) |
| 34 | 4 | `INT(15.5%)`, `ROUND(15%, 1)`, `CEILING(12.5%, 1%)`, `AVERAGE(5%, 10%)`, `MEDIAN(1, 5%, 10%)`, `PRODUCT(10%, 20%)`, `SQRT(4%)`, `FIRST([5%, 1])` | `0%`, `20%`, `13%`, `7.5%`, `0.1`, `0.02`, `0.2`, `5%` |
| 35 | 4 | `4%/month + 1%`; `6%/year to %`; `UNITOF(6%/year)`; `NUMBER(6%/year, UNITOF(6%/year))`; `25 EUR > 1 USD` | message with `%/month`, hint `4%/month + 1%/month`; message with `%/year`, hint `to %/month`; `"%/year"`; `6`; hint `to EUR` |
| 36 | 4 | every entry of `functions::arity_of`, generated: a call with min − 1 arguments, and, when the maximum is finite, with max + 1 (N3) | `arg` "… takes …, got …" each |
| 37 | 5 | `DATE(26, 1, 1)`; `DATE(0, 13, 1)`; `DATE(2026, 13, 1)`; `DATE(2026, 2, 29)`; `DATE(2026, 0, 0)`; `DATE(10000, 1, 1)`; `DATE(0, 1, 1)` | `0026-01-01`; `0001-01-01`; `2027-01-01`; `2026-03-01`; `2025-11-30`; `domain` ×2 |
| 38 | 5 | `WEEKDAY(2026-12-10)`; `WEEKDAY(2026-12-10, 2)`; `WEEKDAY(2026-12-10, 3)`; `WEEKDAY(2026-12-10, 16)`; `WEEKDAY(2026-12-10, 4)` | `5`; `4`; `3`; `6`; `domain` |
| 39 | 5 | `"a" < "B"`; `"Zebra" < "apple"`; table `n` with `apple`, `Zebra`, `banana`; `get` of `(n sort by name).name` | `false`; `true`; `["Zebra", "apple", "banana"]` |
| 40 | 5 | coverage guard over `tests/builtins/*.vx` | every Excel-named built-in in `functions::BUILTINS` (with `FLOOR`, `CEILING`) has a value case, an error case and an `excel-doc` or `closed-form` reference; `NUMBER`, `UNITOF`, `ROWS`, `FIRST`, `LAST`, `prev`, `row` a value case, an error case and a SPEC citation; every `vinex-rule §N` names an existing section |
| 41 | 6 | `x.vx` (§1.5): `get` of `g.B1` … `g.B12`, `g.A6` | exactly §1.5's output, exit 0 |
| 42 | 6 | grid with `A1: 5`, `A3: true`, `A5: 2026-01-01`, `A9` empty: `= ROUND(A9, 0)`, `= MOD(A9, 2)`, `= LEN(A9)`, `= UPPER(A9)`, `= A5 * 1`, `= YEAR(45000)`, `= COUNT(A1:A5)`, `= MAX(A3, 0)`, `= YEAR(A9)`, `= AND(A3)`, `= OR(A1:A4)` (with `A4: "5"`), `= AND(A3, A4, A9)` | `0`, `0`, `0`, `""`, `46,023`, `2,023`, `2`, `0`, `1,900`, `true`, `true`, `true` |
| 43 | 6 | grid: `= LEFT("abc", 1.9)`, `= EDATE(A5, 1.5)`, `= 0^0`, `= POWER(A9, 0)`, `= PMT(5%, 30, 100, 0, 2)`, `= IF("yes", 1, 2)`, `= LEN(1/3)`, `= "x" & 1234567`, `= TEXT(A5, "0")` | `"a"`, `2026-02-01`, `domain` ×2, `-6.1954`, `type`, `17`, `"x1234567"`, `"46023"` |
| 44 | 6 | top level of the same file: `y = TRUE`; `z = ISNUMBER(2026-01-01)`; grid `= ISNUMBER(A5)`; grid `= "a" == "A"` | `unknown-name`, hint "did you mean `true`?"; `false`; `true`; `true` |
| 45 | 6 | `table t excel` with `a` `TRUE`, `"5"`, empty, and `c = a + 1`, `s = SUM(a)`, `ok = AND(a)` | `c`: `2`, `6`, `1`; `s` in row 1 `0` (a column read in its row is a reference); `ok` in row 1 `true` |
| 46 | 7 | `.cargo/mutants.toml`, `.github/workflows/mutants.yml`, `mutants/KNOWN.md`, `scripts/mutants.py` on a fixture `missed.txt` holding one recorded survivor (at a shifted line) and one new one | the config names the four files and `test_tool = "nextest"`; the workflow has a `schedule` and runs `cargo mutants --shard`; no `KNOWN.md` row is for `src/functions.rs`; the script accepts the shifted one and exits 1 naming the new one |
| 47 | all | SPEC.md, README.md, `examples/` | `calc --check` passes; no diagnostic other than those the phase lists |

## 8. Phases

Every phase: strict TDD per `tdd.md` — each red/green cycle runs its own test and the tests
of the code it touches (`cargo nextest run builtins`, `cargo nextest run functions`, …);
**before every commit the full gate** `cargo nextest run && cargo clippy --all-targets -- -D
warnings && cargo fmt --all -- --check`; every commit green on its own, checked with
`git rebase --exec '<gate>' <base>` before review. SPEC updated in the same phase; the
cases it delivers leave `PENDING`; its built-ins get their characterisation file (or
section), with references, and `scripts/oracle.py --check` passes. Each exemption-list
entry gets its own case, seen failing by removing the entry (M3a retrospective).
Characterisation cases of code the phase doesn't change are "seen failing" through
mutation (§1.7): `cargo mutants -f src/functions.rs --re '<the phase's groups>'` (from
phase 2 on), survivors are findings. **Differential run** as in §6. **Timings** with
release builds in `scripts/perf.py` or the phase report, never as assertions, including
the **N × M shape** (`policies.md`), per-item work counted towards `--max-steps`.

### Phase 1 — The thinnest path: the roadmap's `FV`, and the harness

Depends on: nothing. `tests/builtins.rs` with every case `PENDING`; the harness
(`calc --check --json`, references, the coverage guard written but its case pending);
`scripts/oracle.py` (its expression parser, the period and unit rules of §1.1 for the
shorter direction, `FV`, `PV`, `PMT`, `NPV`, and `--check`) and its CI step;
`tests/builtins/finance.vx` with the roadmap case and Excel's documented examples (today's
values for the latter); the `Q < P` payment conversion for `FV` and `PV` (B12) — nothing
else of finance. SPEC §13.2 (the shorter-period rule only). Acceptance: cases 1–2.
Shapes: none new (one conversion per call).

### Phase 2 — Finance with units

Depends on: phase 1. The period model's longer direction, `type` with a converted payment,
amounts and per-time values by dimension, one money unit and N1, results (B-S1), plain `0`
(B-S2), `type` (B-S3), `NPV` values, the `convention` trigger; the dispatch split by group
and `.cargo/mutants.toml` (so this and later reviews run per-group mutants). SPEC §8.3
rule 6, §13.2 (rest, with the isolated example of §3). Acceptance: cases 3–12 (with 4a).
Shapes: `PMT(5%, 1000000, 100)`, and `FV` with a 10⁹-period `nper` and `k = 12`; 10,000
cells each `NPV(r, L)` with `L` a 100,000-item list (N × M: finishes or fails with
`resource`, never hangs).

### Phase 3 — Text on raw values, and `TEXT`

Depends on: phases 1–2. B13 (canonical text of plain numbers; `type` for the rest),
B-S8 (`PROPER`, `TRIM`, bounds, empty pattern, `FIND` start, `SUBSTITUTE` instance), B-S9
(`TEXT` grammar), B-S12 (regression), B-N7, N2, `VALUE` of numbers and dates. SPEC §5,
§13.1 notes, §13.3, §14.6. `tests/builtins/text.vx`. Acceptance: cases 13–23.
Shapes: `LEN`, `FIND`, `SUBSTITUTE` and `PROPER` of a 10,000,000-character text; 10,000
cells each `FIND(k, big)` with `big` 1,000,000 characters (N × M); `LEN` of 50,000 numbers
near 10^±10000 (canonical text, never 10,000 digits); `TEXT(1e9999, "0")` (10,000 digits,
within the text limit, linear).

### Phase 4 — Numbers, lookups and counts

Depends on: phases 1–2. B-S11 (`MOD`), `FLOOR`, `CEILING`, B-S20 (outside Excel mode),
B-S7 (outside Excel mode: the shared whole-number check with its hint), B-S6 (length),
B-S10, B-N3, D2, B-N1, B-N2, N3 (arity cases). SPEC §8.2, §8.3 (unit algebra 5), §8.4
(whole numbers), §13.4. `tests/builtins/maths.vx`, `lookup.vx`. Acceptance: cases 24–36.
Shapes: `MOD`, `FLOOR`, `CEILING` with quotients near 10^±20000 (`MOD(1e9999, 1e-9999)`:
a value or `limit` within 1 s); `COUNT` over a 1,000,000-row date column read by 10,000
cells (N × M); `XLOOKUP` with mismatched 1,000,000-item lists (the length check reads no
item).

### Phase 5 — Dates, ordering and the rest of the library

Depends on: phases 1, 2, 4 (the whole-number check). B3/B-S19 outside Excel mode (written,
today's values), `WEEKDAY` types, B-S17 (written), and characterisation of every built-in
not yet covered: `IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, `NOT`, `ISBLANK`, `ISERROR`,
`ISNUMBER`, `ISTEXT`, `YEAR`, `MONTH`, `DAY`, `EDATE`, `EOMONTH`, `DAYS`, `ROWS`, `FIRST`,
`LAST`, `prev`, `row`, `SIGN`, `EXP`, `LN`, `LOG10`, `PI`, `SQRT`, `NUMBER`. The coverage
guard's case leaves `PENDING`. SPEC §5, §8.4, §13.5. `tests/builtins/dates.vx`,
`logic.vx`. Acceptance: cases 37–40.
Shapes: `WEEKDAY`, `EDATE`, `EOMONTH` over a 1,000,000-row column; `sort by` a
1,000,000-row text column (unchanged, recorded as the baseline).

### Phase 6 — Excel mode

Depends on: phase 3 (the raw-text path that General format extends), phase 4 (`FLOOR`,
`CEILING`, the whole-number check, `0^0`), phase 5 (`DATE`, `WEEKDAY`). B-S16 with the
reference rule, B-N9, the `ABS(A3)` item, `TRUE`/`FALSE` (formulas and cells), date serials
in arithmetic, comparisons and functions, General format in `&`, `CONCAT`, `TEXTJOIN` and
the character functions, the `DATE` year rule, truncation, `0^0`, `type` non-zero,
`COUNTBLANK("")`, `ISNUMBER(date)`, `TEXT` in Excel mode. SPEC §4.3, §9.3, §10.2, §13.6.
`tests/builtins/excel.vx`. Acceptance: cases 41–45.
Shapes: a 100,000-cell grid chain `= A{n-1} & ""` (General formatting, linear);
`SUM(A:A)` over 1,000,000 dates; 10,000 cells each `MAX(A1:A100000)` over a column of
text and booleans (N × M, the reference rule skipping cells).

### Phase 7 — Mutation testing

Depends on: phases 1–6. `.github/workflows/mutants.yml` (scheduled, sharded, durations in
the job summary, failing on an unrecorded survivor); `scripts/mutants.py`; a full run;
every survivor in `src/functions.rs` killed (a characterisation case that fails with the
mutant) or excluded as equivalent with a reason; survivors in `src/ops.rs`,
`src/units.rs`, `src/num.rs` recorded with their owner (M8 or M12) in `mutants/KNOWN.md`;
README (milestone status, `FLOOR`/`CEILING`, characterisation and mutation testing).
Acceptance: case 46, and 47 for the whole milestone.
Shapes: the full run's duration per shard, recorded in `KNOWN.md` and the phase report.

## 9. Decisions for the human

### Real choices (each with a recommendation)

| # | Decision | Options | Recommendation |
|---|----------|---------|----------------|
| D1 | What counts as a reference value (roadmap §3 amendment, quoted below) | (a) keep the roadmap's text: LibreOffice at a pinned version (a CI container) or hand-verified Excel results (a human run of Excel); (b) amend it to also accept Microsoft's documented examples and exact closed forms re-computed in CI, leaving undocumented Excel-mode corners to 0.2's importer | **(b)**: offline, re-checked by CI, exact for finance; no human Excel session and no LibreOffice container; the corners left over are in Excel mode, which is unstable until 0.2's importer checks it anyway |
| D2 | `AND`, `OR`, `XOR` with no `true`/`false` value (`AND((orders where total > 1000).paid)` with no matching rows) | (a) Excel: `arg` (`#VALUE!`); (b) vacuous truth outside Excel mode (`true`, `false`, `false`, as today), Excel's `arg` in Excel mode | **(b)**: vinex filters tables in place, so empty inputs are common; `SUM`, `COUNT`, `MIN` of nothing are already defined without an error; Excel mode keeps Excel's result. Listed in §13.6 |
| D3 | A fraction where a built-in needs a whole number, outside Excel mode (`LEFT("abc", 1.9)`, `ROUND(x, 1.5)`, `EDATE(d, 1.5)`; B-S7) | (a) `arg` with the hint `ROUNDDOWN(x)` or `ROUND(x)`, extending §8.4's rule for a date's year, month and day to every built-in; (b) truncate toward zero, as Excel and §13.1's "semantics match Excel" default (`"a"`). Excel mode truncates either way | **(a)**: a fraction there is usually a slip (a percent, a unit, a `/2` meant as `ROUNDDOWN`), and silent truncation hides it; it matches how dates already behave and costs one `ROUNDDOWN`. Listed in §13.6. Case 30 follows the choice |

**Proposed roadmap amendment (D1).** Roadmap §3, "Correctness", first bullet, today:

> Every built-in in SPEC §13 has characterisation tests: reference values checked
> against LibreOffice (pinned version) or hand-verified Excel results, error cases, and
> unit flow

becomes:

> Every built-in in SPEC §13 has characterisation tests: reference values checked
> against LibreOffice (pinned version), hand-verified Excel results, the Excel results
> printed in Microsoft's documentation of the function (cited by URL), or exact closed
> forms recomputed in CI by a script written from Excel's formulas and SPEC, not from
> vinex's code, that derives the unit and period handling itself (`scripts/oracle.py`);
> error cases; and unit flow. Behaviour no reference covers is a vinex rule written in SPEC (§13.6);
> Excel-mode results Excel doesn't document stay unverified until 0.2's importer checks
> them against Excel's cached values

and the M3b entry's "against reference values (LibreOffice at a pinned version, or
hand-verified Excel results)" becomes "against reference values (as §3)". Roadmap §9 (human
gates) is **unchanged**: no human check is added.

### Settled by Excel or the spec (done as described unless you object)

- **Finance:** the period model (§1.1): shorter payment periods summed (the roadmap's
  `15,816.95 USD`), longer ones at Excel's rate per payment period (`977,189.38 USD`);
  `type` 1 only when the payment's period is at least the rate's; units by dimension;
  plain `0` with any unit; `type` 0/1; a zero rate per payment adds the `N` payments;
  currencies never converted (§8.5).
- **Text:** canonical text for plain numbers only (roadmap `LEN(1234567)` = 7; §5 keeps
  quantities, dates and booleans `type`, so draft 1's D5 is the spec's rule);
  `&`/`CONCAT`/`TEXTJOIN` keep display (§11.2); code points; Excel's `PROPER`, `TRIM`,
  bounds, optional arguments; the `TEXT` grammar; `VALUE` of a number unchanged.
- **Text order** (draft 1's D2): code point outside Excel mode, because §5's `==` is
  case-sensitive; Excel mode unchanged (§10.2).
- **`0^0`** (draft 1's D3): unchanged `1` outside Excel mode; `domain` in Excel mode
  (§10.2 promises Excel's results).
- `MOD` units; `FLOOR`/`CEILING` per Excel's documentation; `COUNT` counts dates; `XLOOKUP`
  lengths; Excel's error codes for empty inputs (`FIND` keeps `not-found`); the percent
  hint list; `%/month` in messages; `DATE` proleptic outside Excel mode, Excel's rule in it.
- **Excel mode:** the coercion table with Excel's reference rule, serials from 1899-12-30,
  General format, `TRUE`/`FALSE`.
- **Mutation testing:** weekly sharded job failing on unrecorded survivors; per-group runs
  in reviews; `mutants/KNOWN.md` keyed without line numbers; M3b clears
  `src/functions.rs`.
- Out of scope: the rate loop beyond 10^±10000 (§4).

## 10. Built-in inventory

Every built-in in `src/functions.rs` (`BUILTINS`, plus the two this milestone adds). **Arity
today**: `functions::arity_of`, or the evaluator's own check (`IF`, `IFS`, `SWITCH`,
`IFERROR`, `IFNA`, `XLOOKUP`, `prev`); `CONCAT` has none (N2). **Refs today**: calls in
`tests/*.rs` / in SPEC's `vinex isolated` blocks / in `#[cfg(test)]` unit tests, counted
on `4db0429` — a reference, not a characterisation (no built-in has one today). **Phase**:
where it gets its characterisation and fixes (6 = Excel-mode cases as well).

| Built-in | Arity today | Refs today | Phase |
|----------|-------------|-----------:|------:|
| `PMT` | 3–5 | 12 / 1 / 0 | 2, 6 |
| `PV` | 3–5 | 3 / 0 / 0 | 1, 2 |
| `FV` | 3–5 | 3 / 0 / 0 | 1, 2 |
| `NPV` | 2+ | 3 / 0 / 0 | 2 |
| `CONCAT` | any (0+) | 5 / 0 / 4 | 3, 6 |
| `TEXTJOIN` | 3+ | 3 / 0 / 3 | 3, 6 |
| `LEN` | 1 | 12 / 2 / 13 | 3, 6 |
| `LEFT` | 1–2 | 1 / 0 / 0 | 3, 6 |
| `RIGHT` | 1–2 | 0 / 0 / 0 | 3 |
| `MID` | 3 | 0 / 0 / 0 | 3 |
| `UPPER` | 1 | 1 / 0 / 1 | 3, 6 |
| `LOWER` | 1 | 0 / 0 / 0 | 3 |
| `PROPER` | 1 | 0 / 0 / 0 | 3 |
| `TRIM` | 1 | 0 / 0 / 0 | 3 |
| `SUBSTITUTE` | 3 (→ 3–4) | 0 / 0 / 2 | 3 |
| `FIND` | 2 (→ 2–3) | 0 / 0 / 0 | 3 |
| `TEXT` | 2 | 2 / 1 / 0 | 3, 6 |
| `VALUE` | 1 | 3 / 0 / 0 | 3 |
| `SUM` | 1+ | 31 / 11 / 36 | 4, 6 |
| `PRODUCT` | 1+ | 1 / 0 / 0 | 4 |
| `MIN` | 1+ | 3 / 3 / 0 | 4, 6 |
| `MAX` | 1+ | 8 / 0 / 0 | 4, 6 |
| `ABS` | 1 | 2 / 0 / 1 | 4, 6 |
| `ROUND` | 1–2 | 4 / 4 / 0 | 4, 6 |
| `ROUNDUP` | 1–2 | 0 / 0 / 0 | 4 |
| `ROUNDDOWN` | 1–2 | 0 / 0 / 0 | 4 |
| `ROUNDBANK` | 1–2 | 0 / 0 / 0 | 4 |
| `INT` | 1 | 0 / 0 / 0 | 4 |
| `MOD` | 2 | 2 / 0 / 0 | 4, 6 |
| `POWER` | 2 | 0 / 0 / 0 | 4, 6 |
| `FLOOR` (new) | — (2) | — | 4 |
| `CEILING` (new) | — (2) | — | 4 |
| `LOG` | 1–2 | 1 / 0 / 0 | 4 |
| `COUNT` | 1+ | 10 / 0 / 4 | 4, 6 |
| `COUNTA` | 1+ | 2 / 0 / 1 | 4 |
| `COUNTBLANK` | 1+ | 3 / 0 / 1 | 4, 6 |
| `AVERAGE` | 1+ | 3 / 0 / 0 | 4 |
| `MEDIAN` | 1+ | 6 / 1 / 0 | 4 |
| `XLOOKUP` | 3–4 | 14 / 2 / 3 | 4 |
| `AND` | 1+ | 1 / 0 / 1 | 4, 6 |
| `OR` | 1+ | 0 / 0 / 0 | 4, 6 |
| `XOR` | 1+ | 0 / 0 / 0 | 4 |
| `NUMBER` | 2 | 0 / 0 / 0 | 4 |
| `UNITOF` | 1 | 0 / 0 / 0 | 4 |
| `SIGN` | 1 | 0 / 0 / 0 | 5 |
| `SQRT` | 1 | 3 / 1 / 0 | 5 |
| `EXP` | 1 | 3 / 0 / 0 | 5 |
| `LN` | 1 | 3 / 0 / 0 | 5 |
| `LOG10` | 1 | 1 / 0 / 0 | 5 |
| `PI` | 0 | 1 / 0 / 0 | 5 |
| `IF` | 2–3 | 25 / 2 / 19 | 5, 6 |
| `IFS` | 2+, even | 2 / 0 / 0 | 5 |
| `SWITCH` | 3+ | 13 / 1 / 0 | 5 |
| `NOT` | 1 | 1 / 0 / 0 | 5 |
| `IFERROR` | 2 | 20 / 3 / 22 | 5 |
| `IFNA` | 2 | 4 / 0 / 1 | 5 |
| `ISBLANK` | 1 | 8 / 2 / 5 | 5 |
| `ISERROR` | 1 | 4 / 2 / 6 | 5 |
| `ISNUMBER` | 1 | 5 / 0 / 1 | 5, 6 |
| `ISTEXT` | 1 | 2 / 0 / 0 | 5 |
| `DATE` | 3 | 6 / 0 / 0 | 5, 6 |
| `YEAR` | 1 | 2 / 0 / 0 | 5, 6 |
| `MONTH` | 1 | 0 / 0 / 0 | 5 |
| `DAY` | 1 | 0 / 0 / 0 | 5 |
| `WEEKDAY` | 1 (→ 1–2) | 0 / 0 / 0 | 5 |
| `EDATE` | 2 | 5 / 0 / 2 | 5, 6 |
| `EOMONTH` | 2 | 1 / 0 / 0 | 5 |
| `DAYS` | 2 | 1 / 0 / 0 | 5 |
| `ROWS` | 1 | 16 / 7 / 51 | 5 |
| `FIRST` | 1 | 0 / 0 / 5 | 5 |
| `LAST` | 1 | 0 / 0 / 1 | 5 |
| `prev` | 1–2 | 9 / 2 / 18 | 5 |
| `row` | 0 | 10 / 1 / 37 | 5 |

71 built-ins today (69 Excel-named plus `prev` and `row`), 73 after M3b. 19 have no call
in any test or isolated example (`SIGN`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`,
`POWER`, `OR`, `XOR`, `RIGHT`, `MID`, `LOWER`, `PROPER`, `TRIM`, `FIND`, `MONTH`, `DAY`,
`WEEKDAY`, `NUMBER`, `UNITOF`), and 3 more only in unit tests (`SUBSTITUTE`, `FIRST`,
`LAST`).
