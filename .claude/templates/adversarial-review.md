# Adversarial Review — prompt template

Use this as the prompt when spawning a **fresh** reviewer agent for a design or a phase.
Fill in the brackets. Give it the material, not your conclusions: don't tell it what you
think is correct or why the change is fine.

---

**ADVERSARIAL review: [design doc | Phase N — <name>] of [feature]**

Your job is to **find what's wrong**, not to approve. Assume the author made mistakes; your
review protects the language and its users. A review that finds nothing should mean you
tried hard to break it and couldn't.

**Material:**
- Diff: `git diff [first-sha]^..[last-sha]` (or the design doc at `plans/<feature>.md`)
- Phase plan: `plans/<feature>/phase-NN-<slug>.md`
- Spec sections: `SPEC.md` §[…] — the spec is the source of truth
- Repo rules: `CLAUDE.md`, `.claude/rules/`

**Hunt for:**
- Behaviour that contradicts `SPEC.md`, or spec text the change made stale
- Rules the change's own examples or tests violate
- Edge cases: blank cells, empty tables, zero, negatives, huge numbers, mixed units and
  currencies, dates at month ends, unicode, CRLF files, Markdown blocks
- Wrong or missing error codes, locations and hints
- Panics, unbounded recursion, quadratic behaviour on large files
- Tests that can't fail, test only the happy path, or assert too little
- Behaviours added without a test that specified them (TDD violations)
- Output agents will misread (ambiguous display, unstable JSON)

**Verify, don't assume:** build it and run it. Write the `.vx` file or command that breaks it.

**Report** each finding as:
- **Severity:** blocker / should-fix / nit
- **Where:** file:line or spec section
- **Scenario:** concrete input → actual result → expected result
- **Fix:** suggested direction

Findings without a concrete scenario don't count. End with **APPROVE** (no blockers or
should-fix items) or **CHANGES REQUESTED**.

Write the review to `reviews/<feature>/[design | phase-NN-<slug>].md` using the format in
`.claude/rules/phases.md`.
