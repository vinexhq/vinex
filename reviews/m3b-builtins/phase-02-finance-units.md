# Phase 2: Finance with units

- **Reviewer:** Claude Opus 5.5, fresh-context adversarial reviewer (not the author)
- **Commits:** 771b437..0fbfa99 (608370b, 56f2a80, 6d76236, 692cc33, 0fbfa99)
- **Date:** 2026-12-10

## Changes
- `src/functions.rs` (modified: dispatch split into `logic`, `maths`, `text`, `dates`,
  `finance`, `lookups`; `finance_*` helpers; `finance_npv`, `finance_annuity`)
- `src/num.rs` (modified: `discounted_sum`, `SDec`)
- `SPEC.md` (modified: §8.1 rule 2, §8.3 rule 6, §12.1 `arg`, §13.2, isolated example)
- `scripts/oracle.py` (modified: exponents, declared units, `Q > P`, `R = 0`)
- `tests/builtins.rs` (modified: `PENDING`, four `the_oracle_*` tests)
- `tests/builtins/finance.vx` (modified)
- `.cargo/mutants.toml` (new)
- `plans/m3b-builtins/phase-02-finance-units.md` (modified: ticks, notes)

## Gates
- [x] At 0fbfa99: `cargo nextest run` (540/540), `cargo clippy --all-targets -- -D warnings`,
      `cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`,
      `python3 -I scripts/oracle.py --check tests/builtins/`: all pass.
- [x] Each commit, checked in a temporary worktree: 608370b (513 tests), 56f2a80 (523),
      6d76236 (533), 692cc33 (540). nextest, clippy, fmt, `calc --check SPEC.md` and the
      oracle pass on every one. (The Windows clippy target was not run.)
- [x] JSON: `eval --json` of 10 finance calls (values, `arg`, `unit-mismatch`, `limit`,
      `convention`), `check --json` and `get --json` of a file with finance errors validate
      against `schema/v1.json` (`jsonschema` 4.26).

## Checklist
- [x] Delivers what the phase file asks for: cases 3–12 and 4a out of `PENDING`; §13.2,
      §8.3 rule 6, §12.1 written as planned.
- [ ] TDD compliance: four surviving mutants are untested behaviour (S4).
- [ ] Matches SPEC.md and the signed-off design: "`Q` equal to `P`" is decided by unit
      name, not size (S1). The time exponent is read from unit names, not by dimension as
      the design says, and this is not listed as a deviation (S2).
- [x] Edge cases: zero, negative and −200 % rates, −100 %, negative and huge counts
      (`1.2e30`), non-whole `k` and `N`, `month^-1`, `USD/month^2`, declared units, mixed
      currencies, a plain `0`, lists of per-week values. Recomputed with Python `fractions`
      by direct sums of each payment, not with the closed forms or `oracle.py`.
- [ ] Errors: codes are right. Some hints are misleading (S3), and a few messages read
      badly (N3).
- [x] No panics: 1,500 random `FV`/`PV`/`PMT`/`NPV` calls over strange rates, counts,
      units and timings. Exit codes were only 0 and 1, JSON always parsed, and each call
      took under 2 s. `NPV` per-value work counts towards `--max-steps`
      (`--max-steps 50000` on a 100,000-row `NPV` is `resource`).

### Independently verified (Python `fractions`, payment by payment)
`FV(0.5%/month, 30 years, -12000 USD/year)` 977,189.376944 (type 1: 1,037,460.279491;
with `1000 USD` pv and type 1: 1,031,437.704279); `PV(…)` 162,254.408206 (type 1:
172,261.905070; `1000 USD` fv: 172,095.863142); `FV(-0.5%/month, 30 years, -12000
USD/year)` 171,734.0048; `FV(-100%/month, 24 months, -100 USD/year)` 100;
`FV(-200%/month, 24 months, -100 USD/year[, 50 USD, 1])` 200 / 150;
`FV(0.5%/month, 30 years, -100 USD/week)` 436,775.696896; `NPV(5%/month, 100 USD/week,
200 USD/week)` 1,202.8827; `NPV(5%/year, 100 USD/month, 100 USD/day)` 34,271.4286;
`NPV(5%/month, 1 t, 100 kg/week)` 1.346769 t; with `unit quarter = 3 months`,
`FV(1%/quarter, 2 years, -100 USD/year)` and `FV(1%/month, 2 years, -100 USD/quarter,
0, 1)`. vinex agrees with all of them.

`NPV` against a 300-digit `decimal` Horner sum, on random series built so the result is
near zero (cancellation of 6–7 digits): n = 2,000 at 0.001 %, 50,000 at 0.03 %,
50,000 at −0.002 %, 100,000 at −0.001 %, 300 at 7 %, 150 at 5 %, 3,500 at −150 %, −250 %
and −199.9 %. Every one agrees to 33–34 digits. The exact cases are flagged exact.

### Dispatch split (task 1)
2,754 calls covering every non-finance built-in, with 0–4 arguments drawn from 26 values
(numbers, text, units, dates, booleans, tables, rows, columns, errors, `1e400`) plus an
unknown name, run through `eval --json -f` against the 771b437 build: **identical**,
outputs and exit codes. An `excel` table that calls `AND`, `SUM`, `NOT`, `TEXT`, `LEN`,
`MAX`, `COUNTBLANK`, `ROW`, `NPV` and `PMT` on blanks and text also recomputes the same.
README.md and `examples/pricing.vx` give the same `check --json`. No behaviour change
found.

### Oracle independence
`oracle.py`'s `payment`/`annuity` follow the same structure as the Rust code: `payment`
returns `(pmt, k)`, and `R` is tested for zero. Both come from the same spec formula, so
an error in the formula would pass both. The defence is
`the_oracle_computes_a_payment_per_a_longer_period`, which checks the oracle against a
direct sum of the payments, but only for type 0 and `FV`. I recomputed type 1 and `PV`
payment by payment (above), and the formula holds. No wrong value is confirmed by the
oracle. The oracle reads only built-in time units, so it cannot reach S1.

### N × M (`NPV` over one large list, many cells)
Measured (release, this machine): one `NPV(0.001%, big.v)` over 100,000 rows takes
0.19 s for the whole run. **200 identical** cells take 10.8 s (54 ms each). 20 cells with
different rates take 1.2 s (60 ms each). 20 cells over a `USD/week` column take 2.3 s
(114 ms each). 200 `SUM(big.v)` cells take 4.3 s (21 ms each). At 771b437, 200 identical
`NPV` cells took 293 s (1.46 s each).

Verdict: **549 s for 10,000 cells is acceptable for this phase.** It is bounded, steps
are counted, and it costs 2.6× `SUM` per value, the same N × M class as `SUM`, which has
no memo either. Computing `NPV(rate, same list)` once is a general evaluator feature
(memoising pure built-in calls on identical arguments, or hoisting invariant
subexpressions out of computed columns). It is not an `NPV` fix, and it belongs in the
roadmap as a follow-up. A concrete case for that follow-up: a 10,000-row table with
`share = cash / NPV(5%, flows.v)` over 100,000 flows would take about 9 minutes, and so
would `cash / SUM(flows.v)` at about 3.5 minutes. The note justifying the number is wrong,
though (S5).

## Findings

### S1 — should-fix: "`Q` equal to `P`" is decided by unit name, not size
- **Where:** `src/functions.rs:1079` (`if q == p_name`). Any equal-size pair with
  different names falls into the "shorter" branch at `:1132`.
- **Scenario:** a file with `unit qtr = 3 months` and `unit quarter = 3 months`.
  - `FV(1%/qtr, 8, -100 USD/quarter, 0, 1)` gives `arg` "payments at the start of each
    quarter need a rate per quarter", hint "`1%/qtr to %/quarter`". Expected: the periods
    are equal, so Excel's formula unchanged: 836.85 USD.
  - Likewise with `unit fortnight = 2 weeks` and `unit biweek = 14 days`:
    `FV(1%/fortnight, 10, -100 USD/biweek, 0, 1)` gives `arg`. Expected 1,056.68 USD,
    which is what `FV(1%/fortnight, 10, -100 USD/fortnight, 0, 1)` gives.
  - SPEC §13.2: "`Q` equal to `P`: Excel's formula unchanged". The hint asks for a no-op
    conversion.
- **Fix:** compare sizes (`ratio == 1` exact), not names. Add a declared-unit case to
  `finance.vx` and a unit test.

### S2 — should-fix: the time exponent is read from unit names, against the signed-off design, and not listed as a deviation
- **Where:** `src/functions.rs:1180` (`finance_time`). The design `plans/m3b-builtins.md`
  §1.1 says "Units, **by dimension** (S5). Let `T` be the time dimension". SPEC §13.2
  says "the exponent of time in a unit", which is ambiguous. The phase notes (Task 2)
  record the name rule, but "Deviations" doesn't list it.
- **Scenario:**
  - `FV(5%, 10, -100 kWh)` → `1,257.7893 kWh`.
  - `FV(5%, 10, -100 kW*h)`, the same quantity written as a product → `arg` "the payment
    must be an amount or an amount per time, found kW*h".
  - `NPV(5%, 100 kW*h)` → `arg`.
  - By the design's dimensional rule both would be `arg` (energy has `T⁻²`). By the
    implemented rule they disagree with each other.
- **Fix:** decide the rule. Names are the better rule, but then a product with a time unit
  of exponent +1 should be handled consistently, or at least explained. Write it in SPEC
  §13.2 ("the exponent of the time units written in the unit; `kWh` is an amount") and
  list it as a user-visible deviation for the human.

### S3 — should-fix: misleading hints
- **Where:** `src/functions.rs:1207–1224` (`finance_amount`), `:1280–1289` (the "cannot
  mix" hint).
- **Scenario (a): "an amount has no period" for units that have no period.**
  - `PV(5%, 10, 0, 100 kW*h)` → hint "an amount has no period: write `100 kW`". Following
    it turns energy into power.
  - `FV(5%, 10, 0, 100 h)` → hint "write `100`".
  - The hint is only true for time exponent −1. Expected: no hint, or the hint only when
    the exponent is −1.
- **Scenario (b): a `to` hint that can't work.**
  - With `unit seat`, `PMT(5%, 10, 100 USD/seat, 10 USD)` → "PMT cannot mix USD/seat and
    USD", hint "convert one of them with `to USD/seat` first". But `10 USD to USD/seat`
    is itself `unit-mismatch: cannot convert USD to USD/seat`.
  - `FV(5%, 10, -100 USD, 10 EUR/seat)` → hint "`to USD`", which is equally impossible.
- **Fix:** give the `to` hint only when the two units differ by their currencies alone
  (the same unit after swapping one currency for the other). `USD/kg` vs `EUR/kg`
  correctly gets it today.

### S4 — should-fix: surviving mutants that are real untested behaviour
- **Where:** the phase notes' mutant list at 692cc33. Each survivor below was confirmed
  by running the call.
- **Scenario:**
  1. `PMT`'s zero-rate branch (`delete -` survives). No test computes a zero-rate `PMT`
     value: `PMT(0%, 10, 100)` → `-10` and `PMT(0%/month, 10, 100 USD)` →
     `-10 USD/month` are untested. Zero rates are in this phase's scope.
  2. `finance_rate`'s time guard → `true`. `FV(5%/kg, 10, -100)` → `arg` "a rate must be
     a plain number or a percent per time…, found kg^-1" is untested. The mutant would
     take `kg` as a period.
  3. `finance_money`'s converted `Num` `v`/`unit`. `NPV(5%/month, 1 t, 100 kg/week)` →
     `1.3468 t` (verified: 1.346769) is untested. The mutants give a wrong value or a
     `unit-mismatch`.
  4. `finance_npv`'s `v.exact && f_exact` → `||`.
     `NPV(5%/month, 100 USD/week, 2^0.5 * 1 USD/week)` has `"exact": false` today. The
     mutant reports `"exact": true` for an inexact result in JSON.
- **Fix:** one case each. The cache's `!v.unit.is_none()` (performance only) and
  `q_exact && r_exact` (different only at `n = 0`) are near-equivalent. Put them in
  `.cargo/mutants.toml`'s `exclude_re` with reasons, as its header comment promises. It
  is still `[]`.

### S5 — should-fix: the N × M note describes a cache that doesn't exist
- **Where:** `plans/m3b-builtins/phase-02-finance-units.md` Timings, "no two calls alike,
  so the built-in cache doesn't help".
- **Scenario:** no built-in call cache exists (only the evaluator's per-name memo).
  200 identical `x_i = NPV(0.001%, big.v)` cells over 100,000 rows take 10.8 s (54 ms
  each), as long as distinct rates (60 ms each). So 10,000 identical cells also take about
  9 minutes. The note leads the reader (and the PR) to think identical calls are cheap.
- **Fix:** correct the note. Record "memoise pure built-in calls / invariant
  subexpressions in computed columns" as a follow-up (affects `SUM` too). See the N × M
  verdict above.

### N1 — nit: `NPV`'s precision claim is false under extreme cancellation, and one inexact value forces the rounded path
- **Where:** `src/num.rs:544–573` (doc comment "at least 30 digits are correct"; SPEC
  §8.1 "with the same working digits").
- **Scenario:** `NPV(10%, -1e60, 2^0.5, 1.21e60)` → `0`. The true value, given the
  34-digit √2, is 1.1687. The single inexact value sends three values down the decimal
  path, where `2^0.5` is dropped beside 1.1e60 (more than p + 2 digits below) and the two
  large terms then cancel. 771b437 gave `-9.09091e24`, so this is not a regression.
  Real money series don't span 47 digits.
- **Fix:** take the exact Horner path whenever the rationals fit, whatever the `exact`
  flags (report `exact = false`). State the bound as absolute (relative to the largest
  partial sum), not "30 digits of the result". Separately, the test name
  `…never_builds_a_power` is wrong: the function calls `pow_int(base, n)` to decide
  exactness.

### N2 — nit: hints print 34-digit expansions
- **Scenario:**
  - `NPV(1/3, 100 USD/month)` → hint "give the rate a period:
    `33.33333333333333333333333333333333%/month`".
  - `NPV(5%, 1/3, 10 USD)` → hint "write `0.3333333333333333333333333333333333 USD`".
- **Fix:** use the value's display (as the type-1 hint already does via
  `value::display`).

### N3 — nit: wording with symbol units
- **Scenario:**
  - "an NPV value is one s's cash flow" and "… one ms's / h's / min's cash flow".
  - "payments at the start of each min need a rate per min".
  - "a month is not a whole number of h".
  - The `year`/`week`/`day`/`h` adjective arms are untested (mutant survivors).
- **Fix:** use the unit's long name or plural for symbols (`seconds`, `hours`), and test
  the arms or replace them with one table.

### N4 — nit (follow-up, pre-existing): closed forms hit `limit` where the value is small
- **Scenario:**
  - `PV(5%, 1000000, -100)` → `limit` "beyond 10^10000", but the value is 2,000. `NPV` of
    the same flows is now a value.
  - `FV(-0.5%/month, 1.2e9, -1 USD/year)` → `limit` "below 10^-10000". Expected
    ≈ 17.13 USD.
- **Fix:** later phase or follow-up. When `q` is out of range, take the limit form
  instead of failing.

## Resolution

All findings were accepted. Commits f7d6dc5..8c5f19b. Each one passes the full gate
(`git rebase --exec` from f7d6dc5: nextest, clippy, fmt, `calc --check SPEC.md`, Windows
clippy, `oracle.py --check`), with 542 to 552 tests. `perf.py --enforce
aarch64-apple-darwin`: every case is within its limit.

- **S1** (3429aee): payment and rate periods are compared by size (`ratio == 1`), not by
  name. A same-size pair across calendar and fixed time warns `convention`. Unit test
  `periods_of_one_size_are_one_period_whatever_their_names` covers `qtr`/`quarter` (836.85 USD)
  and `fortnight`/`biweek` (1,056.68 USD). `finance.vx` gained `same_size_period`, and the oracle
  now reads a file's declared time units by size (`unit quarter = 3 months`; test
  `the_oracle_reads_declared_time_units_by_size`). SPEC §13.2: "`Q` the same size as `P`".
- **S2** (618c936): the time exponent is read from the unit's dimensions, as the design
  says, never from unit names. `kWh` and `kW*h` (energy, −2) are both `arg` as a payment,
  as an amount and as an `NPV` value. A value per time takes its period from the one time
  unit it is written per (`km/h` works). A value per time that is per no time unit
  (`W/kJ`) is `arg` "… is per time but names no period". The changes are in SPEC §13.2,
  in two `vinex-rule` rows in `finance.vx`, and in the phase notes (Task 2, Deviations).
- **S3** (ab2ec23): the hint "an amount has no period" is given only for a value per a
  period. The hint "convert one of them with `to X` first" is given only when the units
  differ by a currency alone and a rate is declared between the two. `USD/seat` with
  `USD`, `kg` with `USD`, and `USD` with `GBP` without a rate now get no hint.
  `a_finance_hint_pasted_gives_a_value` pastes each of the 12 hints where it points and
  checks that the call gives a value. It also checks that 8 unhintable calls get no hint.
  SPEC §13.2 says a hint is given only when following it works.
- **S4** (6292421, 8c5f19b): new tests cover the zero-rate `PMT` (`-10`,
  `-10 USD/month`), `FV(5%/kg, …)`, `NPV(5%/month, 1 t, 100 kg/week)` (`1.3468 t`), an
  `NPV` with an inexact value (`exact` false), and a fractional period count
  (`FV(5%, 2.5, -100)`, 259.4526, inexact). That last test kills the non-integer power's
  `+` mutants and `q_exact && r_exact` → `||`, which is not equivalent: there `R` is exact
  and `q` is not. The redundant match guard of the `to` hint was removed. `exclude_re`
  lists the three equivalent mutants left, each with its reason: `ratio > 1` → `>=`
  (periods of one size return first) and the `NPV` cache's two guards (performance only).
  `cargo mutants -f src/functions.rs --re finance` at 8c5f19b: 91 mutants, 84 caught,
  7 unviable, **0 missed**.
- **S5** (11eb663): the Timings note is corrected. No cache of built-in calls exists, so
  identical calls cost the same (54 ms each). Memoising pure built-in calls, or hoisting
  invariant subexpressions out of computed columns, is recorded as a future evaluator
  follow-up that also affects `SUM`.
- **N1** (ab2d740): `discounted_sum` now takes the exact path whenever `base^n` and the
  sum fit, whatever the values' exactness, and rounds to 34 digits when any value is
  inexact. `NPV(10%, -1e60, 2^0.5, 1.21e60)` is `1.1688`. The decimal path's bound is
  stated relative to the largest partial sum (doc comment, SPEC §8.1). The test was
  renamed `a_long_discounted_sum_keeps_30_digits_of_its_largest_partial_sum`. A
  100,000-value `NPV` still takes 0.25 s for two calls.
- **N2** (d7df903): hints show numbers as they are displayed, without grouping, so they
  paste into a call: `33.33%/month`, `0.33 USD`, `411522.33 USD`. A time count with a
  plain rate now hints the user's rate per the count's unit
  (`PMT(1/3, 30 years, 1000)`: `33.33%/year`), not a fixed `0.5%/month`. The SPEC example
  is now `PMT(0.5%, 360 months, loan)`.
- **N3** (1b4b9ac): time units are named in words ("one second's cash flow", "each minute
  need a rate per minute", "a whole number of hours"). The hint still uses the symbol
  (`to %/s`). One table gives each period's name, plural and adjective, and
  `finance_messages_name_time_units_in_words` tests every adjective.
- **N4** (9733d19): recorded as a follow-up in the phase notes. Each closed form's limit
  form needs care where the limit is itself out of range (a zero payment's `FV`), for
  `PMT`, `PV` and `FV` each.
