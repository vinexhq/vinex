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

### Task 2: nesting limit
**Files:** `src/parser.rs`, `SPEC.md`
**Acceptance:** case 14 delivered (300 nested parentheses → `error[limit]`, no abort).

### Task 3: number model — magnitude, rounding during powers, ROUND
**Files:** `src/num.rs`, `src/ops.rs`, `src/functions.rs`, `SPEC.md`
**Acceptance:** cases 2 (incl. `10^4294967296` → `limit`), 3, 4, 5, 6, 7, 7b delivered;
`PMT(4.5%/12, 360, 200000 USD)` stays `-1,013.37 USD`.

### Task 4: units, rates, finance guards, SQRT
**Files:** `src/units.rs`, `src/doc.rs`, `src/functions.rs`, `src/main.rs`, `SPEC.md`
**Acceptance:** cases 8, 9, 10, 13, 15 delivered.

### Task 5: fuzz targets
**Files:** `fuzz/Cargo.toml`, `fuzz/fuzz_targets/expr.rs`, `fuzz/fuzz_targets/document.rs`
- `expr`: `vinex::parser::parse_expression` then evaluate with a fresh document's evaluator.
- `document`: `vinex::doc::parse_doc` on the input's lines, then evaluate every value and
  cell (as `check` does).
Both run on a 1 GB-stack thread and re-raise panics (as the lexer target does).
**Acceptance:** each runs 60 s locally without findings (if nightly is available), or any
finding is fixed with a regression test, or recorded in `fuzz/KNOWN.md` with a skip predicate
only if its fix needs M1b's evaluator rewrite.

## Phase acceptance

- [ ] `tests/safety.rs` cases 2–15 (incl. 7b, 11b) delivered; `PENDING` updated
- [ ] gates green; `cargo run -q -- calc --check SPEC.md` passes
- [ ] SPEC §4.4, §4.5/Appendix A, §6.3, §8.1, §8.4, §12.1, §13.2 updated
