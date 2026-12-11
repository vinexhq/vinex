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

Fixes: 20f8892..13d5092, one commit per finding, each with a test seen failing first
(F4's new case 36 was checked by widening `FLOOR`/`CEILING`/`DAYS` to `(2, 3)` and by
moving `LEN` to `(1, 2)`: both fail it). Every commit passes the full gate
(`git rebase --exec`).

- **F1 (blocker), 20f8892.**
  - The message shows the fraction as it is: 34 digits ("found 1.9999999"), or `n/d`
    when those 34 digits would round to a whole number (`1e40 + 0.5`).
  - `whole` marks a fraction's error; the evaluator writes the hint from the
    argument's source: `LEFT("abcdef", n / 2)` hints `ROUNDDOWN(n / 2)`. `prev`'s lag
    does the same. An argument written in over 200 bytes gets "round it first with
    `ROUNDDOWN` … or `ROUND`" and isn't repeated.
  - `a_text_hint_pasted_gives_a_value` now pastes `n / 2` and `1.9999999`. New tests:
    `…_is_shown_as_it_is_not_as_displayed`, `the_whole_number_hint_rounds_the_argument_as_written`,
    `a_fractional_prev_lag_hints_to_round_the_lag_as_written`. `maths.vx` has both
    cases. SPEC §13.4 says so.
- **F2, 729a0f4.**
  - `XLOOKUP` counts a step for the key, for each key it compares and for the value it
    returns (with their text). It counts as the scan goes and stops when the budget
    runs out. Neither list is walked up front. SPEC §14.6 says so.
  - Test `an_xlookup_counts_the_keys_it_compares_not_its_lists`: an early match in a
    50,000-item list fits a budget that a late match doesn't.
  - Release timings, 10,000 cells over a 1,000,000-row column:
    - early match: `resource` after 7.3 s before, the values in 3.6 s after;
    - late match: still `resource`, after 334 s, about 33 ns a compared key (bounded,
      under the ~90 ns a step the budget assumes).
  - Enforced perf case `xlookupearly.vx`.
- **F3, 4871575.**
  - `COUNT`, `COUNTA` and `COUNTBLANK` read lists and cells in place. Release timings,
    1,000,000-row column (file read about 2 s):

    | Shape | Before | After |
    |---|---|---|
    | 1,000 cells `COUNT(t.d, k)`, dates | 5.2 s | 4.0 s |
    | 1,000 cells `COUNT(t.a, k)`, numbers | 15.2 s | 2.9 s |
    | 200 cells `COUNTA(t.s, k)`, 20-byte texts | 9.5 s | 2.7 s |

  - Enforced perf case `countmany.vx`: 24.5 s before, 3.3 s after, ceiling 10 s. It is
    the reproducing test.
  - Caching a decomposable aggregate's partial result was not done: the per-item cost
    is now well under the step calibration.
- **F4, e652a7d.**
  - Case 36 has its own table of every built-in's least and most argument counts,
    written from SPEC §13 and Excel's signatures. It doesn't read `arity_of`, and the
    table must name exactly `BUILTINS`.
  - It calls each built-in with one argument fewer than the least and one more than
    the most (both must be count errors), and with the least and the most (neither
    may be).
- **F5 and N4, 7fc0244.**
  - The hint to convert is given only when the two sides differ by a currency alone
    (`ops::currency_swap`, shared with `MOD`'s `converts_by_rate`):
    `25 EUR > 1 USD/month` has none.
  - `MIN` and `MAX` compare in the order written, so `MIN(25 EUR, 1 USD)` names EUR
    first and hints `to EUR`.
  - Test `a_currency_hint_pasted_gives_a_value` pastes the hint into `>`, `+`, `-`,
    `MIN`, `MAX` and `MEDIAN` and gets a value. SPEC §8.5 says so.
  - Without a declared rate the hint still shows (E2E case 35 asks for it); `to EUR`
    then hints `rate USD = n EUR`.
- **F6, 9f26418.**
  - `SUM` reads in place. Whole exact numbers in the sum's unit are kept in an `i128`
    and flushed through `ops::add`; everything else goes through `ops::add` as before.
  - Cost per item went from about 221 ns to 39 ns. Release timings:
    - 100 cells `SUM(t.a, k)` over 1,000,000 rows: 24.0 s before, 5.6 s after;
    - 10,000 cells: `resource` after 306 s (about 40 min before).
  - Test `sum_is_the_values_added_with_plus` checks SUM equals `+` for 13 lists (huge,
    negative, fractions, percents, per mille, units, money, inexact, the range). It
    fails when the fast path drops the percent hint. Enforced perf case `summany.vx`
    (ceiling 15 s). `range_call`'s cache is unchanged.
- **N1, 2c90a2e.** The finding offered two fixes; I took the documentation one. SPEC
  §13.4 says an inexact argument is taken as its 34-digit value, so the remainder is
  that value's, and inexact. `maths.vx` pins `MOD(SQRT(2) * 1e20, 1)` at `0`.
- **N2, a8ce1bb.** A percent second argument with a first argument in a unit is
  `unit-mismatch` ("MOD cannot mix %/month and a dimensionless percent"), as `+` is. A
  percent per time first argument gets the hint `1%/month`. A plain number is still
  taken in the first argument's unit. SPEC §8.3 rule 5 says so.
- **N3, 968f5d8.**
  - List and row indexes (`t[i]`, `t[expr]` selections) and `limit` go through
    `whole`.
  - `t limit 1e30` is every row. `[1, 2][1e30]` is `ref` "row 1e30 is out of range
    (1 to 2)" (integers that fit are still shown without grouping).
  - A fraction says "found 1.5" with the hint to round the index as written. SPEC §13.4
    says so.
- **N5, 13d5092.** Microsoft's `PRODUCT` page (fetched 2026-12-10) says empty cells,
  bools and text in a range are ignored, but not what no numbers give. SPEC §13.4 now
  says "as Excel" for `MIN`/`MAX` only, and states `PRODUCT`'s `1` as vinex's rule. A
  separate §13.6 doesn't exist yet; phase 6 writes it and settles Excel mode.
- **N6, 909d721.** "the length must be a whole number, found a quantity in m" (the unit
  as written elsewhere, `%/month`). Only a fraction gets the hint to round.

New user-visible deviations from the signed-off design:
- The whole-number message writes the fraction in full, without grouping commas (it
  was the display), and the hint wraps the argument's source.
- `XLOOKUP`'s steps are the keys compared, not both lists.
- `MOD`/`FLOOR`/`CEILING` refuse a percent second argument when the first argument has
  a unit.
- Indexes and `limit` accept whole numbers of any size.

Gates after the fixes: `git rebase --exec` with the full gate (nextest, clippy, fmt,
`calc --check SPEC.md`, the oracle, Windows clippy) on every commit 0003e88..HEAD;
`python3 scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every
case within its limit (new: `xlookupearly.vx` 3.1 s, `countmany.vx` 3.7 s,
`summany.vx` 4.6 s). Mutation testing not run (deferred to phase 7).

## Fix re-review (2026-12-10)

- **Reviewer:** the same adversarial reviewer agent (Claude Opus 5.5), scoped to the fix
  diff `b07a3f9..6b4e4ed` and the findings above.
- **Gates at 6b4e4ed:** `cargo nextest run` (642 passed), clippy, fmt,
  `calc --check SPEC.md`, the oracle: all green.
- **Timings:** release, aarch64 laptop. Files regenerated in a private directory. The
  two 10,000-cell runs ran side by side, so they are slightly pessimistic.

| Finding | Status | Checked |
|---|---|---|
| F1 (blocker) | **Fixed**, with one regression (R1) | My scenarios and the paste check are below. |
| F2 | **Fixed** | 10,000 early `XLOOKUP` cells over 1,000,000 rows: values in **3.75 s** (was `resource` at 7.1 s). Late match: `resource` after 369 s, about 37 ns a compared key, so bounded and under the ~90 ns calibration. |
| F3 | **Fixed** | 1,000 cells `COUNT(t.a, k)`: 5.7 s (was 24.0 s). `COUNT(t.d, k)`: 4.7 s. 200 cells `COUNTA(t.s, k)`: 2.1 s (was 8.5 s). |
| F4 | **Fixed** | Case 36 has its own table, which must name exactly `BUILTINS`, and it calls each built-in with the least and the most counts as well as one past each. |
| F5 | **Fixed** | No hint for `25 EUR > 1 USD/month` or `25 EUR + 1 USD/month`. `EUR` vs `USD` keeps it; `MOD` shares `currency_swap`. |
| F6 | **Fixed** | 100 cells `SUM(t.a, k)`: 5.75 s (was about 24 s). 10,000 cells: `resource` after **313 s** (claim 306 s), about 31 ns a step. |
| N1 | Fixed (documented) | SPEC §13.4 states the 34-digit rule, with the `MOD(SQRT(2) * 1e20, 1)` example. |
| N2 | Fixed | `MOD(4%/month, 1%)` → `unit-mismatch`, hint `1%/month`; same for `1‰`. `MOD(10 USD, 3%)` and `FLOOR(10 USD, 5%)` → `unit-mismatch`. `MOD(10, 3%)` is still 0.01 and `MOD(10 USD, 3)` still 1 USD. |
| N3 | Fixed | `t limit 1e30` is every row. `t limit 3 / 2`, `t[1.5]`, `t[3 / 2]` give "found 1.5" with the hint wrapping the source. `[1, 2][1e30]` → `ref`. See nit R2. |
| N4 | Fixed | `MIN(25 EUR, 1 USD)` → "cannot compare EUR with USD", `to EUR`. `MAX(1 USD, 25 EUR)` → `to USD`. Ties keep the first (`MIN(1 m, 100 cm)` is `1 m`; `MIN(100 cm, 1 m)` is `100 cm`). |
| N5 | Fixed (documented) | SPEC scopes "as Excel" to `MIN`/`MAX`, and states `PRODUCT`'s 1 as vinex's rule. |
| N6 | Fixed | `LEFT("abc", 2 m)` → "found a quantity in m". |

### F1 checks

- **Whole numbers that only looked whole:**
  - `LEFT("abcdef", 1.9999999)` → "found 1.9999999", hint `ROUNDDOWN(1.9999999)`.
  - `DATE(2026, 2.9999999, 1)` → "found 2.9999999".
  - `LEFT("abcdef", 1e30+0.5)` → "found 1000000000000000000000000000000.5".
- **The hint wraps the argument as written, so the formula is kept:**
  - In a file: `n / 2` → `ROUNDDOWN(n / 2)`.
  - `SQRT(2)`, `150%`, `IF(true, 1.5, 0)`, `1 / 2` (EDATE) are each wrapped as written.
  - Computed column `LEFT("abc", a / 2)` → `ROUNDDOWN(a / 2)`; `prev(a, n / 2)` →
    `ROUNDDOWN(n / 2)`.
  - Inside `fn f(x) = LEFT("abc", x)` → `ROUNDDOWN(x)`, located in the function body,
    where it pastes.
  - Parenthesised `(3/2)` → `ROUNDDOWN(3/2)`.
- **Changed lines checked for regressions:**
  - `with_round_hint` runs only on a fresh error from `builtin`; arguments that are
    errors return before it.
  - The bare `whole` calls left are `prev`, `limit` and indexes, and each maps the
    argument.
  - `XLOOKUP` stops mid-scan on the budget and returns `Ok(None)`. That is safe because
    `limits::step` is sticky, so the caller's `step(0)` stops the evaluation rather than
    taking the fallback.
  - `Summing` agrees with `+` for mixed `%`/`‰`/plain values, a unit followed by a plain
    number (same error), and i64-overflowing money (`SUM(9223372036854775807 USD, 1 USD,
    0.5 USD)` exact).
  - JSON unchanged in shape.

### New findings

- **R1 — should-fix (a regression in the F1 fix): a negative fraction is shown as `n/d`.**
  - **Where:** `src/functions.rs` `not_whole`. `num::parse_decimal` reads unsigned
    literals only, so `"-1.5"` fails to parse and falls through to the fraction.
  - **Scenario:**

    | Input | Message ends with | Expected |
    |---|---|---|
    | `RIGHT("abc", -1.5)` | "found -3/2" | "found -1.5" |
    | `ROUND(1.25, -0.5)` | "found -1/2" | "found -0.5" |
    | `EDATE(2026-01-31, -1.5)` | "found -3/2" | "found -1.5" |
    | `LEFT("abcdef", -1234567.5)` | "found -2469135/2" | "found -1234567.5" |
    | `[1, 2, 3][-1.5]` | "found -3/2" | "found -1.5" |

    SPEC §13.4 says "showing it as it is"; `n/d` is reserved for 34 digits that round to
    a whole number.
  - **Fix:** test the absolute value (`parse_decimal(decimal.trim_start_matches('-'))`),
    and add a negative case to `…_is_shown_as_it_is_not_as_displayed`.
- **R2 — nit: an index beyond `i64` on a list says "row", with grouping commas.**
  - **Scenario:** `[1, 2][9223372036854775807]` → `ref` "row 9,223,372,036,854,775,807 is
    out of range (1 to 2)".
  - "row" names a list item; `[1, 2][5]` says "row 5" too, which predates this phase.
    The digits are grouped while smaller integers aren't.
  - **Fix:** say "item" for lists, and write the number without grouping, as the
    message for smaller ints does.

**Verdict: APPROVE once R1 is fixed.** No blockers remain. R1 is a small should-fix with
a one-line fix and a test, so it needs no further re-review.

### Fix re-review resolution

- [x] **R1, df0dc69.** `not_whole` tests the magnitude, so a negative fraction is shown
  as a decimal: `RIGHT("abc", -1.5)` says "found -1.5", `LEFT("abcdef", -1234567.5)`
  "found -1234567.5". Both are in `…_is_shown_as_it_is_not_as_displayed` (seen failing
  with "found -3/2").
- [x] **R2, df0dc69.** A list index out of range names an item, without grouping:
  `[1, 2][5]` is "item 5 is out of range (1 to 2)", `[1, 2][9223372036854775807]`
  "item 9223372036854775807 …". Table rows still say "row". SPEC §13.4's example says
  "item 1e30". Test `limits_and_indexes_take_whole_numbers_of_any_size`.
