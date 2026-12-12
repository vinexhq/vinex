# Strict TDD — One Test at a Time

All vinex development follows strict test-driven development.

## The loop

1. **Red** — write exactly ONE failing test that describes a single behaviour. Run it
   (`cargo nextest run <its name>`) and confirm it fails **for the right reason** (not a
   compile error in unrelated code).
2. **Green** — write the MINIMAL code to make that one test pass. Run that test and the
   tests of the code you touched (e.g. `cargo nextest run <module or file>`), not the whole
   suite: a cycle stays fast.
3. **Refactor** — clean up while those tests stay green.
4. **Commit gate** — before every commit, the full quality gates (except commits touching
   only `reviews/`, `plans/`, `.claude/` or `CLAUDE.md`; see
   [phases.md](./phases.md#one-owner-per-check)). **Green means ALL of:**
   - `cargo nextest run` passes (the whole suite; `cargo test` without nextest)
   - `cargo clippy --all-targets -- -D warnings` is clean
   - `cargo fmt --all -- --check` is clean
   If any of these fail, you are NOT green: fix before committing. Several cycles may go
   into one commit, as long as every commit is green on its own.
5. **Repeat** with the next behaviour.

## Rules

- Never write multiple tests before implementing. The one exception is a feature's E2E
  acceptance test, written in full in phase 1 with undelivered cases in a `PENDING` list
  (see design-and-planning.md).
- Never write implementation code without a failing test that asked for it.
- One behaviour per cycle — not a batch.
- **Tests are the specification** — if it isn't tested, it isn't guaranteed.
- **Bugs get a reproducing test first**, then the fix. The test proves it's fixed and keeps it fixed.
- A test that has never been seen failing proves nothing. If a new test passes immediately,
  check it can fail (break the code briefly) before trusting it.
- **Tests never touch the developer's machine.** A test that runs git clears inherited
  `GIT_*` variables (`isolated()` in `tests/scripts.rs`): under `git rebase --exec` in a
  worktree, git exports `GIT_DIR`, and a fixture's `git init` once rewrote the shared
  repository's config (M4 phase 5). A test that runs a script or an installer gives it a
  scratch `HOME`, `TMP`/`TEMP` and working directory (`env -i` where it can).

## Where tests go

| Kind | Location | Use for |
|------|----------|---------|
| Unit | `#[cfg(test)] mod tests` in the same file | pure logic: rationals, display rules, lexer, parser, units, dates |
| CLI / end-to-end | `tests/cli.rs` (runs the real binary) | commands, exit codes, file edits, error rendering, JSON |
| Conformance | `vinex isolated` blocks in `SPEC.md` | language behaviour; `spec_examples_are_up_to_date` recomputes them |

- Prefer the narrowest test that pins the behaviour. A language rule usually wants a unit
  test **and** a spec example.
- When a behaviour is defined by the spec, add or update an `isolated` example in `SPEC.md`
  with its `# =>` results — the conformance test then guards it forever.
- Error behaviour is tested by code, location and hint text, not just "it fails".

## Phase acceptance criteria

- Every phase lists concrete end-to-end tests as acceptance criteria (input file or command →
  exact output, exit code, file contents).
- A phase is not done until those tests pass.
- "Add integration tests" is not an acceptance criterion — name the test and what it asserts.

## Never skip quality gates

- Fix the code, not the lint: no `#[allow(clippy::…)]` without a comment explaining why.
- No `#[ignore]`, no commented-out tests, no deleting a failing test to go green.
- No `--no-verify`.
