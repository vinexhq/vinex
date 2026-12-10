# Phase 1: The thinnest path — the roadmap's `FV`, the harness and the oracle

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference.
The signed-off design is `plans/m3b-builtins.md` (draft 3, decisions D1 (b), D2 (b),
D3 (a)); this file holds everything phase 1 needs.

Phase 1 is the thinnest end-to-end path:
- the milestone's **E2E acceptance test** `tests/builtins.rs`, written in full, with every
  case not yet delivered in a `PENDING` list;
- the **characterisation harness**, which checks `tests/builtins/<group>.vx` files and
  their reference comments;
- **`scripts/oracle.py`**, an independent closed-form implementation that recomputes
  references, and its CI step;
- one behaviour fix, the roadmap's acceptance value: **a payment per a shorter period than
  the rate's** (audit B12). Today `vinex eval "FV(6%/year, 10 years, -100 USD/month)"`
  prints `1,318.08 USD` (the monthly payment taken as yearly); it must print
  `15,816.95 USD`.

**Depends on:** nothing (base: the commit that adds the phase plans on `feat/builtins`).
Later phases depend on this one's harness, oracle and `PENDING` list.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply: strict TDD, one test at a time.
- **Each TDD cycle** runs its focused tests: `cargo nextest run <filter>` (for example
  `cargo nextest run builtins` or `cargo nextest run functions::tests`).
- **Before every commit**, the full gate (`GATE` below) must pass:

  ```bash
  cargo nextest run && cargo clippy --all-targets -- -D warnings \
    && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings \
    && python3 scripts/oracle.py --check tests/builtins/
  ```

  (The last line exists from task 3 on.) Before the review, check that every commit of
  the phase is green on its own: `git rebase --exec '<GATE>' <phase base>`.
- Commits: `<type>(<scope>): <description>`, configured git identity, trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push. Never bare
  `git stash`.
- SPEC.md changes in the same phase as the code. No panics on user input.
- **N × M timing rule** (`policies.md`): any new code that walks a collection is timed on
  the N × M shape (10,000 cells each reading a 1,000,000-item list or a whole column), not
  only one large value read once; per-item work counts towards `--max-steps`. Timings go
  in this file's Notes (release builds), never as test assertions.
- List user-visible deviations from this plan at the end of the phase.

## Reference material (inline)

### The finance model (SPEC §13.2 after M3b; this phase delivers the first rule)

The rate's time unit is **the period** `P`; interest is added at the end of each period.
A payment earns interest from the first period end at or after it is paid. A payment per
time (`-100 USD/month`) with period `Q`:

- **`Q` shorter than `P`** (this phase): the payments of each period are summed and earn
  from the period's end, which is converting the payment's unit to `P`: `-100 USD/month`
  with a `%/year` rate is `-1,200 USD/year`, so `FV(6%/year, 10 years, -100 USD/month)` is
  Excel's `FV(6%, 10, -1200)` = 15,816.9539308570724352 exactly → `15,816.95 USD`.
  `month` → `year` is calendar to calendar, so it gives **no** `convention` warning.
- `Q` equal to `P`: Excel's formula unchanged.
- `Q` longer than `P`, `type` 1 with a shorter `Q`, non-whole counts, zero rates: phase 2.

Excel's formulas (rate `r`, `n` periods, `type` 0 or 1):
- `r ≠ 0`: `FV = −(pv·(1+r)^n + pmt·(1+r·type)·((1+r)^n − 1)/r)`;
  `PV = −(fv + pmt·(1+r·type)·((1+r)^n − 1)/r) / (1+r)^n`;
  `PMT = −(pv·(1+r)^n + fv)·r / ((1+r·type)·((1+r)^n − 1))`.
- `r = 0`: `FV = −(pv + pmt·n)`, `PV = −(fv + pmt·n)`, `PMT = −(pv + fv)/n`.
- `NPV(r, v1…vk) = Σ vi/(1+r)^i`.

Code today (`src/functions.rs`): `Evaluator::finance(&self, name, args)` (around line 972),
helpers `rate_arg(&self, v) -> Result<(R, Option<Unit>), Value>` and
`periods(&self, v, period) -> Result<R, Value>`; a `per` closure keeps the payment's unit,
which is the bug. Unit conversion goes through `ops::value_in` / `ops::convert`, which
already raise `convention` warnings for calendar ↔ fixed conversions.

### Characterisation files and references

`tests/builtins/<group>.vx` (`finance`, `text`, `maths`, `lookup`, `logic`, `dates`,
`excel`) are ordinary vinex files: each case is a declaration whose `# =>` annotation is
the expected display (an error case is annotated `# => !code`). Only computed
declarations are annotated (a literal input's annotation is removed by `calc`). Reference
comments sit on the lines directly above the case they describe:

```vinex skip
# vinex 0.1
# Characterisation: finance (SPEC §13.2).
# docs FV https://support.microsoft.com/office/fv-function-2eef9f44-a084-4c61-bdd8-4fe4bb1b71b3

# ref excel-doc FV: 2581.40
# ref closed-form = 2643357055037623453414407/1024000000000000000000
fv_doc = FV(0.06/12, 10, -200, -500, 1)  # => 2,581.4034

# ref closed-form = 15816.95 USD
saved = FV(6%/year, 10 years, -100 USD/month)  # => 15,816.95 USD

# vinex-rule §13.2: a payment timing other than 0 or 1 is an `arg` error
type_two = PMT(5%, 30, 100, 0, 2)  # => !arg
```

Reference kinds:
- **`# ref closed-form = <value>`** — `scripts/oracle.py` computes the expression of the
  next declaration, **as written, units included**, and derives periods and conversions
  itself. `<value>` is one of:
  - a fraction `p/q` (compared exactly with vinex's JSON `fraction`);
  - a decimal with an optional unit (`977189.37694430820 USD`): vinex's exact value,
    rounded half away from zero to the decimal's places, must equal it, and the unit must
    equal the JSON `unit`;
  - `!<code>` (an error the oracle derives too, phase 2 on);
  - with `~1e-12` before `=` (`# ref closed-form ~1e-12 = 1.41421356237310`), an
    irrational value compared with relative tolerance 10⁻¹².
- **`# ref excel-doc <FUNCTION>: <value>`** — a result printed in Microsoft's
  documentation of that function, compared at its printed precision. The file header has a
  `# docs <FUNCTION> <url>` line for each function so cited.
- **`# vinex-rule §N: <text>`** — no external reference; the behaviour is a vinex rule
  stated in SPEC section `§N` (which must exist).

Documented Excel results this phase uses (verified against Python `fractions` in the
design's POC; vinex today agrees on all of them):

| Expression | Microsoft's documented value | Exact fraction / vinex display today |
|------------|------------------------------|--------------------------------------|
| `FV(0.06/12, 10, -200, -500, 1)` | 2,581.40 | `2643357055037623453414407/1024000000000000000000` → `2,581.4034` |
| `FV(0.12/12, 12, -1000)` | 12,682.50 | `12,682.503` |
| `FV(0.11/12, 35, -2000, 0, 1)` | 82,846.25 | `82,846.2464` |
| `PMT(0.08/12, 10, 10000)` | −1,037.03 | `-1,037.0321` |
| `PMT(0.08/12, 10, 10000, 0, 1)` | −1,030.16 | `-1,030.1643` |
| `PV(0.08/12, 240, 500)` | −59,777.15 | `-59,777.1459` |
| `NPV(10%, -10000, 3000, 4200, 6800)` | 1,188.44 | `1,188.4434` |

Cite each function's page on `support.microsoft.com` by URL in the `# docs` header
(look the URL up when writing the file; the FV page is above).

### `scripts/oracle.py` (Python 3, standard library only)

- `python3 scripts/oracle.py '<expr>'` prints the oracle's value of one expression (a
  fraction, its decimal and unit, or `!code`).
- `python3 scripts/oracle.py --check <file-or-dir>…` reads every `.vx` file, finds each
  `# ref closed-form` line, takes the expression of the next declaration (text after
  `<name> =`, before ` # =>`), computes it and compares with the stated value under the
  rules above. On a difference it prints `<file>:<line>: <name>: stated <value>, oracle
  <value>` and exits 1; an expression outside its subset is also exit 1
  (`unsupported expression`). Exit 0 when all match.
- **Subset parsed:** plain numbers (`300_000`, `0.06`), `+ - * /` and parentheses on plain
  numbers, `-x`, percents `6%`, rates `6%/year`, quantities `x UNIT` and `x UNIT/P`,
  durations `n year(s)|month(s)|week(s)|day(s)`, `<rate> to %/P`, and calls of `FV`,
  `PV`, `PMT`, `NPV` (phase 2 extends; later phases add the maths, text and date
  functions they reference).
- **Derived, not given:** the oracle works out `P`, `Q`, the conversion factor and `n`
  from the units, with SPEC §8.3's time factors: a year is 365.2425 days, a month 1/12 of
  a year (30.436875 days), a week 7 days. `to %/P` on a rate is division by the period
  ratio. Exact arithmetic with `fractions.Fraction`.
- **Written from Excel's formulas and SPEC, never from `src/`.** Its independence is
  checked in review.
- Unit text matches vinex's JSON `unit` (`USD`, `USD/month`, `month^-1`, `null` for plain).

## E2E acceptance test: `tests/builtins.rs` (written in full in task 1)

Pattern of `tests/contract.rs`: a `Case { id, run }` list; `PENDING: &[&str]` holds the ids
not yet delivered; the test asserts every non-pending case passes and every pending case
**still fails** (a pending case that passes fails the test: "case N now passes — remove it
from PENDING"); a crash fails even when pending; no case asserts a time. Files are
written inline into a temp dir; each starts with `# vinex 0.1`. `eval` and single-name
`get` print the bare value; `get` of several names prints `name = value` lines. An error
case expects exit 1 and the code (and the message where given). Use `tests/common`
(`vinex(...)`, JSON validation).

| # | Ph | Input | Expected |
|---|---:|-------|----------|
| 1 | 1 | `eval "FV(6%/year, 10 years, -100 USD/month)"` | `15,816.95 USD`, exit 0, no warnings |
| 2 | 1 | harness on `tests/builtins/finance.vx`; harness on a copy whose one `closed-form` value is off by 1 in its last digit; `oracle.py --check` on a fixture `w = FV(0.5%/month, 30 years, -100 USD/week)` stating `# ref closed-form = 430506.4467654 USD` (a 30-day month) | pass; the harness fails naming the case and both values; `oracle.py` exits 1 naming `w`, `436775.6968964 USD` and the stated value |
| 3 | 2 | `PV(6%/year, 10 years, -100 USD/month)`; `FV(6%/year to %/month, 10 years, -100 USD/month)`; `FV(0.5%/month, 30 years, -100 USD/week) --json` | `8,832.10 USD`; `16,387.93 USD`; display `436,775.70 USD` with exactly one `convention` warning |
| 4 | 2 | `FV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 1 year, -1200 USD/year)`; `FV(0.5%/month, 30 years, -12000 USD/year, 0, 1)`; `PV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 360, -12000 USD/year)` | `977,189.38 USD`; `1,200 USD`; `1,037,460.28 USD`; `162,254.41 USD`; `977,189.38 USD` |
| 4a | 2 | `FV(0%/month, 30 years, -12000 USD/year)`; the same with `, 0, 1`; `PV(0%/month, 30 years, -12000 USD/year)`; `FV(0%, 10, -100)` | `360,000 USD` ×3; `1,000` |
| 5 | 2 | `FV(0.5%/month, 30.5 years, -12000 USD/year)`; `FV(1%/week, 1 year, -100 USD/month)`; `FV(6%/year, 10 years, -100 USD/month, 0, 1)` | `arg` ×3; the third's hint contains `6%/year to %/month` |
| 6 | 2 | `FV(6%/year, 10 years, -100)`; `FV(0.5%/month, 12 months, -100 USD)`; `PMT(0.5%/month, 360, 300000)` | `1,318.0795`; `1,233.56 USD`; `-1,798.6516 month^-1` |
| 7 | 2 | `PMT(0.5%/month, 360 months, 300000 USD, 0, 1)`; `PMT(6%/year to %/month, 30 years, 300000 USD) --json` | `-1,789.70 USD/month`; display `-1,798.65 USD/month`, `warnings` `[]` |
| 8 | 2 | `PMT(5%, 30, 100, 0, 2)`; `PMT(5%, 30, 100, 0, 1)` | `arg` "the payment timing must be 0 (end of period) or 1 (start of period), found 2"; `-6.1954` |
| 9 | 2 | `PMT(0.5%/month, 360, 300000 USD/month)`; `FV(5%, 10, -100 USD/month)`; `unit seat` / `x = PMT(5%, 10, 100 USD/seat)`; `FV(5%, 10, -100 kg)`; `FV(5%, 10, -100 USD/month^2)` | `arg`, hint contains `300000 USD`; `arg`, hint contains `5%/month`; `-12.95 USD/seat`; `1,257.7893 kg`; `arg` |
| 10 | 2 | file `rate EUR = 1.1 USD` / `a = PMT(5%, 10, 100 USD, 10 EUR)` / `b = PMT(5%, 10, 100 USD, 10)` / `c = PMT(5%, 10, 100 USD, 0)`; `get a b c` | `a`, `b` `unit-mismatch` (b's hint contains `10 USD`); `c = -12.95 USD`; exit 1 |
| 11 | 2 | `NPV(5%/month, 100 USD/month)`; `NPV(5%, 100 USD/month)`; `NPV(5%/month, 100 USD/year)` | `95.24 USD`; `arg` ×2 |
| 12 | 2 | `eval "FV(0.06/12, 10, -200, -500, 1)" --json`; `NPV(10%, -10000, 3000, 4200, 6800)`; `PV(0.08/12, 240, 500)`; `PMT(0.08/12, 10, 10000)` | `fraction` `"2643357055037623453414407/1024000000000000000000"`, display `2,581.4034`; `1,188.4434`; `-59,777.1459`; `-1,037.0321` |
| 13 | 3 | `LEN(1234567)`, `LEFT(1234.5, 2)`, `FIND(5, 12345)`, `SUBSTITUTE(1234, 2, 9)`, `UPPER(5)` | `7`; `"12"`; `5`; `"1934"`; `"5"` |
| 14 | 3 | `LEN(1/3)`, `LEN(10%)`; `VALUE(1/3) --json`; `VALUE(1/3) * 3` | `36`, `3`; `fraction` `"1/3"`, `exact` true; `1` |
| 15 | 3 | `LEN(5 USD)`; `LEN(true)`; `LEN(2026-01-05)`; `"a" & 1234567`; `LEN("" & 1234567)` | `type`, hint contains `NUMBER(x, "USD")`; `type`; `type`, hint contains `yyyy-mm-dd`; `"a1,234,567"`; `9` |
| 16 | 3 | `PROPER("hello-world o'neil 2-way")`; `TRIM("  a \t b  ")` (a real tab); `SUBSTITUTE("abc", "", "x")`; `FIND("", "abc")` | `"Hello-World O'Neil 2-Way"`; `"a \t b"`; `"abc"`; `1` |
| 17 | 3 | `LEFT("abc", -1)`; `MID("abcdef", 0, 2)`; `MID("abcdef", 2, -1)`; `FIND("b", "abc", 5)`; `SUBSTITUTE("a-b", "-", "+", 0)` | `arg` ×5 |
| 18 | 3 | `FIND("b", "abcb", 3)`; `SUBSTITUTE("a-b-c", "-", "+", 2)`; `FIND("a", "b")` | `4`; `"a-b+c"`; `not-found` |
| 19 | 3 | `TEXT(5, "00")`, `TEXT(5, "000.0")`, `TEXT(5, "0.0#")`, `TEXT(0, "#")`, `TEXT(5, "0.")`, `TEXT(5, "0.##")`, `TEXT(1234.567, "#,##0.00")`, `TEXT(1234567, "0,000")`, `TEXT(-2.5, "0")`, `TEXT(-0.4, "0")`, `TEXT(0.125, "0.0%")`, `TEXT(5 USD, "0.00")` | `"05"`, `"005.0"`, `"5.0"`, `""`, `"5."`, `"5."`, `"1,234.57"`, `"1,234,567"`, `"-3"`, `"0"`, `"12.5%"`, `"5.00"` |
| 20 | 3 | `TEXT(2026-03-05, "dddd d mmmm yyyy")`; `TEXT(2026-03-05, "dd/mm/yy")`; `TEXT(2026-03-05, "YYYY-MM-DD")`; `TEXT(2026-03-05, "mmm yyyy")` | `"Thursday 5 March 2026"`; `"05/03/26"`; `"2026-03-05"`; `"Mar 2026"` |
| 21 | 3 | `TEXT(5, "0.0 USD")`; `TEXT(1234, "#,##0,")`; `TEXT("abc", "0")`; `TEXT(true, "0")`; `TEXT(5, "yyyy-mm-dd")`; `TEXT(2026-03-05, "0")` | `arg` ×2; `type` ×4 |
| 22 | 3 | `VALUE("(5)")`; `VALUE("1,234.5")`; `VALUE(true)` | `type`; `1,234.5`; `type` |
| 23 | 3 | `LEN("👍🏽")`; `CONCAT()` | `2`; `arg` "CONCAT takes at least 1 argument(s), got 0" |
| 24 | 4 | `MOD(10 USD, 3)`, `MOD(-3, 2)`, `MOD(3, -2)`, `MOD(25%, 10%)`, `MOD(1 h, 25 min)` | `1 USD`, `1`, `-1`, `5%`, `0.166667 h` |
| 25 | 4 | `MOD(10, 3 USD)`; file `rate EUR = 1.1 USD` / `x = MOD(10 USD, 3 EUR)`; `MOD(5, 0)` | `unit-mismatch` ×2; `div-zero` |
| 26 | 4 | `FLOOR(3.7, 2)`, `FLOOR(-2.5, -2)`, `FLOOR(-2.5, 2)`, `FLOOR(1.58, 0.1)`, `FLOOR(0.234, 0.01)`, `CEILING(2.5, 1)`, `CEILING(-2.5, -2)`, `CEILING(-2.5, 2)`, `CEILING(1.5, 0.1)`, `CEILING(0.234, 0.01)` | `2`, `-2`, `-4`, `1.5`, `0.23`, `3`, `-4`, `-2`, `1.5`, `0.24` |
| 27 | 4 | `FLOOR(2.5, -2)`; `CEILING(2.5, -2)`; `FLOOR(5, 0)`; `CEILING(5, 0)`; `FLOOR(12.34 USD, 0.05)`; `CEILING(12.34 USD, 0.05 USD)`; `FLOOR(12.5%, 1%)`; `FLOOR(5 USD, 1 m)`; `FLOOR(5)` | `domain` ×2; `div-zero`; `0`; `12.30 USD`; `12.35 USD`; `12%`; `unit-mismatch`; `arg` |
| 28 | 4 | file `fn floor(x, s) = x - MOD(x, s)` / `y = floor(7, 2)`; `check` | exit 1, `duplicate-name` at the function's name |
| 29 | 4 | `0^0`; `POWER(0, 0)`; `POWER(0, -1)` | `1`; `1`; `div-zero` |
| 30 | 4 | `LEFT("abc", 1.9)`; `ROUND(1.5, 1.5)`; `EDATE(2026-01-31, 1.5)`; `DATE(2026, 1.5, 1)` | `arg` ×4, each message "… must be a whole number, found …", hint contains `ROUNDDOWN` |
| 31 | 4 | `XLOOKUP(1, [1, 2], [3])`; `XLOOKUP(2, [1, 2], [3, 4])` | `arg`, message contains `2` and `1` (both lengths); `4` |
| 32 | 4 | `COUNT([2026-01-01, 1])`; `COUNT(["a", true, 1, 2 USD])`; `COUNTA([1, 1/0])`; `COUNTBLANK(["", blank])` | `2`; `2`; `2`; `1` |
| 33 | 4 | `MEDIAN([])`; `LOG(8, 1)`; `AVERAGE([])`; `MIN([])`; `AND([])`; `OR([])`; `XOR([])` | `domain`; `div-zero`; `div-zero`; `0`; `true`; `false`; `false` |
| 34 | 4 | `INT(15.5%)`, `ROUND(15%, 1)`, `CEILING(12.5%, 1%)`, `AVERAGE(5%, 10%)`, `MEDIAN(1, 5%, 10%)`, `PRODUCT(10%, 20%)`, `SQRT(4%)`, `FIRST([5%, 1])` | `0%`, `20%`, `13%`, `7.5%`, `0.1`, `0.02`, `0.2`, `5%` |
| 35 | 4 | `4%/month + 1%`; `6%/year to %`; `UNITOF(6%/year)`; `NUMBER(6%/year, UNITOF(6%/year))`; `25 EUR > 1 USD` (no rate declared) | `unit-mismatch`, message contains `%/month`, hint contains `4%/month + 1%/month`; `unit-mismatch`, message contains `%/year`, hint contains `to %/month`; `"%/year"`; `6`; exit 1, hint contains `to EUR` |
| 36 | 4 | every entry of `functions::arity_of`, generated: a call with min − 1 arguments, and, when the maximum is finite, with max + 1 | `arg` "… takes …, got …" each |
| 37 | 5 | `DATE(26, 1, 1)`; `DATE(0, 13, 1)`; `DATE(2026, 13, 1)`; `DATE(2026, 2, 29)`; `DATE(2026, 0, 0)`; `DATE(10000, 1, 1)`; `DATE(0, 1, 1)` | `0026-01-01`; `0001-01-01`; `2027-01-01`; `2026-03-01`; `2025-11-30`; `domain` ×2 |
| 38 | 5 | `WEEKDAY(2026-12-10)`; `WEEKDAY(2026-12-10, 2)`; `WEEKDAY(2026-12-10, 3)`; `WEEKDAY(2026-12-10, 16)`; `WEEKDAY(2026-12-10, 4)` | `5`; `4`; `3`; `6`; `domain` |
| 39 | 5 | `"a" < "B"`; `"Zebra" < "apple"`; table `n` with column `name` rows `apple`, `Zebra`, `banana`; `get` of `(n sort by name).name` | `false`; `true`; `["Zebra", "apple", "banana"]` |
| 40 | 5 | coverage guard over `tests/builtins/*.vx` | every Excel-named built-in in `functions::BUILTINS` (with `FLOOR`, `CEILING`) has a value case, an error case and an `excel-doc` or `closed-form` reference; `NUMBER`, `UNITOF`, `ROWS`, `FIRST`, `LAST`, `prev`, `row` a value case, an error case and a `vinex-rule` citation; every `vinex-rule §N` names an existing SPEC section |
| 41 | 6 | `x.vx` (below): `get x.vx g.B1 … g.B12 g.A6` | exactly the output below, exit 0 |
| 42 | 6 | grid `A1: 5`, `A3: true`, `A4: "5"`, `A5: 2026-01-01`, `A9` empty; formulas `= ROUND(A9, 0)`, `= MOD(A9, 2)`, `= LEN(A9)`, `= UPPER(A9)`, `= A5 * 1`, `= YEAR(45000)`, `= COUNT(A1:A5)`, `= MAX(A3, 0)`, `= YEAR(A9)`, `= AND(A3)`, `= OR(A1:A4)`, `= AND(A3, A4, A9)` | `0`, `0`, `0`, `""`, `46,023`, `2,023`, `2`, `0`, `1,899`, `true`, `true`, `true` |
| 43 | 6 | grid (as 42): `= LEFT("abc", 1.9)`, `= EDATE(A5, 1.5)`, `= 0^0`, `= POWER(A9, 0)`, `= PMT(5%, 30, 100, 0, 2)`, `= IF("yes", 1, 2)`, `= LEN(1/3)`, `= "x" & 1234567`, `= TEXT(A5, "0")` | `"a"`, `2026-02-01`, `domain` ×2, `-6.1954`, `type`, `17`, `"x1234567"`, `"46023"` |
| 44 | 6 | top level `y = TRUE`; `z = ISNUMBER(2026-01-01)`; grid `= ISNUMBER(A5)`; grid `= "a" == "A"` | `unknown-name`, hint contains "did you mean `true`?"; `false`; `true`; `true` |
| 45 | 6 | `table t excel` with column `a` rows `TRUE`, `"5"`, empty, and `c = a + 1`, `s = SUM(a)`, `ok = AND(a)` | `c`: `2`, `6`, `1`; `s` in row 1 `0`; `ok` in row 1 `true` |
| 46 | 7 | `.cargo/mutants.toml`, `.github/workflows/mutants.yml`, `mutants/KNOWN.md`, `scripts/mutants.py` on a fixture `missed.txt` with one recorded survivor at a shifted line and one new one | the config names the four files and `test_tool = "nextest"`; the workflow has a `schedule` and runs `cargo mutants` with `--shard`; no `KNOWN.md` row is for `src/functions.rs`; the script accepts the shifted one and exits 1 naming the new one |
| 47 | all | `calc --check` on SPEC.md, README.md, every file in `examples/` | exit 0; no diagnostic other than those the phase lists |

`x.vx` for case 41 and its output:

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

(Grid syntax: use the exact grid form SPEC §10.1 defines; adapt the indentation above if
it differs, keeping the cells and formulas.)

## Tasks

### Task 1: The E2E test with every case pending
**Files:**
- `tests/builtins.rs` (new)
- `tests/common/mod.rs` (modified, only if a helper is missing)

**What to implement:** `tests/builtins.rs` with a `Case` list holding all 48 cases above
(ids `"1"` … `"47"` and `"4a"`), `PENDING`, `verdict`/`judge` as in `tests/contract.rs`,
and one test `m3b_acceptance`. Cases needing the harness or oracle (2, 40) call functions
written in tasks 2–3 (stub them returning `Err("not yet")` so the case fails). Run every
case on the base build: **a case that already passes is not put in `PENDING`** (it guards
behaviour the design keeps); list those ids in the Notes. Expected to pass today, to be
verified: 12, 29, 39, 47, and possibly 22, 36 and 37.

**Acceptance criteria:**
- [x] `cargo nextest run builtins` passes with `PENDING` = every case that fails on the
      base build; removing any id from `PENDING` makes the test fail with "case N" and
      the reason
- [x] adding a passing id to `PENDING` fails with "case N now passes — remove it from
      PENDING"
- [x] Notes list the cases that pass on the base build

### Task 2: The characterisation harness
**Files:**
- `tests/builtins.rs` (modified: harness functions)
- `tests/builtins/finance.vx` (new)

**What to implement:** a `#[test] fn characterisation()` that, for every
`tests/builtins/*.vx`:
1. runs `vinex calc <file> --check --json` and asserts `files[].changes` is `[]` (the
   exit code can't show staleness, since every file has error cases);
2. parses the reference comments (grammar above; a reference applies to the next
   declaration; unknown `# ref` forms fail the test);
3. runs one `vinex get <file> <every annotated name> --json` and checks each
   `closed-form` and `excel-doc` value against `values.<name>` (`fraction` for fractions;
   the exact `fraction` rounded half away from zero for decimals, with `unit`; `error.code`
   for `!code`; relative 10⁻¹² for `~1e-12`), using `num-bigint`/`num-rational` (already
   dependencies);
4. checks each `vinex-rule §N` names a heading that exists in `SPEC.md`.
Failures name the file, line, declaration and both values. Expose
`fn check_file(path) -> Result<(), String>` for case 2. Write `finance.vx` with the seven
documented examples above (each with `excel-doc` and a `closed-form` fraction or
decimal), and one `vinex-rule` error case (`type_two`). Leave the roadmap case out until
task 4.

**Acceptance criteria:**
- [x] `cargo nextest run characterisation` passes on `finance.vx`
- [x] changing one annotation in a copy makes `check_file` fail with the `changes` entry;
      changing one `closed-form` digit fails naming the case and both values;
      `# vinex-rule §99.9` fails naming the missing section

### Task 3: `scripts/oracle.py` and its CI step
**Files:**
- `scripts/oracle.py` (new)
- `.github/workflows/ci.yml` (modified: in the `gates` job, a step
  `python3 scripts/oracle.py --check tests/builtins/` with `if: runner.os == 'Linux'`)
- `tests/builtins.rs` (modified: case 2's oracle part)
- `CLAUDE.md` (modified: the oracle in Commands; Python 3, standard library only, is now a
  development requirement)

**What to implement:** the oracle as specified above, with `FV`, `PV`, `PMT`, `NPV` in
Excel form and the `Q ≤ P` payment conversion; `--check`. Case 2 runs it through
`python3` (falling back to `python` on Windows; if neither exists the case fails — it
doesn't skip).

**Acceptance criteria:**
- [x] `python3 scripts/oracle.py 'FV(0.06/12, 10, -200, -500, 1)'` prints
      `2643357055037623453414407/1024000000000000000000`
- [x] `python3 scripts/oracle.py 'FV(6%/year, 10 years, -100 USD/month)'` prints a value
      that rounds to `15816.95` with unit `USD`
- [x] `python3 scripts/oracle.py 'FV(0.5%/month, 30 years, -100 USD/week)'` prints
      `436775.6968964…` `USD` (weekly payment −434.8125 USD/month); the fixture of case 2
      stating `430506.4467654 USD` makes `--check` exit 1 naming `w` and both values
- [x] `--check tests/builtins/` exits 0; an unsupported expression exits 1

### Task 4: A payment per a shorter period (B12)
**Files:**
- `src/functions.rs` (modified: `finance`)
- `SPEC.md` (modified: §13.2)
- `tests/builtins/finance.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**What to implement:** in `FV` and `PV`, a payment whose unit has time exponent −1 and a
rate with period `P`: when the payment's period `Q` is no longer than `P`, convert the
payment into the rate's period through `ops::value_in` (so `convention` warns for
calendar ↔ fixed) and use Excel's formula. Leave every other case's behaviour as today
(phase 2 defines them). Add to `finance.vx`:
`# ref closed-form = 15816.95 USD` / `saved = FV(6%/year, 10 years, -100 USD/month)  # => 15,816.95 USD`
and `# ref closed-form = 8832.10 USD` / `pv_monthly = PV(6%/year, 10 years, -100 USD/month)  # => 8,832.10 USD`.

**SPEC §13.2**: add after the "Results" bullet:

> - **A payment per time** (`pmt` of `FV` and `PV`) whose period is shorter than the
>   rate's is converted into the rate's period: the payments made during a period are
>   summed and earn interest from the period's end. `FV(6%/year, 10 years,
>   -100 USD/month)` is Excel's `FV(6%, 10, -1200)`: `15,816.95 USD`. Converting between
>   calendar and fixed time warns `convention` ([§8.3](#83-units)).

and extend the isolated example with
`saved   = FV(6%/year, 10 years, -100 USD/month)            # => 15,816.95 USD`.

**Acceptance criteria:**
- [x] `vinex eval "FV(6%/year, 10 years, -100 USD/month)"` prints `15,816.95 USD`, exit 0,
      no warning — case 1 leaves `PENDING`
- [x] `vinex eval "PV(6%/year, 10 years, -100 USD/month)"` prints `8,832.10 USD`
- [x] `cargo run -q -- calc --check SPEC.md` passes; `oracle.py --check` passes

## Timings (release; Notes, not assertions)

No collection walk is added. Record `vinex calc tests/builtins/finance.vx` and
`cargo nextest run builtins` wall time.

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/` and the fuzz corpora
(`check --json`, `get` of every top-level name, `calc` to stdout). Expected class only:
`FV`/`PV` with a payment per a period shorter than the rate's (value ×12 or similar).
Everything else identical.

## Phase acceptance
- [x] cases 1 and 2 delivered (out of `PENDING`); every other case pending or already
      passing as recorded
- [x] full gate green on every commit (`git rebase --exec`)
- [x] SPEC §13.2 updated; `calc --check SPEC.md` passes
- [ ] adversarial review in `reviews/m3b-builtins/phase-01-thin-path.md`, blockers and
      should-fix resolved
- [x] differential run reported; user-visible deviations listed

## Notes (implementation)

### Task 1

- Cases that already pass on the base build (`eaf863b`), so are not in `PENDING`: **12, 22,
  25, 29, 36, 37, 39, 47**. Of the plan's "possibly" list, 22, 36 and 37 pass; 25 passes
  too (`MOD(10, 3 USD)` and `MOD(10 USD, 3 EUR)` are already `unit-mismatch`, `MOD(5, 0)`
  `div-zero`): it now guards those codes while phase 4 changes `MOD`'s plain divisor.
- Every pending case was run and fails for the reason its phase fixes (seen with
  `VINEX_BUILTINS_VERBOSE=1`); none fails on a test mistake.
- Case 46's script part asserts only exit 1 on `tests/mutants/`; phase 7 task 1 adds the
  fixture and the "names the new survivor, not the shifted one" checks.
- `cargo nextest run builtins` matches no test name (nextest filters on test names, not
  binaries): the focused run is `cargo nextest run --test builtins`.

### Task 2

- `finance.vx`'s `vinex-rule` case is `zero_periods = PMT(5%, 0, 100)  # => !domain`
  (§13.2 states it today), not the plan's `type_two`: `PMT(5%, 30, 100, 0, 2)` is
  `-5.9138` until phase 2 makes it `arg` (case 8), and its rule isn't in SPEC yet. Phase 2
  adds `type_two`.
- The Microsoft pages were fetched (2026-12-10): FV, PMT, PV and NPV print the values in
  the table above; each was recomputed with Python `fractions` from Excel's formulas.
  `closed-form` values: fractions where they are short, 10-place decimals otherwise
  (`fv_start`, `pv_doc`).
- The harness also: requires a `# docs <FUNCTION> https://support.microsoft.com/…` line
  for each `excel-doc` function; fails on a reference not directly followed by its
  declaration (a blank line between, or at the end of the file); compares an inexact
  value (JSON `fraction` null) through its JSON `value`; accepts `calc --check` exit 3
  (stale, no errors), reporting the `changes`.
- Unit tests of the harness: `the_harness_*` in `tests/builtins.rs`.

### Task 3

- `python3 -I scripts/oracle.py '<expr>'` prints the fraction with its unit (when it is
  at most 200 characters) and a 13-place decimal with its unit; `!code` for an error;
  exit 1 with `unsupported expression: …` on stderr outside its subset.
- Beyond the phase-1 subset it already derives, from the signed-off design (§1.1, §1.6):
  `type` other than 0/1 → `!arg`; `type` 1 with a shorter payment period → `!arg`; a
  per-time payment with a plain rate → `!arg`; an amount with a time → `!arg`; mixed money
  currencies, or a plain non-zero beside a unit → `!unit-mismatch`; two other units
  (`km`, `m`, which vinex converts) → `unsupported` (review F3); an `NPV` value per a longer
  period → `!arg`. A payment per a **longer** period and non-whole period counts are
  `unsupported` until phase 2. `(1 + r)^n` past 100,000 periods is `unsupported`
  (exact powers that large take minutes).
- The tests find the interpreter by running `python3`, then `python`, with
  `-I -c "import sys; sys.exit(sys.version_info < (3, 8))"`: a `python3` that is the
  Windows Store alias fails that and is skipped. No interpreter fails the case. No
  `actions/setup-python` step: every GitHub runner has a Python 3 on PATH (`python` on
  Windows), and the CI `oracle` step runs on Linux only.
- Unit tests: `the_oracle_*` in `tests/builtins.rs` (they run the script).

### Task 4

- `Evaluator::payment_per_period` converts a `FV`/`PV` payment whose unit has one time
  unit, at exponent −1, no longer than the rate's period, into the rate's period with
  `ops::value_in` (so calendar ↔ fixed warns `convention`). Everything else is as before.
- **Case 3 is delivered too** (out of `PENDING`): its three lines are this rule —
  `PV(6%/year, 10 years, -100 USD/month)` is `8,832.10 USD`, the `to %/month` line already
  agreed, and `FV(0.5%/month, 30 years, -100 USD/week)` is now `436,775.70 USD` with one
  `convention` warning (it was `100,451.50 USD`).
- The harness now reports a reference not followed by its declaration at the line of the
  block's first reference (it gave the next line's), and has its own test for a reference
  at the end of the file (`finance.vx` grew past the old fixture).

### Timings (release, aarch64-apple-darwin, 10-core laptop)

- `vinex calc tests/builtins/finance.vx`: 3.7 ms (median of 20).
- `cargo nextest run --test builtins`: 2.4 s for 16 tests (the 48-case acceptance test
  about 2.2 s, pending cases included); wall 2.7 s with an up-to-date build.
- `scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every case within
  its limit (47.6 s).
- No collection walk was added: the conversion is one per call.

### Differential (eaf863b vs phase build, release)

`check --json`, `get --json` of every top-level name (up to 200 per file), `calc` (stdout
and the file after) on SPEC.md, README.md and `examples/pricing.vx`, and on the 2,025
fuzz-corpus files that mention `FV`, `PV`, `PMT` or `NPV` (66,365 scanned; the expression
corpora also through `eval --json`). The only difference: SPEC.md's new `saved` line (old
build: stale, `1,318.08 USD`). By hand, the changed class is exactly `FV`/`PV` with a
payment per a shorter time than the rate's period: `PV(6%/year, 10 years,
-100 USD/month, 1000 USD)` 177.61 → 8,273.71 USD; `FV(6%/year, 10, -100 USD/day)`
1,318.08 → 481,418.65 USD (warns `convention`, agrees with the oracle);
`FV(6%/year, 10, -100 kg/month)` 1,318.0795 → 15,816.9539 kg;
`FV(6%/year, 10, -100 month^-1)` 1,318.0795 → 15,816.9539. Unchanged: plain and amount
payments, longer periods (`-12000 USD/year` with `%/month`), equal periods, `month^2`,
plain rates, `PMT`.

### Deviations

User-visible:
- Case 3 (planned for phase 2) is delivered here: `PV` with a shorter-period payment and
  `FV` with `-100 USD/week` and a `%/month` rate follow the shorter-period rule now.
- `FV`/`PV` with a shorter-period payment and a `type` other than 0
  (`FV(6%/year, 10 years, -100 USD/month, 0 USD, 1)`) is already the design's `arg`
  ("payments at the start of each month need a monthly rate", hint "give the rate the
  payment's period: `6%/year to %/month`"), from phase 2 (review F2). With a plain `0`
  pv it is still `unit-mismatch`, as before, until phase 2's money rule. Case 5 stays
  pending (its other lines are phase 2's).

Internal:
- `finance.vx`'s `vinex-rule` case is `zero_periods` (§13.2), not `type_two` (phase 2).
- Focused runs use `cargo nextest run --test builtins` (the plan's `builtins` filter
  matches no test name).
- Case 46's script assertion is exit 1 only, until phase 7 adds the fixture.

