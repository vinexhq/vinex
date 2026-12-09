# Phase 2: Demand-driven dependencies and cycles

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** f03579a..36d4e3f (diff `dc71bab..36d4e3f`)
- **Date:** 2026-12-08

## Changes
- src/eval.rs (modified: explicit-stack reads of values/cells/columns/tables, online Tarjan, taints, per-key `fns`)
- src/functions.rs (modified: built-ins take evaluated `Vec<Value>`; PREV/XLOOKUP moved to eval.rs)
- src/report.rs (modified: one diag per error, `affects` lists values and counts cells)
- tests/order.rs (new: permutation property test)
- tests/evaluator.rs (PENDING shrunk)
- SPEC.md §6.2, §6.6, §12.1, §12.2; plans/m1b-evaluator.md §7; phase file

## Gates
- [x] test + clippy + fmt passed at 36d4e3f (re-run by the reviewer), `calc --check SPEC.md` ok

## Checklist
- [x] Delivers what the phase file asks for (cases 2–8, 7b, 10, 17, 22; permutation test)
- [~] TDD compliance: every new behaviour has a test, except deviation 3's TODAY/RAND/unknown-function change (S1)
- [~] Matches SPEC.md: the SPEC doesn't say TODAY/NOW/RAND/unknown functions are `unknown-name` (S1); §12.2 wording is inaccurate (N2)
- [x] Edge cases: blank, errors, text, unknown names, self-referencing columns, predicate indexes, grids, ranges containing themselves
- [x] Errors: code, location (first member's formula, whole formula underlined), path, `affects`
- [x] No panics found; no Rust recursion across dependencies found (N4 is about displaying values, outside this diff)

## What was tried

- **Order independence, beyond the property test.** I wrote a separate fuzzer (`/tmp/vx-m1b-p2/fz`)
  with a richer generator than `tests/order.rs`: 7 values, depth-3 expressions, a 3-row
  table with two computed columns, a 4-cell **grid** (cell formulas reading other cells,
  values and the table, plus `SUM(gg.B1:B4)`), a **recursive two-argument function**
  (`g2(x, y) = IF(x > 2, g2(y, x), v)`) and `f` reading values, plus `SWITCH`, `IFS`, `MOD`,
  `MAX`, `XLOOKUP` over columns, `t[a == 2].b`, `(t sort by b desc)[1].c`, `t[-1].c`,
  `ROWS(t)`, `t[row()].c` (self-row), `prev`, `FOO(1)`, `nosuch`. 24 targets (values, cells,
  columns, table, grid cells), 12 orders each. **60,000 seeds: 0 differences** in value,
  error code, message or location.
- **Mutation:** with cycle taint removed (`is_taint` only `unknown-name`), `tests/order.rs`
  still passes, and so does my fuzzer (5,000 seeds). The abort-on-read machinery alone
  gives order independence; the taint rule is guarded only by the unit tests (N1).
- **Old vs new over the fuzz corpus** (`fuzz/corpus/calc`, 11,572 files, `check --json` +
  `get --json`): 251 files differ. Every changed annotation is to `!unknown-name` (taint,
  whole-table reads) or `!cycle` (a range or table now read in full meets a real cycle, e.g.
  grid `B4: = SUM(B1:B6)` used to be `!parse` because the old SUM stopped at B2's parse
  error). No value changed to a non-taint result. All explained by deviations 2–4.
- **SPEC, README, examples:** identical between dc71bab and HEAD except the new §6.6
  example (old binary: `!cycle`, as expected).
- **Recursion / B7:** SPEC's B7 example, mutual recursion `even/odd` (`even → odd → even`),
  `fn p(n) = IF(n > 0, q1, 0)` with `q1 = p(0) + 1`, `q2 = p(1)` (values), recursion through
  table cells (`x = f(row())`, `f` reading `t[r - 1].x`, 30,000 rows: works, as before).
- **Small-stack probes (2 MB thread, library):** 50,000 functions calling each other,
  50,000-member value cycle, 50,000-row cell chain via `t[row() - 1]`, `prev` chain, reversed
  grid chain, reversed value chain, 20,000 tables each summing the previous one's computed
  column: all evaluate and `analyze`. Only nested values overflow (N4).
- **Performance (release, macOS arm64), old → new:** 1M-row `prev` via `x = t[-1].run`
  5.5 s / 1.77 GB → 4.0 s / 1.82 GB; `get t[-1].run` 4.2 s / 1.85 GB → 3.7 s / 1.34 GB;
  100k value chain 0.40 → 0.37 s; 100k grid chain 0.36 → 0.33 s; 100k-member cycle `check`
  **26.7 s → 0.42 s**; 100k-row `c = c + a` `check` **28.5 s → 0.39 s**; 20,000 values
  reading `SUM(t.a)` 4.7 → 5.0 s. No regression.

## Findings

### S1 — should-fix: TODAY/NOW/RAND/RANDBETWEEN and unknown functions became uncatchable, but the SPEC never says they are `unknown-name`, and no test pins it
- **Where:** `src/functions.rs:795` (refusal uses `unknown-name`), `src/eval.rs:845` (unknown
  functions), SPEC §13.1 "Not provided", §4/§7 "There is no `TODAY()`" (line ~610), §12.1/§12.2.
- **Scenario:** `vinex eval 'IFERROR(TODAY(), 0)'`: dc71bab `0`, now
  `error[unknown-name]: TODAY() is not available…`. Same for `ISERROR(RAND())` (`true` →
  error) and `IFERROR(FOO(1), 0)` (`0` → `error[unknown-name]: unknown function `FOO``).
  §12.2 only says "`IFERROR(nosuch, 0)` is `unknown-name`" and §12.1 defines
  `unknown-name` as "Name not defined"; a reader of the SPEC can't tell that a refused
  built-in or an unknown function is that code and therefore can't be caught. The only
  test is `tests/cli.rs:120` (`eval TODAY()`), which passed before too: the change came
  from no failing test.
- **Fix:** in §13.1 say the four are `unknown-name` errors (uncatchable, §12.2); in §12.1
  widen `unknown-name` to "name or function not defined, or a function vinex doesn't
  provide"; add a `vinex skip` example with `IFERROR(TODAY(), 0)`; add a unit/CLI test for
  `IFERROR(TODAY(), 0)` and `IFERROR(FOO(1), 0)`. The behaviour itself is sensible: phase 4
  makes these static anyway, and a `TODAY()` silenced by `IFERROR` would hide exactly the
  non-determinism the error is there to report.

### N1 — nit: the property test can't catch the loss of the taint rule, and misses grids, recursion, IFS/SWITCH
- **Where:** `tests/order.rs`; design §1 "This is what makes results order-independent".
- **Scenario:** mutate `is_taint` (`src/eval.rs:81`) to ignore `cycle`: `tests/order.rs`
  passes (only `a_cycle_is_the_same_error_on_every_member_and_reader_in_any_order` and
  `whatever_reads_a_cycle_is_the_cycle` fail). Grids, a recursive function,
  `SWITCH`/`IFS`, `t[pred]`, `sort by`, ranges are not generated, though they are the
  cases this phase moved onto the stack.
- **Fix:** add grid cells and ranges, a self-calling function and `SWITCH`/`IFS` to the
  generator (cheap: my version runs 2,000 seeds in 6 s release). Optionally assert, per
  file, that every reader of a `!cycle` target is `!cycle`. Correct the design sentence:
  aborting a reader of an active key is what makes results order-independent; taint is the
  specified semantics for readers.

### N2 — nit: §12.2's description of what is read is inaccurate
- **Where:** SPEC §12.2, "`IF`, `IFS`, `SWITCH`, `IFERROR` and `IFNA`, which evaluate only
  what they return".
- **Scenario:** `IF(q > 0, 1, 2)` with `q` in a cycle is `!cycle`: `IF` evaluates its
  condition, which it doesn't return (likewise IFS conditions, SWITCH subject and cases).
  Not mentioned either: user-function arguments are all evaluated before the call
  (`fn pick(c, a, b) = IF(c, a, b)`, `pick(true, 1, q)` is `!cycle`), unknown functions
  evaluate none, `prev(col, k)` evaluates only `k`.
- **Fix:** "…evaluate their conditions (and SWITCH's subject and cases) and only the
  branch they return"; add a sentence on user-function arguments.

### N3 — nit: §6.6's new claim "a file's values never depend on which value is evaluated first" is false while the step budget is global
- **Where:** `src/eval.rs:715` (`steps` shared by every demand, never reset); SPEC §6.6.
- **Scenario:** `a = 1+1+…+1` and `b` the same (3,000,000 terms each): `vinex get f.vx a b`
  → `a = 3,000,000`, `b: error[limit]`; `get f.vx b a` → `b = 3,000,000`, `a: error[limit]`.
  Pre-existing; phase 5's per-file `error[resource]` (exit 2, nothing written) removes it.
- **Fix:** nothing now; make sure phase 5's acceptance includes this two-orders case, or add
  "(resource limits aside, §14.6)" to the sentence until then.

### N4 — nit (for phase 3, which replaces the 1 GB stack): values nested across dependencies still recurse when displayed
- **Where:** `src/value.rs` display/JSON (not in this diff).
- **Scenario:** `v0 = 1`, `v{i} = [v{i-1}]` for 50,000 values: evaluation and drop on a
  2 MB stack are fine, `display` of `v49999` overflows the stack. With the CLI's 1 GB stack,
  300,000 such values make `check` run for more than 300 s (each annotation's display is
  linear in its depth, so quadratic overall). The 256-level nesting limit doesn't bound
  this, because each value nests only one level.
- **Fix:** in phase 3 or 5, size the fixed stack against this case too, or make display
  iterative and cap the length of displayed text (phase 5's text-length limit).

### N5 — nit: `affects` lists values unbounded
- **Where:** `src/report.rs` `affects()`.
- **Scenario:** a 100,000-value cycle: `check` prints one `affects:` line of 1.5 MB listing
  every value. Cells are counted "since a computed column can have millions", but values
  can be just as numerous. (The old code printed the same list.)
- **Fix:** list the first N values and then "and K more values" (JSON `name` can keep the
  full list).

### N6 — nit: deviation 4 is a regression for readers of a whole table, and case 9 doesn't guard them
- **Where:** `src/eval.rs` `Many::Table`; `tests/evaluator.rs` case 9.
- **Scenario:** table `t` with `top = (t sort by a desc)[1].a` (a real self-read today) and
  `y = ROWS(t)`: dc71bab `y = 2`; now `y: error[cycle]` and `check` says `affects: y and 2
  cells`. Documented as temporary until phase 3, but case 9 only asserts the table's own
  columns.
- **Fix:** add a reader like `y = ROWS(t)` (and `t where …`) to case 9 so phase 3 must
  bring it back.

No blockers. The core algorithm (online Tarjan on the evaluation, aborting at the read that
closes a cycle, so each cycle found is the active path and its members' last reads give the
path) held up against every scenario and 60,000 random files. The performance gains on
cyclic files are large.

**Verdict: CHANGES REQUESTED** (S1).

## On the user-visible deviations
1. `affects` naming readers, cells counted: sensible. Cap the value list too (N5).
2. Built-in arguments evaluated eagerly: sensible and in SPEC §12.2. No result changed
   except to a taint in 11,572 corpus files. Fix the wording (N2).
3. `unknown-name` wins at run time, including `IFERROR(TODAY(), 0)`: sensible and
   consistent with phase 4, but undocumented for TODAY/RAND/unknown functions and untested
   (S1).
4. A whole-table read takes on any cell's cycle or unknown name: acceptable only as a
   temporary state. Make case 9 guard the readers (N6).
5. Messages (`calls itself: f → g → f`, `… (N more)`, located at the first member's
   formula): good, and order-independent in every test.

## Resolution
- **S1** fixed in `19eb92d`: SPEC §4, §12.1 and §13.1 say TODAY/NOW/RAND/RANDBETWEEN and unknown functions are `unknown-name` (uncatchable), with a `vinex skip` example; unit test `refused_and_unknown_functions_are_unknown_names_nothing_can_catch` (`IFERROR(TODAY(), 0)`, `ISERROR(RAND())`, `IFERROR(FOO(1), 0)`), seen failing with `unknown-name` removed from the taints.
- **N1** fixed in `78dcc1a`: `tests/order.rs` adds a grid with ranges, a self-calling function, IFS/SWITCH and a reader `rK = IFERROR(vK, 0)` per value checked to be the cycle; it now fails with `cycle` removed from the taints. Design §1 sentence corrected (abort makes reads order-independent; the taint rule is the specified result).
- **N2** fixed in `19eb92d`: §12.2 lists conditions, SWITCH subject and cases, IFERROR/IFNA, XLOOKUP's fallback, `prev(col, k)`, user-function arguments (all evaluated) and unknown functions (none).
- **N3** fixed in `19eb92d`: §6.6 says resource limits aside, until counted per file; phase 5's acceptance gains the two-orders step-budget case and the removal of the caveat.
- **N4** deferred to phase 3: its acceptance gains the nested-list display and 300,000-value `check` cases.
- **N5** fixed in `765f507`: `affects` lists the first 20 values, then "and N more values"; JSON `name` keeps the full list; unit test `affects_lists_at_most_20_values`.
- **N6** deferred to phase 3: its acceptance requires case 9 to assert `y = ROWS(t)` = 2 and a `where` reader, never `!cycle`.
