# Phase 2: Arithmetic that can't hang or crash

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 030b970..24aa267 (diff `afb6fda..24aa267`)
- **Date:** 2026-12-08

## Changes
- SPEC.md (§4.4, §4.5, §6.3, §8.1, §8.3, §8.4, §12.1, §13.2, Appendix A)
- src/num.rs, src/ops.rs, src/functions.rs, src/units.rs, src/doc.rs, src/dates.rs,
  src/lexer.rs, src/parser.rs, src/main.rs (modified)
- tests/cli.rs, tests/safety.rs (modified)
- fuzz/Cargo.toml, fuzz/fuzz_targets/expr.rs, fuzz/fuzz_targets/document.rs (new targets)
- plans/m1a-safe-files/phase-02-arithmetic.md

## Gates
- [x] test + clippy + fmt passed at 18bf53f (contains 24aa267); `calc --check SPEC.md` ok

## Checklist
- [x] Delivers what the phase file asks for: safety cases 2–15, 7b and 11b pass and are out of `PENDING`
- [~] TDD compliance: every commit carries its tests. Red-first can't be checked from the history; nothing found untested apart from B1/S2
- [~] Matches SPEC.md: see S2 (`exact`), S3 (range promise vs f64 functions), N2 (rounding mode)
- [~] Edge cases: dates, ROUND, powers and finance hold up well; unit factors (B1, S1) and f64 edges (S3) don't
- [~] Errors: see S4 (wrong `arg` error for huge whole numbers in date functions)
- [ ] No panics/hangs: B1 (hang); N3 (stack abort on a long operator chain, which predates this phase)

What I tried and found working: `10^±4294967296`, `(1/2)^4294967296`, `(-1)^(odd 10^22)`,
`2^1e30`, `50%^-1000000`, `(1+1e-33)^(10^33)` (34 digits right), `10^±10000` bounds,
`1e9999*10`, `1e-9999*1e-9999`. ROUND family: half-away, bank, up and down with negative
values; `n` = ±1e400, −10000/−10001, 1000/1001. `ROUNDUP(1e-9999,-10000)`. Dates:
`0001-01-01 - 1 day`, `9999-12-31 + 1 day`, `EDATE`/`EOMONTH` at both ends, `DATE` with
i64::MAX args, `2026-01-01 + 1e20 weeks`. Tokens: `2026-01-01-7 days`, `100-20-5`,
`1e3-01-01`, `2026.0-01-01`, `x2026-01-01`, `a1-2026-01-01`, `2026-1-1-1`, `[d1,d2]`, unicode
before a bad date (caret right). Data cells `0800-123-4567`, `555-123-4567` and
`2026-02-30` stay text, as before. Unit exponents: `m^-2147483648`, `m^1e20`, `m^60*m^60`,
`1 bp^20000` (instant). Rates `1e±9999` to powers and through chains. I compared PMT, FV, PV
and NPV against Python `Decimal` at 80 digits: `FV(5%,20000,-100)`,
`PMT(5%/12,1200,100000)`, `PV(0.1%,50000,-1)`, `NPV(1%,1..10)`, `1.0001^123456789` and
`(7/3)^5000` match to all 34 digits. `PMT(4.5%/12,360,200000 USD)` is still
`-1,013.37 USD`. Performance: SUM of 20k alternating `1e-9000`/`1.5` cells takes 1.35 s,
linear; the base commit hangs on the same file (over 60 s).

## Findings

### B1 (blocker): conversion factors over many unit powers are built in full, so a short file hangs
- **Where:** `src/ops.rs:22` `add` and `:235` `convert`, `compare` (all use `reg.factor(..) / reg.factor(..)`); `src/units.rs:477` `factor`; the size rule at `src/units.rs:406`
- **Scenario:** 40 units declared `unit uI = 3e99 m` and 40 declared `unit vI = 7e-100 m`
  (each one passes the 10^±100 rule), then `a = 1 u0^100*u1^100*…*u39^100`,
  `b = 1 v0^100*…*v39^100`, `c = a + b`, `d = a == b`. `vinex check` was still running
  when I killed it at **120 s**. The same file with 5 units takes 5.1 s for a single `c`
  line, and 1.6 s with 3 units. A real two-dimension case
  (`u = 3e99 m`, `w = 3e99 s`, `a = 1 u^100*w^100`) takes ~2 s for 3 lines. Each unit name
  stays within ±100, but the factor is Σ over all the names: 10^±(100·100·n). It is built as
  an exact rational, then divided and gcd'd. Deviation 8 says the size bound makes "every
  unit power within ±100 stay inside the number range, so conversions never build huge
  factors". That holds for one unit name, not for a product of names. The design requires
  no hang (§6 says "no hang" means 10 s on debug).
- **Expected:** a `limit` error (or a cheap answer) within milliseconds.
- **Fix:** estimate log10 of a unit's factor (Σ e·log10 size, from bit lengths) and refuse
  it before building when it is beyond 10^±10000. Also compute the ratio `factor(b)/factor(a)`
  without gcds (`num::mul` with `recip`). An alternative is to apply the ±100 exponent rule to
  the *dimension* exponents of results (here m^4000). Either way, add a timing test with
  many units.

### S1 (should-fix): the 10^±100 unit-size rule rejects real derived units that work fine inline
- **Where:** `src/units.rs:406`; SPEC §6.3
- **Scenario:** `unit planck = 1.616255e-35 m` then `unit planck_volume = 1 planck^3` →
  `error[limit]: a unit's size is out of range (beyond 10^±100 base units)` (4.2e-105 m³).
  The same applies to `unit pt3 = 1 planck_time^3` and `unit ym5 = 1 yoctometer^5`. But
  `v = 1 planck^3 to m^3` evaluates fine (`0.000…422211 m^3`). Single-dimension real units
  pass: lightyear, parsec, `1e9 parsec`, `1e-9`, ångström, Planck length, eV, dalton,
  electron mass, `1e53 kg`, `1e100`, `unit Rial = 1e-5 USD`. Units with powers of a
  dimension are the ones refused: `1 lightyear^7` (1e111 m⁷) and `1 tiny^2` too. The rule
  also doesn't prevent B1.
- **Fix:** once factors are range-checked as in B1, drop the rule. Otherwise scale it by the
  dimension: |log10 size| ≤ 100 × max|dimension exponent|. Update SPEC §6.3 either way.

### S2 (should-fix): a rate chain rounded to 34 digits is reported `exact: true` with a fake fraction
- **Where:** `src/units.rs:569` (`num::mul(&f, &n, false)` rounds silently); `src/ops.rs:206` takes `exact` only from `pow_int`
- **Scenario:** `rate EUR = 1.333…37 USD` and `rate GBP = 2.999…91 USD` (each with 700
  decimals), `x = 1 EUR to GBP`. `get --json` gives `"exact": true`,
  `"fraction": "1111111111111111111111111111111111/2500000000000000000000000000000000"`.
  The true value isn't that fraction: the path product went past the bound and was rounded.
  SPEC §8.1 says inexactness propagates and is reported.
- **Fix:** have `find_rate` return whether the factor is exact (false once any path product
  was rounded), and AND it into `src.exact` in `convert`. Add a test.

### S3 (should-fix): f64-backed `EXP`/`LN`/`LOG`/`^fraction` give silent zeros or false errors inside the new range
- **Where:** `src/functions.rs:600-620` (EXP/LN/LOG via `to_f64`), `src/ops.rs` `pow` non-integer branch
- **Scenario:**
  - `EXP(-1000)` → `0`, and `EXP(-1000) == 0` → `true`. The true value is 10^-434.3, inside the range.
  - `1e-400^0.5` → `0`; the true value is 1e-200.
  - `LN(1e-400)` → `error[domain]: LN needs a positive number`, but the argument is positive. `LOG(1e-400, 10)` does the same.
  - `LN(1e400)`, `LOG(1e400)`, `1e400^0.5` and `1e9999^0.5` → `error[domain]: result is not a finite number`, but each result is small and finite.

  None of these is new, but this phase writes into SPEC §8.1 rule 3 that every number in
  10^±10000 is a valid value. It also fixed exactly this problem for `SQRT` ("works across
  the whole number range"), not for its siblings.
- **Fix:** compute these in the log domain using `num::log10_abs`: split the decimal exponent
  from an f64 mantissa, so ≥ 15 digits like today, and range-check the result. If that is
  deferred to M8, at least give a correct error (a `limit` naming the f64 limitation, not
  "needs a positive number" or a silent `0`) and say so in SPEC §8.1/§8.3.

### S4 (should-fix): date functions call a huge whole number "not a whole number"
- **Where:** `src/functions.rs:743` (`DATE` month/day), `:761` (`EDATE`/`EOMONTH` months), via `ops::as_int` (`src/ops.rs:533`)
- **Scenario:** `EDATE(2026-01-01, 1e30)` → `error[arg]: the number of months must be a
  whole number`. `DATE(2026, 1e30, 1)` → `error[arg]: the month must be a whole number`.
  `DATE(2026, 1, 1e30)` does the same. With `9223372036854775000` (in i64) the result is the
  designed `domain` "date is out of range". By contrast `2026-01-01 + 1e30 days` correctly
  gives `domain`. SPEC §8.4 says a computed date outside the range is a `domain` error.
- **Fix:** like `digit_count`, separate "not whole" (`arg`) from "whole but beyond i64"
  (saturate → the range check gives `domain`). Add the 1e30 cases to the date tests.

### N1 (nit): NPV costs ~0.3 ms per deeply-discounted term on debug
- **Where:** `src/functions.rs` NPV, then `self.sum`
- **Scenario:** `NPV(100%, t.v)` over a 20,000-row column takes 6.3 s on debug (10k rows:
  2.5 s; `NPV(7.3%, …)` over 20k rows: 2.6 s; `SUM` over the same column: 0.35 s). Every tiny
  term (down to 10^-6000) is added at full width before rounding to 34 digits. This is not
  quadratic and far better than the base commit, which hangs at 10k rows. It is still the
  slowest path I found.
- **Fix (optional):** when a term's magnitude is more than ~40 digits below the running
  inexact sum, skip the full-width add (the rounded result can't change), or round each term
  first.

### N2 (nit): the rounding mode for 34-digit results is unspecified, and isn't decimal128's
- **Where:** `src/num.rs:555` `sig_digits`, `:488` `Dec::round` (half away from zero); SPEC §8.1 ("IEEE 754 decimal128 precision")
- **Scenario:** `12345678901234567890123456789012345 * 1e1000` → value starts
  `1234567890123456789012345678901235`, and `…012365 * 1e1000` → `…901237`. decimal128's
  default (half-even) gives `…234` and `…236`. M8 will pick a library whose default is likely
  half-even, so results would change under the same pragma.
- **Fix:** state the mode in SPEC §8.1 (either is fine; half-even matches the decimal128
  reference). If it is half-even, change the two functions.

### N3 (nit): a long operator chain still aborts the process; the 256 nesting limit doesn't cover it
- **Where:** parser/evaluator recursion on left-deep binary trees; SPEC §4.5
- **Scenario:** `vinex eval "1+1+…+1"` with 100,000 terms (200 KB) →
  `thread '<unknown>' has overflowed its stack` / `fatal runtime error`, even on the 1 GB
  stack (60,000 terms work). The base commit does the same. The design (§5 POC, §3) defers
  operator and dependency chains to M1b. But SPEC §4.5 now says "expressions nest at most 256
  deep", which a reader can take to cover this, and `fuzz/KNOWN.md` doesn't list it (the
  4096-byte fuzz inputs can't reach it).
- **Fix:** add a `KNOWN.md` row owned by M1b, or a sentence in §4.5 that binary-operator
  chains are bounded separately in M1b. A cheap stopgap is a static `limit` on operators per
  expression (e.g. 10,000).

### N4 (nit): a malformed date in a `date` column loses its date message
- **Where:** `src/doc.rs` `data_cell` → `parse_data_literal`
- **Scenario:** a column `d: date` with cell `2026-02-29` → `error[type]: column d holds
  date values, found text`. The lexer's "2026-02-29 is not a valid date (February 2026 has
  28 days)" is lost, although the same text in an expression gets it. This predates the
  phase; it is behaviour-neutral (text, as before), but now that the message exists, typed
  date columns could use it.
- **Fix (optional):** in `apply_spec` for a `date` column, rerun `dates::parse_token` on
  text cells shaped like a date token and report its message.

### On the deviations
- **4 (`ROUNDUP` n < −10000 → `limit`):** reasonable. Rounding away from zero can't give 0,
  and rule 3 makes the result out of range. It is in SPEC §8.1.
- **5 (every inexact result rounded to 34 digits):** reasonable and matches the existing
  wording of §8.1. `calc --check SPEC.md` is unchanged. Only JSON digits of inexact values
  change, and the PR must say so. The open point is N2 (rounding mode).
- **6 (extra finance zero divisors, NPV per-term power):** reasonable. `PMT(-2,2,100)` and
  `FV(-1,-2,100)` really divide by zero, and §13.2 documents them. The values I checked
  match Decimal to 34 digits.
- **7 (derived-unit dimension bound; declarations keep their error codes):** reasonable and
  in SPEC §6.3. But the dimension bound covers declarations only, not expression results,
  which is the gap behind B1.
- **8 (unit size within 10^±100 base units):** too blunt, and it doesn't achieve its stated
  goal. It rejects real derived units (S1) and leaves the factor blow-up across several unit
  names (B1). Replace it with a factor-magnitude estimate checked before building.

**Verdict: CHANGES REQUESTED** (1 blocker, 4 should-fix).

## Resolution
- **B1** fixed in d74c235 + 510d3e0: every conversion factor (`Registry::ratio`, used by
  `+`/`-`, comparisons, `to`, date shifts, unit products and folding; rate powers and
  chains) is a product Π fᵢ^eᵢ estimated from bit lengths before it is built (`limit`
  beyond 10^±10000; exact when small; 50 working digits when huge terms cancel). The
  reviewer's 80-unit file checks in 8 ms (0.06 s for 600 such lines) with `limit` on
  `c` and `d`; regression tests `conversion_factors_beyond_the_range_are_refused_before_they_are_built`
  (ops) and `products_of_unit_factors_are_estimated_before_they_are_built` (num).
- **S1** fixed in 9ead3a7: the 10^±100 size rule is gone; a unit's size only has to be
  within 10^±10000. `unit planck_volume = 1 planck^3` works; `unit a = 1e9000 m` is valid
  and `1 a^100 to m^100` is `limit` (test `a_unit_size_only_has_to_be_in_the_number_range`).
  SPEC §6.3 and phase deviation 8 rewritten.
- **S2** fixed in 33b16ed: `find_rate` returns whether the path factor is exact (products
  stay exact within the 1,000-digit bound, rounded and inexact past it) and `convert` ANDs it
  in. The reviewer's 700-digit rates turn out to stay exact now (their quotient reduces to
  ~700-digit parts, so the fraction is the true value); the test uses a chain whose product
  passes the bound (`a_rounded_rate_chain_makes_the_conversion_inexact`).
- **S3** fixed in 7378f61: `EXP`, `LN`, `LOG`, `LOG10` and non-integer powers use f64 only
  where it holds operands and result; otherwise m·10^e (LN, LOG10), e^n·e^f with a 50-digit
  e and a 45-digit series (EXP), and e^(y·ln x) with a 45-digit ln (powers). `EXP(-1000)` =
  5.075958897549457e-435, `LN(1e±400)` = ±921.0340371976183, `1e-400^0.5` = 1e-200,
  `10^4000.5` = 3.162277660168379e4000 (16 digits); `limit` only beyond 10^±10000. SPEC §8.1.
- **S4** fixed in 5cc5690: `DATE`, `EDATE`, `EOMONTH` (and `ROUND` digits) read whole numbers
  of any size, saturating beyond i64, so `EDATE(2026-01-01, 1e30)` and `DATE(2026, 1e30, 1)`
  are `domain` "date is out of range"; a fraction stays `arg`. SPEC §8.4.
- **N1** no change: NPV is linear (the reviewer's own measurement); the per-term cost is
  the full-width add of tiny terms, acceptable for M1a.
- **N2** fixed in 2c1d2d2: 34-digit rounding of inexact results and power working digits is
  half to even; SPEC §8.1 says so; `ROUND` keeps half away from zero.
- **N3** addressed in 7464970: `fuzz/KNOWN.md` row owned by M1b (no skip predicate needed:
  4,096-byte inputs can't reach 100,000 operators); SPEC §4.5 says binary-operator chains
  aren't nesting and are bounded later.
- **N4** fixed in 2e7763d: a date-shaped text cell in a `date` column reports the date
  message (`type` error); SPEC §8.4.

Gates after the fixes: `cargo test` (54 unit, 24 CLI, 2 safety), clippy and fmt clean,
`calc --check SPEC.md` ok. Fuzz: expr, document and lexer 120 s each on the final code, no
findings. Debug timings unchanged or better: 6,000 large-number lines 4.9 s, 8,000
ROUND/PMT lines 0.5 s, 15,000 error-case lines 2.3 s, 10,000 lines of EXP/LN/fractional
powers and unit conversions 1.4 s.

## Fix re-review (2026-12-08)

Scoped to `git diff 18bf53f..eab986f`. At eab986f `cargo test` passes (54 unit, 24 CLI,
2 safety) and `calc --check SPEC.md` is ok.

| Item | Status | Evidence |
|------|--------|----------|
| B1 | fixed | The original 40+40-unit file checks in 0.33 s; `c`, `d` and `e` are `limit` |
| S1 | fixed | `unit planck_volume = 1 planck^3` is accepted; `1 planck^3 to m^3` still works |
| S2 | fixed | The 700-digit pair is truly exact (true numerator 702 digits, matches the fraction shown); the author's test covers a rounded chain |
| S3 | fixed | `EXP(-1000)` = 5.075958897549457e-435, `LN(1e-400)` = -921.0340371976183, `1e-400^0.5` = 1e-200, `EXP(23025)` matches Decimal to 16 digits, `EXP(±23026)` is `limit` |
| S4 | fixed | `EDATE(2026-01-01, 1e30)`, `DATE(2026, 1e30, 1)` and `DATE(2026, 1, -1e30)` are `domain`; `EDATE(d, 0.5)` stays `arg` |
| N1 | accepted (no change) | linear; fine for M1a |
| N2 | fixed | the tie cases round to `…234` and `…236` (half-even); `ROUND(±2.5, 0)` is still ±3; SPEC §8.1 updated |
| N3 | fixed | `fuzz/KNOWN.md` row owned by M1b; SPEC §4.5 sentence added |
| N4 | fixed | a `date` column gives "2026-02-29 is not a valid date (February 2026 has 28 days)" and "dates are written YYYY-MM-DD: 2026-01-05"; real text still gives "found text" |

Extra behaviour: `0^0.5` → `0` (exact), `0^-0.5` → `div-zero`, `0^0` → `1`. `LOG(8, 1)`,
`LOG(8, 0)` and `LOG(8, -2)` → `domain` "LOG needs a positive base other than 1".
`LOG(1e-400, 1e-400)` → `1`. All correct.

Observations, no action needed:
- `(2e-400)^0.25` gives `1.189207115002725e-100`; the true value is
  `1.1892071150027211e-100`, so about 15 correct digits rather than the 16 the resolution
  claims. That is within "≥ 15 digits like today".
- With `unit u = 3e99 m`, `unit w = 3e99 s`, `a = 1 u^100*w^100` and a tiny `b`, `a > b` is
  now `limit` where it used to be `true`. This is consistent with the new rule that a
  conversion factor beyond 10^±10000 is a `limit` error, since `a`'s magnitude in base units
  is itself out of range.
- `LN(1 + 1e-30)` → `0`: f64 cancellation near 1. This predates the fixes; M8.

**Verdict: APPROVE**
