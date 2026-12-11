# Phases & Adversarial Reviews

A feature is built as a sequence of phases on **one feature branch**. Phases are commit
ranges, reviewed locally. Only the finished feature goes to GitHub as a PR.

## Phase plan files

After the design doc is approved, write one self-contained file per phase:

```
plans/<feature>/
├── phase-01-<slug>.md
├── phase-02-<slug>.md
└── ...
```

Each file must let a different agent implement the phase **without reading the design doc
or the other phases**: include the context, the spec sections, signatures and examples it
needs inline.

```markdown
# Phase N: <name>

## Context
What the feature is, what this phase delivers, link to the design doc.

## Tasks

### Task 1: <description>
**Files:** (max 5, tests included)
- `src/foo.rs` (modified)
- `tests/cli.rs` (modified)

**What to implement:** concrete description.

**Acceptance criteria:**
- [ ] `vinex eval "…"` prints `…`
- [ ] `vinex check bad.vx` exits 1 with `error[unit-mismatch]` at 3:12
```

Rules:
1. **Max 5 files per task**, test files included. Bigger → split the task. The exception is
   a type change that can't compile in fewer files; record it in the phase file.
2. Tasks within a phase are sequential; the first one lays the foundation.
3. Acceptance criteria are concrete and testable — exact output, exit code, file contents.
4. Every task lists the files it creates or modifies.
5. Tick the checkboxes as tasks complete; the file shows where implementation stands.

## The phase loop

For each phase:

1. **Implement** with strict TDD ([tdd.md](./tdd.md)).
2. **Quality gates** — all must pass:
   `cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`
   Every commit must be green on its own, not only the last one. Check a range with
   `git rebase --exec '<gates>' <base>` before handing the phase to review.
   A gate script starts with `set -euo pipefail` and chains its steps with `&&`, never
   `;`; its output goes to a log file, never through `tail` or `head` (without `pipefail` a
   pipe reports the last command's status, so a failing test passes; with it, the cut
   output still hides which test failed). Commit with `<gates> && git commit`.
   The `&&` chain is the script's last command (anything after it joins the chain with
   `&&`): `set -e` ignores a failure inside a chain that is followed by other commands.
   Before relying on a new gate script, see it exit non-zero with a step made to fail.
3. **Commit** the phase.
4. **Adversarial review** — spawn a fresh reviewer agent (never review your own phase in the
   same context). Give it the diff (`git diff <first>^..<last>`), the phase file and the spec
   sections involved — **not** your summary of what you did or why it's right. Use
   [the review template](../templates/adversarial-review.md).
5. **Fix-review loop** until the reviewer has no blockers:
   a. fix every blocker and should-fix finding
   b. re-run the quality gates
   c. commit the fixes
   d. if there were blockers, re-review the new code. A **fix re-review** is scoped: give
      the reviewer only the fix diff and the findings it addresses, ask it to verify those
      and look for regressions in the changed lines, and cap it at about 5 minutes. It
      repeats heavy checks (large-input timings, long fuzz runs) only when the fix is about
      them. The full review happens once per phase, on the whole phase diff.
6. Record the resolution in the review file, then **move to the next phase** — no pause.
   If the phase introduced **user-visible deviations** from the signed-off design, list them
   for the human in one short message at the end of the phase (don't wait for the PR); keep
   working while they decide.

## Review files

```
reviews/<feature>/
├── design.md
├── phase-01-<slug>.md
└── ...
```

```markdown
# Phase N: <name>

- **Reviewer:** <agent / model>
- **Commits:** <first-sha>..<last-sha>
- **Date:** YYYY-MM-DD

## Changes
- src/foo.rs (modified)

## Gates
- [x] test + clippy + fmt passed at <sha>

## Checklist
- [ ] Delivers what the phase file asks for
- [ ] TDD compliance — every behaviour has a test that was seen failing
- [ ] Matches SPEC.md (and the spec was updated where behaviour changed)
- [ ] Edge cases: blank, empty, zero, negative, huge, malformed, unicode
- [ ] Errors: right code, location and hint
- [ ] No panics on user input; no unbounded recursion or quadratic paths on large files

## Findings
Blocker / should-fix / nit, each with a concrete failing scenario.

## Resolution
How each finding was addressed (commit sha), or why it was rejected.
```

Rules:
- The reviewer is a **different agent** from the author.
- Reviews are adversarial: assume there are bugs and find them. "Looks good" without having
  tried to break it is not a review.
- Every finding needs a concrete scenario (input → wrong output / crash). Reject findings
  that don't have one, and say why in Resolution.
- Review files are working artifacts on the feature branch. The PR description summarises
  them; delete `reviews/<feature>/` in the last commit before the PR is merged.
