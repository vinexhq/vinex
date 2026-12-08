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

1. Explicit-stack evaluation across values, cells and columns, with memoisation and read
   recording. Files: `src/eval.rs`, `src/functions.rs`, `src/report.rs`. Acceptance: cases 2,
   3, 22.
2. Cycle detection and "cycle wins at the point of reading". Files: `src/eval.rs`,
   `src/value.rs`, `SPEC.md` (§6.6, §12.1, §12.2). Acceptance: cases 4, 5, 6, 7b, 10.
3. Per-value recursion detection and paths. Files: `src/eval.rs`, `SPEC.md`. Acceptance: cases
   7, 8.
4. One error per cycle; `affects`. Files: `src/report.rs`, `src/eval.rs`. Acceptance: cases 4
   (single error), 17.
5. Permutation property test: random small files (values, a table, IF/IFERROR/IS…/COUNT/&/
   AND/OR/??), every evaluation order gives the same values. Files: `tests/evaluator.rs` or a
   new test module. Record the result in design §7.

## Phase acceptance

- [ ] cases 2–8 (incl. 7b), 10, 17, 22 pass; permutation test passes
- [ ] gates green; SPEC §6.6, §12.1, §12.2 updated
- [ ] user-visible deviations listed for the human at the end of the phase
