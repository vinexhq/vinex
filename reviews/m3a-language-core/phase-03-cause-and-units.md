# Phase 3: Where errors come from, and units that read back

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), separate from the author
- **Commits:** b00e0ec..fcab05e (`git diff 3d91668..fcab05e`)
- **Date:** 2026-12-10

## Changes
- SPEC.md (§11.2 units bullet and isolated example; §12.2 cause; §12.3 `(through …)`; §14.3 `cause`, `unit`)
- schema/v1.json (`Frame` final, `cause` `maxItems: 20`)
- src/value.rs (`VxError` = `Rc<ErrInfo>` + shared chain `Link`, `Frame`, `CallSite`, `cause()`, iterative drop; `fmt_num` units)
- src/eval.rs (`through`/`as_own`, `Task::Return`, `Machine.root/direct`, `frame_name`, `frame_at`)
- src/main.rs (`errors_json` as text with shared frame texts, `Locator::through`, `shown_errors` own cells, `inputs` dedup)
- src/units.rs (`display` negative-only as `s^-1`, `display_per`)
- tests/cli.rs, tests/contract.rs (cases 13–15 out of PENDING)
- scripts/perf.py, **scripts/__pycache__/perf.cpython-313.pyc**
- plans/m3a-language-core/phase-03-cause-and-units.md

## Gates
- [x] `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check` pass at fcab05e (re-run by the reviewer)
- [x] `vinex calc --check SPEC.md` → `SPEC.md: ok`

## Checklist
- [x] Delivers what the phase file asks for (cases 13, 14, 15 pass; case 3/6 cause parts delivered)
- [ ] TDD compliance — several user-visible behaviours have no test (see S4); Task 1 was written before its tests (recorded by the author)
- [ ] Matches SPEC.md — §14.6 memory check during output (B1), §14.3 "`[]` when the error started in `names[0]`'s own formula" is false for more cases than the documented list gap (S3)
- [x] Edge cases: blank, zero, negative, unicode, CRLF Markdown, empty cells — cell columns are right (Unicode scalar columns, CRLF, indented fence, tab)
- [ ] Errors: right code, location and hint — literal grid-cell frames are located at the wrong line (S2)
- [ ] No panics; no unbounded recursion or quadratic paths — no panics found; a quadratic path in `errors_text` is ~2.8× slower now (S1)

## What was tried (and held)
- **Order independence of `cause`.** `tests/order.rs` copied to a scratch crate with `shown()` extended to print `cause()` frame names and `cause_omitted` (the r_k-is-v_k cycle check compared without cause). 500 seeds × 12 orders: **passes**. By hand: `get o.vx s 't[3].z * 1' g.A2 t` vs `t g.A2 't[3].z * 1' s` vs `g.A2` alone: identical causes; cycle members/readers (`d`, `a d`, `b d`, `c d`) identical; `IFERROR(nosuch, 2)` taint identical in both orders.
- **Calls:** `fn g(x) = f(x) + 1` → `(through g() at 5:5 → f() at 3:11)`; error passed as an argument `k(zero)` → `k() at 8:6 → g() at 7:11 → zero`; recursion is a `cycle` with one `h()` call frame; a call inside a `set` value → `f() at <value of churn>:1:1`, JSON `file: null`.
- **Correlated `where` / `@name`:** `SUM((orders where customer == @customer).amount) / d` → cells `c[1].tot` with `[]`, readers `(through c[1].tot)`. Where-condition errors carry their call frames (`f() at <expr 3>:1:9`).
- **Grids:** ranges (`SUM(A1:A2)` → `g.A3 → g.A1 → e`), cross table→grid→value chains, CRLF + Unicode Markdown cells all located correctly. OFFSET/INDIRECT are not implemented yet (`unknown function`), so untestable.
- **Long chains:** 100,000-row case 13 `get 't[-1].run' --json` 0.21 s / 180 MB vs 0.20 s / 173 MB pre-phase (release) — matches the notes. Dropping a 1,000,000-link chain on a 64 KB stack is unit-tested.
- **Frames over the fuzz corpora:** 1,997 `get --json` runs (800 sampled files each of `document`, `calc`, `eval`, first 10 names + first table): 214 diagnostics with a `cause`, every frame has exactly the five keys and integer `line`/`col` ≥ 1, never > 20 frames, `cause_omitted > 0` only with 20 frames.
- **Units round trip.** 30+ shapes; for each, `eval` display pasted back as an expression `(<display>) == (<expr>)` → `true`, and as a data cell `t.v == t.w` → `true` (13 rows): `5 s^-1`, `1 s^-1*m^-1`, `1 kg*m/s^2`, `1 s^-2`, `4%/month`, `4%/month^2`, `4%/s/m^2`, `0.04 month^-1`, `100 USD/month`, `1 USD^-1*month^-1`, `3 EUR^-1`, `1 m/s/kg`, `1 h/km`, `1 in^-1`, `5 kWh^-1`, `12 year^-1`, custom `5 seat^-1`, `3 seat/sprint`, `1 sprint^-1`, `10 USD/seat/month`, `0.5 seat^-1` (never plural), `-5 s^-1`; `to s^-1`, `to h^-1`; header units `f: s^-1`. Only inexact displays (`1/3 / 1 s` → `0.333333 s^-1`) don't round-trip, as expected. JSON `unit` strings all parse under Appendix A `unit_expr`.
- **Differential spot check:** `examples/*` `check --json` identical pre/post.
- **Schema:** the closed overlay (`tests/common`) closes `Frame`; case 13 validates 20 frames through it.

## Findings

### B1 — blocker: the memory limit is not enforced while the (4.5× larger) JSON output is built
- **Where:** `src/main.rs` `errors_json` (787) builds every diagnostic text with no `limits::check()`/`afford()`; `cmd_get` calls `ran_out` (memory check) and *then* `envelope(&errors, …)` (1053) copies all of it into a second `String` while `errors` is still alive. Same pattern at 948, 1613, 2038.
- **Scenario:** 300,000-row case-13 table (`a` 0 in row 1, `run = (prev(run) ?? 0) + 1 / a`):
  `vinex get big3.vx t --json --max-memory 1G` → exit 1, prints 565 MB, **peak footprint 2.1 GB** (`/usr/bin/time -l`). Pre-phase: 126 MB printed, peak 1.08 GB. 100,000 rows with `--max-memory 350M` → succeeds with peak 700 MB (pre-phase passes at 250M with peak 375 MB).
- **Expected:** SPEC §14.6: "Memory is every byte vinex has allocated … checked at every step and **while output is built**"; design §5 "Output size": "the memory limit fails the command cleanly (`resource`)". The pre-existing double copy was tolerable at 1×; with `cause` the output is 4.5× and the overshoot is now ~2× the limit. The phase's timing table measured this shape but not under `--max-memory`.
- **Fix:** `limits::afford(len)` / `limits::check()` in the `errors_json` loop and before the envelope copy (or write the envelope from the parts without first concatenating them); add a `tests/safety.rs`-style test: the 100,000-row chain `get t --json --max-memory <just above evaluation>` exits 2 with `error[resource]` rather than printing.

### S1 — should-fix: quadratic `affects` grouping in text, ~2.8× slower with `(through …)`
- **Where:** `src/main.rs:839` `if !names.contains(&name)` — linear scan per error, now over strings that include the `(through …)` text, and `at.through(e)` is formatted for every one of the N names although at most 20 are printed.
- **Scenario:** `vinex get big.vx t` (text), 100,000-row chain: **26.4 s** (pre-phase 9.5 s); 50,000 rows 3.4 s (pre 2.1 s) — 4×/7.7× per doubling, i.e. quadratic. 1,000,000 rows would take tens of minutes. 100,000 independent `1 / a` errors in one column: 9.6 s both builds.
- **Expected:** policies.md "no quadratic paths"; the phase's own adversarial-input list asks for `get t` on 100,000-row tables (only `--json` was timed).
- **Fix:** a `HashSet` per group for the names seen; build the `(through …)` text only for the names that are printed (first 20). Add the text shape to `scripts/perf.py`.

### S2 — should-fix: a literal grid cell's frame points at the `grid` line, not the cell
- **Where:** `src/eval.rs:299` `.unwrap_or(PlaceAt::Line(self.doc.grids[g].line, 0))`.
- **Scenario:** `grid g` (line 3) / `  A2: 1e99999` (line 5) / `z = g.A2 * 2`: `get gl.vx z --json` → diagnostic at 5:7 (right), `cause` `[{"kind":"cell","name":"g.A2","line":3,"col":1}]` — line 3 is `grid g`. A table data cell is located at the cell (`t[1].a` at its row line and column), so the two kinds disagree, and an agent jumping to the frame lands on the wrong line.
- **Expected:** the cell's own line and text column (`5:7`, like table cells). SPEC §14.3 only says "a grid cell, located at its formula"; the grid-line fallback is undocumented.
- **Fix:** locate literal grid cells at their own line/column; say so in §14.3; test it.

### S3 — should-fix: `cause` skips every value that holds a container, not just "lists"; SPEC overstates what `[]` means
- **Where:** SPEC §12.2 ("the values, cells and user-function calls they passed through"), §14.3 1676–1682; `src/eval.rs` (frames are only added when a key's value *is* the error).
- **Scenario:** `table t | a | b = 1 / a |` rows `1`, `0`; `c = t.b`; `z = SUM(c)`; `r = t[2]`; `q = r.b + 1`; `x = [1, 1 / 0]`; `y = SUM(x)`; `k = y + 1`:
  - `z` → `(through t[2].b)` — `c` missing (reads as if `z` read the cell directly)
  - `q` → `(through t[2].b)` — `r` (a row value) missing
  - `k` → `(through y)` — `x` missing; `y` → `[]` while located in `x`'s formula
  - cycle member `x` in `x = t[1].b` / `t[1].b` cycle: `cause` `[]`, located at `t[1].b`'s formula (3:11), not `x`'s.
  §14.3 says "`cause` is `[]` when the error started in `names[0]`'s own formula outside any call" — false in all of these; it documents only `x = [1, 1/0]`. An agent will read `[]` as "fix it here".
- **Expected / fix:** either follow containers (a link when an item error leaves a list/row/table value — likely too costly now), or state the rule exactly: "a value is a frame only when its value is the error; values that hold a list, row or table, and the other members of a cycle, aren't" and drop the "`[]` means own formula" sentence (or say "`[]` means no frame was recorded"). The documented-gap view: acceptable for 0.1 **if** the spec says exactly this.

### S4 — should-fix: user-visible text forms with no test (TDD gap)
- **Where:** `tests/cli.rs`, `tests/order.rs`.
- **Scenario:** each of these can be broken without any test failing (checked by grep; only `(through ltv)`, `(through churn)`, `(through x)` and case 13's JSON are asserted):
  - text elision `(through t[29].run → … → t[20].run → … 9 more … → t[10].run → …)` and its thousands grouping;
  - `(through f() at 3:11)`, `f() at <expr 2>:1:1`, `f() at <value of churn>:1:1`;
  - `set … --json` override frame `{"kind":"value","name":"churn","file":null,"line":1,"col":1}`;
  - order independence of `cause` — `tests/order.rs::shown` (147) prints code/message/origin only, so the memoisation-order risk this phase introduced is unguarded (it passes when extended — see above — so this is a one-line test change);
  - `4%/month` JSON `display` and `display_hint` (case 15 checks `unit` only; covered in a unit test, not end-to-end); the phase file listed `tests/cli.rs` for Task 3 but no CLI test was added.
  - `Locator::through`'s `None => (0, 0)` branch (508) would print `f() at 0:0`; unreachable or untested — either assert it can't happen or test it.
- **Fix:** add the CLI tests above; add `cause` (frame names + omitted) to `tests/order.rs::shown`, excluding it only from the r_k/v_k cycle equality.

### S5 — should-fix: generated binary committed
- **Where:** `scripts/__pycache__/perf.cpython-313.pyc` (fcab05e); `.gitignore` has only `/target`.
- **Scenario:** `git show --stat fcab05e` → `Bin 0 -> 14741 bytes`. Python bytecode embeds the author's absolute source path and is interpreter-version specific.
- **Fix:** `git rm --cached`, add `__pycache__/` to `.gitignore`.

### N1 — nit: SPEC §12.3 example mixes literal and editorial ellipses
- **Where:** SPEC.md:1363 `(through t[99999].run → … → t[99990].run → … 99,979 more … → t[10].run → … → t[1].run)`.
- **Scenario:** the real output has `→ t[99998].run → …` frames where the spec writes `→ … →`; only `… 99,979 more …` is literal. An agent matching the spec text will mis-parse.
- **Fix:** write the full 20-frame line once, or say "(frames 2–9 elided here)".

### N2 — nit: a request that is a single read loses its name in text
- **Where:** `src/main.rs` labels (`<expr>`/`<expr N>`) + `as_own`.
- **Scenario:** `vinex get c.vx 't[-1].run'` → `affects: <expr> (through t[29].run → …)` — the reported cell (`t[30].run`) appears nowhere in the text; JSON has `names: ["t[-1].run"]`. Same for `get g2.vx g.A3` → `affects: <expr 1> (through g.A1 → e)`.
- **Fix:** optional — label a single-read request by the key it reads, or keep it as written (`t[-1].run`) as JSON does.

### N3 — nit (pre-existing, out of phase scope): `check` text omits `affects:` for an error that started in a function body
- `fn f(x) = 1 / x` / `y = f(0)`: `check fy.vx --json` has `names: ["y"]`; the text has no `affects:` line (same pre-phase). Route to the §12.3 owner.

## User-visible deviations (reviewer's view)
- **`(through …)` shows the same 20 frames as JSON** — disagree. The design's one-each-side form was signed off for readability; with 20 the `affects:` line of `get c.vx t` is ~3 KB for 20 names, and a 3-name request is ~900 chars on one line. Keep 20 in JSON; in text show the design's form (or ≤ 3 each side). Needs human sign-off either way.
- **Calls in a command-line expression as `f() at <expr 2>:1:1`** — fine; consistent with diagnostic labels.
- **Grid cells are `cell` frames located at their formula** — fine for formula cells; the literal-cell fallback to the `grid` line is wrong (S2).
- **A request that is a read of a value or cell is reported as it** — agree (needed for case 13's 99,979 and natural), but text loses the cell's name (N2).
- **Errors passing through lists are not followed** — acceptable for 0.1 only if documented exactly; the gap is wider than lists (rows, tables, values holding a column, cycle members) and SPEC's "`[]` = own formula" sentence is wrong (S3).
- **`cause` in `inputs`** — fine (always `[]`, schema-consistent).

**CHANGES REQUESTED** (1 blocker, 5 should-fix).

## Resolution
- **B1** fixed in `7bb0d7f`: `errors_json` checks the limit after each diagnostic; the envelope is printed part by part (`print_envelope`/`JsonOut`), never concatenated. 300,000-row chain `get t --json --max-memory 1G`: 2.1 GB → 1.08 GB peak (whole output); 100,000 rows at 350M: 357 MB (whole output), at 250M: exit 2, `resource` only (270 B). Test `the_memory_limit_holds_while_json_output_is_built` (tests/evaluator.rs: 20,000 rows at 50M/80M).
- **S1** fixed in `0c8b0a6`: names grouped with a `HashSet`, `(through …)` built only for the ≤ 20 names shown. `get t` (text) on the 100,000-row chain: 25.9 s → 0.69 s (pre-phase 9.5 s); in `scripts/perf.py` (0.30 s).
- **S2** fixed in `d32fa09`: grid cells (literal or formula) are located at the cell (its line and the column where its text starts); `GridCell` records them; SPEC §14.3 says so; tested.
- **S3** fixed in `d32fa09` by documenting: SPEC §14.3 states a frame is recorded only where a value or cell *is* the error (not where it holds it in a list/row/table, nor for the rest of a cycle) and that `[]` means "no followed read"; the "`[]` = own formula" sentence is gone; unit test `values_holding_an_error_in_a_list_row_or_table_are_not_places_it_passed`.
- **Text `(through …)`** reverted to the design's form in `0c8b0a6`: up to 3 places, else nearest → `… N more …` → first, with N the true count between them (`t[99999].run → … 99,997 more … → t[1].run`; the design's 99,979 was JSON's `cause_omitted`). JSON keeps 20.
- **S4** in `0c8b0a6` / `d32fa09` / `06ac7b0`: CLI tests for the elision, call frames in the file, in `<expr 2>` and in `<value of y>`, and `set --json`'s override frame (file null, 1:1); `tests/order.rs` compares `cause` (seen failing with an order-dependent mutation); case 15 checks `display` and `display_hint`; the `None => (0, 0)` branch is gone (a call's site is always in a source, so `place` is `Some`; without one no ` at …` would be written).
- **S5** fixed in `9abd213`: bytecode removed, `__pycache__/` in `.gitignore`.
- **N1** fixed in `0c8b0a6`: §12.3 shows the literal one-each-side form.
- **N2** fixed in `0c8b0a6`: a request that is a read of one value or cell is named as it in `affects` (`t[1200].run (through …)`), in `get`, `eval` and `set --get` (`Evaluator::eval_read`).
- **N3** not changed: by §12.3 `check` lists `affects:` only when there are several names; pre-existing and as specified.
- Re-check vs `fcab05e` (3,603 inputs, 18,624 runs): JSON byte-identical except grid-cell frame columns (S2); text differs only in the `(through …)` form.


## Fix re-review (2026-12-10)

Scoped to `git diff fcab05e..15174fa` (9abd213, 7bb0d7f, 0c8b0a6, d32fa09, 06ac7b0). Gates re-run at 15174fa: `cargo test` (all suites), clippy `-D warnings`, fmt check, `calc --check SPEC.md` → all green. Release builds; `/usr/bin/time -l`.

| Finding | Status | Evidence |
|---|---|---|
| B1 memory limit during output | **Fixed** | 300k-row chain `get t --json --max-memory 1G`: exit 1, 565 MB printed, peak **1.11 GB** (was 2.1 GB; ≈ pre-phase 1.08 GB). 100k at 350M: exit 1, peak **375 MB** (was 700 MB). 100k at 250M: exit 2, `resource` only (266 B), peak 294 MB. `errors_json` stops at the limit (`take_while(limits::check)`); `print_envelope` writes parts, no concatenated copy. Closed pipe (`| head -c 40`): no panic. Test `the_memory_limit_holds_while_json_output_is_built` added. |
| S1 quadratic text `get t` | **Fixed** | 100k-row chain `get big.vx t` (text): **0.28 s** (was 26.4 s; pre-phase 9.5 s). `HashSet` per group; `(through …)` built for the ≤ 20 names shown only. |
| S2 literal grid-cell frame | **Fixed** | `gl.vx`: `z` → frame `g.A2` at **5:7** (the cell), was 3:1. Formula grid cells are now at the cell's text start (`g.A3` at 6:7, the `=`), consistent with table cells; SPEC §14.3 says so. |
| S3 container gap / meaning of `[]` | **Fixed (documented)** | SPEC §14.3 "Which reads are followed" states the rule exactly (holding vs being the error, cycle members), and `[]` = "no followed read"; the wrong sentence is gone. Unit test covers `SUM(c)`, `r.b + 1`, `SUM(x)`, `y + 1`. Accepted for 0.1. |
| S4 untested behaviour | **Fixed** | `tests/order.rs::shown` now includes `cause`, and the r_k/v_k check compares the error without it; CLI tests for elision, call frames (file, `<expr 2>`, `<value of y>`), `set --json` override frame; case 15 checks `display`/`display_hint`; the `(0, 0)` branch is removed (a call without a place now omits ` at …` rather than printing `0:0`). |
| S5 committed bytecode | **Fixed** | `git ls-files | grep pycache` → none; `.gitignore` has `__pycache__/`. |
| Text `(through …)` vs design | **Matches the design's form** | ≤ 3 places shown in full; else nearest → `… N more …` → first: `affects: t[30].run (through t[29].run → … 27 more … → t[1].run)`; §12.3 example `t[100000].run (through t[99999].run → … 99,997 more … → t[1].run)`. N is the true count between the two shown (the design's 99,979 was JSON's `cause_omitted`), so the human should note that number differs from the design text. JSON keeps 20. |
| N1 spec ellipses | **Fixed** | §12.3 now shows the literal output form only. |
| N2 single-read request name | **Fixed** | `get c.vx 't[-1].run'` → `affects: t[30].run (through …)`; `get g2.vx g.A3` → `affects: g.A3 (through g.A1 → e)`; `eval x -f`, `set --get ltv` likewise; non-reads keep `<expr N>`. |
| N3 `check` affects for a function-body origin | **Rejected, accepted** | Pre-existing and as §12.3 specifies (one name → no `affects:` line in `check`). |

Regressions looked for in the changed lines: JSON output assembled in parts (`get` `values` braces/commas, `eval`, `set`, `check`, `inputs`, usage/path/resource envelopes) — the suites and contract schema validation pass and outputs parse; text dedup by name within a group (same origin) loses nothing that was shown before; `take_while` truncation only happens when `ran_out` then replaces the whole output with `resource`. None found.

Nit (no action needed): with exactly 4 places the elided form (`t[5].run (through t[4].run → … 2 more … → t[1].run)`) is as long as listing all four.

**Verdict: APPROVE** — no blockers or should-fix items open.
