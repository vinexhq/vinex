# M3b design review: Built-in semantics (`plans/m3b-builtins.md`, draft 1)

- **Reviewer:** Claude Opus 5.5, fresh-context adversarial design reviewer (not the author)
- **Commits:** `4e79715` (design draft 1), on base `4db0429`
- **Date:** 2026-12-10

## Material

- `plans/m3b-builtins.md` (draft 1), all sections
- `plans/roadmap-0.1.md`: §2 contract, §3 release criteria, M3b entry, §9 human gates
- `plans/prototype-audit.md` (M3b section) and `plans/prototype-audit/area-b.md` (B3, B12,
  B13, S1–S3, S6–S12, S16, S17, S19, S20, N1–N3, N7, N9)
- `plans/m3a-language-core.md` §1.4, §4, §9, §10; `plans/m3a-language-core/phase-06-*.md`
- `plans/retrospectives/m3a-language-core.md`
- `SPEC.md` §5, §8.2, §8.3 (unit algebra 5, 6), §8.4, §9.7, §10.2, §11.2, §12, §13, §14.6
- `src/functions.rs` (`arity_of`, `BUILTINS`, `finance`), `src/ops.rs` (Excel-mode text
  comparison)
- Rules: `CLAUDE.md`, `.claude/rules/{design-and-planning,phases,tdd,policies,workflow}.md`

**Verification:** debug build of `4e79715`. Every "today" claim in §1–§2 was run with
`vinex eval`/`get`. Every finance value in §1.1, §1.6 and E2E cases 1–8 was recomputed with
Python `fractions`. Excel behaviour was checked against Microsoft's documented examples
where I know them. Scratch files are in `/private/tmp/m3brev/`.

## Checklist

- [x] Required sections present (surface, spec changes, non-goals, unknowns, POC, E2E with
      invalid inputs, phases)
- [x] Finance values recomputed independently: all §1.1 and E2E 1–8 values are right
      (`15,816.95`, `8,832.10`, `16,387.93`, `1,318.0795`, `1,233.56`, `-1,789.70`,
      `-1,798.6516`, `-6.1954`, `-12.95`, the FV fraction, `1,188.4434`, `-59,777.1459`,
      `-1,037.0321`)
- [x] `FLOOR`/`CEILING` examples match Excel's documentation; 2026-12-10 and 2026-03-05
      are Thursdays; `WEEKDAY` types 1/2/3/16 are right
- [ ] Semantics fully specified: no. Finance periods, the `TEXT` grammar, Excel-mode
      reference arguments, and D2 in Excel mode are open (B1, S1, S2, S4, S5)
- [ ] Consistent with SPEC and M3a: no. D2 in Excel mode contradicts §10.2; raw text
      contradicts §5 with no §5 change listed (S1, S3)
- [ ] Reference plan (D4) feasible and honest about the roadmap: no (B2, S6–S8)
- [ ] Mutation plan feasible: partly (S9, S10)
- [ ] Breaking changes fully called out: no (S11)
- [x] Phase 1 writes the full PENDING E2E; every case has an exact expectation
- [ ] Phase dependencies explicit; phase 1 the thinnest path: no (N5)

## Findings

### B1. A per-time payment longer than the rate's period is spread over periods, which gives wrong money

- **Severity:** blocker
- **Where:** §1.1 ("every other argument is brought to it"), §1.8 finance row, §3 §13.2
  rewrite
- **Scenario:** under the design, `FV(0.5%/month, 1 year, -1200 USD/year)` is converted to
  `-100 USD/month` over 12 periods, giving `1,233.56 USD`. The cash flow is one 1,200 USD
  payment at the end of the year, so the right value is `1,200.00 USD`. Over 30 years,
  `FV(0.5%/month, 30 years, -12000 USD/year)` gives `1,004,515.04 USD` under the design,
  against `977,189.38 USD` for annual payments with monthly compounding: 27,325.67 USD
  (2.8%) too high, shown as exact.

  The roadmap's direction, a monthly payment with a yearly rate, has a defensible
  convention: sum the payments into the period, with no interest inside it. The reverse
  direction has no such convention, because it moves cash earlier.

  `type` is also undefined for a converted payment. `FV(6%/year, 10 years, -100 USD/month,
  0, 1)` becomes 1,200 USD paid at the start of each year, `16,765.97 USD`, which models
  neither monthly-in-advance payments nor anything Excel can express.
- **Fix:** convert a per-time payment only when its period is no longer than the rate's,
  and write the convention in §13.2: payments are summed per rate period and treated as
  paid at the period's end (or start, for `type` 1). Otherwise give `arg`, with the hint
  "give the rate the payment's period: `(1 + r)^12 - 1` per year, or `r to %/year`".
  Alternatively, make this a decision (D6) with the numbers above. Add both directions and
  `type` 1 as E2E cases.

### B2. D4 changes a signed-off release criterion and adds a human gate the roadmap doesn't list

- **Severity:** blocker
- **Where:** §1.6, §5 (first row), §9 D4; roadmap §3 "Correctness" and §9
- **Scenario:**
  - Roadmap §3 requires "reference values checked against LibreOffice (pinned version) or
    hand-verified Excel results". D4 replaces this with Python closed forms, plus
    Microsoft's documented examples, plus an optional human Excel run. It doesn't amend the
    roadmap.
  - The human Excel run is a manual check, so `workflow.md` requires it in the roadmap's
    human-gate list ("The current list is in the active roadmap"). Roadmap §9 lists only
    Claude Desktop and the announcement.
  - The design says "the phase doesn't wait", and defines no exit rule for `# ref
    unverified`. M3b can therefore be merged with `TEXT(-0.4, "0")` → `"-0"`,
    `PMT(…, 2)` → `-6.1954`, `CEILING(x, 0)` → `0` and General-format thresholds all
    unverified. The release criterion is then claimed but not met.
  - If the human's Excel later disagrees (for example `TEXT(-0.4, "0")` is `"0"`), that is
    a user-visible change after sign-off, with no owner and no phase.
  - Practical problem: a "sheet to paste" of English formulas such as
    `=TEXT(-0.4, "0")` fails in an Excel set to a locale with `;` separators or localised
    function names.
- **Fix:**
  - Add the roadmap amendments to §3 as a "Roadmap changes" row for sign-off:
    - the criterion's text (closed forms and documented examples count as references);
    - a §9 gate, "one-off Excel check of M3b's `excel` references".
  - State the exit rule: either M3b's PR isn't opened while any `unverified` remains, or
    the remaining ones are listed as M12 items and the harness fails at M12.
  - Make the human check produce data, not a paste. Ship the sheet as a list of formulas
    with an English-locale instruction (or `FORMULA` property via a script), plus a column
    for the observed value. The phase then turns the recorded values into references, and
    any disagreement goes to the human as a deviation.

### S1. D2 in Excel mode contradicts §10.2 and Excel equality, and would regress today's behaviour

- **Severity:** should-fix
- **Where:** §1.8 "Text ordering", D2, §13.6 ("Excel-mode text order approximates…")
- **Scenario:** in a grid, `C1: = "a" == "A"` is `true` today (§10.2: "text comparison is
  case-insensitive", `src/ops.rs:442`). `C2: = "A" < "a"` is `false` today, as in Excel.
  The design orders "by the lowercase text, then code point", so `"A" < "a"` becomes
  `true` while `"A" == "a"` stays `true`, and `<` and `==` then disagree. Excel gives
  `FALSE` for `"A" < "a"`. §10.2 already settles the Excel-mode half of D2, so that half
  isn't a decision.
- **Fix:** in Excel mode, `<`/`>` compare lowercase only, as today (`src/ops.rs:515`). Use
  code point only as the stable tiebreak inside `sort by`, which isn't `<`. Add
  `"A" < "a"` → `false` (grid) to case 35 or 41.

### S2. Excel mode ignores Excel's difference between reference and literal arguments; case 37's `MIN(A4, 3)` passes by coincidence

- **Severity:** should-fix
- **Where:** §1.5, §1.8 coercion table, §3 §10.2
- **Scenario:** Excel's documentation for `MAX`/`MIN`/`SUM`/`AVERAGE` says: "If an argument
  is an array or reference, only numbers in that array or reference are used… logical
  values, or text in the array or reference are ignored." A single cell is a reference.
  With `A4: "5"` and `A3: true`:
  - Excel gives `MAX(A4, 3)` = 3, `SUM(A3)` = 0 and `MAX(A3, 0)` = 0.
  - The design's table ("applied to every built-in argument by what the parameter takes";
    text "read as a data cell", bool `1`) gives 5, 1 and 1.
  - Case 37's `MIN(A4, 3)` = 3 under both rules, so it can't tell them apart.

  The audit's own expectation (`MAX(A3, 0)` → `1`) is wrong. SPEC §10.2's "convert direct
  arguments" is ambiguous on exactly this point.
- **Fix:** define "direct argument" as a literal or computed value, and say a cell
  reference or range is skipped by the aggregates. Replace `B2` with `MAX(A4, 3)` → `3`,
  and add `SUM(A3)` → `0` and `SUM(TRUE, 1)` → `2`. Correct B-S16 in the findings table.

### S3. Raw text for numbers, dates and booleans is an implicit conversion that §5 forbids, and §5 isn't in the spec changes

- **Severity:** should-fix
- **Where:** §1.2, §1.8 "What text functions see", D5, §3 (no §5 row except ordering),
  §13.6
- **Scenario:** SPEC §5 says "Outside Excel mode there is no implicit conversion between
  types". The audit's B13 expected answer was a `type` error, with `&` as the only
  exception. The roadmap forces `LEN(1234567)` → `7`, but the design goes further:
  - `LEN(true)` → `4` and `LEFT(true, 1)` → `"t"`, where Excel gives `"T"`. This
    difference is missing from §13.6.
  - `LEN(2026-01-05)` → `10`, where Excel gives 5, the serial's length.

  D5 then cites §5 to reject quantities. The rule and its justification contradict each
  other.
- **Fix:** add a §5 row to §3 that names the exception (character functions read a plain
  number's canonical text). Decide booleans and dates explicitly: either `type`
  (consistent with §5 and with D5's reasoning), or raw text with the `"true"` vs `"TRUE"`
  difference listed in §13.6. Specify the Excel-mode rule for a quantity with a unit in a
  `table … excel` (General of its number, or `type`).

### S4. The `TEXT` grammar contradicts itself and leaves common codes unspecified

- **Severity:** should-fix
- **Where:** §1.8 `TEXT` row, E2E 16–18
- **Scenario:**
  - The grammar `[#,][#…][0…][.[0…][#…]][%]` allows a comma only as a leading `#,`, but the
    prose says "`,` anywhere in the integer part groups thousands". `TEXT(1234567, "0,000")`
    is therefore either `arg` or `"1,234,567"`.
  - `TEXT(5, "0.##")` is `"5."` in Excel: the point is printed when every decimal is an
    omitted `#`. The rule only covers a literal trailing `.`, so the design likely gives
    `"5"`.
  - Date tokens: is `TEXT(d, "YYYY-MM-DD")` `arg`? Excel's date codes are
    case-insensitive, and agents often write upper case.
  - `TEXT(2026-03-05, "0")` (a date with a number format; Excel gives `"46086"`) and
    `TEXT(5, "yyyy-mm-dd")` (a number with a date format) are unspecified outside Excel
    mode.
- **Fix:**
  - Write the grammar so it matches the prose, or the reverse.
  - Pin `"0.##"` → `"5."`.
  - Accept date tokens case-insensitively, or give `arg` with the lowercase hint.
  - Give `type` for each kind mismatch outside Excel mode, with a hint.
  - Add these to case 16–18.

### S5. Finance units are still underspecified beyond B1

- **Severity:** should-fix
- **Where:** §1.8 finance row, §3 §13.2 and §8.3 rule 6, phase 1 ("`NPV` units" with no
  rule)
- **Scenario:**
  - `NPV(5%/month, 100 USD/month)` is `95.24 USD/month` today. The design says NPV's
    result is "the money unit" but never says whether NPV values may be per time.
  - `PMT(5%, 10, 100 USD/seat)`: is `USD/seat` an "amount" (per-seat economics) or `arg`?
    "Amount" is never defined. Which units are "per time": any unit with a time dimension
    in the denominator?
  - `FV(5%, 10, -100 kg)`: "one money unit" suggests currencies only. Is a non-currency
    unit allowed?
  - `FV(6%/year, 10 years, -100 USD/week)` converts week to year, which warns
    `convention` today and should. §8.3 rule 6's list names "finance period arguments"
    only, and §3 doesn't update it for payment conversion.
- **Fix:** define "amount" and "per time" by dimension and state NPV's value rule. Say
  "one unit" (any dimension) or restrict it to currencies. Add the payment conversion to
  §8.3 rule 6. Add an E2E case for each.

### S6. 15-significant-digit references for irrational results depend on the OS, and the harness rule says "decimals"

- **Severity:** should-fix
- **Where:** §1.6 harness rules, §4 "characterisation compares irrationals at 15
  significant digits"
- **Scenario:**
  - Inexact results come from platform f64 until M8 (roadmap §4: "may differ by OS"). The
    JSON `value` of `SQRT(2)` is `1.414213562373095`, 16 digits.
  - A 1-ulp difference in `powf` for a fractional `nper` (`FV(6%/year, 18 months, …)`)
    flips the 15th digit whenever the true value lies near a rounding boundary. That
    happens with probability around 1–5% per case, so a suite of hundreds of irrational
    references will fail on one CI OS but not another.
  - The harness also compares "rounded to the reference's decimals", not to significant
    digits.
- **Fix:** compare irrationals with a relative tolerance (for example 1e-12) until M8, and
  tag them `# ref … ~1e-12`. Don't reference character functions applied to inexact
  values (see N9). Run the harness on all three CI OSes.

### S7. The oracle is never re-run, so a reference can't be told apart from a copied vinex output

- **Severity:** should-fix
- **Where:** §1.6 ("run by the implementer, output checked in; no test runs Python"), D4
- **Scenario:** an implementer pastes vinex's own fraction as `# ref closed-form:`. Every
  check passes, and no reviewer can detect it without re-running the script. Python 3 is
  preinstalled on every GitHub runner, and `fractions` is stdlib, offline and
  deterministic, so the stated reason for not running it doesn't hold.
- **Fix:** have `scripts/oracle.py --check tests/builtins/finance.vx` recompute every
  `closed-form` reference and fail on a difference. Run it as a CI step (not a cargo
  test).

### S8. The coverage guard doesn't enforce the roadmap's reference requirement

- **Severity:** should-fix
- **Where:** §1.6 guard, E2E 36
- **Scenario:** case 36 requires "a value case and an error case" per built-in. `PROPER`,
  `TRIM`, `SUBSTITUTE`, `MOD`, `WEEKDAY`, `EOMONTH` and so on can therefore pass with only
  author-written expectations and no `excel-doc`, `excel` or `closed-form` reference. The
  roadmap criterion asks for reference values for every built-in.
- **Fix:** the guard also requires at least one external reference per Excel-named
  built-in, or a `deviation §13.6` line explaining why there is none (`NUMBER`, `UNITOF`,
  `prev`, `row`, `FIRST`, `LAST`).

### S9. "Each case seen failing" is unworkable for characterisation, and `--in-diff` can't check phase 4

- **Severity:** should-fix
- **Where:** §8 preamble, phase 4, `tdd.md`
- **Scenario:** phase 4 characterises about 30 built-ins whose code doesn't change. Each
  case passes on first run, so `tdd.md` requires breaking the code by hand for every case,
  several hundred times. The reviewer's `cargo mutants --in-diff` sees no diff in
  `src/functions.rs` for these functions, so nothing mechanical checks that the cases can
  fail until phase 6.
- **Fix:** for characterisation-only work, define "seen failing" as "the function's
  mutants are caught". Run
  `cargo mutants -f src/functions.rs --re '<the phase's functions>'` per phase, and record
  survivors as findings. Consider `--test-tool nextest`, already the full-gate runner
  since `051d07f`, to cut the 65–107 s per missed mutant.

### S10. `mutants/KNOWN.md` will go stale on every edit, and nothing compares the weekly run with it

- **Severity:** should-fix
- **Where:** §1.7, phase 6, E2E 42
- **Scenario:**
  - cargo-mutants names a mutant by `file:line:col: replace … with …`. Any edit above a
    recorded line invalidates the `KNOWN.md` entry.
  - The weekly job only records durations. A new survivor in `src/functions.rs` added in
    M4 passes the job silently, so roadmap §3's "every surviving mutant is either killed
    or listed" can't be checked.
  - Case 42 only asserts that rows parse.
- **Fix:** key entries by file, function and mutation text without line or column. Put
  equivalents in `.cargo/mutants.toml` `exclude_re`, so they aren't re-run. Make the job
  fail, or at least emit a summary diff, when a survivor isn't in `KNOWN.md`.

### S11. The breaking-changes list misses several output changes

- **Severity:** should-fix
- **Where:** §3 "Breaking changes", §6 differential classes
- **Scenario:** these changes are not called out:
  - `XLOOKUP(1, [1, 2], [3])`: `3` → `arg` (only in the phase 3 classes).
  - `VALUE` of a number becomes exact: `VALUE(1/3) * 3` goes from `0.999999` to `1`.
  - `TEXT("abc", "0")`: `arg` → `type`.
  - Adding `FLOOR`/`CEILING` as built-ins makes a file with `fn floor(x, s) = …` or
    `fn Ceiling(…)` a `duplicate-name` error in `check`, exit 1 (verified with `fn round`).
    Its calls then reach the new built-in, with different arity and semantics. Agents
    that met `unknown function FLOOR` are exactly who would write such a function.
- **Fix:** list all four in §3 and in the phase 2/3 differential classes. Add a case for
  `fn floor` → `duplicate-name`.

### S12. Empty `AND`/`OR`/`XOR` becoming `arg` is a real decision hidden among "straightforward fixes"

- **Severity:** should-fix
- **Where:** §1.8 "Empty inputs", §9 straightforward fixes, E2E 29
- **Scenario:** `IF(AND((orders where total > 1000).paid), "ok", "check")` with no
  matching rows is `"ok"` today (`AND([])` is `true`, the vacuous truth). Under the design
  it becomes `!arg`, and `IF` propagates it. vinex filters tables in place, where Excel
  works on ranges that are rarely empty, so this pattern is far more common in vinex.
  `SUM([])` = 0 and `MIN([])` = 0 follow Excel's "empty is neutral" rule. Only the
  booleans would error.
- **Fix:** move it to §9 as D6 or D7 with the options (Excel's `#VALUE!` versus the
  vacuous truth, with `true`/`false`/`false`), and list it in §13.6 if it differs from
  Excel.

### N1. Excel-mode serial 0 and booleans as dates differ from Excel beyond "one less"

- **Severity:** nit
- **Where:** §1.8 coercion table, §13.6
- **Scenario:** grid `= YEAR(A9)` with `A9` empty: the design gives serial 0 =
  `1899-12-30`, so `1899`; Excel gives `1900`, because serial 0 is "1900-01-00". `DAY(A9)`
  is `30` in the design and `0` in Excel. `YEAR(TRUE)` is `type` in the design's table,
  while Excel coerces TRUE to 1, giving `1900`.
- **Fix:** list both in §13.6 with these examples, or map serials 0–60 as Excel does for
  `YEAR`/`MONTH`/`DAY`.

### N2. D3's justification is wrong

- **Severity:** nit
- **Where:** D3, §1.8 `0^0` row
- **Scenario:** finance computes `(1 + r)^n` with `num::pow_int` (`src/functions.rs`,
  `finance`), not with `^`/`POWER`. `(1 + r)^0` is `0^0` only when `r` is −100%, so D3
  doesn't affect finance in either mode.
- **Fix:** drop the claim, and justify (c) on its own: the maths convention, and Excel's
  `#NUM!` where Excel is promised.

### N3. Case 32 says "one argument too many" but its examples have too few

- **Severity:** nit
- **Where:** E2E 32
- **Scenario:** `MID("a", 1)`, `PMT(1, 2)`, `SUM()` and `NPV(1)` are below the minimum, and
  a variadic `SUM` can't take too many.
- **Fix:** "min − 1 and, when finite, max + 1 arguments, generated from `arity_of`".

### N4. Factual slips

- **Severity:** nit
- **Where:** §10, §1.5
- **Scenario:**
  - `BUILTINS` has 71 entries (69 Excel-named, plus `PREV` and `ROW`), not 72, so M3b
    ends with 73, not 74.
  - §1.5's "today" for `B6` is `"x0.333333"`, not `"x0.3333"`.
- **Fix:** correct both.

### N5. Phase dependencies are implicit, and phase 1 isn't the thinnest path

- **Severity:** nit
- **Where:** §8
- **Scenario:**
  - Phase 5 depends on phase 2's raw-text path, phase 3's `FLOOR`/`CEILING` and D1
    machinery, and phase 4's `WEEKDAY` types and `DATE`. None of this is stated, as
    `design-and-planning.md` requires.
  - Phase 1 bundles five findings, NPV units, the oracle, `mutants.toml` and three timing
    shapes.
- **Fix:** add a "Depends on" line per phase. Consider making phase 1 the roadmap `FV`
  case, the harness and the PENDING test, and moving the rest of finance to phase 2.

### N6. D1's hint suggests `INT`, which floors negatives, while Excel mode truncates

- **Severity:** nit
- **Where:** §1.3, E2E 26
- **Scenario:** `ROUND(1234, -1.5)`: following the hint gives `INT(-1.5)` = −2, so
  `1,200`. Excel truncates to −1, giving `1,230`.
- **Fix:** hint `ROUNDDOWN(x, 0)` (toward zero), or name both.

### N7. D2 mentions "`MEDIAN` keys"

- **Severity:** nit
- **Where:** §1.8 "Text ordering"
- **Scenario:** `MEDIAN(["a", "b"])` is a `type` error ("MEDIAN needs numbers"), so no
  text ordering is involved.
- **Fix:** remove it.

### N8. The harness can't use `calc --check`'s exit code

- **Severity:** nit
- **Where:** §1.6
- **Scenario:** a file with `x = 1/0  # => !type` and `y = 2 + 2  # => 5` exits **1**
  (errors), not 3, under `calc --check`. Every characterisation file has error cases, so
  the exit code never shows staleness.
- **Fix:** the harness asserts `files[].changes == []` (or no `stale-annotation`) from
  `--json`.

### N9. Raw text of inexact values changes in M8 and may differ by OS

- **Severity:** nit
- **Where:** §1.8 "What text functions see"
- **Scenario:** `LEN(SQRT(2))` is `17` now (shortest f64 form, `1.414213562373095`) and
  about `35` after M8's 34-digit contract. `RIGHT(SQRT(2), 1)` depends on libm.
- **Fix:** say so in §13.3, and keep such cases out of the characterisation files until M8.

### N10. Text limit and `MOD` exactness wording

- **Severity:** nit
- **Where:** §3 (no §14.6 row), §13.6
- **Scenario:**
  - `TEXT(1e9999, "0")` builds 10,000 characters, but §14.6's list of text-making
    functions doesn't include `TEXT` or raw-text conversion.
  - §13.6 says `MOD` is "exact for any quotient", while phase 3's shape allows
    `MOD(1e9999, 1e-9999)` to be `limit`.
- **Fix:** add `TEXT` and the character functions to §14.6. Say "exact within §8.1's
  range".

### N11. B13's `CONCAT` bullet is silently not fixed

- **Severity:** nit
- **Where:** §2 B13 row, "None rejected"
- **Scenario:** the audit lists `CONCAT("a", 1/3)` → `"a0.333333"` as part of B13. The
  design keeps display text (§11.2), so `LEN("" & 1234567)` = 9 while `LEN(1234567)` = 7.
  Defensible, but it is a rejection of that bullet, not a fix.
- **Fix:** mark that bullet rejected, with the reason, and put this example in §13.3.

### N12. §3 refers to example names that §1.1 doesn't have

- **Severity:** nit
- **Where:** §3 §13.2 row
- **Scenario:** "§1.1's `saved`, `monthly`, `due`": §1.1 has only `eval` lines.
- **Fix:** give the exact isolated block to be added.

### N13. `COUNTBLANK("")` isn't a checkable Excel fact

- **Severity:** nit
- **Where:** §5 first row
- **Scenario:** Excel's `COUNTBLANK` accepts only a range, so `=COUNTBLANK("")` is a
  formula error. That cells returning `""` are counted is already in Microsoft's
  documentation.
- **Fix:** use `excel-doc` for it, and drop it from the human sheet.

### N14. `DATE`'s year range: argument or result?

- **Severity:** nit
- **Where:** §1.8 `DATE` row, E2E 33
- **Scenario:** `DATE(0, 13, 1)` has year argument 0, which is outside "years from 1 to
  9999", but its result `0001-01-01` is in range (§8.4 checks the computed date).
- **Fix:** state which applies, and add the case.

## Verdict

**CHANGES REQUESTED.** There are 2 blockers (B1, B2) and 12 should-fix items (S1–S12).

## Resolution


Draft 2 (`plans/m3b-builtins.md`, same branch) answers every finding. Values new in draft 2
were recomputed with Python `fractions`; "today" values were re-run on `4db0429`.

- **B1 — fixed, with a model rather than an error.** §1.1 states one rule: interest is
  added at the end of each rate period, and a payment earns from the first period end at
  or after it is paid. A payment period shorter than the rate's sums the payments per
  period (unit conversion; the roadmap's `15,816.95 USD`); `type` 1 there is `arg` with the
  hint `6%/year to %/month`. A longer one uses Excel's formula at the rate per payment
  period `R = (1 + r)^k − 1`; `k` and the number of payments must be whole, else `arg`.
  `FV(0.5%/month, 30 years, -12000 USD/year)` = 977,189.3769… exactly, equal to the
  brute-force sum of the 30 payments; `type` 1 1,037,460.28; `PV` 162,254.41; `k = 1`
  reproduces Excel's `FV`. E2E cases 3–5 cover both directions, `type` 1, the weekly
  `convention` warning and the three `arg` errors; §3 gives the new isolated §13.2 block.
- **B2 — fixed without a human gate.** Draft 1's Excel check is dropped. References are
  Microsoft's documented examples (`excel-doc`, cited by URL) and closed forms that
  `scripts/oracle.py --check` recomputes in CI; behaviour no reference covers is a
  `vinex-rule` citing SPEC §13.6, and undocumented Excel-mode corners stay unverified
  until 0.2's importer, as roadmap §2 already plans for Excel mode. That widens the §3
  criterion's wording, so it is D1 in §9 with the exact amendment quoted; §9 (human gates)
  is unchanged. No `# ref unverified` tag exists, so it needs no exit rule.
- **S1 — fixed.** Excel mode keeps lowercase comparison for `<` and `==`; `sort by` is
  stable. `"A" < "a"` → `false` is `g.B12` in §1.5 (case 41). Code point applies outside
  Excel mode only, which §5's case-sensitive `==` settles, so draft 1's D2 is folded.
- **S2 — fixed.** §1.8 defines the reference rule: aggregates skip text and booleans from
  a cell reference, range, or (in `table … excel`) a column read in its row, and convert
  only literals and computed values. §1.5 has `MAX(A4, 3)` → 3, `SUM(A3)` → 0,
  `SUM(TRUE, 1)` → 2; case 42 has `MAX(A3, 0)` → 0, case 45 the table column. B-S16's
  audit expectation is marked corrected in §2.
- **S3 — fixed.** Only plain numbers (also `%`, `‰`) get canonical text; quantities, dates
  and booleans are `type` in character functions, in both modes for quantities. §3 adds
  the §5 row. Excel mode: booleans `TRUE`/`FALSE`, dates their serial in General. Draft 1's
  D5 is folded into this rule.
- **S4 — fixed.** One grammar, matching the prose (§1.8): commas only between integer
  placeholders, a scaling comma is `arg`; the point is always printed (`"0.##"` → `"5."`);
  date tokens case-insensitive; kind mismatches `type` outside Excel mode, the serial in
  it. Case 19–21 add `0,000`, `0.##`, `YYYY-MM-DD`, `#,##0,`, both mismatches.
- **S5 — fixed.** "Amount" is time exponent 0, "per time" −1, others `arg`; any dimension
  is allowed (`USD/seat`, `kg`); `NPV` values follow the payment rule
  (`NPV(5%/month, 100 USD/month)` → `95.24 USD`; longer periods and plain rates `arg`);
  §8.3 rule 6 gains payments and `NPV` values. Cases 3, 9, 11.
- **S6 — fixed.** Irrational references are tagged `closed-form ~1e-12:` and compared with
  relative tolerance 10⁻¹² until M8; the harness is a cargo test, so it runs on all three
  CI OSes; character functions of inexact values are excluded (N9).
- **S7 — fixed.** `closed-form: <call> = <value>` names an `oracle.py` function;
  `scripts/oracle.py --check tests/builtins/` recomputes them in a Linux CI step (Python
  standard library only). Case 2 includes a copied-value file that `--check` must reject.
- **S8 — fixed.** The guard (case 40) requires an `excel-doc` or `closed-form` reference
  per Excel-named built-in; the vinex-only ones (`NUMBER`, `UNITOF`, `ROWS`, `FIRST`,
  `LAST`, `prev`, `row`) need a SPEC citation instead; `ROUNDBANK` gets a closed form.
  Phase 1 checks every Excel-named built-in's documentation page has a usable example.
- **S9 — fixed.** "Seen failing" for characterisation-only cases means the mutants of the
  phase's group are caught; phase 2 splits the dispatch into one function per group so
  `--re` targets it; `test_tool = "nextest"`. Survivors are review findings.
- **S10 — fixed.** `KNOWN.md` keyed by file, function, mutation text and source-line text
  (no line/column); equivalents in `exclude_re` with reasons; `scripts/mutants.py`
  compares, and the weekly job fails on an unrecorded survivor (case 46 tests a shifted
  line and a new survivor).
- **S11 — fixed.** All four are in §3's breaking changes and the phase 3/4 differential
  classes; case 28 is `fn floor` → `duplicate-name`. Also added: `LEN(true)`/dates → `type`,
  `NPV`'s unit, `CONCAT()`.
- **S12 — raised as D2** in §9: (a) Excel's `arg` everywhere; (b) vacuous truth
  (`true`/`false`/`false`) outside Excel mode, `arg` in Excel mode. Recommended (b), listed
  in §13.6. Case 33 depends on it.
- **N1 — fixed.** §1.8 lists serial 0 and `TRUE` as dates (`YEAR` 1899 vs 1900, `DAY` 30
  vs 0) for §13.6; case 42 has `YEAR(A9)` → 1,899.
- **N2 — fixed.** `0^0`'s justification is the maths convention outside Excel mode and
  §10.2's promise of Excel's `#NUM!` in it; the finance claim is gone. No longer a decision.
- **N3 — fixed.** Case 36: min − 1 and, when finite, max + 1, generated from `arity_of`.
- **N4 — fixed.** 71 built-ins (69 + `prev`, `row`), 73 after; `B6` today `"x0.333333"`.
- **N5 — fixed.** Every phase has "Depends on". Phase 1 is now the roadmap `FV` case, the
  harness, `oracle.py` with its CI step and the PENDING test; the rest of finance is
  phase 2. Seven phases. Commands updated to `051d07f`'s rules (focused
  `cargo nextest run <filter>` per cycle, the full nextest gate before every commit).
- **N6 — fixed.** The hint names `ROUNDDOWN(x)` (toward zero, as Excel truncates) and
  `ROUND(x)`.
- **N7 — fixed.** Removed with draft 1's D2.
- **N8 — fixed.** The harness asserts `files[].changes` is empty in `--json`.
- **N9 — fixed.** §1.6 and §1.8 say inexact values' text changes in M8; such cases are
  kept out until then.
- **N10 — fixed.** §3 adds the §14.6 row; `MOD` is "exact within §8.1's range".
- **N11 — fixed.** B13's `CONCAT` bullet is marked rejected in §2 with the reason (§11.2);
  §1.2 and case 15 have `LEN("" & 1234567)` = 9 beside `LEN(1234567)` = 7.
- **N12 — fixed.** §3 gives the exact isolated §13.2 block.
- **N13 — fixed.** `COUNTBLANK` of `""` uses `excel-doc`; there is no human sheet.
- **N14 — fixed.** The range applies to the result: `DATE(0, 13, 1)` → `0001-01-01`,
  `DATE(0, 1, 1)` `domain` (case 37); Excel mode adds 1900 to years 0–1899.

## Re-review (2026-12-10)

- **Reviewer:** the same fresh-context agent as round 1; a scoped re-review of
  `git diff 1c3dd93..7f0adeb` (draft 2) and the Resolution above
- **Verification:** draft 2's new values were recomputed with Python `fractions`:
  - `FV(0.5%/month, 30 years, -12000 USD/year)` = 977,189.3769… The exact fraction equals
    the brute-force sum `Σ 12000·1.005^(360−12j)` for j = 1…30.
  - `type` 1: 1,037,460.28. It equals the brute-force sum with payments at the start of
    each year.
  - `PV`: 162,254.41.
  - `FV(0.5%/month, 1 year, -1200 USD/year)`: 1,200.
  - The roadmap case: 15,816.95.
  - The weekly payment: −434.8125 USD/month, and `FV` 436,775.70.
  - `FV(5%, 10, -100 kg)`: 1,257.7893.

  All are right. (Nit: the fraction has 804 numerator and 798 denominator digits, not
  "797 digits".)

### Status of round-1 findings

| Finding | Status | Note |
|---------|--------|------|
| B1 | **resolved** | The model is coherent, and both directions and `type` 1 are verified exactly. One gap remains: R2, a zero rate |
| B2 | **resolved** (one should-fix left: R3) | The amendment is honest, quoted exactly and put to the human as D1. No hidden gate remains, since §9 is unchanged and the human check is dropped. Undocumented Excel-mode corners are openly deferred to 0.2's importer, consistent with roadmap §2 |
| S1 | resolved | `g.B12`, case 44 |
| S2 | resolved, with a regression | R1: the reference rule is wrong for `AND`/`OR`/`XOR` |
| S3 | resolved | §5 row added; booleans and dates are `type` |
| S4 | resolved | The grammar matches the prose; cases 19–21 |
| S5 | resolved | Amount and per time are defined by dimension; NPV values; §8.3 rule 6 |
| S6 | resolved | Tolerance 10⁻¹²; the harness runs on all three OSes |
| S7 | partly | R3 |
| S8 | resolved | Case 40 |
| S9 | resolved | Per-group `--re` after the dispatch split |
| S10 | resolved | Line-free keys and `scripts/mutants.py`; case 46. Minor: two identical source lines in one function collide, so add an occurrence index |
| S11 | resolved | All four listed; case 28 |
| S12 | resolved | Now D2. Recommendation (b) is sound and matches today's values (`AND([])` true, `OR([])`/`XOR([])` false, verified) |
| N1–N14 | resolved | Each checked in the draft |

### New findings

**R1 — should-fix — §1.8 "Excel-mode coercions", the reference rule.**

The rule lists `AND`, `OR` and `XOR` among the aggregates that skip "text and booleans that
come from a reference". Booleans in references are exactly what these functions read.

- **Scenario:** with grid `A3: true`, `= AND(A3)` would skip `A3`, find no logical value,
  and give `arg` under D2. Excel gives TRUE. In `table t excel`, `ok = AND(paid)` gives
  `arg` on every row.
- **Microsoft's documentation** for `AND`/`OR`/`XOR`: "If an array or reference argument
  contains text or empty cells, those values are ignored." Booleans and numbers in
  references count, and a number is true when non-zero.
- **Fix:** for `AND`/`OR`/`XOR`, a reference skips only text and blanks. Add
  `= AND(A3)` → `true` and `= OR(A1:A4)` (with `A1: 5`) → `true` to cases 42–45.

**R2 — should-fix — §1.1 longer-period formula, a zero rate.**

With `r = 0`, `R = (1 + r)^k − 1 = 0`, so both formulas are 0/0. Excel's own formula has
the separate zero-rate branch `FV = −(pv + pmt·nper)`, and today's code has one too. Reused
as written, with `n` periods, it gives 12× too much.

- **Scenario:** `FV(0%/month, 30 years, -12000 USD/year)`. The right value is
  `360,000 USD` (N = 30 payments). The existing zero-rate branch would give
  `4,320,000 USD` (n = 360).
- **Fix:** state `r = 0`: `FV = −(pv + pmt·N·…)` and `PV = −(fv + pmt·N)`, with `type`
  irrelevant. Add the case to case 4.

**R3 — should-fix — §1.6 `closed-form` references, D1's "independent script".**

`oracle.py --check` proves that the stated value equals `oracle(<call>)`, and the harness
proves that vinex equals the stated value. A value copied from a wrong vinex is therefore
caught, and case 2 tests that.

But for the unit cases the call's arguments are derived by hand:
`fvk(0.005, 360, 12, -12000)` stands for `FV(0.5%/month, 30 years, -12000 USD/year)`. So
`k`, `n`, `N`, the week/month ratio and the `type` rules are worked out by the same author
as the implementation, and nothing re-derives them independently. That unit and period
logic is exactly the class of bug B12 and B1 were.

- **Scenario:** an author who believes a month is 30 days writes
  `closed-form: fv(0.005, 360, -100*30/7)` for the weekly case and implements the same
  ratio. Both checks pass with the wrong value: the right ratio is 365.2425/12/7, so
  −434.8125 USD/month.
- **Fix:** have `oracle.py` take the call as written, with units (a small parser for
  `%/P`, `n years|months|weeks|days`, `x CUR/P`, and the SPEC §8.3 time factors), and
  derive `k`, `n`, `N` itself. At least cases 3–5 and 11 must use it. The harness also
  checks that a `closed-form` call's text matches the annotated expression's arguments.
- Also reword the amendment's "independent" as "written from Excel's formulas and SPEC,
  not vinex's code, with its unit handling re-derived". CI can't enforce independence;
  only review can.

**R4 — should-fix — §9 "Settled by Excel or the spec", whole-number arguments.**

§8.4's "only a fraction is an `arg` error" is about a date's year, month and day. §13.1
says "semantics match Excel unless stated otherwise", and Excel truncates `LEFT`, `ROUND`
digits, `FIND` start and `EDATE` months. So the spec, if anything, points the other way.

The audit's "spec changes to settle" table assigns B-S7 to M3b's design for human sign-off.
Draft 1 had it as a real choice (D1, with options). Moving it to "settled" removes the
choice from the human's view.

- **Scenario:** `LEFT("abc", 1.9)` gives `arg` under draft 2's "settled" rule; Excel and
  §13.1's default give `"a"`.
- **Fix:** restore it to "Real choices" with both options. The other moved items are
  argued well enough to stay as recommendations: text order (a case-insensitive `<` would
  disagree with `==`), `0^0`, and code points.

**R5 — nit — §1.1, `type` 1 with a shorter payment period.**

"No Excel formula expresses it" is false under the draft's own model. Every payment inside
a period earns from that period's end, so `type` 1 has the same value as `type` 0 (Excel's
formula with `type` 0). Refusing it is still right, because it would silently ignore
`type`.

- **Fix:** give that as the reason.

**R6 — nit — §1.8 `FLOOR`/`CEILING`, significance 0.**

Draft 1 had `CEILING(x, 0)` → `0` (Excel). Draft 2 makes it `div-zero` because "Excel
doesn't document it". Microsoft documents `0` for zero significance on the sibling
`CEILING.PRECISE`/`FLOOR.PRECISE` pages, and Excel's `CEILING(5, 0)` is widely reported as
0.

- **Scenario:** a grid with `= CEILING(5, 0)` gives `div-zero` in the design; Excel gives
  0.
- **Fix:** keep `0` for `CEILING` (at least in Excel mode), or cite why not.

**R7 — nit — D2 rationale.**

"`SUM`, `COUNT`, `MIN` of nothing are already neutral (0)": a minimum of nothing being 0
isn't neutral, it is Excel's convention.

- **Fix:** say "already defined without error".

### Verdict

**CHANGES REQUESTED.** No blockers remain: B1 and B2 are resolved. There are four
should-fix items: R1, R2, R3 and R4. Each is small and local. Per `phases.md`, fixing
them needs no further full re-review; R4 needs the human's choice.

### Resolution (draft 3)

- **R1 — fixed.** §1.8: `AND`, `OR`, `XOR` are out of the aggregates' reference rule; from
  a reference they read booleans and numbers (non-zero is `true`) and skip only text and
  blanks, quoting Microsoft's documentation. Case 42 adds `= AND(A3)` → `true`,
  `= OR(A1:A4)` → `true` and `= AND(A3, A4, A9)` → `true`; case 45 adds `ok = AND(a)` →
  `true` in row 1.
- **R2 — fixed.** §1.1 adds the `R = 0` branch: `FV = −(pv·(1 + r)^n + pmt·N)`,
  `PV = −(fv + pmt·N) / (1 + r)^n`, `type` irrelevant. The test is on `R`, so it also
  covers −200% with an even `k`. New case 4a: `FV(0%/month, 30 years, -12000 USD/year)` →
  `360,000 USD` (also with `type` 1 and for `PV`), and `FV(0%, 10, -100)` → `1,000`
  (today's value, checked).
- **R3 — fixed.** A `closed-form` reference no longer carries a hand-written call: the
  oracle parses the annotated expression as written (literals with `%/P`, `x UNIT/P`,
  durations, dates, `to`) and derives `P`, `Q`, `k`, `n`, `N`, the conversions and the
  `type`/whole-count errors itself from SPEC §8.3's time factors; it states errors as
  `!arg`. Expressions it can't parse are an oracle error, so nothing needs a text match.
  Case 2's third check is the reviewer's scenario: a stated `430506.4467654 USD` (30-day
  month) for the weekly `FV` fails `oracle.py --check` against `436775.6968964 USD`. The
  amendment now reads "a script written from Excel's formulas and SPEC, not from vinex's
  code, that derives the unit and period handling itself", and §1.6 says independence is
  checked in review, not CI.
- **R4 — fixed.** Whole-number arguments are D3 again in §9's real choices: (a) `arg` with
  the `ROUNDDOWN` hint, extending §8.4's date-part rule; (b) truncate as Excel and §13.1's
  default. Recommended (a). Excel mode truncates either way. §1.8, §2, §3 and §13.6 point
  to D3; case 30 gives both outcomes.
- **R5 — fixed.** The reason is now that `type` 1 would give `type` 0's value and silently
  ignore the argument.
- **R6 — fixed, following Excel.** `CEILING(x, 0)` is `0` in both modes (Microsoft
  documents a zero result for a zero significance on `CEILING.PRECISE`/`CEILING.MATH`, and
  Excel's `CEILING` gives it). `FLOOR(x, 0)` stays `div-zero`, Excel's reported `#DIV/0!`,
  listed in §13.6 as undocumented. Case 27 updated.
- **R7 — fixed.** D2 now says "already defined without an error".
- **Digits nit — fixed.** 804-digit numerator, 798-digit denominator.
- **S10 minor — fixed.** `KNOWN.md` keys add the occurrence index among identical lines
  in the function.
