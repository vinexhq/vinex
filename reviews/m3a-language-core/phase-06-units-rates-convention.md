# Phase 6: Units, rates and the `convention` warning

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** db4b4cf..755b865 (f10f37f: phase 5 nit N6; the rest: phase 6)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §6.3, §8.3 incl. unit algebra 6, §8.4, §8.5, §9.3, §12.1, §17.2, Appendix A)
- schema/v1.json (modified: `convention` code)
- scripts/iso4217.py, src/iso4217.rs (new)
- src/ast.rs, src/doc.rs, src/eval.rs, src/lib.rs, src/main.rs, src/ops.rs, src/parser.rs,
  src/report.rs, src/units.rs, src/value.rs (modified)
- tests/cli.rs, tests/contract.rs (modified)
- scripts/perf.py, plans/m3a-language-core.md,
  plans/m3a-language-core/phase-06-units-rates-convention.md (modified)

## Gates
- [x] `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md` at 755b865: lib 296 passed, clippy and fmt clean, `SPEC.md: ok`. In the first full run `tests/cli.rs` had one failure, `calc_keeps_acls_and_extended_attributes` (tests/cli.rs:1024, ACL/xattr). It passed alone and in two more full runs (123/123). This phase doesn't touch it, so it looks flaky (N7).
- [x] `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`: clean.

## What was tried (release build, aarch64; pre-phase = db4b4cf, built in a temporary worktree)
- Rates: case 46 (`r4.vx`) and reversed order; 1,000 random rate graphs (3–8 currencies, random
  pairs, some rates scaled by 1.5) checked against a brute-force Python model (components,
  bridges, and which rates are on loops, with the 20-item limit applied). **0 mismatches.**
  Shuffled declaration order gave the same conversions. Also tried: reverse pairs, self-rates,
  identical duplicates on a loop, rates in Markdown blocks (shared and `isolated`), `set --rate`
  adding and removing a conflict, a self-rate and a reverse rate, lower-case and withdrawn codes
  in `rate`, and loops built from rates near 10^±6000.
- Rate performance: 10,000 rates among the 165 codes, consistent → 0.06 s (pre 0.55 s with
  errors); with one conflicting rate → 0.06 s, one error. A 151-rate chain with 50,000
  conversions from end to end: 4.9 s (pre 12.0 s). No quadratic or exponential path found.
- Unit literals: `100 USD/x`, `5 m/s`, `1 kWh`, `1 km*m`, `3 h/min`, `2 USD/month*year`,
  `10 USD/month*12`, `m^60*m^60`, `m^100*m`, `km^100*nm^100`, `L*m`, `B*bit`,
  `1 day*month^-1*year`, `100 USD/SUM(1,2)`, and `2 USD*A1` / `10 USD/seats` in grids.
  Value-name hints tested in values, function bodies, computed columns, cells and grids.
- Units: built-in names and aliases, case variants, irregular and invariant plurals,
  clashes between plurals, plurals that are keywords or built-in units, `-es`/`-ies` rules.
- ISO 4217: BGN, HRK, SLL, ZWL, ANG, VEF, CUC, MRO, STD, BYR, LTL, EEK, DEM, XEU (withdrawn);
  USN, CHE, CHW, BOV, MXV, COU, UYI, CLF, UYW, VED, XCG, ZWG (current); XTS, XXX (excluded);
  XAU, XAG, XPT, XBA, XSU, XUA, XDR (no minor unit); `usd`, `Usd`, `GBp`.
- `convention`: every trigger in the spec (`to`, `+`/`-`, comparisons, `where`, `sort by`,
  `t[pred]`, `*`/`/`, `SUM`/`MIN`/`MAX`, `PMT` periods, data cells, computed headers, function
  bodies), the non-triggers (`year`↔`month`, `USD/month`↔`USD/year`, `week`↔`day`),
  deduplication, and `check`/`calc`/`get`/`eval -f`/`set` (value and cell, with and without
  `--write`). Locations checked on CRLF files, with Unicode before the cell, and with cells
  padded 0, 1 and 6 spaces.
- Typed columns (N6): blank, errors, unit-compatible results and wrong types for formulas in
  every column type; computed headers; locations on CRLF files, with Unicode, and with extra
  spaces after `=`.
- Determinism: `check --json` on a file with 3 conflicting components, 8 warnings and a
  function body, run 15 times: identical output.
- JSON from `eval`, `eval -f`, `get`, `set` (value and cell), `check` (3 files) and
  `calc` (Markdown) validated against the closed overlay of `schema/v1.json` (Python
  jsonschema, Draft 2020-12): all valid.
- Large inputs (`check`, phase vs pre): a 100,000-row computed column `d = m to days` plus
  `SUM` took 0.93 s vs 0.87 s (2 warnings); a 100,000-row mixed `SUM` 0.33 s vs 0.31 s;
  100,000 `n days/month` literals 0.62 s vs 0.57 s (0 warnings, see B1); 20,000 values each
  converting and reading the previous one 0.29 s vs 0.19 s (19,999 warnings).
- SPEC.md, README.md, `examples/pricing.vx`: `check` is clean (no errors or warnings).

## Checklist
- [ ] Delivers what the phase file asks for. Cases 46–57 pass, but B1 (literal units skip
      `convention`), S4 (`get` misses data-cell conversions) and S5 (date ± a calendar-derived
      unit) don't follow the design's rules.
- [ ] TDD compliance. Most behaviours have unit, CLI or contract tests. Untested: `set` cell
      locations with padding other than one space (S3), two tables with data-cell warnings
      (S2), reverse-pair messages for rates that don't fit the currency's decimals (S6), and
      date ± a calendar-derived unit (S5).
- [ ] Matches SPEC.md. B1 (§8.3 rule 6, "every conversion counts"), S1 (§8.5, "around every
      loop… within one part in 10⁹"), S8 (§8.3 value hint), N5 (§9.3 "checked the same way").
- [ ] Edge cases: S2, S3, S7, N1, N2.
- [ ] Errors: right code, location and hint. S3, S5, S6, S8, N3, N4.
- [x] No panics on user input; no unbounded recursion or quadratic paths on large files. No
      panic found in any input above; rate graphs are linear (bridges and tree), and the
      convention text is made once per unit pair.

## Findings

### B1 — blocker: unit literals convert between calendar and fixed time silently
**Where:** `src/units.rs` `Registry::combine` (calls `mul_in(…, note = false)`) and
`src/parser.rs` (literal → `combine` → `normalize`); implementer's note in the phase file,
Task 5 ("literal units combined at parse time don't").
**Scenario:**
- `vinex eval "20 days/month"` → `0.657098`, no warning. `vinex eval "20 days / 1 month"`
  → the same value **with** `warning[convention]`.
- `vinex eval "160 h/month"` → `0.219033`, no warning. `160 h / 1 month` warns.
- `vinex eval "1 h*month"` → `730.485 h^2`, no warning. `1 h * 1 month` warns.
- `vinex eval "2 USD/h*month"` → `1,460.97 USD`, no warning. Pre-phase gave `2 USD*month/h`:
  this phase **adds** a silent month → h conversion.
- `20 days/month * 12 months` → `7.8852 months`, no warning.

`n days/month` and `n h/month` are among the most natural inputs (working days, billable
hours), and they are exactly the silent 30.436875-day convention the warning exists to show.
SPEC §8.3 rule 6 says "Every conversion counts: … the first unit winning in `*` and `/`", and
§8.3 defines literal combination as "the first unit of each dimension winning as in `*`". The
design (§1.3, principle 4 "No silent conventions") has no exemption for literals. This is an
undocumented, user-visible deviation, and it also undercounts the noise check: 100,000 such
literals gave 0 warnings.
**Expected:** each of these warns `convention` once, at the literal, like the spaced form.
**Fix:** note the conversion in `combine` (and in the `normalize` step that cancels
`day/month` into a number). Carry the notes out of the parser with the literal's span, so
the builder or evaluator can raise them as a warning per formula and unit pair. Add tests
for `20 days/month`, `1 h*month` and `2 USD/h*month`. If the exemption is meant, it is a
user-visible deviation that needs sign-off and a sentence in §8.3.

### S1 — should-fix: the 1-in-10⁹ tolerance is checked against a tree picked by code order, not "around every loop"; renaming a currency changes the verdict
**Where:** `src/units.rs` `RateGraph::build` (each non-tree rate is checked against the BFS
tree rooted at the first code in sort order).
**Scenario** (`tol_AUD.vx`):
```
rate AUD = 1 CAD
rate AUD = 1 CHF
rate AUD = 1 DKK
rate CAD = 1.0000000009 CHF
rate CHF = 1.0000000009 DKK
rate DKK = 1.0000000009 CAD
```
`check` → ok. The loop CAD → CHF → DKK → CAD multiplies to 1.0000000027 (2.7 parts in 10⁹):
`(1 CAD to CHF) to DKK` = 1.0000000018 DKK, while `1 CAD to DKK` = 0.9999999991 DKK. The
same file with `AUD` renamed to `ZAR` (so the tree's root becomes CAD) → `rate-conflict`
at 7:6. SPEC §8.5 promises "around every loop … the rates multiply to 1 within one part in
10⁹" and a verdict that doesn't depend on declaration order. Here the verdict depends on the
currency codes, and some loops that disagree get through.
**Fix:** check agreement exactly (tolerance 0). Exact agreement composes, so every loop
agrees whatever the tree, and the spec already says rounded quotes never close a loop. If a
tolerance is kept, restate §8.5 as "each rate agrees with the path through the others within
1 part in 10⁹, per rate", and say the result may depend on which tree is used.

### S2 — should-fix: data-cell `convention` deduplication confuses columns of different tables
**Where:** `src/doc.rs` `cell_convention`: the key is `(column.at.0, cal, fixed)`, and
`Column::at.0` is the name's byte offset **within its header line**.
**Scenario:**
```
# vinex 0.1
table t
| d: days |
|---|
| 1 month |
table u
| d: days |
|---|
| 2 months |
```
`check` → one warning (5:3). Expected two: table `u`'s column converts too, at 9:3. Any two
tables whose columns start at the same offset hide each other's warnings: in practice, every
first column.
**Fix:** key on the table and column (as `WarnScope::Column(t, c)` does in `set`), or on the
absolute line and offset.

### S3 — should-fix: `set` places a cell's `convention` warning at `cell.start + 1` and shows the old line
**Where:** `src/main.rs` `cmd_set`: `map: vec![(0, cell.line, cell.start + 1)]`.
**Scenario:** `pad.vx`:
```
# vinex 0.1
table t
| name | d: days |
|---|---|
|é|3 days|
|ü   |      4 days |
```
- `vinex set pad.vx "t[1].d=1 month"` → `pad.vx:5:5`, with the caret under ` days|`.
  Expected 5:4: `check` puts the same cell at 5:4.
- `vinex set pad.vx "t[2].d=1 month"` → `pad.vx:6:8`, caret on the blanks. Expected 6:13.
- In every case the excerpt is the **old** line (`| c    | 3 days  |`), with carets the length
  of the new text (`^^^^^^^^` for `2 months`), with and without `--write`. After `--write`
  the file already says `2 months`.

The only test (`set_reports_a_converted_data_cells_convention_warning_at_the_cell`) uses
`| 2 |`, the one padding where `+1` is right.
**Fix:** use the cell content's start, as the builder does (`start + lead`). Show the new
text in the excerpt (the written line when `--write`, otherwise the cell as set). Add tests
with `|x|` and wide padding.

### S4 — should-fix: `get` / `eval -f` don't report the data-cell conversions their request reads
**Where:** data-cell conversions are static diagnostics (`src/doc.rs`), never in
`Evaluator::warnings`. SPEC §12.1 says "those raised while evaluating what was asked".
**Scenario:**
```
# vinex 0.1
table t
| d: days |
|---|
| 1 month |
| 2 h |
total = SUM(t.d)
```
`vinex get f.vx total` → `30.5202 days` with no warning. `vinex eval -f f.vx "t.d"` → no
warning. `check` warns at 5:3. Design §1.3 says `get`/`eval`/`set` report the warnings
raised by "the requested values **and everything they read**". An agent using `get` reads a
value built on the 30.436875-day convention and is never told. The spec's narrower wording
is a user-visible deviation that the phase file doesn't record.
**Fix:** when the evaluator first reads a cell of a column with a static data-cell
`convention`, raise it as a runtime warning (`WarnScope::Column`). Otherwise get sign-off for
the narrower rule and record it.

### S5 — should-fix: date ± a unit declared from `month`/`year` is treated as fixed time
**Where:** `src/ops.rs` `date_shift`: the EDATE branch tests only `u == "month" || u == "year"`.
**Scenario:**
- `unit cycle = 400 years`, `d = 2000-01-01 + 1 cycle` → `2400-01-01`, plus a `convention`
  warning, while `2000-01-01 + 4800 months` (the same length) is a `type` error with the
  EDATE hint.
- `unit quarter = 3 months`, `2026-01-01 + 1 quarter` → `type` "dates move by whole days; 1
  quarter is 91.3106 days" with no EDATE hint, **plus** a `convention` warning on a
  conversion that produced no value.

SPEC §8.4 allows fixed-length time "or a unit declared from them". §8.3 calls `quarter`
calendar time.
**Fix:** test `reg.calendar(&n.unit) != 0` before converting, so the EDATE error comes first
and nothing is noted. Add a test with `unit quarter = 3 months`.

### S6 — should-fix: the reverse-pair message misquotes the earlier rate
**Where:** `src/units.rs` `add_rate`, reverse branch (`fmt_num` rounds to the currency's minor
unit).
**Scenario:** `rate GBP = 150.4 JPY` then `rate JPY = 0.0066 GBP` → "the rate between JPY and
GBP is already declared as **rate GBP = 150 JPY**". No such line exists. The same-direction
message shows `150.4 JPY`. `rate USD = 1234.567 BRL` reversed would show `1,234.57`.
**Fix:** quote the declaration as written: `decl_lines` already keeps it.

### S7 — should-fix: a conflict is located at an identical duplicate rate and lists the rate twice
**Where:** `src/doc.rs` `Builder::rate_conflicts`: it filters `doc.rates` by `accepted`, and
identical duplicates are accepted.
**Scenario:**
```
rate EUR = 1.08 USD      # line 5
rate USD = 5 BRL         # line 6
rate EUR = 5.5 BRL       # line 7
rate EUR = 1.08 USD      # line 8
```
→ `8:6: error[rate-conflict]: … EUR → USD (line 5), USD → BRL (line 6), EUR → BRL (line 7),
EUR → USD (line 8)`. Following the hint ("delete one of the rates on the loop") by deleting
the reported line 8 changes nothing: the conflict moves to line 7. Design §6 counts 472
corpus files that repeat an identical rate.
**Fix:** list and locate each pair once, at its first accepted declaration.

### S8 — should-fix: the value hint for C9 is missing in grids and `set`; cell references get unrelated currency suggestions
**Where:** grid formulas and `set` formulas don't go through `parse_known` (`src/doc.rs`
grid builder; `src/main.rs` `parse_in_row` for `set`).
**Scenario:**
```
seats = 4
grid f
  A1: 3
  B1: = 2 USD*A1
  B3: = 10 USD/seats
```
- `B3` → `unknown-unit` `seats`, hint "did you mean `secs`, `years`?". SPEC §8.3 promises
  "to divide by the value `seats`, write `10 USD / seats`" when `seats` is a value.
- `B1` → `unknown-unit` `A1`, hint "did you mean `AED`, `AFN`, `ALL`?". Pre-phase this cell
  was `6 USD`. It is a breaking change in grids (C9, as designed), but the hint should be
  "to multiply by the cell `A1`, write `2 USD * A1`".

**Fix:** pass `known` (top-level values, plus cell references inside a grid) to grid and
`set` formula parsing.

### N1 — nit: a loop that agrees exactly is a `rate-conflict` when a tree size leaves 10^±10000
**Where:** `RateGraph::build`: sizes relative to the root, and `Err` → disagree.
**Scenario:** `rate AUD = 1e6000 BRL`, `rate BRL = 1e6000 CAD`, `rate CAD = 1e-6000 DKK`,
`rate AUD = 1e6000 DKK` (the loop multiplies to exactly 1) → `rate-conflict` at 5:6, and
`1 BRL to CAD` is refused. Without the 4th rate, `1 AUD to DKK` converts.
**Fix:** check a non-tree rate along the tree path between its two currencies (as
`find_rate` does), or report `limit` instead of a conflict.

### N2 — nit: the value hint drops the exponent
`c = 100 USD/users^2` (with `users` a value) → hint "write `100 USD / users`", which changes
the meaning. Suggest `100 USD / users^2`.

### N3 — nit: `2026-01-01 + 0.5 days` → "dates move by whole days; 0.5 days is 0.5 days"
Omit the "is …" clause when the unit is already `day`.

### N4 — nit: unhelpful hints for excluded or lower-case codes
`1 XTS` → "did you mean `ARS`, `BTN`, `ETB`?". `1 XXX` → "`MXN`, `MXV`, `UGX`". Say that
`XTS`/`XXX` are ISO's testing and no-currency codes, which vinex leaves out.
`rate eur = 1.08 USD` → "`eur` is not an ISO 4217 currency code" with no `EUR` hint, though
§8.3 suggests a code that differs by case alone.

### N5 — nit: a formula result in a unit column isn't "checked the same way" as a literal
In a `p: %` column, the literal `5 USD` → `type` "column `p` holds % values, found USD". The
formula `= 5 USD` → `unit-mismatch` "cannot convert USD to %". §9.3 says a formula's
result "is checked the same way". The behaviour predates this phase, but N6 extended the
sentence to cover it.

### N6 — nit: `year` wording
"years to days uses 1 year = 365.2425 days (a 365.2425-day year)" says the same thing twice,
and its hint talks about months ("for calendar months, use EDATE(date, n)"). For example:
"(vinex's year is 365.2425 days)" and "for calendar years, use EDATE(date, 12 * n)".

### N7 — nit (not this phase): flaky `calc_keeps_acls_and_extended_attributes`
It failed once in a full `cargo test` (tests/cli.rs:1024), then passed alone and in two more
full runs. Probably the `chmod +a` or `xattr` setup racing with parallel tests. It needs a
look before CI relies on it.

**Verdict: CHANGES REQUESTED** (1 blocker, 8 should-fix, 7 nits).

## Resolution
- **B1** — fixed in 70078bb. The parser records the calendar/fixed pair a literal's
  combined unit converts between; evaluation notes it, so `20 days/month`, `160 h/month`,
  `1 h*month`, `2 USD/h*month` warn once per formula and pair, at the literal. Literal data
  and grid cells (`| 20 days/month |`, `A1: 160 h/month`) and text read as a number
  (`VALUE`, Excel coercion) warn too. SPEC §8.3 rule 6 lists literals. Tests:
  `unit_literals_mixing_calendar_and_fixed_time_warn_convention`,
  `data_and_grid_cells_mixing_calendar_and_fixed_time_warn_convention`,
  `excel_text_read_as_a_number_mixing_calendar_and_fixed_time_warns_convention`.
- **S1** — fixed in e1ac980. Rule chosen: rates agree **exactly** around every loop (no
  tolerance). Each rate off the spanning tree is compared exactly with the tree's sizes, or,
  past the number bounds, with the tree path; exact agreement composes, so the verdict
  depends on neither names, tree nor order. A loop whose product passes the number limits
  counts as disagreeing. SPEC §8.5 states it; `tol_AUD.vx` and its `ZAR` rename are both
  `rate-conflict` (`rates_around_a_loop_must_agree_exactly_whatever_the_currency_names`).
  perf.py's rate case now uses exact rates. User-visible deviation from the signed-off
  1-in-10⁹ rule.
- **S2** — fixed in bbb3b56 (key includes the table); since 288f3b2 the warning is raised
  per `WarnScope::Column(t, c)`. Test `data_cell_convention_warnings_are_once_per_column_of_each_table`.
- **S3** — fixed in 1f60ae0. Without `--write` the warning is at the cell's text (5:4, 6:13
  in `pad.vx`) on the line as it would read with the new text; with `--write`, where the
  written text is (after one blank), on the written line. Test
  `set_places_a_cells_convention_warning_at_its_text_and_shows_the_new_text`.
- **S4** — fixed in 288f3b2. Literal-cell conversions are recorded by the builder and raised
  when the evaluator reads the cell, so `get`/`eval -f` report those their request reads;
  `check`/`calc` read every cell and report each once. SPEC §12.1. Test
  `get_and_eval_report_the_data_cell_conversions_their_request_reads`.
- **S5** — fixed in f004336 (calendar flag, not unit names): `+ 1 quarter`, `+ 1 cycle` are
  the EDATE `type` error and note nothing. SPEC §8.4.
- **S6** — fixed in 3cb0d11: the reverse-pair message quotes the first rate as written
  (`rate GBP = 150.4 JPY`).
- **S7** — fixed in 403dd7b: each pair listed and located once, at its first declaration.
- **S8** — fixed in b387832. Decision: `2 USD*A1` stays an `unknown-unit` error, per SPEC
  §8.3 / C9 (every name in a literal's unit must be a unit, values included); its hint is
  now "to multiply by the cell `A1`, write `2 USD * A1`". Grid formulas and `set` values
  and cell formulas get the value hint; `set` prints the parser's hint; function bodies
  name parameters ("the parameter `x`"). SPEC §8.3.
- **N1** — not fixed. Checking the loop along the tree path (done since e1ac980 when sizes
  leave the bounds) still multiplies through 10^-12000 in the scenario, so a loop that
  agrees exactly but only through values beyond 10^±10000 stays a `rate-conflict`; SPEC
  §8.5 now says so. Fixing it needs unbounded intermediate arithmetic.
- **N2** — fixed in ece9494 (`write `100 USD / users^2``).
- **N3** — fixed in 881e7fd ("dates move by whole days" alone for a quantity in days).
- **N4** — fixed in 0e58d84 (`XTS`/`XXX` say they are ISO's testing/no-currency codes, left
  out; `rate eur` hints `EUR`). SPEC §8.3.
- **N5** — fixed in c4910d9: a formula result of another dimension in a unit column is the
  literal's `type` error ("column `p` holds % values, found USD"); different currencies keep
  `unit-mismatch` with the `to` hint.
- **N6** — fixed in cddfce6: "years to days uses 1 year = 365.2425 days", hint "for calendar
  years, use EDATE(date, 12 * n)"; years to other units keep "(a 365.2425-day year)".
- **N7** — not reproduced: 40 runs of the test alone and 4 full `cargo test --test cli` runs
  all passed. Nothing in the test or the write engine is shared with other tests (a
  per-pid directory, emptied first; the ACL is copied with `fcopyfile` after the rename).
  No obvious cause; left as is, to watch in CI.

Gates after the fixes (at cddfce6): `cargo test` 452 passed; clippy, fmt, Windows clippy
clean; `calc --check SPEC.md` ok; `perf.py --enforce aarch64-apple-darwin` every case within
its limit (`rates.vx` 0.07 s, `convention.vx` 0.49 s). Fuzz 60 s: `calc` 15,014 runs,
`document` 20,048 runs, no crash. A 100,000-row `days` column of `1 month` cells: `check`
0.51 s, `get` of its `SUM` 0.50 s, one warning.


## Fix re-review (2026-12-10)

Scoped to `git diff ce46908..2060b1a` (70078bb..2060b1a). Release build at 2060b1a,
original scenarios re-run, plus probes on the changed lines. `cargo test`: all suites green
(lib 297, cli 137, the rest green).

| Finding | Status | Evidence |
|---------|--------|----------|
| B1 | fixed | `20 days/month`, `160 h/month`, `1 h*month` and `2 USD/h*month` each give exactly 1 warning. `5 days`, `3 months`, `100 USD/month`, `1 km*m`, `2 USD/month*year` and `1 year/month` give 0. `(20 days/month) + (30 days/month)` gives 1 (once per formula and pair). `b = a * 2` reading `a = 20 days/month` doesn't warn again. Data cell `20 days/month` and grid cell `A1: 160 h/month` warn once, at the cell; `get g.B1` reports the grid cell's warning. |
| S1 | fixed (exact agreement) | `tol_AUD.vx` and `tol_ZAR.vx` are both `rate-conflict` at 7:6; `r4.vx` gives 1 conflict. **Noise:** SPEC.md, README.md and `examples/pricing.vx` have 0 `rate-conflict`; their only rates are a single `rate EUR = 1.08 USD` (no loops anywhere); `calc --check SPEC.md` ok. **Timing (release, `check`):** 2,500 / 5,000 / 10,000 / 13,001 rates took 0.02 / 0.03 / 0.07 / 0.08 s, so linear; with a conflict 0.07–0.08 s, one error. The 151-rate chain with 50,000 conversions took 5.3 s (4.9 s before; it depends on the conversions, not the graph). User-visible deviation from the signed-off 1-in-10⁹ rule: correctly flagged in Resolution for the human. |
| S2 | fixed | `two.vx` warns at 5:3 and 9:3. |
| S3 | fixed | `pad.vx`: 5:4 with excerpt `\|é\|1 month\|`, 6:13 with `\|ü   \|      1 month \|`. With `--write`: 6:8, the caret on `1 month` in the written line. Cosmetic: the excerpt is `\|ü   \| 1 month \|`, while the file reads `\|ü   \| 1 month     \|` (padding differs, column right). Not a finding. |
| S4 | fixed | `get leak4.vx total` reports 5:3; `eval -f leak4.vx "t.d"` gives 1 warning. `get reg.vx u` (reads the column twice) and `get reg.vx s u` give 1 warning, not duplicated. |
| S5 | fixed | `+ 1 quarter` and `+ 1 cycle` give the `type` error with the EDATE hint, and no `convention`. |
| S6 | fixed | "already declared as rate GBP = 150.4 JPY". |
| S7 | fixed | `multi.vx`: the conflict is at 7:6 and lists EUR → USD once (line 5). |
| S8 | fixed | Grid: "to multiply by the cell `A1`, write `2 USD * A1`" and "to divide by the value `seats`, write `10 USD / seats`". `set "x=100 USD/users"` gives the value hint; a function body gives "the parameter `x`". |
| N1 | accepted (not fixed) | `big.vx` is still a conflict; SPEC §8.5 now states the limit. Reasonable. |

No regression found in the changed lines: 5 runs of `check --json` gave identical output,
and the convention dedupe across reads, grids and untyped columns behaves as specified.

**Verdict: APPROVE.** No blockers or should-fix items remain. One item for the human: S1's
change from a 1-in-10⁹ tolerance to exact agreement is a user-visible deviation from the
signed-off design (D2).
