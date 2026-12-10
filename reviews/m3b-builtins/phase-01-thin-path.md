# Phase 1: The thinnest path — the roadmap's `FV`, the harness and the oracle

- **Reviewer:** Claude Opus 5.5, fresh-context adversarial reviewer (not the author)
- **Commits:** eaf863b..ac8ed79 (f12dde3, 70532b0, dd0a84b, ac8ed79)
- **Date:** 2026-12-10

## Changes
- `src/functions.rs` (modified: `payment_per_period`, used by `FV`/`PV`)
- `SPEC.md` (modified: §13.2 bullet and isolated example)
- `tests/builtins.rs` (new: M3b acceptance test, harness, harness and oracle unit tests)
- `tests/builtins/finance.vx` (new)
- `scripts/oracle.py` (new)
- `.github/workflows/ci.yml` (modified: `oracle` step, Linux)
- `CLAUDE.md` (modified: Python requirement, layout, command)
- `plans/m3b-builtins/phase-01-thin-path.md` (modified: ticks, notes)

## Gates
- [x] `cargo nextest run` (505/505), `cargo clippy --all-targets -- -D warnings`,
      `cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md` all passed at
      a273dfa (ac8ed79 plus a docs-only commit)
- [x] `python3 -I scripts/oracle.py --check tests/builtins/` exits 0 (Python 3.13.3)
- [x] PENDING checked against the base: HEAD's `tests/builtins.rs`, `finance.vx` and
      `oracle.py`, with `"1", "2", "3"` added to `PENDING`, pass `m3b_acceptance` on the
      f12dde3 build (base code). So every non-pending case passed before the phase, and
      1, 2 and 3 failed for the right reason (`1,318.08 USD`, `736.01 USD`, stale
      `finance.vx`). f12dde3's own test (its PENDING) also passes on its build. Every
      pending case at HEAD was run with `VINEX_BUILTINS_VERBOSE=1`. Each fails on a real
      behaviour gap, not on a mistake in the test.

## Checklist
- [x] Delivers what the phase file asks for: case 1 (`15,816.95 USD`, no warning), case 2,
      and case 3 early (a listed deviation)
- [~] TDD compliance: cases 1 and 3 were pending and seen failing on the base. The
      harness's vacuous paths (F1, F6) have no test that could have caught them
- [~] Matches SPEC.md: the new §13.2 bullet is contradicted by `type` 1 (F2); §8.3 rule 6's
      list doesn't name payments (F7)
- [x] Edge cases: independent Python `fractions` recomputation (my own script, not the
      oracle) agrees with vinex on every case below
- [x] Errors: no new error paths in vinex this phase
- [x] No panics or slow paths in vinex. A 20,000-row computed column of
      `FV(0.5%/month, 30 years, -p)`, with `p: USD/week`, takes 24.7 s in a debug build,
      against 24.4 s on the base: the time is the existing exact power, not the
      conversion. It gives one `convention` warning

Independent recomputation (Python `fractions`, SPEC §8.3 factors), vinex display. Every
value matched:

| Expression | Reference | vinex |
|---|---|---|
| `FV(6%/year, 10 years, -100 USD/month)` | 15,816.95 | `15,816.95 USD`, no warning |
| `PV(6%/year, 10 years, -100 USD/month)` | 8,832.10 | `8,832.10 USD` |
| `FV(0.5%/month, 30 years, -100 USD/week)` | 436,775.70 | `436,775.70 USD` + 1 `convention` |
| `PV(0.5%/month, 30 years, -100 USD/week)` | 72,523.08 | `72,523.08 USD` + `convention` |
| `FV(6%/year, 10 years, -100 USD/week)` | 68,774.09 | match + `convention` |
| `FV(0%/year, 10 years, -100 USD/month)`, same `PV` | 12,000 | `12,000 USD` |
| `FV(-5%/year, 10 years, -100 USD/month)`, `PV` | 9,630.31; 16,084.38 | match |
| `FV(…, -1000 USD)`; `PV(…, 1000 USD)` (pv/fv args) | 17,607.80; 8,273.71 | match |
| `FV(6%/year, 10, -100 USD/day)`; `/h` | 481,418.65; 11,554,047.59 | match + `convention` |
| `FV(6%/year, 10, -100 kg/month)`; `month^-1` | 15,816.9539 | `kg`; plain |
| `FV(6%/year, -2, …)`; `0` periods; `-100%/year` | -2,200.07; 0; 1,200 | match |
| `unit quarter = 3 months` / `unit sprint = 2 weeks` payments; `6%/quarter` rate | 5,272.32; 34,387.05; 46,428.59 | match (`sprint` warns) |
| `FV(0.0001%/month, 1000000 months, -100 USD/week)` (Decimal, 50 digits) | 747,129,826.57 | match, instant |
| `PV(0.0123%/year, 99999 years, -100 USD/ms, 1 USD)` | 25,655,941,654,023,922.24 | match, instant |
| `FV(6%/year, 1000000 years, -100 USD/month)` | — | `limit` error, instant |

The seven `excel-doc`/`closed-form` values in `finance.vx` were recomputed separately and
are right. The oracle was written (dd0a84b) before the fix (ac8ed79). It reads nothing from
`src/`, and its period, unit and `to %/P` rules come from SPEC §8.3 and §13.2.

## Findings

### F1 — should-fix: the harness passes a file whose annotated cases don't parse
- **Where:** `tests/builtins.rs:263` (`check_file`): staleness is read only from
  `files[].changes`, and errors are accepted because "every file has error cases".
- **Scenario:** in `tests/builtins/`, add `zz.vx`:
  ```
  # vinex 0.1
  a = PMT(5%, 0, 100)  # => !domain
  b = FV(5%, 10, -1  # => 12.5779
  c = FV(5%, 10, -1) +* 2  # => 99
  ```
  `calc --check --json` gives `changes: []` with two `parse` errors, and
  `cargo nextest run --test builtins characterisation` **passes**. `b` and `c` are never
  checked. Later phases add many value and error cases without references, so a typo
  silently removes a case from the characterisation.
- **Fix:** fail on any error in `calc --check --json`'s `errors` whose line isn't an
  annotated `# => !code` declaration with that code; at the least, fail on `parse`.
  Better: `get` every annotated name and compare its `display` with the annotation. Add a
  `the_harness_fails_on_an_unparsable_case` test.

### F2 — should-fix: `type` 1 with a shorter payment period contradicts the new §13.2 text
- **Where:** `src/functions.rs:976` (`payment_per_period`) and `:1061` (`timing`);
  `SPEC.md` §13.2, the new "A payment per time" bullet.
- **Scenario:** `vinex eval "FV(6%/year, 10 years, -100 USD/month, 0 USD, 1)"` gives
  `16,765.97 USD`, and the same `PV` gives `9,362.03 USD`. Those are Excel's
  `FV(6%, 10, -1200, 0, 1)`: each year's twelve payments earn interest from the year's
  *start*. The §13.2 sentence added in this phase says they "are summed and earn interest
  from the period's end", which gives 15,816.95 USD whatever the `type`. The design (§1.1)
  makes this case `arg`, and `oracle.py` agrees (`!arg`). Before the phase it gave
  1,397.16 USD, which was also wrong. Now it is a plausible number that breaks the rule
  the spec states. The phase's deviation note mentions only the plain-`0` form (which is
  `unit-mismatch`), not `0 USD`.
- **Fix:** add the `arg` now (`typ == 1` and a converted payment, with the design's
  message and hint `6%/year to %/month`), with a test. It is one condition. Otherwise,
  limit the §13.2 bullet to `type` 0 and list `0 USD, 1` among the deviations.

### F3 — should-fix: the oracle makes compatible units a `unit-mismatch`, against the design
- **Where:** `scripts/oracle.py:310` (`Money.take`: any two different unit dicts raise
  `unit-mismatch`).
- **Scenario:** `python3 -I scripts/oracle.py 'FV(5%, 10, -100 km, -1000 m)'` prints
  `!unit-mismatch`. Design §1.1: "compatible units convert to the first given (`km`, `m`);
  currencies never convert". vinex gives `1,259.4181 km`, which matches the design. If
  phase 2 wrongly made vinex reject `km` with `m` and stated
  `# ref closed-form = !unit-mismatch`, the oracle would confirm it. That is exactly the
  shared wrong rule the oracle is meant to catch. This rule is outside the phase-1 subset,
  but the notes advertise it as already derived.
- **Fix:** convert compatible non-currency units (only time is known today, so treat
  anything else as `Unsupported`), or limit the mismatch to identical-dimension currencies
  (three uppercase letters) and make any other pair of different units `Unsupported`.

### F4 — should-fix: the oracle crashes or misreports on large exact results
- **Where:** `scripts/oracle.py:445` (`show` builds the fraction string *before* the
  200-character test); `:510` (`compare`); `:555` (`except (ValueError, …)` reports
  "unreadable stated value").
- **Scenario:**
  - `python3 -I scripts/oracle.py 'FV(6%/year, 99999 years, -1)'` fails with a traceback:
    `ValueError: Exceeds the limit (4300 digits) for integer string conversion`
    (Python 3.11+). Older Pythons print the number, so the outcome depends on the
    Python version.
  - `--check` on `# ref closed-form = 1/2` / `x = FV(5%, 5000, -1)  # => 1` prints
    `x: unreadable stated value \`1/2\``. The stated value is readable. The oracle's
    own value is what can't be printed.
- **Fix:** test `x.v.numerator.bit_length()` (or call `sys.set_int_max_str_digits(0)`
  once) before building the string, and report "oracle value too large to show" in
  `--check`. Catch `ValueError` only around `parse_stated`.

### F5 — nit: the oracle reads tokens it doesn't support as units or names
- **Where:** `scripts/oracle.py:91-95` (`tokens`), `:239` (`.upper()`), `quantity`.
- **Scenario:**
  - `oracle.py 'FV(5%, 1e5, -1)'` prints `!arg`: it reads `1` followed by the unit `e5`.
    vinex gives `1.70191e2120`.
  - `oracle.py 'FV(5%, 10, -1 foo)'` prints `12.5778925355488 foo`. vinex gives
    `unknown-unit`.
  
  In both cases the oracle states a result for input outside its subset instead of
  `unsupported expression`. This can't cause a slip today, because vinex disagrees.
- **Fix:** reject an identifier glued to a number (`1e5`). Accept only a known set of
  unit names (`USD`, `EUR`, `kg`, …) and fail on the rest with `Unsupported`.

### F6 — nit: malformed reference lines are silently ignored by both checkers
- **Where:** `tests/builtins.rs:340` (`references`); `scripts/oracle.py` `check_file`.
- **Scenario:** in a copy of `finance.vx`, indent `  # ref excel-doc NPV: 9999.99`
  (wrong value) and write `# vinex-rule 99.9: …` (missing `§`, section doesn't exist).
  Both `characterisation` and `oracle.py --check` pass. Only references at column 0 with
  the exact prefix are read. Separately, the harness reads only the files directly in
  `tests/builtins/`, while the oracle also walks subdirectories.
- **Fix:** treat any line whose trimmed text starts with `#ref`, `# ref` or
  `# vinex-rule` as a reference that must parse strictly. Read the directory the same way
  in both checkers.

### F7 — nit: §8.3 rule 6 doesn't list payment conversions, which now warn
- **Where:** `SPEC.md` §8.3, unit algebra rule 6 ("Every conversion counts: … finance
  period arguments …").
- **Scenario:** `vinex eval "FV(0.5%/month, 30 years, -100 USD/week)"` warns
  `convention`. Rule 6's list names `PMT(0.5%/month, 52 weeks, …)` but no payment. The
  design (§3) schedules "payments and `NPV` values" for this rule, but the behaviour ships
  in this phase. Only the §13.2 bullet mentions it.
- **Fix:** add "payments (`FV(0.5%/month, 30 years, -100 USD/week)`)" to rule 6 now.

### F8 — nit: `Cx::eval_is` claims "no warning" but doesn't check it
- **Where:** `tests/builtins.rs:127`.
- **Scenario:** `cx.eval_is("FV(0.5%/month, 30 years, -100 USD/week)", "436,775.70 USD")`
  passes, even though stderr carries a `convention` warning. Its doc comment says
  "exits 0 printing exactly `shown`, and no warning". Later phases will rely on that
  comment (case 7's "warnings `[]`").
- **Fix:** assert `out.stderr.is_empty()`, or correct the doc comment.

### F9 — nit: case 2's oracle part asserts too little
- **Where:** `tests/builtins.rs:656`.
- **Scenario:** the needle `"w"` is always found in the output, because the path
  `…/w.vx` contains it. The design's row 2 also asks for `oracle.py --check` on
  `finance.vx` to pass, but case 2 doesn't run it. Only the unit test
  `the_oracle_agrees_with_every_closed_form_reference` does.
- **Fix:** look for `w.vx:2: w: stated 430506.4467654 USD, oracle 436775.6968964 USD`,
  and run `--check` on `finance.vx` inside case 2.

### F10 — nit: misaligned annotation in the §13.2 isolated example
- **Where:** `SPEC.md` §13.2 example: the `saved` line's `# =>` is at column 60, while
  `payment`'s is at column 52.
- **Fix:** align them (cosmetic).

Verdict: **CHANGES REQUESTED** (no blockers; should-fix F1–F4).

## Resolution

Fixed by the author in fresh commits on `feat/builtins`, each with a reproducing test seen
failing first (except F7 and F10, which are spec text). Gates (nextest, clippy, the
Windows-target clippy, fmt, `calc --check SPEC.md`, `oracle.py --check tests/builtins/`)
pass on every commit from `eaf863b` (`git rebase --exec`); `perf.py --enforce
aarch64-apple-darwin` is within every limit.

- **F1 — fixed in c0a27b5.** `check_file` fails on every `parse` error from
  `calc --check --json`, and reads back every annotated top-level declaration with one
  `get --json`: its `display` must be its annotation (`<file>:<line>: <name>: annotated
  12.5779, vinex !parse`). Test: `the_harness_fails_on_an_unparsable_case` (the review's
  `b` and `c` lines). Grid cells and table rows aren't read back yet (no file has them
  until phase 6, which adds them for `excel.vx`).
- **F2 — fixed in 96ba6a6.** `FV`/`PV` with a payment converted into the rate's period
  and a `type` other than 0 is `arg`: "payments at the start of each month need a monthly
  rate", hint "give the rate the payment's period: `6%/year to %/month`" (the design's
  wording, built from the rate as written and the payment's period). §13.2's bullet says
  so; `finance.vx` has `start = FV(6%/year, 10 years, -100 USD/month, 0 USD, 1)` with
  `# ref closed-form = !arg` (the oracle agrees). Test:
  `a_start_of_period_payment_per_a_shorter_period_is_arg`. Case 5 stays in `PENDING`: its
  other two lines (non-whole payment count, a month that isn't whole weeks) are phase 2's.
- **F3 — fixed in 8ccd2c4.** The oracle's money rule: two currencies, or a plain
  non-zero beside a quantity, is `!unit-mismatch`; any other pair of different units
  (`km`, `m`) is `unsupported`, since vinex converts them and the oracle can't. Test:
  `the_oracle_mixes_no_units_it_cannot_convert`.
- **F4 — fixed in 8bdea4b.** A fraction is shown only when short, judged on bit lengths
  before any digit is built; `sys.set_int_max_str_digits(0)` where it exists; `--check`
  catches `ValueError` only around reading the stated value and shows an oracle value too
  long for a fraction as its decimal, "(fraction too long to show)"; any other exception
  is one line on stderr, exit 1, never a traceback. Test:
  `the_oracle_shows_a_huge_exact_result` (`FV(6%/year, 99999 years, -1)`, 0.07 s; the
  `1/2` vs `FV(5%, 5000, -1)` fixture).
- **F5 — fixed in 31c29d3.** A number with a letter glued to it (`1e5`) and units other
  than time, currency codes and `kg`, `g`, `km`, `m` are `unsupported`. Test:
  `the_oracle_refuses_unknown_units_and_exponents`.
- **F6 — fixed in 34ae7c1.** Both checkers fail on a line that reads as a reference but
  isn't written exactly (indented, `#ref`, `# vinex-rule` without `§`): "malformed
  reference". The oracle now reads only the `.vx` files directly in a directory, as the
  harness does. Tests: `malformed_references_fail_both_checkers`,
  `the_oracle_reads_a_directory_as_the_harness_does`.
- **F7 — fixed in a821ec1.** §8.3 rule 6 lists payments converted into the rate's period
  (`FV(0.5%/month, 30 years, -100 USD/week)`). Phase 2 adds `NPV` values when it ships
  them.
- **F8 — fixed in 6bf913d.** `Cx::eval_is` asserts stderr is empty. Test:
  `eval_is_fails_on_a_warning`.
- **F9 — fixed in 6bf913d.** Case 2 looks for the whole line
  `w.vx:2: w: stated 430506.4467654 USD, oracle 436775.6968964 USD` and runs
  `oracle.py --check` on `finance.vx` (seen failing with the oracle's wording altered).
- **F10 — fixed in a821ec1.** The `saved` annotation is aligned with `payment`'s.
