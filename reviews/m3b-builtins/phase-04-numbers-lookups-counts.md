# Phase 4: Numbers, lookups and counts

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 0003e88..e484e26 (ef5e33e phase 3 nits, f51cbfd, fae2aca, 25d8955, 80e5460,
  b2ee1e8, f95478f, e484e26)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §8.2, §8.3 rule 5, §8.4, §8.5, §13.3, new §13.4)
- src/functions.rs (modified: `whole` with hint, `MOD`, new `FLOOR`/`CEILING`,
  `rounded_quotient`, `in_unit_of`, `converts_by_rate`, `xlookup_lengths`, `COUNT` dates,
  `MEDIAN([])`, `LOG(x, 1)`, `UNITOF`, `unit_text` in messages, `TEXT` hint, `FIND` needle)
- src/eval.rs (modified: `XLOOKUP` length check before `work`, `prev` lag via `whole`,
  percentage-points hint)
- src/ops.rs (modified: `unit_text`, shared `mismatch` hint for comparisons, `to %` hint)
- src/value.rs (modified: `quote_within`)
- tests/builtins.rs, tests/builtins/maths.vx (new), tests/builtins/lookup.vx (new),
  tests/cli.rs, tests/evaluator.rs, scripts/oracle.py, scripts/perf.py
- plans/m3b-builtins/phase-04-numbers-lookups-counts.md, reviews/m3b-builtins/phase-03-text.md

## Gates
- [x] `cargo nextest run` (630 passed) + clippy + fmt + `calc --check SPEC.md` +
      `python3 -I scripts/oracle.py --check tests/builtins/` passed at e484e26
      (Windows-target clippy not run by the reviewer)
- [x] JSON of every new error and value checked (`eval --json`, `check --json`,
      `calc --json`) validates against `schema/v1.json` (jsonschema, 13 documents)

## Checklist
- [ ] Delivers what the phase file asks for: cases 24–36 pass, but the D3 hint isn't what
      the design specifies (F1); per-group mutants not run (deferred, recorded)
- [ ] TDD compliance: each task commit holds its tests and code together, so "seen
      failing" can't be checked from history; case 36 can't fail for a widened arity
      bound (F4)
- [x] Matches SPEC.md for MOD/FLOOR/CEILING signs, zero, units and percents; counts; empty
      inputs; Excel error mapping (`MEDIAN([])` `#NUM!`, `LOG(x, 1)` `#DIV/0!`,
      `AVERAGE([])` `#DIV/0!`, `MIN([])` 0 are Excel's)
- [ ] Edge cases: displayed-not-actual value in the whole-number message (F1); currency
      hint for a rate (F5)
- [ ] Errors: right code, location and hint (F1, F5)
- [ ] No panics found (MOD/FLOOR/CEILING at 10^±10000, zero, inexact, units, dates, bools,
      blanks); no quadratic path, but N × M costs well above the step budget's calibration
      (F2, F3, F6)

What I checked and found right:
- `MOD`: `MOD(-3, 2)` 1, `MOD(3, -2)` -1, `MOD(-3, -2)` -1, `MOD(5.5, 2)` 1.5,
  `MOD(-5.5, 2)` 0.5, `MOD(0, 0)` and `MOD(10 USD, 0 USD)` `div-zero`, `MOD(1 h, 25 min)`
  1/6 h, `MOD(10 m, 3 ft)` 0.856 m, `MOD(10 USD/month, 3 USD/year)` 0 USD/month,
  `MOD(1e9999, 7)` 6, `MOD(-1e9999, 7)` 1, `MOD(1e9999, -1e-9999)` `limit`,
  `MOD(-1e-9999, -1e9999)` -1e-9999, all under 0.01 s.
- `FLOOR`/`CEILING` against Microsoft's rules: positive `x` with negative `s` `#NUM!`
  (`domain`), negative `x` with positive `s` away from / toward zero, both negative toward
  / away from zero, `CEILING(x, 0)` 0 keeping the unit and percent, `FLOOR(0, -2)` 0,
  `CEILING(5 USD, 0 m)` `unit-mismatch` before the zero rule, `FLOOR(-9.95e9999, 1e9999)`
  -1e10000 (in range), `CEILING(9e9999, 7e9999)` `limit`.
- `XLOOKUP`: length `arg` before the blank-key check, before an error in the fallback, and
  never the fallback; error cells in the lookup list never match; an error in the return
  list is returned only when picked; `XLOOKUP(1 m, [100 cm], [3])` 3; 5 arguments `arg`.
- `COUNT` of dates in both modes, `COUNTA([1/0])` 1, `COUNT(1/0)` `div-zero`.
- `prev(a, 1e30)` blank, `prev(a, i64::MAX)` blank, `prev(a, -1e30)` "at least 1": the
  deviation is correct and SPEC §13.4 states it ("a `prev` lag beyond the first row is
  blank").
- `UNITOF`/`NUMBER` round trip: `NUMBER(x, UNITOF(x))` gives the written number for
  `6%/year` (6), `5‰/month` (5), `5%/kg` (5), `5%/year/year` (`"%/year^2"`, 5), `5%` (5).
  Correct, and in SPEC §8.2.
- `fn floor`/`fn ceiling`/`fn mod` are `duplicate-name`; values and columns named `floor`
  or `ceiling` still work (a breaking change for user functions only: call it out in the PR).
- ef5e33e: `quote_within` stops at the cap (bounded on a 1 MB text), never splits an
  escape; the `FIND` needle check compares byte lengths after a valid char boundary.

## Findings

### F1 — blocker: the whole-number message and hint show the displayed value, not the argument
- **Where:** `src/functions.rs:355-377` (`whole`); SPEC §13.4 first bullet; design D3
  ("the hint `ROUNDDOWN(x)` … or `ROUND(x)`").
- **Scenario:**
  - `vinex eval 'LEFT("abcdef", 1.9999999)'` → `arg` "the length must be a whole number,
    found 2", hint "`ROUNDDOWN(2)` (toward zero, as Excel does)". The message says 2 is
    not whole. Pasting the hint gives `LEFT("abcdef", 2)` = `"ab"`, but rounding the
    argument toward zero, as Excel does, gives 1 (`"a"`). Expected: "found 1.9999999", or
    the argument's source.
  - The same happens with `DATE(2026, 2.9999999, 1)` ("found 3", `ROUNDDOWN(3)`: March
    where Excel gives February) and with `LEFT("abcdef", 1e30 + 0.5)` ("found 1e30").
  - Computed arguments are the usual case: file `n = 3` / `s = LEFT("abcdef", n / 2)` →
    hint `ROUNDDOWN(1.5)`. Pasting it freezes the formula into a constant, which no longer
    follows `n`. The design's hint is `ROUNDDOWN(x)`: `ROUNDDOWN(n / 2)`.
  - The paste test `a_text_hint_pasted_gives_a_value` only pastes literals, so it can't
    see either problem.
- **Fix:**
  - Build the hint from the argument's source text, as the `+` percent hint already does
    with `self.source(...).slice(span)`. Pass the span or the text into the `arg` error,
    or add the hint in the evaluator.
  - Show the value in the message with enough digits that it never looks whole: the exact
    decimal or fraction, cut as `display_brief` does.
  - Add `LEFT("abcdef", 1.9999999)` and the `n / 2` file as cases.

### F2 — should-fix: XLOOKUP charges both whole lists per call; most of the run time is spent counting them
- **Where:** `src/eval.rs:2097-2110` (`work(&vals)` before `xlookup`), `src/eval.rs:3220`
  (`work` walks every item to sum text bytes); SPEC §14.6 step definition.
- **Scenario (release, aarch64 laptop):** 1,000,000-row table `t(a, b)`, 10,000 rows each
  `c = XLOOKUP(k, t.a, t.b)` (match within the first 10,000 items).
  - Default limits: `error[resource]` after 7.1 s.
  - With `--max-steps 1e11`, the whole job finishes in 12.3 s, 2.2 s of it reading the
    file.
  - The default budget is "roughly 15 minutes of work" and "stops runaway formulas, not
    real models", yet it refuses a 12-second job: 10,000 orders looked up in a big
    catalogue.
  - About 1 ms per call is `work()` iterating 2,000,000 items to add text bytes (0 for
    numbers). The lookup itself compares at most 10,000 keys.
  - Late match (`999990 + MOD(k, 10)`): 33 ms per call (1,000 cells 35.5 s), about 17 ns a
    step, so `resource` after about 170 s, as reported. For the late match, `resource` is
    the right outcome.
- **Fix:**
  - Charge a lookup for the items it compares, plus one for the value returned, and the
    text bytes of the compared keys only. Count them as the scan goes (stop on
    `limits::step` failure mid-scan).
  - Write that in §14.6 ("a value a built-in reads"). At least stop walking a numeric list
    to compute 0 bytes: cache bytes per `Rc` list, as `range_lists` does for ranges.

### F3 — should-fix: COUNT/COUNTA/COUNTBLANK copy the whole list on every call
- **Where:** `src/functions.rs:745-756` (`flatten(args.to_vec())`), `src/functions.rs:317`
  (`items.iter().cloned()`); `src/eval.rs:2628` (`range_call` caches only when every
  argument is a range list).
- **Scenario (release):** 1,000,000-row table, 1,000 reader cells. Baseline file read
  2.2 s.

  | Reader formula | Time | Per call | Per item |
  |---|---|---|---|
  | `COUNT(t.d, k)`, dates | 5.9 s | 3.7 ms | 3.7 ns |
  | `COUNT(t.a, k)`, numbers | 24.0 s | 22 ms | 22 ns |
  | `COUNTA(t.s, k)`, 20-byte texts (200 cells) | 8.5 s | 35 ms | 35 ns |

  - The phase timed only the cheapest of the three (dates). Each call builds a
    1,000,000-entry `Vec<(Value, bool)>`, bumps an `Rc` on every scattered `Num`, and
    deep-copies every `String`.
  - Why `COUNT(t.d) + k` (3.1 s) and `COUNT(t.d, k)` (41.5 s) differ by more than 10×:
    `range_call` keys the result cache only when every argument is a cached range list.
    `COUNT(t.d)` is computed once; `COUNT(t.d, k)` has a plain `k`, so it misses the cache
    and walks and copies 1,000,000 items in each of 10,000 rows.
  - `resource` at 10^10 steps is then reached in bounded time (about 40 s for dates,
    about 220 s for numbers), so the outcome is correct.
- **Fix:**
  - Count by reference without `flatten` (iterate lists and table cells in place).
  - Optionally, for the decomposable aggregates (`COUNT*`, `SUM`, `MIN`, `MAX`), cache the
    per-list partial result, so `COUNT(t.d, k)` is the cached `COUNT(t.d)` plus one.
  - Time the number and text columns in the Notes.

### F4 — should-fix: case 36 can't detect a wrong arity bound, only a missing entry
- **Where:** `tests/builtins.rs` case 36. The calls are generated from `arity_of` itself.
- **Scenario:** In a scratch worktree, change `"MOD" | "FLOOR" | "CEILING" | … | "DAYS" =>
  (2, 2)` so that `FLOOR`, `CEILING` and `DAYS` take `(2, 3)`.
  - All 630 tests pass (`cargo nextest run --no-fail-fast`).
  - With that build, `FLOOR(2.5, 1, 99)` → `2` and `DAYS(2026-01-10, 2026-01-01, "x")` →
    `9 days`: an extra argument is silently ignored.
  - (Widening `MOD` alone is caught, only because `tests/cli.rs` happens to call
    `MOD` with 3.)
- **Fix:** Assert each built-in's `(min, max)` against an independent table written in the
  test, or against SPEC §13.1's signatures.

### F5 — should-fix: the currency hint offers a conversion that fails, now on every comparison
- **Where:** `src/ops.rs:68-79` (`mismatch`: "both have a currency and they differ"),
  now used by `compare` as well as `add`.
- **Scenario:** File `rate EUR = 1.1 USD` / `x = 25 EUR > 1 USD/month`.
  - Actual: `unit-mismatch` "cannot compare EUR with USD/month", hint "convert one side
    with `to EUR`".
  - Following the hint, `25 EUR > (1 USD/month to EUR)`, gives `unit-mismatch` "cannot
    convert USD/month to EUR".
  - Expected: no hint, because the units differ by more than a currency.
  - The same wrong hint appears for `+` (pre-existing), and this phase spreads it to `<`,
    `==`, `MIN`, `MAX`, `MEDIAN`, sorts and `XLOOKUP`. `MOD` uses the correct check
    (`converts_by_rate`'s dimension test).
- **Fix:** Give the hint only when swapping the currency makes the dimensions equal (the
  dimension half of `converts_by_rate`). Add a case for `EUR` vs `USD/month`.

### F6 — should-fix (pre-existing; fix or record with an owner): SUM per row runs about 2.6× past the budget's time calibration
- **Where:** `SUM` in `src/functions.rs` (maths group, characterised in this phase).
  SPEC §14.6: 10^10 steps is "roughly 15 minutes", about 90 ns a step.
- **Scenario (release):** 1,000,000-row integer column `t.a`.
  - `SUM(t.a, k)` per row costs about 237 ms a call (10 cells: 4.6 s; 1,000 cells:
    228 s), about 240 ns an item.
  - With 10,000 reader cells, `resource` arrives only after about 40 minutes, not about
    15. `SUM(t.a) + k` is computed once (2.5 s).
- **Fix:** Find the per-item cost (likely unit and dimension work per addition). Sum plain
  numbers of one unit directly. Add the N × M SUM shape to `scripts/perf.py`.

### N1 — nit: MOD/FLOOR/CEILING of an inexact value past its 34 digits return noise as a number
- **Where:** `rounded_quotient`; SPEC §13.4 says "Exact within §8.1's range" and nothing
  for inexact values.
- **Scenario:**
  - `MOD(SQRT(2)*1e40, 7)` → `3`; `MOD(SQRT(2)*1e20, 1)` → `0`;
    `MOD(1e5000 + 1, 1e-5000)` → `0`.
  - Every digit of these results lies below the operand's precision (`exact: false` in
    JSON, nothing in text). Excel gives `#NUM!` for large quotients.
- **Fix:** Either `domain` when an inexact quotient's size passes 10^34, or one sentence in
  §13.4 saying the result is the remainder of the 34-digit value.

### N2 — nit: a plain percent as the second argument is taken in the first's unit
- **Scenario:** `MOD(4%/month, 1%)` → `0%/month`, while `4%/month + 1%` is refused with
  the percentage-points hint. `MOD(10 USD, 3%)` → `0.01 USD`.
- **Fix:** Treat a percent-hinted plain second argument with a non-plain first argument as
  `unit-mismatch` with the same `1%/month` hint, or document it under rule 5.

### N3 — nit: `limit` and indexes say a whole number is not whole
- **Scenario:**
  - `ROWS(t limit 1e30)` → `arg` "`limit` must be a whole number", although 1e30 is a
    whole number.
  - `[1, 2][1e30]` → "a list index must be a whole number".
  - `[1, 2, 3][1.5]` → no "found 1.5" and no hint.
  - §8.4 now says whole numbers of any size are accepted. These go through `ops::as_int`,
    not `whole`.
- **Fix:** Use `whole` there too: `limit` saturates, an index beyond the list is `ref`.

### N4 — nit: MIN/MAX name and hint the currencies in reverse order
- **Scenario:** `MIN(25 EUR, 1 USD)` → "cannot compare USD with EUR", hint
  "`to USD`". The user wrote EUR first, and SPEC §8.5 says "a comparison hints the left
  side's currency".
- **Fix:** Compare in argument order (`compare(best, next)`) or word the hint for
  aggregates.

### N5 — nit (unverified against Excel): `PRODUCT` of no numbers in Excel mode
- **Scenario:** grid `B1: = PRODUCT(A2:A4)` with `A2:A4` empty → `1`. SPEC §13.4 says
  "`SUM` is `0`, `PRODUCT` `1`, `MIN` and `MAX` `0` (as Excel)", which reads as Excel's
  value for all four. Excel is widely reported to give 0 for a range with no numbers. I
  could not confirm this from a Microsoft page.
- **Fix:** Scope "(as Excel)" to `MIN`/`MAX`, and settle `PRODUCT` in Excel mode in phase 6.

### N6 — nit: a quantity where a whole number is needed is described as "number"
- **Scenario:** `LEFT("abc", 2 m)` → "the length must be a whole number, found number".
  Expected: "found a quantity in m" (with `NUMBER(x, "m")` as in the character
  functions' hint).
- **Fix:** In `as_int`/`whole`, name the unit with `unit_text`.

### Not re-checked
- The differential against 0003e88 and the fuzz corpora were not re-run (claims taken from
  the phase file). Windows-target clippy not run. `cargo mutants` deferred by the
  coordinator (phase 7).

**Verdict: CHANGES REQUESTED** (F1 blocker; F2–F6 should-fix).

## Resolution
