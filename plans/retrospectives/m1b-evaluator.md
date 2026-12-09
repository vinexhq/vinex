# Retrospective — M1b: evaluator rewrite

- **Date:** 2026-12-09
- **Design:** `plans/m1b-evaluator.md` (signed off after two adversarial review rounds)
- **Phases:** expression core · dependencies and cycles · lazy tables and scope · static
  names · limits and performance
- **Outcome:** every case in `tests/evaluator.rs` passes; the order-independence property
  test passes; results identical to the pre-M1b evaluator on tens of thousands of fuzz files
  except the documented cases; roadmap §3 performance ceilings enforced in CI.

## What went well

- **The design review changed the model before any code was written.** Draft 1's "cycles
  regardless of branches" would have broken valid files; draft 2's "uncatchable runtime
  cycles" still allowed order dependence through `&`, `ISNUMBER` and `COUNT`. "A cycle wins
  at the point of reading" came out of the second round.
- **Differential testing against the previous build** (every phase review built the
  pre-phase commit and compared outputs over SPEC, README, examples and fuzz corpora) gave
  strong evidence that nothing correct changed.
- **The property test** (every evaluation order gives the same results) caught a real
  regression during phase 2 and was strengthened after review so it would fail if the core
  rule were removed.
- **Large wins:** share-of-total 100k rows from timeout to 0.45 s; a 100k-member cycle check
  from 26.7 s to 0.42 s; 20,000 `1e10000` literals from 249 MB to 24 MB; million-term
  expressions and million-row chains on a 32 MB stack.

## What went wrong

- **Reviews kept finding performance cliffs the author missed:** exponential walks of
  nested values (phase 3 B1), limits that made runs slower and bigger once hit (phase 5 B1).
- **A blocker fix introduced a regression** (phase 3: every nested row displayed as
  `row (…)`), caught only by the scoped re-review.
- **A warning shipped too noisy** (`shadowed-name` for parameters), because the design
  specified it without trying it on real code; the human had to decide a narrowing.
- **Five-file task limit** was exceeded several times by type changes that can't compile in
  smaller pieces.

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| Missed performance cliffs | Every phase plan lists the adversarial input shapes to time (self-reference, doubling nesting, limit hit early), and the implementer reports their timings |
| Regressions from blocker fixes | Fix re-reviews always include a differential run against the pre-fix commit on the existing corpus |
| Noisy warnings | Any new warning is run over SPEC, README, examples and the fuzz corpus in the design phase, and its hit list is shown to the human before sign-off |
| Type changes over 5 files | Allowed when the change can't compile in a smaller set; the phase file records it (rule clarified) |

## Process changes adopted

- `phases.md`: user-visible deviations are reported at the end of each phase (applied
  throughout M1b; the human approved them phase by phase).
- `.claude/rules/phases.md`: the 5-file rule allows type changes that can't compile in
  fewer files, recorded in the phase file.
