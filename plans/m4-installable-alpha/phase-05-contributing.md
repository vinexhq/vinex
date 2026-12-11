# Phase 5: Contributing, security policy, changelog, the DCO check

## Context

Milestone M4, "Installable alpha" (roadmap `plans/roadmap-0.1.md`), makes vinex
installable and ready for contributions. The signed-off design is
`plans/m4-installable-alpha.md` (2026-12-11). Phases 1–4 delivered:
- the six targets, both installers and the install checks (`release.yml`);
- the licences (`LICENSE-MIT`, `LICENSE-APACHE`);
- the notices (`THIRD-PARTY-NOTICES.txt`);
- `cargo deny` (`deny.yml`);
- `scripts/archive-check.sh`.

Phase 5 delivers the rest of roadmap §3's "Docs and proof" files for M4: `CHANGELOG.md`,
`CONTRIBUTING.md` with the DCO, and `SECURITY.md`. It adds the **DCO check** as a tested
script with a CI job, and updates the agents' workflow rules.

The DCO decision (design D9 (a), signed off with an explicit yes):
- every non-merge commit of every pull request carries a `Signed-off-by` matching its
  author, checked by `scripts/dco-check.sh`;
- agents commit with `git commit -s` as the human, under a standing instruction in
  `workflow.md`.

M4's own commits were all signed off by one `git rebase --signoff` on 2026-12-11; the
SHA mapping is in the design's "Sign-off". Every commit since then uses `-s`. So the new
`dco` job must pass on this branch's own pull request.

**Depends on:** phase 4.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD: `dco-check.sh`'s behaviours are
  written one test at a time.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, configured
  identity, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never bare
  `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`: a
  `set -euo pipefail` script, output to a log, steps chained with `&&`:
  `cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all --
  --check && cargo run -q -- calc --check SPEC.md && cargo clippy --all-targets --target
  x86_64-pc-windows-msvc -- -D warnings`. Check the phase with
  `git rebase --exec '<gate>' <phase base>`.
- Workflow rules as before:
  - `permissions: {}` at the top, `contents: read` per job;
  - `persist-credentials: false`;
  - actions pinned by SHA;
  - no secrets.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release, or hold a publishing credential.

## Reference material (inline)

### `scripts/dco-check.sh <base> <head>` (POSIX `sh`)

- Checks every **non-merge** commit in `git rev-list --no-merges <base>..<head>`.
  Merge commits are skipped.
- A commit passes when **one** of its `Signed-off-by:` trailers equals its author:
  - read with `git log -1 --format='%an <%ae>'` and
    `%(trailers:key=Signed-off-by,valueonly)`;
  - names are compared exactly, after trimming and collapsing runs of spaces;
  - emails are compared case-insensitively.

  Only the author counts. A web-UI commit (committer `GitHub <noreply@github.com>`)
  passes when the author signed off.
- Failures print one line each, then the script exits 1:
  - `<short-sha> missing Signed-off-by`;
  - `<short-sha> Signed-off-by does not match the author (<name> <email>)`.
- On success it prints `dco: <n> commit(s) signed off`, and exits 0.
- A bad range or a missing argument prints `usage: dco-check.sh <base> <head>` or git's
  error, and exits 2.

### CI job `dco` (in `ci.yml`)

It runs on `pull_request` only, with `actions/checkout` `fetch-depth: 0`, then:
`sh scripts/dco-check.sh "${{ github.event.pull_request.base.sha }}"
"${{ github.event.pull_request.head.sha }}"`.

Squash merges create commits on `main` that this check never sees. That is fine: the
check covers the pull request's commits.

### Keep a Changelog 1.1.0

dist reads the bracketed form `## [0.1.0-alpha.1] - 2026-12-11` (verified in the POC):
the release title becomes `0.1.0-alpha.1 - 2026-12-11`, and the section becomes the
release notes. Sections: `### Added`, `### Changed`, `### Fixed`, `### Security`. In this
phase, everything sits under `## [Unreleased]`; phase 6 turns it into the
`0.1.0-alpha.1` section.

### What `CONTRIBUTING.md` and `SECURITY.md` say

`CONTRIBUTING.md`:
- Building and testing: the commands of `CLAUDE.md` ("Commands" and "Quality gates"),
  Python 3 as a development requirement, and `cargo-about` and `cargo-deny` for
  dependency changes (regenerate `THIRD-PARTY-NOTICES.txt`; `cargo deny check`).
- The **DCO 1.1** text, verbatim from `https://developercertificate.org/`. Save it into
  a fresh empty directory, and compare it with the copy in any well-known repository
  (record both in the Handover). Then the rule: sign every commit off with
  `git commit -s`, and why (no CLA; contributors keep their copyright; licences MIT OR
  Apache-2.0, spec CC BY 4.0).
- What a pull request needs: tests first, the gates, a `CHANGELOG.md` entry under
  `## [Unreleased]` for user-visible changes, and `SPEC.md` updated for language
  behaviour.
- A "Releasing" heading with "Added in phase 6" as a placeholder. Phase 6 writes it.

`SECURITY.md`:
- **Supported versions:** the latest 0.1 prerelease (then 0.1.x).
- **Reporting:** GitHub private vulnerability reporting only ("Security" tab → "Report a
  vulnerability"), acknowledged within 7 days on a best-effort basis (design D11). No
  email address.
- **Scope:** the threat model of SPEC §14.6. Evaluation never reaches the network, and
  file writes are safe.
- **What the release guarantees** (design §5.3, verbatim in substance):
  - the one-liners trust HTTPS to github.com;
  - the sh installer's checksum comes from the same release, so it guards against
    corruption and mirrors only, and is skipped without `sha256sum`;
  - the PowerShell installer checks nothing;
  - published releases are immutable;
  - a manual download can be verified with `gh attestation verify <file> --repo
    vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml
    --source-ref refs/heads/main`;
  - `VINEX_GITHUB_TOKEN` is sent to whatever download URL is in use.

## Tasks

### Task 1: `scripts/dco-check.sh` and its tests (case 21)

**Files:**
- `scripts/dco-check.sh` (new)
- `tests/scripts.rs` (modified)

**What to implement:** one test per behaviour. Each test builds a fixture repository in a
temp directory (`git init`, commits with `-c user.name=… -c user.email=…`, messages with
or without trailers), runs `sh scripts/dco-check.sh <base> <head>`, and asserts stdout
and the exit code. Behaviours, in order:
1. one signed commit → exit 0, `dco: 1 commit(s) signed off`;
2. one unsigned commit → exit 1, `<sha> missing Signed-off-by`;
3. a sign-off with a different name, or a different email → exit 1, `does not match the
   author`;
4. a sign-off differing from the author only in email case, or in extra spaces → exit 0;
   one differing in name case → exit 1;
5. two `Signed-off-by` trailers, one matching → exit 0;
6. a merge commit without a sign-off between signed commits → exit 0 (skipped);
7. a commit whose committer is `GitHub <noreply@github.com>` and whose author signed off
   → exit 0;
8. no arguments, or an unknown base → exit 2.

**Acceptance criteria:**
- [ ] `cargo nextest run dco` runs the eight tests; each was seen failing first.
- [ ] `sh scripts/dco-check.sh $(git merge-base HEAD origin/main) HEAD` on this branch
      exits 0.
- [ ] The gate passes.

### Task 2: The `dco` CI job

**Files:**
- `.github/workflows/ci.yml` (modified)

**What to implement:** the job above.

**Acceptance criteria:**
- [ ] The PR run's `dco` job is green and prints the commit count.
- [ ] A deliberately unsigned temporary commit (`git commit` without `-s`) makes it red,
      naming that SHA. The next commit drops it: `git rebase` removing the unsigned
      commit, before review. Both run URLs are in the Handover.
- [ ] The gate passes.

### Task 3: `CHANGELOG.md` and the archive contents (case 18, second part)

**Files:**
- `CHANGELOG.md` (new)
- `.github/workflows/release.yml` (modified: the expected archive list gains
  `CHANGELOG.md`)

**What to implement:** Keep a Changelog 1.1.0 with `## [Unreleased]`, listing the
user-visible work of M1a, M1b, M2, M3a, M3b and M4.
- Sources: the merged pull requests (`gh pr view 1` … `gh pr view 7 --json body`, their
  "User-visible changes" sections) and `plans/retrospectives/`.
- Group the entries under `Added`, `Changed`, `Fixed` and `Security`, and keep them
  short.

**Acceptance criteria:**
- [ ] The six `build` jobs' archive check passes with `CHANGELOG.md` in the list.
- [ ] `grep -c '^## \[Unreleased\]' CHANGELOG.md` prints `1`.
- [ ] The gate passes.

### Task 4: `CONTRIBUTING.md` and `SECURITY.md`

**Files:**
- `CONTRIBUTING.md` (new)
- `SECURITY.md` (new)

**What to implement:** as in the reference material.

**Acceptance criteria:**
- [ ] `CONTRIBUTING.md` contains the DCO 1.1 text, identical to the second source (diff
      recorded), and the words `git commit -s`.
- [ ] `SECURITY.md` names private vulnerability reporting, 7 days, and the
      `gh attestation verify` command above, character for character.
- [ ] The gate passes.

### Task 5: The agents' rules (design §11)

**Files:**
- `.claude/rules/workflow.md` (modified)
- `CLAUDE.md` (modified)

**What to implement:**
- `workflow.md`, under "Commits": commit with `git commit -s` (DCO; the human's
  standing instruction, design D9).
- `workflow.md`, under "Autonomous development loop": every feature adds its
  user-visible changes under `## [Unreleased]` in `CHANGELOG.md`; releasing follows
  CONTRIBUTING's "Releasing"; agents never dispatch workflows, approve environments,
  push tags or publish releases.
- `CLAUDE.md`, "Stack" or "Commands": `cargo-about` and `cargo-deny` as development tools
  for dependency changes; perf runs in `release.yml` on the release archives.
- Plans/rules-only commit: no gate.

**Acceptance criteria:**
- [ ] `grep -n 'commit -s' .claude/rules/workflow.md` matches.
- [ ] `grep -n 'cargo-deny' CLAUDE.md` matches.

## Phase acceptance

- [ ] Cases 18 (complete list) and 21 pass; the `dco` job is green on this pull request.
- [ ] Gate green on every commit; every commit signed off.
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-05-contributing.md`, all
      blockers and should-fix items resolved.

## Handover

_Filled in by the author: the commit range, the gate result per commit, the test count,
the run URLs and per-job results (including the deliberately red `dco` run), the DCO text
sources and diff, and deviations._
