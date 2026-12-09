# Phase 3: Lazy tables, scope and `@`

## Context

vinex (Rust CLI; `SPEC.md` source of truth). Milestone M1b (design `plans/m1b-evaluator.md`,
signed off). Phases 1–2 made evaluation iterative and cycles order-independent. This phase
makes tables lazy views (no false cycles through table operators), implements the scope rules
for predicates and `@name`, and replaces the 1 GB stack thread.

Rules as before; gates incl. Windows clippy and `calc --check SPEC.md`; commit trailer; don't
push; move cases out of `PENDING`.

## Rules (design §1, §2.1, §3.3)

- **Lazy tables:** a table value (declared or the result of `where`, `sort by`, `select`,
  `limit`, `t[i]`, function arguments) reads only the rows and columns actually used.
  `ROWS(s where v > 1)` reads column `v` only; `(t sort by a desc)[1].a` reads `a` only.
  Remove the computed-column warm-up.
- **Resolution order:** in a predicate: (1) columns of the tested row, (2) columns of each
  enclosing tested row, innermost first, (3) columns of the current row (computed column or
  cell formula), (4) function parameters, (5) top-level. `$name` → (5). `@name` skips (1): the
  nearest enclosing row that has a column `name`; no enclosing row → `parse` error; enclosing
  rows without `name` → `unknown-name`. `sort by` keys stay column names.
- **Stack:** the CLI worker thread gets a fixed stack sized by a test of the deepest allowed
  nesting (256) on a debug build on every CI OS, with a 2× margin. Fuzz targets measure their
  own (sanitizer frames are larger).

## Tasks (≤ 5 files each)

1. Lazy table views and per-column reads. Files: `src/eval.rs`, `src/value.rs`,
   `src/functions.rs`. Acceptance: case 9.
2. Resolution order and correlated predicates. Files: `src/eval.rs`, `SPEC.md` (§9.5, §9.6).
   Acceptance: cases 12, 14.
3. `@name`. Files: `src/lexer.rs`, `src/parser.rs`, `src/eval.rs`, `SPEC.md` (§9.5,
   Appendix A). Acceptance: cases 13, 15.
4. Fixed stack sized by test. Files: `src/main.rs`, `tests/evaluator.rs`, fuzz harness.
   Acceptance: case 21 on all three OSes (CI).

## Phase acceptance

- [ ] cases 9, 12–15, 21 pass; case 15 also asserts the `@` error's message and hint (today it
      passes only because the lexer doesn't know `@`; phase 1 review N3)
- [ ] a failing predicate inside a nested `where` names its row once: case 14's file with a
      typo gives `row 1: unknown name …`, not `row 1: row 1: …` (pre-existing; phase 1 review)
- [ ] a function parameter is visible inside a `where` in the function's body:
      `fn rowfn(x) = customers where seats > x` reads the parameter `x` (pre-existing; case 12
      covers it; phase 1 review)
- [ ] case 9 also asserts readers of the whole table: with `t`'s `top` column, `y = ROWS(t)`
      gives `2` and `z = ROWS(t where a > 1)` gives `1`, in every order, never `!cycle`
      (phase 2 review N6: until lazy tables, a whole-table read takes any cell's cycle)
- [ ] the fixed stack also covers values nested across dependencies: `v0 = 1`,
      `v{i} = [v{i-1}]` for 50,000 values, `get` of the last one displays on the CLI stack
      (or display is made iterative), and `check` on 300,000 such values finishes in
      seconds, not minutes (phase 2 review N4: display recursion, quadratic annotations)
- [ ] gates green; SPEC §9.5, §9.6, Appendix A updated
- [ ] user-visible deviations listed for the human at the end of the phase
