# Phase 2: Demand-driven dependencies and cycles

## Context

vinex (Rust CLI; `SPEC.md` is the source of truth). Milestone M1b (design
`plans/m1b-evaluator.md`, signed off) rewrites the evaluator. Phase 1 put expressions in an
arena and evaluates them with an explicit stack. This phase moves **dependencies between
values, cells and columns** onto the same explicit stack and makes cycles order-independent.

Rules as in phase 1 (CLAUDE.md, `.claude/rules/`); gates incl. Windows clippy and
`calc --check SPEC.md`; commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push. Move cases out of `PENDING` in `tests/evaluator.rs` as
delivered.

## Rules to implement (design §1)

- **Demand-driven, memoised:** a value/cell/column is evaluated when read; only what's read is
  evaluated (taken `IF` branch only). All on the explicit stack — no Rust recursion across
  dependencies.
- **A cycle wins at the point of reading:** reading a value that is being evaluated, or that is
  `!cycle`, makes the reader `!cycle`, whatever the operation (IFERROR, IS…, COUNT, `&`,
  XLOOKUP, AND/OR, `??`). Same rule for `unknown-name` (static checks come in phase 4).
- **Recursion per value:** the set of active user functions resets when evaluation of a value,
  cell or column starts; re-entering an active function within that evaluation is a cycle.
- **One error per cycle:** after evaluation, compute strongly connected components of the
  recorded reads (iterative Tarjan); report each cycle once at its first member in file order,
  path starting there; for computed columns, once per formula with "affects N cells".
- Today's computed-column warm-up and the 1 GB stack stay until phase 3.

## Tasks (≤ 5 files each)

1. [x] Explicit-stack evaluation across values, cells and columns, with memoisation and read
   recording. Files: `src/eval.rs`, `src/functions.rs`, `src/report.rs`. Acceptance: cases 2,
   3, 22.
2. [x] Cycle detection and "cycle wins at the point of reading". Files: `src/eval.rs`,
   `src/value.rs`, `SPEC.md` (§6.6, §12.1, §12.2). Acceptance: cases 4, 5, 6, 7b, 10.
3. [x] Per-value recursion detection and paths. Files: `src/eval.rs`, `SPEC.md`. Acceptance: cases
   7, 8.
4. [x] One error per cycle; `affects`. Files: `src/report.rs`, `src/eval.rs`. Acceptance: cases 4
   (single error), 17.
5. [x] Permutation property test: random small files (values, a table, IF/IFERROR/IS…/COUNT/&/
   AND/OR/??), every evaluation order gives the same values. Files: `tests/evaluator.rs` or a
   new test module. Record the result in design §7.

## Phase acceptance

- [x] cases 2–8 (incl. 7b), 10, 17, 22 pass; permutation test passes
- [x] gates green; SPEC §6.6, §12.1, §12.2 updated (and §6.2)
- [x] user-visible deviations listed for the human at the end of the phase (below)

## Implementation notes and deviations

Commits: `f03579a` (tasks 1–3), `6127b80` (task 4), `e862714` (task 5), then fixes.

**Internal**
- Tasks 1–3 landed in one commit: aborting a reader that reads a key still being evaluated
  and the Tarjan bookkeeping are part of the same `Finish`/`active` machinery that moved
  dependencies onto the stack, so splitting them would have meant writing throwaway code.
  Each behaviour still has its own unit test, each seen failing on the pre-phase evaluator
  except `a_long_prev_chain_evaluates_on_a_small_stack` (the old warm-up ran everywhere, so
  the old code never built that chain; it guards the new path, where it does).
- Cycles are found with Tarjan's algorithm run **during** evaluation (the evaluation is the
  depth-first search), not in a pass afterwards; only each key's last read is kept, which
  is enough because each member of a cycle stops at the read that made it one (design §7).
- The computed-column warm-up stays (until phase 3) but runs only when nothing else is being
  evaluated; otherwise it creates B8's false cycle (case 6). The property test catches it.

**User-visible** (for sign-off)
1. `affects` names every value and cell that is the error, readers included, not only the
   cycle's members: `a = IFERROR(b, 0)`, `b = a + 1`, `c = ISERROR(a)` gives
   `affects: a, b, c`. Cells are counted rather than listed, for every error code:
   `affects 20 cells`, `affects: x and 2 cells`. JSON `name` still lists every name.
2. Built-ins other than `IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, `PREV` and `XLOOKUP`'s
   fallback evaluate all their arguments before they run (before, some stopped at the first
   bad argument). Only visible when a later argument is a cycle or an unknown name:
   `MOD("x", q)` with `q` in a cycle is now `!cycle`, not `!type`. SPEC §12.2 says so.
3. `unknown-name` already wins at the point of reading at run time (the phase rule "same rule
   for unknown-name"): `IFERROR(nosuch, 0)` and `IFERROR(TODAY(), 0)` are `unknown-name`
   (TODAY's refusal uses that code). Phase 4 adds the static check.
4. Until phase 3 makes tables lazy, reading a whole table reads every cell, so one cycle or
   unknown name in a table makes `ROWS(t)`, `t where …`, `t sort by …` that error too
   (case 9's `top` and `bigger` columns are `!cycle` in every order).
5. Messages: recursion is `function `f` calls itself: f → g → f`; a cycle longer than 10
   members shows `… (N more)` in its path; a cycle error is located at the formula of its
   first member in file order (the whole formula underlined).

## Sign-off

2026-12-09: the human approved all five user-visible deviations above (affects lists readers
and counts cells, eager evaluation of built-in arguments, `unknown-name` for
TODAY/NOW/RAND/RANDBETWEEN and unknown functions winning at the point of reading, the new
messages, and the temporary whole-table read until phase 3).
