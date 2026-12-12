# Phase 5: Contributing, security policy, changelog, the DCO check

- **Reviewer:** fresh reviewer agent (Claude Opus 5.5), not the phase's author
- **Commits:** bc45ebe..2b31ea1 (base b455fb4)
- **Date:** 2026-12-12

## Changes
- `scripts/dco-check.sh` (new), `tests/scripts.rs` (modified: eight DCO tests, the
  `GIT_DIR` decoy test, `isolated()`)
- `.github/workflows/ci.yml` (modified: `permissions: {}`, `contents: read` per job, the
  `dco` job)
- `.github/workflows/release.yml`, `dist-workspace.toml` (modified: `CHANGELOG.md` in the
  archive list and comment)
- `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md` (new)
- `.claude/rules/workflow.md`, `CLAUDE.md` (modified)
- `plans/m4-installable-alpha/phase-05-contributing.md` (ticks, Handover)

## Gates
- Author's Handover: `git rebase --exec` over b455fb4..c80beee, 5 × `PASS`, 734 tests
  each; Windows clippy, `calc --check SPEC.md` and the oracle in the gate; actionlint and
  `shellcheck -s sh` clean; CI, Release and Dependencies green on c80beee; red `dco` run
  on the deliberately unsigned `440e77f` recorded. Not re-run by the reviewer.
- Read-only checks by the reviewer: `env -i … sh scripts/dco-check.sh a6812dc 2b31ea1` →
  `dco: 94 commit(s) signed off`; `git rev-list --count --no-merges a6812dc..c80beee` →
  93, the count the green CI run printed; the shared repository config is back at
  `core.bare = false`.

## Checklist
- [x] Delivers what the phase file asks for (script, eight behaviours, `dco` job seen red
      and green, CHANGELOG in the archives, CONTRIBUTING, SECURITY, rules)
- [x] TDD compliance: each DCO behaviour recorded as seen failing (5, 6, 7 and the spaces
      case by breaking the code); the decoy test recorded failing with `bare = true`
- [x] Matches the design: D9 (non-merge PR commits, author's sign-off), D11 (private
      reporting only, 7 days, best effort), §5.3 in SECURITY; no SPEC change needed
- [x] Edge cases tried on `dco-check.sh`: trailer placement, key case, folding, tabs, CR,
      NBSP, unicode names (NFC/NFD), upper-case emails, empty email, several trailers,
      co-author only, committer only, evil merge, `log.showSignature`
- [x] Errors: exit 0/1/2 and messages as documented
- [ ] Documents accurate: CHANGELOG's "Writes are atomic" contradicts SPEC §14.6 (S1)
- [x] No Rust source changed; the only new walk is `rev-list` over the PR's commits

## What was tried

All in scratch repositories under `/private/tmp/p5rev`, with every `GIT_*` variable
unset, `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1`.

**Trailer placement** (`%(trailers:key=Signed-off-by,valueonly)`):
- Subject only (`git commit-tree -m 'Signed-off-by: Alice <alice@x.org>'`): `missing
  Signed-off-by`, exit 1. Git never reads the subject as a trailer. (`git commit -m` with
  that message aborts as an empty message, so the range is empty, exit 0: not a bypass.)
- Mid-body, with a prose paragraph after it: `missing Signed-off-by`, exit 1.
- In the last paragraph with three prose lines after it (git's 25 % rule), before a `---`
  line, with a lower-case key, with `Signed-off-by :`, tabs, a trailing CR, a NBSP before
  `<`, or no space before `<`: all pass. Each still names the author; git's own reading
  of a trailer, not a forgery path.
- Folded across two lines, no angle brackets, `Alice <a> <b>`, `Bob <b> Alice <a>` on
  one line, the author's sign-off in the body with Bob's in the trailer: all exit 1.

**Identity:** email case passes, name case fails (as specified); a `Co-authored-by` alone
or the committer's sign-off alone fails; two trailers with one matching passes;
`José Ñandú` and NFD vs NFC `José` pass; an empty author email with `Signed-off-by:
Alice <>` passes (N1).

**Merges:** an unsigned non-merge commit reached through a merge is still listed by
`--no-merges` and fails. A merge commit's own changes are never checked (N2).

**CI semantics.** The job passes `github.event.pull_request.base.sha` and `.head.sha`,
not the merge ref and not `github.event.before`; so force-pushes and a fork's first push
(where `before` is all zeros) don't matter. `base..head` excludes everything reachable
from the base, so a base that is not an ancestor of head (main moved on) still yields
only the PR's own commits. PR #8's payload base is `a6812dc` (main after #9, which merged
after the PR was opened), so GitHub refreshes it; the green run's 93 equals
`rev-list --count --no-merges a6812dc..c80beee`. Commits on `main` are not checked (the
job is `pull_request` only): every one is a GitHub squash, and `2769675` carries no
sign-off at all. That is within D9's scope ("pull-request commits") and the job's comment
says so. The job runs the PR's own copy of the script, as every `pull_request` check runs
the PR's own workflow; reviewers see such a change in the diff.

**Test isolation.** `grep` over `tests/`, `tests/common/` and `scripts/`: only the DCO
fixtures and `dco-check.sh` run git. Every other test runs `sh`, `tar`, `zip`, `python3`,
`ls`, `chmod`, `mkfifo`, `id` or the vinex binary, none of which read `GIT_*` or touch a
repository; `install-check.sh` and `archive-check.sh` don't call git. In the DCO tests,
every git call (`Repo::git`, `Repo::commit`, `dco_check`'s `sh`, the decoy's own setup)
goes through `isolated()`, which removes every inherited `GIT_*` (so `GIT_DIR`,
`GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_CONFIG_PARAMETERS`, `GIT_TEMPLATE_DIR`) and
replaces the global and system config (so no `core.hooksPath`, `init.templateDir` or
`$EMAIL`-free ident surprises). The decoy test re-runs the test binary with `GIT_DIR`
aimed at a scratch linked worktree, so a regression damages the decoy, not the real
repository. No remaining path to the real repository found.

**Permissions.** `ci.yml`'s three jobs (`gates`, `dco`, `fuzz`) each get `contents:
read`; none uses `gh`, the API or a write. `actions/cache` and `rust-cache` use the
runtime token, not `GITHUB_TOKEN` scopes. CI on c80beee is green with it.

**Documents.** SECURITY's link `…/security/advisories/new` is the private-reporting form,
and `gh api …/private-vulnerability-reporting` → `{"enabled":true}`; D11's channel, 7 days
and best effort are there, no email; §5.3's guarantees are all present, the `gh
attestation verify` command exact; `SPEC.md#146-limits-and-safety` resolves to "### 14.6
Limits and safety". CONTRIBUTING's commands and gate equal CLAUDE.md's; cargo-deny 0.22.3
and cargo-about 0.9.3 equal `deny.yml`'s pins; the DCO block matches the 1.1 text.
CHANGELOG uses `## [Unreleased]` and `### Added/Changed/Fixed/Security`, which dist's
bracketed-version lookup ignores until phase 6 renames it.

## Findings

### S1 (should-fix): CHANGELOG says every write is atomic; SPEC §14.6 says some aren't
- **Where:** `CHANGELOG.md:85`, "Writes are atomic, never follow a symlink …".
- **Scenario:** `ln m.vx n.vx; vinex calc m.vx` (two hard links). SPEC §14.6: vinex then
  writes **in place**, and "an in-place write is not atomic: a crash or a full disk during
  it can leave the file incomplete". The same applies to a file owned by another user, one
  whose ACL or xattrs can't be copied, and a directory where no new file can be created.
  The CHANGELOG's Security section, which phase 6 turns into the release notes, promises
  atomicity unconditionally; SECURITY.md words it correctly ("replace the file atomically
  (or write in place only in the cases §14.6 lists)").
- **Fix:** "Writes replace the file atomically (in place only in the cases SPEC §14.6
  lists), never follow …".

### N1 (nit): an empty author email passes the check
- **Where:** `scripts/dco-check.sh` `normalise`.
- **Scenario:** `GIT_AUTHOR_NAME=Alice GIT_AUTHOR_EMAIL= git commit-tree -m
  "$(printf 'feat\n\nSigned-off-by: Alice <>')" …` → `dco: 1 commit(s) signed off`, exit
  0. The DCO's sign-off names a reachable identity; `<>` is none.
- **Fix:** fail a commit whose `%ae` is empty (e.g. `<sha> author has no email`), with a
  test.

### N2 (nit): a merge commit's own changes go unchecked
- **Where:** `scripts/dco-check.sh` (`--no-merges`), as D9 specifies.
- **Scenario:** a signed commit S, then `git commit-tree -p S -p <base> <tree with a new
  payload.txt> -m "Merge branch 'main'"`, unsigned → `dco: 1 commit(s) signed off`, exit 0;
  the squash merge carries `payload.txt`. Same for conflict resolutions in a "merge main
  into the branch" commit. D9 chose this (as GitHub's DCO app does), so no change is
  required; it is worth one sentence in CONTRIBUTING ("resolve conflicts by rebasing") or
  checking merges whose tree differs from an automatic merge of their parents.

### N3 (nit): `log.showSignature=true` makes the script fail signed commits locally
- **Where:** `scripts/dco-check.sh:41–43` (`git log -1 --format=…`).
- **Scenario:** in a repository with `log.showSignature = true` (common for people who
  sign commits), an SSH-signed, signed-off commit → `f2e939d Signed-off-by does not match
  the author (No signature` / `Alice <alice@x.org>)`, exit 1: the verification text lands
  in `$author` and `$signoffs`. CI has no such config; CONTRIBUTING and workflow.md send
  people to run the check locally after `git rebase --signoff`.
- **Fix:** `git log --no-show-signature -1 …` (or `git -c log.showSignature=false`), with
  a test that sets the config in the fixture.

### N4 (nit): `dco` is not a required check, and the PR doesn't list it yet
- **Where:** the `main` ruleset requires `gates` ×3 and `fuzz` only; design H3 (4) says
  "the agent lists `deny`, `notices`, `dco`, … in the pull request, to add before H5".
- **Scenario:** a PR with an unsigned commit has a red `dco` and stays mergeable; PR #8's
  body mentions neither `dco` nor the checks to add. D9 is unenforced until the human adds
  it.
- **Fix:** list the checks to add (with `dco`) in the PR body and the Handover now, so H5
  can't miss it.

### N5 (nit): web-UI commits aren't signed off by GitHub
- **Where:** repository setting `web_commit_signoff_required: false` (read with `gh api
  repos/vinexhq/vinex`).
- **Scenario:** a reviewer clicks "Commit suggestion" on a PR → a commit authored by the
  reviewer without `Signed-off-by` → `dco` red; the contributor must rebase locally.
  CONTRIBUTING says nothing about web edits.
- **Fix:** a human setting (Settings → General → "Require contributors to sign off on
  web-based commits"), or a line in CONTRIBUTING. The reviewer changed no setting.

### N6 (nit): workflow.md now asks for two different last lines
- **Where:** `.claude/rules/workflow.md`, "Commits": "End the body with the
  `Co-Authored-By:` line" and, two bullets later, `git commit -s`.
- **Scenario:** `git commit -s` appends `Signed-off-by` after `Co-Authored-By` (c80beee's
  last line is `Signed-off-by: Vinicius Dacal …`), so every compliant commit breaks the
  first rule's letter.
- **Fix:** "End the body with the `Co-Authored-By:` line (`-s` adds the
  `Signed-off-by` after it)".

### N7 (nit, pre-existing): `gates` and `fuzz` keep the checkout credentials
- **Where:** `.github/workflows/ci.yml`, `gates` and `fuzz` checkouts.
- **Scenario:** both run dependencies' build scripts and `cargo install cargo-fuzz` with
  the `contents: read` token persisted in `.git/config`; the phase's own workflow rules
  ask for `persist-credentials: false`, which only `dco` has. Read-only token on a public
  repository, so low impact; the diff touched these jobs' `permissions` without it.
- **Fix:** `persist-credentials: false` on both checkouts.

## Verdict

**CHANGES REQUESTED**: one should-fix (S1); no blockers. The DCO check has no bypass of
D9 found: placement, case, co-author, committer, unicode, multiple trailers and range
semantics all behave as specified. The test isolation fix covers every git-running test.

## Resolution

Fix range `c9a487c..2b37e3d` (base `8e6d382`, this review), every commit signed off.
`git rebase --exec '<gate>' 8e6d382` over the fix commits: 5 × `PASS` (735 tests at
`c9a487c`, 736 from `21ff694`), and the shared repository config byte-identical
before and after (`cmp`).

- **S1, fixed in `f9b1c14`.** CHANGELOG's Security entry now says a write normally
  replaces the file atomically, and writes in place, which is not atomic, only in the
  cases SPEC §14.6 lists (several hard links or another owner, a group, ACL or extended
  attributes the new file can't be given exactly, no new file possible in the
  directory).
- **N1, fixed in `c9a487c`.** A commit whose `%ae` is empty fails with `<sha> author has
  no email`. Test first: `dco_check_rejects_an_author_without_an_email` (author `Alice
  Example <>`, sign-off `Alice Example <>`) was seen failing with exit 0.
- **N2, accepted under D9.** Merge commits are skipped by design, as GitHub's DCO app
  does; a merge's own changes are not checked. No change.
- **N3, fixed in `21ff694`.** Every field is read through one helper,
  `git -c log.showSignature=false log -1 --no-show-signature --format=…`. Test first:
  `dco_check_ignores_log_show_signature` makes an SSH-signed, signed-off commit
  (`ssh-keygen`, `gpg.format=ssh`) and sets `log.showSignature = true` in the fixture;
  it failed with `No signature` inside the author (`… does not match the author (No
  signature`), as reported, and passes now.
- **N4, fixed in `2b37e3d`.** Phase 6's task 9 (H5) now lists, by their exact names on
  the pull request, every check to add to the `main` ruleset: `dco`, `deny`, `notices`
  (not `advisories`), the six `build (…)`, `global`, the three `perf (…)` and the nine
  `install-check (…) / run`; task 8's PR description carries the list. PR #8's body
  lists no required checks today, so it was not edited.
- **N5, fixed in `2b37e3d` (plan only; no setting changed).** Phase 6's task 9 gains a
  human step: "Require contributors to sign off on web-based commits" (Settings →
  General), with `gh api -X PATCH repos/vinexhq/vinex -F web_commit_signoff_required=true`
  and its read-back.
- **N6, fixed in `2b37e3d`.** workflow.md: "End the body with the `Co-Authored-By:` line
  …; `git commit -s` then adds the `Signed-off-by:` line after it, as the last line."
- **N7, fixed in `aaf881d`.** `persist-credentials: false` on the `gates` and `fuzz`
  checkouts.

CI on `2b37e3d`, all green:
- CI <https://github.com/vinexhq/vinex/actions/runs/48983280081>: `dco` (`dco: 100 commit(s) signed off`),
  `gates` (ubuntu, macos, windows), `fuzz`;
- Release <https://github.com/vinexhq/vinex/actions/runs/48983280057>: six `build`,
  `global`, three `perf`, nine `install-check`;
- Dependencies <https://github.com/vinexhq/vinex/actions/runs/48983280059>: `deny`,
  `notices`, `advisories`.

No blockers; S1 and every nit resolved or accepted. **Phase 5 is closed.**
