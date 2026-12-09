# Phase 5: Limits and performance

## Context

vinex (Rust CLI; `SPEC.md` source of truth). Milestone M1b (design `plans/m1b-evaluator.md`,
signed off). Phases 1–4 delivered the new evaluator. This last phase bounds resources and
makes the roadmap's performance ceilings (roadmap `plans/roadmap-0.1.md` §3) enforced in CI.
At its end, `PENDING` in `tests/evaluator.rs` must be empty.

Rules as before; gates incl. Windows clippy and `calc --check SPEC.md`; commit trailer; don't
push.

## Rules (design §3)

- **Structural limits (fixed, `limit` error values):** table rows 10,000,000; list length
  10,000,000; range cells 1,000,000; text length 10,000,000 characters, checked **before**
  building the text; file 50 MB and nesting 256 (already done).
- **Resource limits (exit 2, `error[resource]`, file not written; other files still processed;
  budget per file):** steps 10,000,000,000 per file (`--max-steps`), counting work inside
  aggregates, ranges and table operators; memory 2 GB (`--max-memory`), measured by a
  counting allocator including parsing, checked at every step; wall-clock none by default
  (`--timeout`).
- Large numbers shared, not copied: the 20,000-line `1e10000` file must peak under 100 MB.
- Row-invariant subexpression caching in computed columns (e.g. `SUM(t.value)` computed once).

## Tasks (≤ 5 files each)

1. Structural limits. Files: `src/eval.rs`, `src/functions.rs`, `src/value.rs`, `SPEC.md`.
2. Step accounting and `--max-steps`, per file. Files: `src/eval.rs`, `src/main.rs`,
   `SPEC.md`. Acceptance: cases 18, 19.
3. Counting allocator and `--max-memory`; shared large numbers. Files: `src/main.rs`, new
   `src/alloc.rs`, `src/value.rs`, `src/num.rs`. Acceptance: case 20. POC: allocator overhead
   (with and without, and with `mimalloc` on musl) recorded in design §7.
4. `--timeout`. Files: `src/main.rs`, `src/eval.rs`, `SPEC.md`.
5. Row-invariant caching. Files: `src/eval.rs`. Acceptance: case 13 (release perf job).
6. Evaluator fuzz target with small limits; perf job enforces the roadmap §3 ceilings
   (`scripts/perf.py` gains a `--enforce` mode with the ceilings and baselines). Files:
   `fuzz/fuzz_targets/eval.rs`, `fuzz/Cargo.toml`, `scripts/perf.py`, `.github/workflows/ci.yml`.

## Phase acceptance

- [ ] every case in `tests/evaluator.rs` passes; `PENDING` empty
- [ ] perf job enforces the ceilings and passes on CI
- [ ] a 50 MB one-declaration chain (`x = 1+1+…+1`, 25,000,000 terms) gives its value under
      the default `--max-memory` (2 GB), release build (phase 1 review S1: 10 MB peaks at
      577 MB after the S1 fixes, design §7)
- [ ] running out of steps doesn't depend on the order: two values each needing more than half
      the budget give the same `error[resource]` for `get f.vx a b` and `get f.vx b a`; remove
      the "resource limits aside" caveat from SPEC §6.6 (phase 2 review N3)
- [ ] a step or resource limit hit in a computed column is reported once per formula
      ("affects N cells"), not once per row: SPEC §9.5's `customer_total = SUM((orders where
      customer == @customer).amount)` over 2,000 rows (phase 3 review N5)
- [ ] `tests/evaluator.rs`'s stack test (`deepest_files`) also covers a Markdown file, calc's
      write-back (`files::apply`), `set`, and nested `where` with `@`, `XLOOKUP`, `sort by`,
      `??`, `&` and `not` 256 deep (phase 3 review N6)
- [ ] `to_json` of a 256-deep value doesn't rebuild the display at every level (quadratic
      in depth; slow for 50,000 such values in `set` and the calc fuzz target; phase 3)
- [ ] `get` and `check` on `v0 = 1`, `v{i} = [v{i-1}, v{i-1}]` (40 levels) finish: display
      and JSON of shared nested values are exponential today (pre-existing; phase 3 fix
      re-review)
- [ ] gates green; SPEC §14.1, §14.6, §12.1 updated
- [ ] user-visible deviations listed for the human at the end of the phase
