# Design & Planning

## How much planning

- **Small change** (a bug fix, a missing built-in, a message tweak): no design doc. Failing
  test → fix → gates → adversarial review.
- **Feature** (a new command, a new language construct, import/export, the MCP server):
  design doc first, then phase plans. See below.

## Roadmaps

Work that spans several features (a release, a major capability) starts with a **roadmap**
at `plans/roadmap-<name>.md`: goal, the contract it commits to, release criteria,
milestones in order with dependencies, decisions for sign-off, risks and non-goals. A
roadmap gets the same adversarial review and human sign-off as a design doc, but it is not
one: **each milestone is a feature with its own design doc**, review, phases and PR.

## Design doc

Every feature gets a design doc at `plans/<feature>.md` before implementation:

1. **Surface** — concrete examples of what users and agents will write and see: `.vx`
   snippets, CLI invocations with exact output, JSON shapes. They must be runnable once built.
2. **Spec changes** — the exact `SPEC.md` sections added or changed. Language and CLI
   behaviour lives in the spec, not only in the design doc.
3. **Non-goals** — what this deliberately won't do.
4. **Unknowns** — "none identified", or each unknown with how it gets resolved
   (discussion, or a POC).
5. **POC results** — question, what was tried, what was learned (if a POC was needed).
   A POC that measures a run in hours of machine time (a tool, a soak, a corpus run) puts
   that cost to the human as an explicit decision before sign-off, not only in Unknowns;
   such runs use bounded parallelism locally and never run alongside other builds.
6. **E2E acceptance test** — a concrete input (file and/or command) with its exact expected
   output, written from the user's or agent's point of view, including at least one invalid
   input and the error it must produce.
7. **Phases** — vertical slices (see below), each with its acceptance tests.

## Design approval

Before implementation starts:

1. **Adversarial design review** by a separate agent, given the design doc and the relevant
   spec sections — not the author's conclusions. It hunts for contradictions with the spec,
   rules the examples violate, underspecified semantics and claims the design can't deliver.
   Findings go in `reviews/<feature>/design.md`. Iterate until it has no blockers.
2. **Human sign-off** on the design doc. This is the one approval point before building.

## Phases are vertical slices

- Each phase is usable end-to-end: something a user or agent can run and see working.
  Not "internals first, integrate later".
- **Phase 1 is the thinnest possible end-to-end path**, and writes the feature's E2E
  acceptance test as a failing (red) test. Because every commit must be green, cases not
  yet delivered sit in a `PENDING` list that the test asserts **still fail**; when a phase
  makes one pass, the test fails until the case leaves `PENDING`. Never `#[ignore]`.
- Each phase lists concrete acceptance tests. Dependencies between phases are explicit.
- A job that runs only at a human gate (a release, a publish) can't be run before it:
  its logic lives in a script tested offline against stubs (a stub `gh`, a local
  server), and the workflow step only fetches inputs and calls it. Its recovery tells a
  wrong release (delete, yank, next version) from a wrong check (re-run, fix, re-dispatch).
  A value a person types into such a job (a version, a tag, a branch) is tested with a
  plausible wrong one: an older version, the example pasted from the docs, another branch.
- Files kept in another repository (a Homebrew tap) come with an update procedure that
  re-runs harmlessly, and with a byte-for-byte check against the tested files.
- Break the approved design into phase files: see [phases.md](./phases.md).

## Spec discipline

- A change in behaviour updates `SPEC.md` in the **same phase** as the code.
- Examples added to the spec are `vinex isolated` (checked) unless they are fragments or
  deliberate errors (`vinex skip`).
- Spec changes that affect existing files (new keywords, changed display rules) are called
  out in the PR description.

## Definition of done

### Phase
- [ ] Every behaviour came from a failing test (TDD cycles complete)
- [ ] Phase acceptance tests pass
- [ ] Quality gates clean (test + clippy + fmt)
- [ ] `SPEC.md` updated for any behaviour change; `calc --check SPEC.md` passes
- [ ] Adversarial review written in `reviews/<feature>/phase-NN-<slug>.md`, all blockers and
      should-fix items resolved

### Feature
- [ ] All phases done
- [ ] E2E acceptance test passes
- [ ] Design doc updated if the implementation deviated
- [ ] `README.md` updated (usage, prototype status)
- [ ] Retrospective written in `plans/retrospectives/<feature>.md`
- [ ] PR rebased on latest `main`, quality gates green after the rebase
- [ ] Human approves and merges the PR

### Bug fix
Reproducing test → fix → quality gates → adversarial review of the fix → PR.
If the fix changes documented behaviour, update `SPEC.md` and say so in the PR.

### Design deviation during implementation
Stop and record it in the design doc. If it changes user-visible behaviour (syntax, CLI,
output, errors), get human sign-off before continuing. Internal-only deviations: note them
and carry on.

## Retrospective (after every feature)

`plans/retrospectives/<feature>.md`:
- What went well
- What went wrong
- How to avoid it — concrete actions, not "be more careful"
- Process changes adopted (update these rules if needed)
