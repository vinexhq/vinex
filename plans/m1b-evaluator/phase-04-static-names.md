# Phase 4: Static name checks and warnings

## Context

vinex (Rust CLI; `SPEC.md` source of truth). Milestone M1b (design `plans/m1b-evaluator.md`,
signed off). Phases 1–3 delivered iterative, order-independent, lazy evaluation with scope
rules. This phase adds a static resolution pass so `check` reports misspelled names without
evaluating, and the `shadowed-name` warning.

Rules as before; gates incl. Windows clippy and `calc --check SPEC.md`; commit trailer; don't
push; move cases out of `PENDING`.

## Rules (design §2.2, §2.3)

- Before evaluation, resolve every name that can be resolved statically: everything outside
  predicates, and predicates over a declared table (its columns are known).
- In a function body, a predicate over a parameter can't be resolved statically; there a name
  is a static `unknown-name` only if it is no parameter, no top-level name and no column of
  any declared table; otherwise it's checked when evaluated.
- `unknown-name` follows "wins at the point of reading" (phase 2), so `IFERROR(nosuch, 0)` and
  `IF(false, nosuch, 1)` are errors that `check` reports (B11).
- `shadowed-name` warning (static outside function bodies; from evaluation inside them, once
  per function and name): a column hiding a parameter or top-level value, or a parameter hiding
  a top-level value; hint suggests `@name` or `$name`.

## Tasks (≤ 5 files each)

1. [x] Static resolution pass and static `unknown-name`. Files: new `src/resolve.rs`,
   `src/report.rs`, `src/lib.rs`, `SPEC.md` (§12.1). Acceptance: case 11.
2. [x] `shadowed-name` warning. Files: `src/resolve.rs`, `src/eval.rs`, `SPEC.md` (warnings
   table). Acceptance: case 16.

## Phase acceptance

- [x] cases 11, 16 pass; no existing SPEC example or test gains a warning it shouldn't
- [x] gates green; SPEC updated
- [x] user-visible deviations listed for the human at the end of the phase

## Status

| Task | Commits |
|------|---------|
| 1. Static `unknown-name` | `94adb02` (faster `closest`), `90e705c` (pass), `88bc5f9` (check, SPEC §12.1, case 11), `fcd9e0f` (functions) |
| 2. `shadowed-name` | `270b167` (static, SPEC §9.5 and warnings table, case 16), `55fde5d` (from evaluation in function bodies), `d600c35` (narrowed as signed off) |
| Review fixes | `b309f35` (S2), `937fb36` (S3), `7fbf808` (N1), `17b3475` (N2), `2206702` (N4, N5), `d600c35` (S1, N3) |
| Fix (found on the way) | `30a207f` (grid cell reference overflow panicked) |

`tests/evaluator.rs` after phase 4: delivered 1–17 (incl. 7b), 21, 22; pending 18, 19, 20.

## Implementation notes and deviations

**Design (internal)**
- `src/resolve.rs` walks every formula (values, computed columns, cell formulas, grid
  cells, function bodies) with an explicit stack, resolving names in the order of
  `Evaluator::lookup`. A condition's rows are known (`Shape::Known`) when its table is a
  declared table, a value naming one (followed iteratively, memoised per value), or
  `where`/`sort by`/`limit` of one; `select` always gives its listed columns. Otherwise the
  rows are a view of *some* declared table, so a name that is no column of any table falls
  through to the next level, and any other name is left to evaluation (`Res::Maybe`). The
  design's function-body rule is this rule applied to conditions over parameters.
- `t[x]` with a predicate-shaped `x` over a base not known to be a table is treated as a
  condition over unknown rows (at run time it's a condition only if the base is a table);
  this over-approximates safely.
- `prev(col)`'s column is not resolved (it is a `ref` error when evaluated).
- Messages are shared with evaluation (`resolve::unknown_name`, `not_top_level`,
  `no_enclosing`, `functions::not_provided`); `check` keeps evaluation's diagnostic when
  both report the same place (evaluation's hint can name the columns of a row the static
  pass couldn't know), and adds the static one's formula to `affects`.
- A test-only record of the names evaluation resolved (`Evaluator::resolved`) backs
  `no_name_found_unknown_means_something_when_evaluated`: over SPEC.md, README.md, the
  example and any directory in `VINEX_RESOLVE_FILES`, no static `unknown-name` is a name
  evaluation found.
- Shadowing from evaluation is noted only in conditions in function bodies (scope with
  parameters and tested rows), and only for columns hiding a parameter or top-level name;
  everything else is static. Warnings in a function body are merged (static and
  evaluated) to one per function, name and kind, at the earliest place; a formula's `$`
  names (recorded by the static pass per source) drop the column-hides-top-level ones.

**Internal deviations**
- Task 1 took 7 files (split into 4 commits): `src/eval.rs` (shared messages, test record),
  `src/util.rs` (`closest` without per-candidate allocation) and `src/functions.rs`
  (`not_provided`) beyond the plan. Task 2 also touched `src/report.rs` and
  `tests/evaluator.rs` (the deepest-files stack test's `fn f(x)` hid its top-level `x`, so
  it was renamed `fn f(q)` to stay diagnostic-free).
- Suggestions (`did you mean`) cost a pass over every name; the static pass gives them to
  the first 100 unknown names (and functions) of a file only, so 20,000 unknown names check
  in 2.3 s (debug) instead of > 5 minutes. **Not fixed (for phase 5):** evaluation's own
  suggestions are still O(names × unknown names evaluated) — 4,000 `xN = nosuchN` take
  ~6 s in a debug build, as before this phase (pre-existing).

**User-visible (for sign-off)**
1. `check`/`calc` report `unknown-name` for names, `$name`, `@name` and function calls
   that can't resolve wherever they are: untaken branches (`IF(false, nosuch, 1)`),
   functions never called, arguments of a call with the wrong arity, the other operand
   of an operator whose first operand is an error, a condition over a table that is
   itself an unknown name (`nosuch where seats > 1` reports both names when `seats` is no
   column of any table). `get`/`eval` are unchanged: `x = IF(false, nosuch, 1)` still gets
   `1`. In function bodies the error has no `name` (JSON `null`) unless a call reports it
   too.
2. Beyond the 100th unknown name or function in a file, static diagnostics have no
   `did you mean` hint.
3. *(Replaced by the sign-off below; implemented in `d600c35`.)* `shadowed-name` is
   narrower than design §2.2:
   - a column hiding a parameter or a top-level name: "`n` here is a column of the row
     being tested / an enclosing row / the current row, not the top-level `n`" (hint "write
     `@n` for this row's column / the enclosing row's column, or `$n` for the top-level
     `n`", or "write `$n`…" for the tested row) or "…, not the parameter `n`" (hint "…,
     or rename the parameter", or "rename the parameter or the column"). **No warning when
     the same formula writes `$n`.**
   - **no warning** for a parameter named like a top-level value (`fn tax(price)` next to
     `price = 100`; SPEC §9.5's `fn big(tab, n)` doesn't warn).
   - **new:** a condition comparing a column of the row being tested with itself while an
     enclosing row has that column: "`customer == customer` compares the row being tested
     with itself", hint "write `@customer` for the enclosing row's `customer`". Same code
     (`shadowed-name`: the tested row's column hides the enclosing one); static only, so
     not found in a function body's condition over a parameter.
   - function bodies and table columns: once per name and kind (review S2, N1).
4. Outside function bodies, a condition over a table the static pass can't know (e.g.
   `IF(c, t, s) where n > 1`) gets no `shadowed-name` warning (the design makes those
   static; only function bodies warn from evaluation).
5. A grid formula naming a cell reference with a row number too big to represent
   (`B99999999999999999999999`) is `ref: no cell …` instead of a crash.

## Verification

- False positives: `check --json` over SPEC.md, README.md, examples/pricing.vx, every
  `plans/` and `reviews/` Markdown file and 5,000 fuzz corpus files (calc, document), before
  and after the phase: the only new diagnostic in the docs is the intended SPEC §9.5
  warning; the corpus gains 1,935 `unknown-name` (sampled: untaken branches, calls to
  unknown functions, operands after an error, conditions over unknown names) and no
  removed diagnostics. The evaluation oracle passes over the same 5,000 files.
- Large inputs (debug): 20,000 `xN = IF(false, nosuchN, 1)` 2.3 s; a 100,000-row table
  with `b = IF(false, zz, a)` 1.7 s.
- Fuzz: `document` 45,117 runs (76 s), `calc` 24,397 runs (61 s), no findings.
- After the narrowing (`d600c35`), the same check against the pre-phase baseline: no new
  or removed diagnostic in SPEC.md, README.md, examples/pricing.vx, `plans/` or
  `reviews/` (the SPEC §9.5 warning is gone); the corpus keeps its 1,935 new
  `unknown-name` and has no `shadowed-name`. The evaluation oracle passes on all of it.

## Sign-off

2026-12-09: the human approved deviations 1, 2, 4 and 5, and the narrowing of
`shadowed-name` proposed by the review (S1, N3): no warning when a parameter shares a name
with a top-level value; keep column-hides-parameter; no warning when the formula itself
writes `$name`; a new warning for a condition comparing a column with itself where an
enclosing row has that column (a forgotten `@`, e.g. `orders where customer == customer`).
This replaces deviation 3.
