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

1. Static resolution pass and static `unknown-name`. Files: new `src/resolve.rs`,
   `src/report.rs`, `src/lib.rs`, `SPEC.md` (§12.1). Acceptance: case 11.
2. `shadowed-name` warning. Files: `src/resolve.rs`, `src/eval.rs`, `SPEC.md` (warnings
   table). Acceptance: case 16.

## Phase acceptance

- [ ] cases 11, 16 pass; no existing SPEC example or test gains a warning it shouldn't
- [ ] gates green; SPEC updated
- [ ] user-visible deviations listed for the human at the end of the phase
