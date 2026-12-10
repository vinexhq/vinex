# Phase 2: Finance with units

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phase 1 delivered the E2E test `tests/builtins.rs` (cases in a `PENDING` list), the
characterisation harness over `tests/builtins/*.vx`, `scripts/oracle.py` (closed forms of
`FV`, `PV`, `PMT`, `NPV`, computed from each expression as written, units included) and
the rule for a payment per a period **shorter** than the rate's
(`FV(6%/year, 10 years, -100 USD/month)` → `15,816.95 USD`).

This phase finishes finance (`FV`, `PV`, `PMT`, `NPV`): the period model in both
directions, `type` with a converted payment, units by dimension, one money unit with no
implicit currency conversion, zero rates, `NPV` values per time, the `convention` trigger
for payments; and it splits the built-in dispatch by group and adds the `cargo-mutants`
configuration so this and later reviews can run per-group mutants.

Audit findings: B-S1 (nonsense result units), B-S2 (`fv = 0` with a currency), B-S3
(`type` not a 0/1 flag), N1 (currencies converted through declared rates). Today:
`FV(6%/year, 10 years, -100)` → `1,318.0795 years`; `FV(0.5%/month, 12 months, -100 USD)`
→ `1,233.56 USD*month`; `PMT(0.5%/month, 360 months, 300000 USD, 0, 1)` →
`unit-mismatch: cannot convert a plain number to USD`; `PMT(5%, 30, 100, 0, 2)` →
`-5.9138`; with `rate EUR = 1.1 USD`, `PMT(5%, 10, 100 USD, 10 EUR)` → `-13.83 USD`;
`NPV(5%/month, 100 USD/month)` → `95.24 USD/month`;
`FV(0.5%/month, 30 years, -12000 USD/year)` → `12,054,180.51 USD`.

**Depends on:** phase 1 (harness, oracle, `PENDING`, the shorter-period rule).

## Rules

- `CLAUDE.md` and `.claude/rules/` apply: strict TDD, one test at a time.
- **Each TDD cycle**: `cargo nextest run <filter>` (`builtins`, `functions::tests`, …).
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
- SPEC in the same phase. No panics on user input. Remove each delivered case from
  `PENDING` in the commit that delivers it.
- **N × M timing rule** (`policies.md`): code that walks a collection is timed on many
  readers of one large value (10,000 cells reading a 1,000,000-item list or a whole
  column), not only one large value read once; per-item work counts towards
  `--max-steps`. Timings are Notes (release), never assertions.
- **Characterisation "seen failing"**: cases for code the phase doesn't change are shown
  to bite through mutation: `cargo mutants -f src/functions.rs --re 'finance'
  --test-tool nextest` after task 1; survivors are review findings.
- List user-visible deviations at the end of the phase.

## The rules this phase implements (SPEC §13.2, final text)

Replace SPEC §13.2 with the following (keep the anchors; `[§8.3]` etc. are links as in the
rest of the spec):

> ### 13.2 Finance functions and units
>
> - **Rate arguments** are either dimensionless (a rate per period, Excel style) or a
>   percent per time (`6%/year`, `0.5%/month`). The rate's time unit is **the period**:
>   interest is added at the end of each period.
> - When the rate has a period, a **period-count argument** (`nper`) may be a time
>   quantity, converted to the rate's period (`30 years` with a `%/month` rate is `360`).
>   A plain number is a count of periods. A time quantity with a dimensionless rate
>   (`PMT(0.5%, 30 years, loan)`) is an `arg` error with the hint "give the rate a
>   period: `0.5%/month`".
> - **Amounts and values per time.** Let *time exponent* be the exponent of time in a
>   unit. An **amount** has time exponent 0 (a currency, a plain number, `kg`,
>   `USD/seat`); a value **per time** has −1 (`USD/month`). `pv` and `fv` are amounts
>   (`PMT(0.5%/month, 360, 300000 USD/month)` is `arg`, hint "an amount has no period:
>   write `300000 USD`"). `pmt` and the values of `NPV` are amounts (one per period) or
>   per time; any other time exponent is `arg`. A value per time with a dimensionless rate
>   is `arg` ("give the rate a period: `5%/month`").
> - **One unit of money.** The money of one call (`pv`, `fv`, `pmt` without its period,
>   every `NPV` value) has one unit, of any dimension: compatible units convert to the
>   first one given; currencies never convert ([§8.5](#85-currencies)), so
>   `PMT(5%, 10, 100 USD, 10 EUR)` is `unit-mismatch` even with a declared rate (hint
>   "convert one of them with `to USD` first"). A plain `0` goes with any unit; another
>   plain number beside a quantity is `unit-mismatch` (`PMT(5%, 10, 100 USD, 10)`: hint
>   "write `10 USD`").
> - **A payment per time** whose period `Q` differs from the rate's period `P`. A payment
>   earns interest from the first period end at or after it is paid:
>   - `Q` shorter than `P` (monthly payments, yearly rate): the payments made during a
>     period are summed and earn from the period's end, which is converting the payment's
>     unit: `FV(6%/year, 10 years, -100 USD/month)` is Excel's `FV(6%, 10, -1200)`,
>     `15,816.95 USD`. `type` must be 0: with every payment earning from its period's
>     end, `type` 1 would give the same value and silently be ignored, so it is `arg`
>     with the hint "give the rate the payment's period: `6%/year to %/month`".
>   - `Q` longer than `P` (yearly payments, monthly rate): each payment earns from the end
>     of its own period. With `k = Q/P` periods per payment, `n` periods and `N = n/k`
>     payments, Excel's formula applies at the rate per payment period
>     `R = (1 + r)^k − 1`:
>     `FV = −(pv·(1 + r)^n + pmt·(1 + R·type)·((1 + r)^n − 1) / R)`,
>     `PV = −(fv + pmt·(1 + R·type)·((1 + r)^n − 1) / R) / (1 + r)^n`.
>     `k` and `N` must be whole numbers, else `arg` ("30.5 years is not a whole number of
>     yearly payments"; "a month is not a whole number of weeks").
>   - `Q` equal to `P`: Excel's formula unchanged.
>   - **When `R = 0`** (a zero rate, or −200% with an even `k`) each payment is added:
>     `FV = −(pv·(1 + r)^n + pmt·N)`, `PV = −(fv + pmt·N) / (1 + r)^n`; `type` makes no
>     difference. `FV(0%/month, 30 years, -12000 USD/year)` is `360,000 USD`.
>   - The values of `NPV` are each one period's cash flow: a value per a period shorter
>     than or equal to the rate's is converted to the rate's period
>     (`NPV(5%/month, 100 USD/month)` is `95.24 USD`); a longer period is `arg`.
> - **`type`** (the payment timing) is `0` (end of period) or `1` (start); anything else
>   is `arg` "the payment timing must be 0 (end of period) or 1 (start of period),
>   found 2".
> - **Results.** `FV`, `PV` and `NPV` are amounts in the money unit (`USD`, `USD/seat`,
>   `kg`, plain). `PMT` (and `IPMT`, `PPMT`) is the money unit per period when the rate
>   has one (`USD/month`; `month^-1` for plain money) and the unit alone otherwise. Excel's
>   sign convention is kept (payments are negative).
> - `IRR` returns a dimensionless per-period rate; `XIRR` returns `%/year`.
> - **Zero periods and zero divisors.** *(unchanged text)*
> - Converting a rate between periods with `to` *(unchanged text)*.
>
> ```vinex isolated
> # vinex 0.1
> loan    = 300_000 USD
> payment = PMT(6%/year to %/month, 30 years, loan)          # => -1,798.65 USD/month
> due     = PMT(0.5%/month, 360 months, loan, 0, 1)          # => -1,789.70 USD/month
> saved   = FV(6%/year, 10 years, -100 USD/month)            # => 15,816.95 USD
> monthly = FV(6%/year to %/month, 10 years, -100 USD/month) # => 16,387.93 USD
> yearly  = FV(0.5%/month, 30 years, -12000 USD/year)        # => 977,189.38 USD
> ```

**SPEC §8.3 rule 6**: in the list of conversions that count, replace "finance period
arguments (`PMT(0.5%/month, 52 weeks, 1000 USD)`)" with "finance period arguments,
payments and `NPV` values (`PMT(0.5%/month, 52 weeks, 1000 USD)`,
`FV(0.5%/month, 30 years, -100 USD/week)`)".

**SPEC §12.1**: `arg` gains the finance timing, period and amount rules (one line each in
the code's description, wording as above).

### Verified values (Python `fractions`)

| Expression | Value | Display |
|------------|-------|---------|
| `FV(0.5%/month, 30 years, -12000 USD/year)` | 977,189.3769443082… (exact; 804-digit numerator, 798-digit denominator); equals `Σ 12000·1.005^(360−12j)`, j = 1…30 | `977,189.38 USD` |
| the same, `type` 1 | 1,037,460.2794915… | `1,037,460.28 USD` |
| `PV(0.5%/month, 30 years, -12000 USD/year)` | 162,254.4082064… | `162,254.41 USD` |
| `FV(0.5%/month, 1 year, -1200 USD/year)` | 1,200 | `1,200 USD` |
| `FV(0.5%/month, 30 years, -100 USD/week)` | payment −434.8125 USD/month (week → month: 30.436875/7); 436,775.6968964… | `436,775.70 USD`, one `convention` |
| `FV(0%/month, 30 years, -12000 USD/year)` | 360,000 (not 4,320,000) | `360,000 USD` |
| `PV(6%/year, 10 years, -100 USD/month)` | Excel `PV(6%, 10, -1200)` | `8,832.10 USD` |
| `FV(6%/year to %/month, 10 years, -100 USD/month)` | | `16,387.93 USD` |
| `FV(5%, 10, -100)` | 1,257.7892536… | `FV(5%, 10, -100 kg)` → `1,257.7893 kg` |
| `PMT(5%, 10, 100)` | −12.950457… | `PMT(5%, 10, 100 USD/seat)` → `-12.95 USD/seat` |
| `PMT(5%, 30, 100, 0, 1)` | | `-6.1954` |

Draft 1 of the design converted the longer direction too, which gives 1,004,515.04 USD
(2.8% too much): don't.

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 3 | `PV(6%/year, 10 years, -100 USD/month)`; `FV(6%/year to %/month, 10 years, -100 USD/month)`; `FV(0.5%/month, 30 years, -100 USD/week) --json` | `8,832.10 USD`; `16,387.93 USD`; display `436,775.70 USD` with exactly one `convention` warning |
| 4 | `FV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 1 year, -1200 USD/year)`; `FV(0.5%/month, 30 years, -12000 USD/year, 0, 1)`; `PV(0.5%/month, 30 years, -12000 USD/year)`; `FV(0.5%/month, 360, -12000 USD/year)` | `977,189.38 USD`; `1,200 USD`; `1,037,460.28 USD`; `162,254.41 USD`; `977,189.38 USD` |
| 4a | `FV(0%/month, 30 years, -12000 USD/year)`; the same with `, 0, 1`; `PV(0%/month, 30 years, -12000 USD/year)`; `FV(0%, 10, -100)` | `360,000 USD` ×3; `1,000` |
| 5 | `FV(0.5%/month, 30.5 years, -12000 USD/year)`; `FV(1%/week, 1 year, -100 USD/month)`; `FV(6%/year, 10 years, -100 USD/month, 0, 1)` | `arg` ×3; the third's hint contains `6%/year to %/month` |
| 6 | `FV(6%/year, 10 years, -100)`; `FV(0.5%/month, 12 months, -100 USD)`; `PMT(0.5%/month, 360, 300000)` | `1,318.0795`; `1,233.56 USD`; `-1,798.6516 month^-1` |
| 7 | `PMT(0.5%/month, 360 months, 300000 USD, 0, 1)`; `PMT(6%/year to %/month, 30 years, 300000 USD) --json` | `-1,789.70 USD/month`; display `-1,798.65 USD/month`, `warnings` `[]` |
| 8 | `PMT(5%, 30, 100, 0, 2)`; `PMT(5%, 30, 100, 0, 1)` | `arg` "the payment timing must be 0 (end of period) or 1 (start of period), found 2"; `-6.1954` |
| 9 | `PMT(0.5%/month, 360, 300000 USD/month)`; `FV(5%, 10, -100 USD/month)`; file `unit seat` / `x = PMT(5%, 10, 100 USD/seat)`; `FV(5%, 10, -100 kg)`; `FV(5%, 10, -100 USD/month^2)` | `arg`, hint contains `300000 USD`; `arg`, hint contains `5%/month`; `-12.95 USD/seat`; `1,257.7893 kg`; `arg` |
| 10 | file `rate EUR = 1.1 USD` / `a = PMT(5%, 10, 100 USD, 10 EUR)` / `b = PMT(5%, 10, 100 USD, 10)` / `c = PMT(5%, 10, 100 USD, 0)`; `get a b c` | `a`, `b` `unit-mismatch` (b's hint contains `10 USD`); `c = -12.95 USD`; exit 1 |
| 11 | `NPV(5%/month, 100 USD/month)`; `NPV(5%, 100 USD/month)`; `NPV(5%/month, 100 USD/year)` | `95.24 USD`; `arg` ×2 |
| 12 | `eval "FV(0.06/12, 10, -200, -500, 1)" --json`; `NPV(10%, -10000, 3000, 4200, 6800)`; `PV(0.08/12, 240, 500)`; `PMT(0.08/12, 10, 10000)` | `fraction` `"2643357055037623453414407/1024000000000000000000"`, display `2,581.4034`; `1,188.4434`; `-59,777.1459`; `-1,037.0321` |

Case 12 may already pass after phase 1; if so it is not in `PENDING` (phase 1 notes say).

## Characterisation (`tests/builtins/finance.vx`)

By the end of the phase the file has, for each of `FV`, `PV`, `PMT`, `NPV`: Microsoft's
documented examples (`excel-doc` + `closed-form`), every row of the verified-values table
above as a case with `# ref closed-form = <value> <unit>`, and every error rule as a case:
errors the oracle derives (`!arg` for a non-whole payment count, a non-whole period
ratio, `type` 1 with a shorter payment period, a per-time value with a plain rate, a
per-time `pv`/`fv`, a time exponent other than 0/−1, `NPV` with a longer period) carry
`# ref closed-form = !arg`; `unit-mismatch` cases (currency mix, plain non-zero with a
quantity) carry `# vinex-rule §13.2: …`; `type` 2 carries `# vinex-rule §13.6: Excel
treats a non-zero type as 1` (§13.6 is written in phase 6; until then cite §13.2).

## Tasks

### Task 1: Split the dispatch by group; mutants configuration
**Files:**
- `src/functions.rs` (modified)
- `.cargo/mutants.toml` (new)

**What to implement:** `Evaluator::builtin_inner` (one large `match` today) delegates to
one private method per group — `finance`, `text`, `maths`, `lookups`, `dates`, `logic` —
each holding its built-ins' arms (keep `builtin_inner` as the dispatcher). No behaviour
change. `.cargo/mutants.toml`:

```toml
# Mutation testing (M3b). Equivalent mutants are excluded below, each with its reason.
examine_globs = ["src/functions.rs", "src/ops.rs", "src/units.rs", "src/num.rs"]
test_tool = "nextest"
exclude_re = []
```

**Acceptance criteria:**
- [x] the full gate passes with no test changed
- [x] `cargo mutants --list -f src/functions.rs --re 'finance'` lists only mutants in the
      finance group's functions (record the count in Notes)

### Task 2: Amounts, per-time values, one money unit, `type`
**Files:**
- `src/functions.rs` (modified: `finance` and helpers)
- `SPEC.md` (modified: §13.2 bullets "Amounts and values per time", "One unit of money",
  "`type`", "Results"; §12.1)
- `tests/builtins/finance.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**What to implement:** classify each money argument by time exponent; `pv`/`fv` per time
→ `arg`; payment per time with a plain rate → `arg`; other exponents → `arg`. One money
unit: compatible units convert to the first given (through `ops::value_in`); currencies
never convert (check for two different currencies **before** conversion, since
`ops::convert` would use declared rates); plain `0` fits any unit; another plain number
beside a quantity → `unit-mismatch` with the `write \`10 USD\`` hint. `type` ∉ {0, 1} →
`arg`. Result units as specified.

**Acceptance criteria:**
- [x] cases 6, 7, 8, 9, 10 pass and leave `PENDING`
- [x] `vinex eval "PMT(5%, 10, 100 USD, 10 EUR)"` with a declared `rate EUR = 1.1 USD`
      is `unit-mismatch` (not `-13.83 USD`)

### Task 3: The longer payment period, zero rates, timing with a shorter period
**Files:**
- `src/functions.rs` (modified)
- `scripts/oracle.py` (modified: `Q > P`, `R = 0`, the `!arg` rules)
- `SPEC.md` (modified: §13.2 "A payment per time" in full)
- `tests/builtins/finance.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**What to implement:** `k = Q/P` and `N = n/k` (exact rationals; not whole → `arg` with
the messages above); `R = (1 + r)^k − 1` with `num::pow_int`; the `R = 0` branch tested
on `R` (not `r`); `type` 1 with `Q < P` → `arg` with the hint. The oracle derives the same
from the expression's units (independently written from the text above, not from the
Rust code).

**Acceptance criteria:**
- [x] cases 4, 4a, 5 pass and leave `PENDING`
- [x] `python3 scripts/oracle.py 'FV(0%/month, 30 years, -12000 USD/year)'` prints
      `360000` `USD`; `… 30.5 years …` prints `!arg`
- [x] `oracle.py --check tests/builtins/` passes with every row of the verified table

### Task 4: `NPV` values, the `convention` trigger, the isolated example
**Files:**
- `src/functions.rs` (modified)
- `SPEC.md` (modified: §13.2 `NPV` bullet and isolated example; §8.3 rule 6)
- `tests/builtins/finance.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**What to implement:** `NPV` values per time convert to the rate's period when not
longer, `arg` otherwise or with a plain rate; payment and `NPV` conversions go through
`ops::value_in` so calendar ↔ fixed warns `convention` once per formula and unit pair.

**Acceptance criteria:**
- [x] cases 3, 11, 12 pass and leave `PENDING`
- [x] `vinex eval "FV(0.5%/month, 30 years, -100 USD/week)" --json` has exactly one
      warning, code `convention`
- [x] `cargo run -q -- calc --check SPEC.md` passes with the new isolated block

## Timings (release; Notes, not assertions)

- `PMT(5%, 1000000, 100)`; `FV(0.5%/month, 1000000000, -12000 USD/year)` (`k = 12`, a
  10⁹-period power): a value or a `limit`/`resource` error, never a hang.
- **N × M:** 10,000 cells each `NPV(r, L)` with `L` a 100,000-item list: finishes or fails
  with `resource` under the default limits, never hangs; per-item work counted towards
  `--max-steps`.

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/`, `tests/builtins/` and the
fuzz corpora (`check --json`, `get` of every top-level name, `calc` to stdout). Expected
classes: the longer payment direction; finance result units (`years`, `USD*month`,
`/month^2`, `NPV`'s `/month` gone); new `arg` (timing, per-time amounts, per-time payment
with a plain rate, `type` 1 with a shorter payment period, non-whole payment counts,
`NPV` longer periods) and `unit-mismatch` (mixed currencies, a plain non-zero with a
quantity); `convention` warnings on payment conversions. Everything else identical; count
each class and list it in Notes.

## Phase acceptance
- [x] cases 3–12 and 4a delivered
- [x] full gate green on every commit (`git rebase --exec`)
- [x] SPEC §8.3 rule 6, §12.1, §13.2 updated; `calc --check SPEC.md` passes
- [x] per-group mutants (`--re 'finance'`) run; survivors listed in the review
- [ ] review in `reviews/m3b-builtins/phase-02-finance-units.md`, blockers and should-fix
      resolved; timings, differential and deviations reported

## Notes (implementation)

### Task 1

- `builtin_inner` checks the argument count, then asks each group in turn (`logic`,
  `maths`, `text`, `dates`, `finance`, `lookups`); a group returns `None` for a name that
  isn't its own. Aggregates, counts, `NUMBER` and `UNITOF` are in `maths`; `ROW`, `ROWS`,
  `FIRST`, `LAST` in `lookups`.
- The finance helpers are named for their group so `--re 'finance'` selects them:
  `finance_rate`, `finance_periods`, `finance_payment`, `finance_annuity` (PMT, PV, FV),
  `finance_div_zero`.
- `cargo mutants --list -f src/functions.rs --re 'finance'`: 53 mutants, every one in
  `finance`, `finance_annuity`, `finance_payment`, `finance_periods`, `finance_rate` or
  `finance_div_zero`.

### Task 2

- Unit tests in `functions::tests` (`eval_in` evaluates an expression in a document and
  shows an error as `!code: message (hint: …)`, then any `convention` warning).
- Messages, from the design's surface (§1.1): "the present value must be an amount, found
  USD/month" (hint "an amount has no period: write `300000 USD`"); "a payment per time
  needs a rate with a period" (hint "give the rate a period: `5%/month`", the rate shown
  as a percent whatever it was written as); "the payment must be an amount or an amount
  per time, found USD/month^2"; "the future value is a plain number, the present value is
  in USD" (hint "write `10 USD`"); "PMT cannot mix USD and EUR" (hint "convert one of them
  with `to USD` first", only when the units differ by a currency alone and a rate is
  declared between them, review S3; `kg` and `USD`, or `USD/seat` and `USD`, have no
  hint). "an amount has no period" is hinted only for a value per a period (S3).
  `a_finance_hint_pasted_gives_a_value` pastes each hint where it points. Arguments are named the payment, the present value, the future value.
- *Time exponent* is read from the unit's dimensions, as the design says (review S2;
  first written from the unit's time units, which made `kWh` an amount and `kW*h` an
  `arg`). Energy has −2, so both are `arg`. A value per time names its period, the one
  time unit it is written per; `W/kJ`, per time but per no time unit, is `arg` "… is per
  time but names no period".
- Two units of the same dimensions convert (`ops::value_in`); different dimensions are a
  mismatch without converting, so a declared rate is never used (each currency is its own
  dimension).
- `type` is read as a number: dimensionless and equal to 0 or 1, else `arg` ("found
  1 USD" for a quantity, which was `unit-mismatch`). Excel mode reads it the same way
  until phase 6 writes §13.6.
- `finance.vx` gained the task's rows (amount results, `month^-1`, the plain `0`,
  `type` 1 and 2, the `!arg` rules, the two `unit-mismatch` rules). `rate EUR = 1.1 USD`
  sits near the end, so the harness tests' line numbers are unchanged. The `USD/seat`
  and `USD/month^2` rows wait for task 3's oracle (it reads neither yet); the time
  exponent rule is tested with `-100 years` meanwhile.

### Task 3

- `finance_payment` returns the payment and `k`; `finance_annuity` computes `R` with
  `num::pow_int` (exact when it can be) and tests `R`, not `r`, for the no-growth branch
  (`N = n/k` payments added). `PMT` is unchanged (`k` = 1).
- Messages: "a month is not a whole number of weeks" (the payment's unit, then the rate's
  period in the plural); "30.5 years is not a whole number of yearly payments" (the
  period count as written, or `366 months` for a plain count; "yearly", "monthly",
  "weekly", "daily", "hourly", else "payments per quarter").
- Counting the rate's periods in a longer payment converts calendar into fixed time when
  the two differ (`FV(0%/s, 2629746, -1 USD/month)`, `k` whole): it warns `convention`
  once, like the shorter direction. (A calendar and a fixed unit seldom divide: a year or
  a month in seconds or milliseconds do.)
- The oracle, written from §13.2's text: `payment` returns the payment and `k` (`!arg`
  when `k` or `N` isn't whole), `annuity` the payments' part at `R` (`N` payments when
  `R = 0`); NPV still raises `!arg` for a longer period. It also reads exponents
  (`USD/month^2`, `month^-1`) and a file's `unit seat` lines (opaque units, as `kg`).
  New oracle tests: `the_oracle_computes_a_payment_per_a_longer_period` (against the sum
  of the 30 payments, computed in the test), `the_oracle_adds_each_payment_when_nothing_grows`,
  `the_oracle_refuses_partial_payments`, `the_oracle_reads_exponents_and_declared_units`.
- `finance.vx` has every row of the verified table (`fv_kg` stands for `FV(5%, 10, -100)`
  too), the `-12000 USD/year` lines with a count and with `type` 1, and the `!arg` rows
  for a partial year, a month that isn't whole weeks and `USD/month^2`.

### Task 4

- Cases 3 and 12 were already out of `PENDING` (phase 1); case 11 leaves it here.
- `NPV` reads its values through `finance_payment` (no period count: a value per a longer
  period is `arg`, "an NPV value is one month's cash flow, found USD/year") and the same
  money rule (values named "value 1", "value 2": "value 2 is a plain number, value 1 is
  in USD", hint "write `121 USD`").
- **`NPV` no longer computes a power per value** (`num::discounted_sum`, also a 5th file
  of the task: `src/num.rs`). Before, each value was discounted by its own
  `pow_int(1 + r, i)`: 14 µs a value at a rate like 0.001%, 1.4 s per 100,000-value call,
  so the plan's N × M shape (10,000 cells) would have run about 4 hours under the default
  limits (each value is one step; 10⁹ steps are within the 10¹⁰ default). Now Horner's
  rule from the last value: exact while every value is and `(1 + r)^n` and the sum stay
  within the 1,000-digit bound (the same exactness as before), otherwise
  34 + ⌈log10 n⌉ + 10 working digits rounded to 34 (the power's own guarantee: an error
  below 10⁻³⁰ of the largest partial sum, not of a result that cancellation makes
  small). SPEC §8.1 says so. After review N1, an inexact value no longer forces the
  decimal path: the exact path is taken whenever it fits, and rounded to 34 digits.
- Consequences (user-visible): a long series at a positive rate whose discount passes
  10⁻¹⁰⁰⁰⁰ is now a value, its tail too small to count (`NPV(1000%, t.v)` over 10,000
  ones is `0.1`; it was `limit`, "beyond 10^10000"); a negative rate whose terms pass
  10¹⁰⁰⁰⁰ is `limit` "beyond 10^10000" (it said "below 10^-10000"). Inexact results may
  differ from the old ones past the 30th digit.
- A list's values are classified and converted once per unit (the last unit's factor is
  kept), so a 100,000-value list per week costs one conversion and one `convention`
  note, not 100,000.

### Timings (release, aarch64-apple-darwin, 10-core laptop)

- `PMT(5%, 1000000, 100)`: `limit` (beyond 10^10000), 0.03 s.
  `FV(0.5%/month, 1000000000, -12000 USD/year)`: `arg` ("1,000,000,000 months is not a
  whole number of yearly payments"), 0.03 s; with `1200000000` (N whole): `limit`,
  0.03 s; `FV(0%/month, 1200000000, -12000 USD/year)`: `1,200,000,000,000 USD`, instant.
  `FV(1%/ms, 1 year, -1 USD/year)` (`k` = 31,556,952,000): `limit`, 0.03 s;
  `FV(0.0000001%/ms, 12 months, -1 USD/month)`: a value, 0.03 s.
- **N × M**, 10,000 cells each `NPV(i * 0.001%, big.v)` over a 100,000-row column:
  **549 s**, finishes under the default limits (10⁹ steps of the 10¹⁰ allowed). There is
  no cache of built-in calls (only the evaluator's memo of each name), so identical
  calls cost the same: 200 cells of the same `NPV(0.001%, big.v)` take 10.8 s, 54 ms
  each (review S5), and 10,000 of them would also take about 9 minutes. `SUM` is in the
  same N × M class (21 ms a call).
- **Follow-up (future evaluator work, out of this phase's scope):** memoise pure
  built-in calls on identical arguments, or hoist invariant subexpressions out of
  computed columns, so `share = cash / NPV(5%, flows.v)` (or `/ SUM(flows.v)`) in a
  10,000-row table computes the call once. It is a general evaluator feature, not an
  `NPV` fix, and belongs in the roadmap. Before task 4 it was 1.43 s a call
  (100 cells: 143 s at `771b437`), about 4 hours for the 10,000. Now 59 ms a call
  (100 cells: 5.9 s); the same shape with `SUM(big.v, i)` takes 20 ms a call.
  Values per week (`v: USD/week`, a `%/month` rate): 105 ms a call (100 cells: 10.5 s;
  `771b437`: 158.5 s). One reader of 100,000 `USD/week` values: 0.6 s (1.7 s before).
- `scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every case
  within its limit (50 s).

### Mutants (`cargo mutants -f src/functions.rs --re 'finance' --test-tool nextest`)

- At `608370b` (task 1, the code before this phase's behaviour): 53 mutants, 34 caught,
  4 unviable, **15 missed**: `NPV`'s range-error direction (`base > 1` → `==`, `<`,
  `>=`) and its `exact` field; `finance_rate`'s time guard → `true` (`5%/kg` taken as a
  period); `finance_payment`'s `||` → `&&` and `ratio > 1` → `==`/`>=` (code since
  rewritten); the `year`/`week`/`day`/`h` arms of the start-of-period message (only
  `month` is tested); `1 + r` → `1 - r`/`1 * r` in the non-integer power (no fractional
  `nper` is tested); `delete -` in `PMT`'s zero-rate branch (no zero-rate `PMT` is
  tested). For the review.
- At `692cc33` (task 4): 89 mutants, 66 caught, 6 unviable, **17 missed**:
  `finance_rate`'s time guard → `true` (as before); the `month`/`week`/`day`/`h` arms of
  "payments at the start of each …" and the `year`/`week`/`day`/`h` arms of "… is not a
  whole number of yearly payments" (only one adjective of each is tested);
  `finance_money`'s `v` and `unit` fields of the converted `Num` (only told apart by a
  per-time payment in a unit compatible with, but not equal to, the first one's);
  `finance_npv`'s `v.exact && f_exact` → `||` and the cache's `!v.unit.is_none()` →
  `v.unit.is_none()` (the cache result is the same; no test reads `exact` there); the
  non-integer power's `1 + r` (`+` → `-`, `*`); `finance_annuity`'s `q_exact && r_exact`
  → `||` (no test checks an inexact `R`'s `exact`); `PMT`'s zero-rate `delete -`. For
  the review.
- After the review fixes (S4), at the fix commits: 98 mutants, 83 caught, 7 unviable,
  8 missed. Tests now pin the zero-rate `PMT`, the rate's time guard, `NPV` values
  converted to the first value's unit, an inexact `NPV`'s `exact`, and a fractional
  period count (`FV(5%, 2.5, -100)`, which also kills `q_exact && r_exact` → `||`:
  `R` is exact there and `q` is not). The match guard of the `to` hint was redundant with
  its dimension check and is gone. The three left are equivalent and listed in
  `.cargo/mutants.toml`'s `exclude_re` with reasons: `ratio > 1` → `>=` (periods of one
  size return first) and the `NPV` cache's two guards (performance only).
- `num::discounted_sum` and the `SDec` helpers are in `src/num.rs`, outside the
  `finance` filter; their tests are `num::tests::a_short_discounted_sum_is_exact` and
  `a_long_discounted_sum_keeps_30_digits_of_its_largest_partial_sum` (renamed, review
  N1), and `a_short_discounted_sum_with_an_inexact_value_is_computed_exactly`.

### Differential (`771b437` vs phase build, release)

`calc - --json` (Markdown for SPEC.md and README.md) on SPEC.md, README.md,
`examples/pricing.vx`, `tests/builtins/finance.vx` and every fuzz-corpus file calling
`FV`, `PV`, `PMT` or `NPV` (66,365 scanned; the `eval`, `expr` and `lexer` corpora also
through `eval --json`): 1,567 runs, **12 differ**, each in an expected class:

- SPEC.md: the new example lines (`due` was `unit-mismatch`, `yearly` `12,054,180.51 USD`).
- `finance.vx`: the new rows (the old build: 24 stale results and the old errors).
- 10 fuzz expressions, all `PMT`:
  - a plain `0` present value beside a `USD` future value is now a value
    (`PMT(4.5%/12, 3,0, 200000 USD)` → `-66,417.29 USD`, was `unit-mismatch`): 2;
  - a plain non-zero present value beside a `USD` future value: `unit-mismatch` both
    times, the message now names them ("the present value is a plain number, the future
    value is in USD"): 4;
  - `type` with a unit (`00 USD`, `221615 USD`): `arg` "the payment timing must be 0 …,
    found 0 USD" (was `unit-mismatch`): 3;
  - `type` 30300 (plain): `arg` (was the value `-0.00000990099`): 1.
- README.md and `examples/` are identical.

Classes the corpora don't reach were checked by hand (each is a test here): the longer
payment direction (`FV(0.5%/month, 30 years, -12000 USD/year)` 12,054,180.51 →
977,189.38 USD), result units (`years`, `USD*month`, `NPV`'s `/month` gone), per-time
amounts, the plain-rate and other-exponent `arg`s, mixed currencies (`-13.83 USD` →
`unit-mismatch`), `NPV` longer periods, and long `NPV` series (`limit` → a value).

### Deviations

User-visible:
- `type` must be dimensionless and 0 or 1: a quantity (`0 USD`) is `arg` "the payment
  timing must be 0 (end of period) or 1 (start of period), found 0 USD" (it was
  `unit-mismatch`). Excel mode reads `type` the same way (`arg` for 2) until phase 6
  writes §13.6's "non-zero is 1".
- `NPV` sums by Horner's rule (task 4): a long series at a positive rate whose discount
  passes 10⁻¹⁰⁰⁰⁰ is a value (it was `limit`); a negative rate whose terms pass 10¹⁰⁰⁰⁰
  says "beyond 10^10000" (it said "below 10^-10000"); inexact results may differ past
  the 30th digit. SPEC §8.1 says how `NPV` computes.
- Messages the plan left open: "the payment must be an amount or an amount per time,
  found USD/month^2"; "an NPV value is one month's cash flow, found USD/year"; "an NPV
  value per time needs a rate with a period"; "value 2 is a plain number, value 1 is in
  USD"; "FV cannot mix kg and USD" (no hint: the `to` hint is given only when the units
  differ by a currency alone and a rate is declared, review S3); "366 months is not a
  whole number of yearly payments" for a plain count.
- After the review (S2): the time exponent is read from dimensions, as the design says,
  so an energy amount (`kWh`, `kW*h`) is `arg` in every finance argument (`kWh` was an
  amount); a value per time per no time unit (`W/kJ`) is `arg` "… is per time but names
  no period". (S1) Periods of one size are one period whatever their names.
- After the review (N2): a time count with a plain rate hints the user's rate per the
  count's unit (`PMT(1/3, 30 years, 1000)`: `33.33%/year`), not a fixed `0.5%/month`;
  hints show numbers as displayed, ungrouped (N2), and name time units in words (N3).

### Follow-ups

- **Closed forms out of range where the value is small** (review N4, pre-existing):
  `PV(5%, 1000000, -100)` is `limit` "beyond 10^10000" though the value is 2,000, and
  `FV(-0.5%/month, 1.2e9, -1 USD/year)` is `limit` "below 10^-10000" though it is about
  17.13 USD. The fix takes each formula's limit form when `(1 + r)^n` is out of range
  (`1/q` → 0 for `PV` and `PMT` above it, `q` → 0 for `FV` and `PMT` below it), but must
  keep `limit` where the limit itself is out of range (a zero payment's `FV` below it),
  for `PMT`, `PV` and `FV` each, with `exact` false. Not cheap enough for this fix round;
  a later phase or the M8 numerics work.
- **Memoising pure built-in calls** (review S5): see Timings.
- Counting a longer payment's periods between calendar and fixed time (`k` whole, e.g.
  `USD/month` with a `%/s` rate) warns `convention`, as §8.3 rule 6's "payments" reads.

Internal:
- Task 4 changed a fifth file, `src/num.rs` (`discounted_sum`).
- Unit tests live in `functions::tests` (the plan's filter); `tests/builtins.rs` gained
  four `the_oracle_*` tests (task 3).
- The oracle reads exponents and a file's `unit X` lines (needed for the verified
  table's `USD/seat` and the `USD/month^2` rule).
