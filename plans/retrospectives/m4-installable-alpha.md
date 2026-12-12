# Retrospective — M4: installable alpha

- **Date:** 2026-12-12
- **Design:** `plans/m4-installable-alpha.md` (draft 3 signed off; decisions D1–D15;
  deviations in §12: V1, the sh installer under Git Bash/MSYS2, signed off)
- **Phases:** the thin path (Linux x86_64, the sh installer, a red E2E) · every Unix
  target · Windows · licences, notices and dependency policy · contributing, security,
  changelog · the release path and `0.1.0-alpha.1`
- **Outcome:** release archives for six targets with sh and PowerShell installers, built
  by dist 0.34.0 in a hand-written `release.yml`, checked on clean runners (cases 1–25 on
  every pull request; `PENDING` empty); licences, notices and `cargo deny` in CI; the DCO
  enforced by the `dco` job; a release path that drafts, never publishes, and a
  `publish.yml` that checks the published release before crates.io (cases 26–29, first
  run at H7). 767 tests pass (717 before M4).

## What went well

- **Reviews found real defects, most of them before they could ship.** The design review
  (1 blocker, 13 should-fix) turned "test by publishing" into a draft-then-verify release
  path (S3), caught that the tagged commit was never the one checked (S5) and that perf
  didn't time the shipped binary (S7). Phase 1's F1: the installer check's `cleanup` ran
  `rm -rf` on word-split paths and deleted sibling directories. Phase 2's S1: container
  rows passed when the installer skipped its checksum. Phase 4's S1: the notices left out
  the crates the Rust standard library is built from. Phase 6's S1: an attested archive
  swapped in under another archive's name passed every check, and S2: crates.io's
  alpha.1 and the GitHub release could have been different commits.
- **Every new CI check was seen red once, for its own reason,** on a temporary commit
  pushed and then dropped (phases 1, 3, 4, 5, 6). Phase 6's second red push found that
  a check (case 28) had never run, because an earlier failure ended the step first.
- **Offline tests for release logic.** `draft-release.sh`, `verify-assets.sh`,
  `crate-published.sh`, `crate-commit.sh` and `install-check.sh release` are tested
  against a stub `gh`, a local sparse index and a local release server, so the jobs that
  can first run only at H7 have their logic exercised on every pull request.
- **Human gates held.** No agent dispatched a release, created a tag or draft, published,
  approved an environment or changed a setting; the U9 probe confirmed workflow tokens
  can't create tags, and the tag ruleset and immutable releases (D15) make it a property
  of the repository, not of agent discipline.
- **The `PENDING` list** again showed progress target by target: five targets pending
  after phase 1, empty after phase 3.

## What went wrong

- **Checks that passed without proving anything** were the most common finding (about
  11): the design's case 1 couldn't fail (S4) and its DCO case could fail only once
  (S10); phase 1's cleanup self-test passed without running (R2); phase 2's container
  rows passed on a skipped checksum (S1), and case 7 passed on macOS without
  `sha256sum` (it lives in `/sbin`); phase 3's N3 and phase 4's N1–N3; phase 6's
  attestation check bound an asset to no name (S1).
- **Tests leaked into the real environment** (about 7): phase 1's `rm -rf` (F1) and
  `CDPATH` (R1); phase 3's installer temp files in the real `%TEMP%` (S1, N1, N2, N4);
  phase 5's N3. The worst was an incident, not a finding: in phase 5, `git rebase
  --exec` in a linked worktree exported `GIT_DIR`, and a test fixture's `git init` wrote
  `core.bare = true` into the shared repository's config, breaking every worktree until
  it was restored by hand.
- **Docs and Handovers claimed more than was true** (7): the installer's "writes" table
  (design S4), integrity claims (design S12), SPEC §14's `eval --version` (phase 1 F2), the
  Handover's account of a perf failure (F4), the Git Bash behaviour filed as "not a
  deviation" (phase 3 S2), "every write is atomic" in the changelog (phase 5 S1). In
  phase 6 the README first said an unmanaged install writes `GITHUB_PATH` (it doesn't;
  caught by running it).
- **Perf limits from too few samples.** `main` set a 30 s Windows ceiling with no CI
  baseline (28.51 s once); `excelmaxnum.vx` then ran 33.81 s and 42.31 s and PR #8 stayed
  red until `fix/ci-timing-flakes`. Phases 2 and 3 recorded limits from 3 jobs each,
  re-recorded from 17–20 in phase 6.
- **Assumptions about tools on runners and hosts**: Git Bash has no `unzip` (phase 4),
  macOS keeps `sha256sum` in `/sbin`, dist's `.sha256` files end in an empty line (found
  in phase 6's fixes only by running the script on a real artifact), YAML reads forty
  zeros as the number 0.
- **The release path can't be run before H7.** `publish.yml` has no trigger a pull
  request can fire, so `gh workflow view` 404s before merge and its jobs first run on
  the real alpha.1; the recovery first treated any red check as a broken release (phase
  6 S3), which would have burnt a good version over a runner failure.
- **External noise** cost time: `macos-15` runners cancelled for capacity (phase 1, twice)
  or queued ~5 minutes (phase 2), a toolchain download failure (phase 3), and a local
  test, `calc_keeps_acls_and_extended_attributes`, that fails under load (phases 4 and
  6).
- **Order of work**: phase 2's task 3 waited for PR #9, forcing a 35-commit `rebase
  --signoff` and a re-gate; one phase 2 commit was made before its gate ran (N6).

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| A check that can pass without proving anything | Rule added to `phases.md`: every new CI check (job or step) is seen red once, for its own reason, on a temporary commit that is pushed and then dropped; the Handover links the red run. When one step runs several checks, each is made red on its own. A check whose tool is missing fails; it never skips |
| Tests that leak into the developer's machine | Rule added to `tdd.md`: a test that runs git clears inherited `GIT_*` variables (`isolated()` in `tests/scripts.rs`); a test that runs an installer or script gives it a scratch `HOME`, `TMP`/`TEMP` and working directory, and `env -i` where the script allows |
| Logic that first runs at a human gate | Rule added to `design-and-planning.md`: a job that runs only at a human gate (a release, a publish) keeps its logic in a script tested offline against stubs (a stub `gh`, a local server); the workflow step only fetches inputs and calls it. Its recovery says how to tell a wrong release from a wrong check |
| Integrity checks that check less than they claim | Phase 6's resolution: an attestation binds bytes to a workflow, not to a name or a commit, so `verify-assets.sh` adds `sha256.sum`, each `.sha256` and `--source-digest`. Any new integrity claim names what it binds (bytes, name, commit) and has a test that swaps each |
| Claims in docs not run | Already a rule (`workflow.md`, "Verify real behaviour"); M4's misses were claims about third-party behaviour (the installer, dist's files). Run the claim, or quote the source |
| Perf limits from few samples | `perf.py`'s docstring already asks for ~20 jobs; a new ceiling set on `main` comes with the CI runs that justify it, in the same pull request |
| Waiting on another pull request mid-phase | Plan cross-PR dependencies before the phase starts; when one appears, finish the phase's independent tasks first and rebase once |

## Process changes adopted

- **One owner per check** (`phases.md`, "One owner per check"): the author runs the gate
  on every commit and records it in the Handover; reviewers don't re-run it, and run
  only their own scenarios and focused tests. Every M4 review recorded "not re-run by
  the reviewer".
- **Gate script rules** (`phases.md`, `workflow.md`, from M3b, applied throughout M4): `set
  -euo pipefail`, steps chained with `&&` ending in `&& echo PASS`, output to a log,
  never through `tail` or `head`; seen failing before use; `<gate> && git commit`;
  `git rebase --exec` over every commit before review, and over the fix commits only
  after a review. Phase 4 added: no `grep -q` on a pipe under `pipefail`.
- **Stripping `GIT_*` in tests that run git** (phase 5's incident; `isolated()` and
  `dco_fixtures_ignore_an_inherited_git_dir`), now a rule in `tdd.md`.
- **Signed-off commits** (`workflow.md`, D9): `git commit -s`, the `dco` CI job, and
  `git rebase --signoff` to fix a range.
- **Scoped fix re-reviews** (`phases.md` step 5d), used in phase 1; reviews without
  blockers closed without one (phases 2–6).
- **User-visible deviations go to the human mid-phase** (phase 3 S2 → V1, signed off).
- **Red once, then dropped**, and **gate-only logic in tested scripts**: new rules, above.
