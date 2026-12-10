# Retrospective — M3a: language core

- **Date:** 2026-12-10
- **Design:** `plans/m3a-language-core.md` (signed off 2026-12-10, decisions D1–D13; deviations in §10)
- **Phases:** JSON envelope · error text · cause and units · parsing and declarations ·
  tables, grids and annotations · units, rates and convention · values and display
- **Outcome:** all 64 cases of `tests/contract.rs` pass (PENDING empty); every `--json` run
  in the suite validates against `schema/v1.json`; README, SPEC and examples unchanged
  except where the spec changed on purpose.

## What went well

- **The PENDING acceptance test** made progress visible: each phase took cases out, and a
  wrong expectation (case 60) was caught and corrected against D1, not quietly loosened.
- **Schema validation on every `--json` test** meant no phase could ship invalid JSON; the
  one additive field (`removed` on `calc` changes) went through the schema deliberately.
- **Differential runs against the pre-phase commit** explained every changed output across
  tens of thousands of corpus files, and caught classes the phase notes hadn't listed.
- **Fuzzing paid off again:** `calc` annotation removal wasn't idempotent with a second
  `# =>` in the comment (phase 5), found in a 60 s run and fixed before review.
- **Scoped fix re-reviews** (about 2 minutes each) kept the fix loop cheap without losing
  the check that blockers were really fixed.

## What went wrong

- **Three performance regressions reached review:** 20,000 `rate (` lines took 95 s and
  1.6 GB (phase 4), whole-column `SUM(A:A)` was quadratic (phase 5), and joining text to a
  large list re-walked it on every call, 0.65 s → 35 s, outside `--max-steps` (phase 7).
  Implementers timed the cases they were given; each regression was an N × M shape
  (many readers of one large value) nobody had listed. Phase 5 also had an exponential
  slip in bracket nesting, caught only by the deepest-file test.
- **Non-green intermediate commits:** splitting a task by staging hunks put a line in the
  wrong commit; three commits failed clippy and a test. Rewritten before push.
- **Exemption lists without tests:** the phase 7 review removed entries from the
  blank/error exemption lists and every test still passed — lists added in one batch, not
  one behaviour per TDD cycle.
- **A signed-off rule changed during review:** the rate tolerance (D2) became exact
  agreement because the tolerance made results depend on currency names. Right call, but
  it needed a late human decision.
- **Many user-visible deviations per phase** (8–12 each) for the human to approve.

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| N × M performance regressions | Rule added to `policies.md`: new code that walks a collection is timed on the many-readers shape, and per-item work counts towards `--max-steps` |
| Non-green intermediate commits | Rule added to `phases.md`: check a phase's range with `git rebase --exec '<gates>' <base>` before review |
| Untested exemption lists | Implementer prompts ask for a test per list entry, shown failing by removing the entry |
| Rule changes found in review | Reviewers flag any fix that changes a signed-off decision; it goes to the human at once, not at the end of the phase |
| Many small approvals | Keep bundling per phase with a recommendation; the design should pin error wording and edge rules so fewer surface as deviations |

## Process changes adopted

- `phases.md`: every commit green on its own, checked with `git rebase --exec`.
- `policies.md`: N × M timing for collection-walking code; per-item work counts as steps.
