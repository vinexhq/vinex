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
- [x] `cargo nextest run dco` runs the eight tests; each was seen failing first.
- [x] `sh scripts/dco-check.sh $(git merge-base HEAD origin/main) HEAD` on this branch
      exits 0.
- [x] The gate passes.

### Task 2: The `dco` CI job

**Files:**
- `.github/workflows/ci.yml` (modified)

**What to implement:** the job above.

**Acceptance criteria:**
- [x] The PR run's `dco` job is green and prints the commit count.
- [x] A deliberately unsigned temporary commit (`git commit` without `-s`) makes it red,
      naming that SHA. The next commit drops it: `git rebase` removing the unsigned
      commit, before review. Both run URLs are in the Handover.
- [x] The gate passes.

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
- [x] The six `build` jobs' archive check passes with `CHANGELOG.md` in the list.
- [x] `grep -c '^## \[Unreleased\]' CHANGELOG.md` prints `1`.
- [x] The gate passes.

### Task 4: `CONTRIBUTING.md` and `SECURITY.md`

**Files:**
- `CONTRIBUTING.md` (new)
- `SECURITY.md` (new)

**What to implement:** as in the reference material.

**Acceptance criteria:**
- [x] `CONTRIBUTING.md` contains the DCO 1.1 text, identical to the second source (diff
      recorded), and the words `git commit -s`.
- [x] `SECURITY.md` names private vulnerability reporting, 7 days, and the
      `gh attestation verify` command above, character for character.
- [x] The gate passes.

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
- [x] `grep -n 'commit -s' .claude/rules/workflow.md` matches.
- [x] `grep -n 'cargo-deny' CLAUDE.md` matches.

## Phase acceptance

- [x] Cases 18 (complete list) and 21 pass; the `dco` job is green on this pull request.
- [x] Gate green on every commit; every commit signed off.
- [x] Adversarial review in `reviews/m4-installable-alpha/phase-05-contributing.md`, all
      blockers and should-fix items resolved.

## Handover

**Status: done; reviewed (S1, N1–N7), every finding resolved or accepted (N2, under
D9); fix range `c9a487c..2b37e3d`, see `reviews/m4-installable-alpha/phase-05-contributing.md`.
Phase 5 is closed.**

**Commits** (base `b455fb4`, the phase 4 close; each made with `git commit -s` and
co-authored; `sh scripts/dco-check.sh b455fb4 HEAD` prints `dco: 5 commit(s) signed off`):

| Commit | What | Gate |
|--------|------|------|
| `bc45ebe` | task 1: `scripts/dco-check.sh`, eight behaviour tests and a fixture-isolation test in `tests/scripts.rs` | PASS, 734 tests |
| `582a709` | task 2: the `dco` job; `ci.yml` at `permissions: {}` with `contents: read` per job | PASS, 734 tests |
| `4fcd64e` | task 3: `CHANGELOG.md`; `CHANGELOG.md` in `release.yml`'s expected archive list (and the `dist-workspace.toml` comment) | PASS, 734 tests |
| `9676d1b` | task 4: `CONTRIBUTING.md`, `SECURITY.md` | PASS, 734 tests |
| `c80beee` | task 5: `workflow.md`, `CLAUDE.md` (rules only; gated anyway by the rebase) | PASS, 734 tests |

Gate: `/private/tmp/m4p5/gate.sh`, `set -euo pipefail`, one `&&` chain ending in `&& echo
PASS`, output to a log: `cargo nextest run`, clippy, fmt, `calc --check SPEC.md`,
`python3 -I scripts/oracle.py --check tests/builtins/`, Windows clippy. Seen failing first
(exit 1, no `PASS`, with `tests/scripts.rs` unformatted). Each commit was made with
`<gate> && git commit -s`. `git rebase --exec '<gate> > <log> && echo …' b455fb4` then ran
it on all five: 5 × `PASS`, 734 tests each, HEAD unchanged. Test count at the tip:
**734** (725 before; nine added). `actionlint` is clean on `ci.yml` and `release.yml`;
`shellcheck -s sh` is clean on `dco-check.sh`, which also runs under `dash` (Ubuntu's
`sh`): `dco: 88 commit(s) signed off` on this branch locally at task 1.

**Incident and fix (in `bc45ebe`).** The first `rebase --exec` run failed at task 1's
commit, and broke the repository: in a linked worktree `git rebase --exec` exports
`GIT_DIR` (checked: a scratch repository's `rebase --exec 'env'` shows it only from a
linked worktree). The fixtures inherited it, so a fixture's `git init` re-initialised
this worktree's repository and wrote `core.bare = true` into the **shared** config
(`/Users/viniciusdacal/github/vinex/.git/config`, 10:31:24), which made every worktree of the
repository fail (`fatal: this operation must be run in a work tree`). Restored at once
to `bare = false` (all three worktrees checked); no other damage: no ref moved, no
fixture commit in any ref, reflog or dangling object (`git fsck`; `git log --all
--author='Alice Example'` empty). Fix: every fixture command starts from `isolated()`,
which removes every inherited `GIT_*` variable. Test first:
`dco_fixtures_ignore_an_inherited_git_dir` runs `dco_check_passes_a_signed_off_commit`
(the test binary itself, `--exact`) with `GIT_DIR` set to a decoy linked worktree, and
checks the decoy's shared config and commits are unchanged; it failed with `bare = true`
before the fix. The fix was folded into task 1's commit (`--fixup`, `--autosquash`), so
no commit of the phase carries the bug; the second `rebase --exec` run left the shared
config byte-identical (`cmp` against a copy taken before).

**Task 1.** Each of the eight tests was seen failing first: 1, 2, 3, 4 and 8 failed
against the missing or partial script (exit 127, then 0 for 1, 0 for 1, 1 for 0, 0 for
2); 5, 6 and 7 passed at once and were then seen failing by breaking the code (only the
first trailer read; `--no-merges` dropped; `%cn <%ce>` for the author); the spaces case
of 4 by removing the collapse. Behaviour beyond the reference: empty arguments (`"" ""`,
which git would read as `..`, i.e. `HEAD..HEAD`, a vacuous pass) are a usage error, and
the range is given after `--end-of-options`.

**Task 2.** `dco` runs on `pull_request` only (`if: github.event_name ==
'pull_request'`), `fetch-depth: 0`, `persist-credentials: false`, and passes the two SHAs
through `env` rather than inline `${{ }}` in the script.
- Red, on the deliberately unsigned temporary commit `440e77f` ("chore(dco): temporary
  unsigned commit, to see the dco job fail", `git commit` without `-s`):
  <https://github.com/vinexhq/vinex/actions/runs/48979483452/job/150648718809>, log
  `440e77f missing Signed-off-by`, `Process completed with exit code 1`. The next step
  dropped it (`git rebase --onto HEAD~1 HEAD`, force-pushed with a lease on `440e77f`).
- Green, on the phase tip `c80beee`:
  <https://github.com/vinexhq/vinex/actions/runs/48980705935/job/150652712355>, log
  `dco: 93 commit(s) signed off` (the pull request's base..head).

**Task 3.** Sources: `gh pr view 1` … `7` ("User-visible changes" of #3–#7; #1 and #2
have none: the prototype and its audit, summarised from #1's "Prototype scope") and
`plans/retrospectives/`. Bracketed headings, as the design's N4 resolution and this file
say. Phase 6 adds what it delivers (crates.io, attestations, immutable releases) and
turns `[Unreleased]` into the `0.1.0-alpha.1` section. dist adds `CHANGELOG.md` to the
archives by itself (its auto-includes); no `include` change was needed. The six `build`
jobs' archive checks pass with it, e.g. `archive-check:
target/distrib/vinex-x86_64-pc-windows-msvc.zip holds the 6 expected files`.

**Task 4.** DCO text: `https://developercertificate.org/` saved with `curl` into the
empty `/private/tmp/m4p5/dco-src/`, the `<pre>` block extracted, trailing blank lines
dropped (SHA-256 `f7ac75b4…fa90`); the block in `CONTRIBUTING.md` is byte-identical to it
(same digest). Second source: the Linux kernel,
`torvalds/linux` `Documentation/process/submitting-patches.rst` at `c7e6e954`: its
indented certificate, de-indented, is byte-identical to ours from "Developer's
Certificate of Origin 1.1" to the end; the kernel carries no title, copyright or
permission lines, so `diff` shows exactly those nine leading lines as ours only. No copy
of the full text in a well-known repository matched exactly: Mbed TLS's `dco.txt`
(`Mbed-TLS/mbedtls@597f3930`) differs only by three address lines (`1 Letterman Drive` /
`Suite D4700` / `San Francisco, CA, 94129`) that the site has since dropped; GitLab's page
is reflowed; PowerDNS's adds its own clause (d). `SECURITY.md` holds the `gh attestation
verify` command of this file character for character (`grep -c` → 1), private
vulnerability reporting (enabled: `gh api …/private-vulnerability-reporting` →
`{"enabled":true}`) and 7 days.

**Task 5.** `grep -n 'commit -s' .claude/rules/workflow.md` → line 56; `grep -n
'cargo-deny' CLAUDE.md` → line 18. `CLAUDE.md`'s "Git" also gained the `-s` line.

**CI on `c80beee`** (all green):
- CI <https://github.com/vinexhq/vinex/actions/runs/48980705935>: `dco`, `gates`
  (ubuntu, macos, windows), `fuzz`: success.
- Release <https://github.com/vinexhq/vinex/actions/runs/48980705981>: six `build`, `global`,
  three `perf`, nine `install-check`: success.
- Dependencies <https://github.com/vinexhq/vinex/actions/runs/48980705854>: `deny`,
  `notices`, `advisories`: success.

**Deviations** (none user-visible beyond what the files say):
- `ci.yml`'s top-level `permissions` went from `contents: read` to `{}`, with `contents:
  read` on each job, as this file's workflow rules ask (internal).
- The `dco` job passes the SHAs through `env` (internal; same values).
- `dco-check.sh` also rejects empty arguments (exit 2), see task 1 (internal, stricter).
- `dist-workspace.toml`'s comment names `CHANGELOG.md` (a file task 3 doesn't list;
  comment only).
- The DCO's second source matches the body only, not the header (task 4).
- Design §11 asks for the rules in the same commit as the `dco` job; this file's task 5
  asks for a separate rules-only commit, which is what was done.
