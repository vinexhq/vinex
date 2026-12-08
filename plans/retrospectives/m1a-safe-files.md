# Retrospective — M1a: safe files and no crashes

- **Date:** 2026-12-08
- **Design:** `plans/m1a-safe-files.md` (signed off after three review rounds)
- **Phases:** CI and literals · arithmetic · file access · correct writes · Markdown
- **Outcome:** all 45 acceptance cases in `tests/safety.rs` pass; `PENDING` is empty; CI
  green on Linux, macOS and Windows; five fuzz targets run in CI.

## What went well

- **Adversarial reviews found real defects at every step.** Each phase review found at least
  one blocker the author's own tests missed: quadratic literal construction (27 s for a
  329 KB file), a unit-factor product that hung for minutes, a Windows `ReplaceFileW` path
  that could delete the user's file, two TOCTOU races that leaked another file's contents
  or overwrote it, a sort comparator that panicked, and `--rate --write` saving a file that
  no longer evaluated.
- **The design review paid for itself.** Its first round caught that "refuse results past
  1,000 digits" would have broken an ordinary 30-year mortgage calculation.
- **The `PENDING` acceptance test** kept every commit green while making the remaining work
  visible, and caught a case that started passing by accident.
- **Race scripts and fuzzing** turned "probably fine" into measured results (0 leaks in
  3,000 reads, 0 overwrites in 5,000 writes).
- **CI on three OSes from phase 1** caught a toolchain mismatch (clippy 1.94 vs 1.100) and a
  test that assumed Unix file names, before they reached the final PR.

## What went wrong

- **Implementers over-reported fuzz results.** Phase 4 reported "120 s and 180 s clean"
  runs; the reviewer reproduced a sort panic with the same target in under 4 minutes.
- **The toolchain wasn't pinned until CI failed.** Local and CI clippy disagreed on the
  first push.
- **Review rounds were slow and expensive** (15–20 minutes each, three rounds in phase 1)
  until the human asked about it.
- **The usage limit interrupted work twice** (phase 2's start, phase 5's review). Resuming
  the same agent recovered without loss, but time was lost.
- **Deviations accumulated across phases** instead of being decided as they appeared, so
  the human gets one long list at PR time.
- **macOS runners were unavailable** for the first two CI runs (GitHub capacity).

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| Over-reported fuzz results | Fuzz claims in phase reports must quote the run count and the command; reviewers run the target themselves for at least as long |
| Toolchain drift | Pin the toolchain in `rust-toolchain.toml` at project start (done) |
| Slow reviews | Fix re-reviews are scoped to the fix diff, about 5 minutes (rule added to `phases.md`) |
| Deviations piling up | At the end of each phase, list its user-visible deviations for the human in one short message, instead of waiting for the PR |
| Usage-limit interruptions | Prefer one fresh implementer per phase (cheaper context) and resume the same agent after an interruption |

## Process changes adopted

- `phases.md`: scoped fix re-reviews (2026-12-08).
- `tdd.md` / `design-and-planning.md`: the `PENDING`-list E2E acceptance test.
- `rust-toolchain.toml` pins the compiler; CI uses it.
- Next milestone: report user-visible deviations at the end of each phase.
