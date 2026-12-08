# Phase 2: Arithmetic that can't hang or crash

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Milestone M1a (design `plans/m1a-safe-files.md`, signed off) makes vinex safe on any
input. Phase 1 added CI, the acceptance test `tests/safety.rs` with a `PENDING` list, and
number-literal limits. This phase removes every crash and hang in evaluation found by the
prototype audit (`plans/prototype-audit/area-b.md` B1–B5, area-c C2, area-a A2, A11) and
the design review.

Rules: `CLAUDE.md`, `.claude/rules/tdd.md` (strict TDD, gates green before every commit),
`.claude/rules/workflow.md` (commit format, `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`). Don't push. Move each case out of `PENDING` in
`tests/safety.rs` as you deliver it. Update `SPEC.md` in the same task as the behaviour.

## The rules this phase implements (from the design, §1.1–§1.3)

**Number model.**
1. A number stays an exact fraction while numerator and denominator have ≤ 1,000 digits.
2. When an operation's exact result would pass that bound, compute it inexactly and round to
   34 significant digits (`exact: false`). Powers `x^n` with integer `n` of **any size**
   (not just `i32`) use repeated squaring; once past the bound, intermediates carry
   `34 + ⌈log₁₀ n⌉ + 10` working digits, then the result is rounded to 34. Estimate sizes
   before multiplying so nothing builds a million-digit integer. Finance compounding
   (`(1 + r)^n` in `PMT`, `PV`, `FV`, `NPV`) uses the same power function.
3. Every non-zero result has magnitude in 10⁻¹⁰⁰⁰⁰ … 10¹⁰⁰⁰⁰; outside → `limit` error
   ("result is out of range (beyond 10^10000)"). Check every arithmetic result, cheaply
   (bit lengths), and before building powers.
- Unit exponents in any literal or result are within ±100; beyond → `limit` ("unit exponent
  is out of range"). Use checked `i32` arithmetic for unit exponents everywhere.
- `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK` with digit count `n` (any `i64`, never cast to
  `u32`): `n` ≥ the value's exact decimal places → value unchanged; a value without a finite
  decimal expansion and `n > 1000` → the value rounded to 34 significant digits, inexact;
  `n < -10000` → `0`; otherwise round normally.
- `SQRT` must never `unwrap`: when `f64` overflows, compute via integer square root of a
  scaled value (inexact, ≥ 16 correct digits).

**Dates.** Range 0001-01-01 … 9999-12-31. A date token is `\d{4,}-\d+-\d+` with no spaces,
not followed by another digit. Only valid `YYYY-MM-DD` dates in range are accepted; any other
date token is a `parse` error with hint `for subtraction, put spaces around '-': …`.
`2026-1-5` → "dates are written YYYY-MM-DD: 2026-01-05". `0000-01-01` → "dates start at
0001-01-01". `100-20-5` stays subtraction; `2026-01-01-7 days` is a date minus 7 days; a data
cell `555-123-4567` is text. All date arithmetic and date functions use checked `i64`; a
result outside the range → `domain` ("date is out of range (0001-01-01 to 9999-12-31)").

**Declarations.** `unit z = 0 m`, `unit z = -2 m`, `rate EUR = 0 USD`, `rate GBP = -2 USD` →
`domain` at the declaration ("a unit's size must be positive" / "a rate must be positive").
`set --rate "EUR=0 USD"` → exit 2 with `error[domain]`.

**Finance.** `PMT` with zero periods → `domain` ("PMT needs a non-zero number of periods");
`PMT`/`PV`/`FV`/`NPV` with a zero divisor (`1 + rate × type = 0`, a rate of −100%) →
`div-zero`. `FV(5%, 0, -100, -1000)` → `1,000` and `PV` with zero periods are valid.

**Also from the phase 1 review:** `vinex eval "1 bp^20000"` takes 2 s on debug before giving
`limit` — the unit-exponent bound must be checked before building the power.

**Nesting.** Parser nesting depth (brackets, calls, unary chains) ≤ 256; deeper → `limit`.

## Tasks

Keep each task ≤ 5 files (tests included). Suggested split:

### Task 1: date tokens and range
**Files:** `src/lexer.rs`, `src/dates.rs`, `src/ops.rs`, `src/functions.rs`, `SPEC.md`
**Acceptance:** cases 11, 11b, 12 delivered.
- [x] done (030b970, 5f5fdc5; 11b already passed in phase 1)

### Task 2: nesting limit
**Files:** `src/parser.rs`, `SPEC.md`
**Acceptance:** case 14 delivered (300 nested parentheses → `error[limit]`, no abort).
- [x] done (1705261)

### Task 3: number model — magnitude, rounding during powers, ROUND
**Files:** `src/num.rs`, `src/ops.rs`, `src/functions.rs`, `SPEC.md`
**Acceptance:** cases 2 (incl. `10^4294967296` → `limit`), 3, 4, 5, 6, 7, 7b delivered;
`PMT(4.5%/12, 360, 200000 USD)` stays `-1,013.37 USD`.
- [x] done (abd78f2; 4 and 5 already passed in phase 1 and still do)

### Task 4: units, rates, finance guards, SQRT
**Files:** `src/units.rs`, `src/doc.rs`, `src/functions.rs`, `src/main.rs`, `SPEC.md`
**Acceptance:** cases 8, 9, 10, 13, 15 delivered.
- [x] done (425f586, 77cce33, 5ccf9c1; plus 4120b85, see Deviations 8)

### Task 5: fuzz targets
**Files:** `fuzz/Cargo.toml`, `fuzz/fuzz_targets/expr.rs`, `fuzz/fuzz_targets/document.rs`
- `expr`: `vinex::parser::parse_expression` then evaluate with a fresh document's evaluator.
- `document`: `vinex::doc::parse_doc` on the input's lines, then evaluate every value and
  cell (as `check` does).
Both run on a 1 GB-stack thread and re-raise panics (as the lexer target does).
**Acceptance:** each runs 60 s locally without findings (if nightly is available), or any
finding is fixed with a regression test, or recorded in `fuzz/KNOWN.md` with a skip predicate
only if its fix needs M1b's evaluator rewrite.
- [x] done (cb3a2db): no findings; `fuzz/KNOWN.md` stays empty (see Deviations 9)

## Phase acceptance

- [x] `tests/safety.rs` cases 2–15 (incl. 7b, 11b) delivered; `PENDING` updated
- [x] gates green; `cargo run -q -- calc --check SPEC.md` passes
- [x] SPEC §4.4, §4.5/Appendix A, §6.3, §8.1, §8.4, §12.1, §13.2 updated (also §8.3)

## Deviations

Recorded during implementation. Items 2, 4, 5, 6 and 7 change what users see beyond
the design's wording and need the human's sign-off at PR review.

1. **Task splits for the 5-file budget.** Task 1 is two commits: 1a date tokens
   (`lexer.rs`, `parser.rs`, `doc.rs`, `dates.rs`, `SPEC.md`; lex errors needed a span
   and hint carried through the parser and declarations) and 1b date range (`dates.rs`,
   `ops.rs`, `functions.rs`, `SPEC.md`). Task 4 is three: 4a unit exponents (`parser.rs`,
   `units.rs`, `ops.rs`), 4b positive units and rates (`units.rs`, `doc.rs`, `main.rs`),
   4c finance and `SQRT` (`functions.rs`, `num.rs`, `tests/cli.rs`). Every task also edits
   `tests/safety.rs` (its `PENDING` list), so 1a touched six files.
2. **Date messages.** Every date-token error carries the "put spaces around `-`" hint
   (the design shows it on two of its examples). A malformed token gets "dates are written
   YYYY-MM-DD" plus the padded date only when that is a valid date (`2026-1-5` →
   `2026-01-05`; `20260-01-01`, `2026-01-011` get no suggestion). Month 13 says
   "(months go from 01 to 12)".
3. **Nesting** counts each open bracket, call, index, unary operator and `^` exponent;
   the error ("expression is nested more than 256 deep") is at the token opening the 257th
   level.
4. **`ROUNDUP` with `n < -10000`** of a non-zero value is a `limit` error, not `0`: rounding
   away from zero to a multiple of 10^10001 can't be in range. `ROUND`, `ROUNDDOWN` and
   `ROUNDBANK` give `0` as designed. Digit counts beyond `i64` saturate (`ROUND(1/3, 1e30)`
   is the 34-digit value).
5. **Every inexact result is rounded to 34 significant digits**, not only results past the
   1,000-digit bound: SPEC §8.1 already says an inexact value has 34 significant digits, and
   without it `FV(5%, 20000, -100)` displayed `…721,999,999,999…` (an inexact `q` minus 1
   kept 400 exact digits). JSON `value` of some inexact results now has fewer digits.
   After review (N2) the 34-digit rounding is half to even, as SPEC §8.1 now states.
   Related: a power whose exact result would pass the bound is rounded inside the power
   (finance then works on a 34-digit `q`; `PMT(4.5%/12, 360, 200000 USD)` still matches the
   exact answer in all 34 digits).
6. **More finance zero divisors** than the design lists: `PMT` when `(1 + rate)^periods = 1`
   (`PMT(-2, 2, 100)`) is `div-zero` "PMT divides by zero ((1 + rate)^periods = 1)", and `FV`
   with a −100% rate and negative periods is `div-zero` like `PV`. `NPV` discounts each value
   with the §8.1 power instead of an exact running product.
7. **Declarations.** A derived unit's dimension exponents follow the ±100 rule (a chain of
   five `unit x = 1 y^100` declarations overflowed `i32` and panicked), and `unit`/`rate`
   declarations keep their parse error's code (`limit`, `unknown-unit`) instead of `parse`.
8. **Conversion factors are estimated before they are built** (replaces the first
   version's "unit size within 10^±100 base units" rule, which rejected real derived
   units such as `unit planck_volume = 1 planck^3` and didn't stop products of many unit
   powers from blowing up: review B1/S1). Every conversion factor — between units
   (`Registry::ratio`, used by `+`, `-`, comparisons, `to`, date shifts, unit products and
   folding), a rate to a power, and chains of rates — is a product Π fᵢ^eᵢ whose magnitude
   is estimated from bit lengths: beyond 10^±10000 it is a `limit` error without building
   anything; small terms give the exact product; huge cancelling terms are combined with 50
   working digits (inexact). A unit's size only has to be within the number range itself
   (`unit a = 1e9000 m` is valid; `1 a^100 to m^100` is `limit`). The review's 80-unit file
   checks in 0.3 s; `unit a = 1e9000 m` with `1 a^100 to m^100` used to run past 60 s.
9. **Fuzzing.** Each target (lexer, expr, document) ran 240 s during the phase and 60 s on
   the final code, without findings. Seed corpora (SPEC.md expressions and vinex blocks)
   are local only (`fuzz/corpus` is git-ignored).
10. **Performance (debug build, macOS arm64).** 6,000 lines mixing `10^4294967296`,
    `9e9999 * 9e9999`, `7e9999 / 3 * 1e-9999`, `2^5000`, `(1 + 1e-33)^(10^33)` and
    `1e-9999 / 7 + 3e-9998` check in about 4.5–4.9 s; 8,000 lines of the `ROUND`/`PMT` cases
    in 0.5 s; 15,000 lines of the other new error cases (`DATE` out of range, 300 nested
    parentheses, unit exponent overflow, `PMT` divisor zero, `SQRT(2 * 10^400)`) in 2.3 s. The costliest in-range operation is an addition of two ~10,000-digit
    values (about 3 ms per line in debug: long division of 20,000-digit integers). Out of
    range results are refused from bit lengths before they are built. Done through gcd-free
    helpers (`num::mul`, `num::add`, integer rounding and display) and cached powers of ten.
11. **After review (S3, S4).** `EXP`, `LN`, `LOG`, `LOG10` and non-integer powers now work
    across the whole range with at least 16 correct digits (they were f64-only: silent
    zeros and false errors); date functions accept whole numbers of any size (saturating),
    so huge month counts are `domain` "date is out of range" rather than `arg`.
