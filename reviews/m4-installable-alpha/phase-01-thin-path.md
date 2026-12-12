# Phase 1: The thinnest path — Linux x86_64, the sh installer, a red E2E

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** cbc09f6..5924495 (code), 6f44eaf (Handover); base 173ea6b
- **Date:** 2026-12-11

## Changes
- `.github/dist-sha256.txt` (new)
- `.github/workflows/release.yml` (new)
- `.github/workflows/install-check.yml` (new)
- `scripts/install-check.sh` (new)
- `tests/scripts.rs` (new)
- `tests/cli.rs` (modified: case 10)
- `SPEC.md` (modified: §14, first paragraph)
- `Cargo.toml` (modified: `repository`, `[package.metadata.dist]`, `[profile.dist]`)
- `dist-workspace.toml` (new)
- `plans/m4-installable-alpha/phase-01-thin-path.md` (Handover)

## Gates
- Author's Handover: `git rebase --exec` of the gate over all 8 code commits, 8 × PASS;
  719 tests at the tip; the gate also ran `calc --check SPEC.md`, the oracle and Windows
  clippy. Not re-run by the reviewer.
- CI (read, not re-run): `release.yml` run 48886167803 at `5924495` is green on every job.
  `install-check (ubuntu-22.04, x86_64-unknown-linux-musl) / run` prints `ok 1` … `ok 9`;
  the five pending rows print `ok pending <target>`. The deliberately red run 48879324723
  failed on the run row with `FAIL 2: … vinex 0.1.0-wrong …`, cases 1 and 3–9 `ok`, as the
  Handover says. The `dist` artifact (downloaded from 48886167803) holds exactly the seven
  files the phase asks for.
- Signed-off-by and Co-Authored-By: one of each on every commit 173ea6b..6f44eaf.

## What the reviewer ran
- `cargo build` once, then `vinex --version` edge cases (below).
- `scripts/install-check.sh run` against stub installers under `/private/tmp`, to test
  the cleanup path.
- Read the CI logs: the probe job, the red run row, the pending rows, the Windows perf
  job on this branch and on `main`'s last five `ci.yml` runs.
- Read the generated `vinex-installer.sh` from the CI artifact: platform selection,
  checksum, default URL.

## Checklist
- [x] Delivers what the phase file asks for (all tasks; findings below)
- [x] TDD compliance: case 10 seen failing; each script case seen failing, as the Handover
      records; case 25's self-test inverts as specified
- [ ] Matches SPEC.md: the new §14 sentence is wrong for `eval` (F2)
- [ ] Edge cases: a served directory whose path contains whitespace deletes unrelated
      directories (F1)
- [x] Errors: N/A beyond F2 (no new error codes)
- [x] No panics on user input; no unbounded recursion or quadratic paths (no Rust source
      changed)

Workflow security, checked and found sound:
- Only `pull_request` and `push: main` triggers. No `pull_request_target`, `workflow_run`
  or tag trigger.
- Top-level `permissions: {}`; every job has `contents: read`; the reusable workflow has
  `contents: read` and gets no secrets.
- No `${{ }}` inside any `run:`; matrix and input values reach the scripts through `env`.
- Every `actions/checkout` has `persist-credentials: false`.
- Actions are pinned by SHA and match `ci.yml`. `download-artifact@9000827…` is the
  v8.0.2 tag's commit.
- dist is downloaded over HTTPS and checked with `sha256sum -c` against exactly one line
  before extraction.
- Artifacts come only from the same run.
- The probe job is gone at the tip.

`repository = "https://github.com/vinexhq/vinex"` matches `origin`, and the installer's
default base URL (`https://github.com/vinexhq/vinex/releases/download/v0.1.0`) is correct.

## Findings

### F1 — blocker: `cleanup` runs `rm -rf` on word-split paths and deletes unrelated directories
- **Where:** `scripts/install-check.sh:44` (`for d in $made; do rm -rf "$d"; done`),
  with `made="$made $dir/$1"` at line 289.
- **Scenario (reproduced):**
  1. `/private/tmp/m4p1-review/sp/` holds `my dir/` (a stub installer and an empty
     `vinex-x86_64-unknown-linux-musl.tar.gz`), a sibling `my/precious.txt`, and
     `cwd/dir/tampered/also-precious`.
  2. From `sp/cwd`, run `sh scripts/install-check.sh run --dir "$R/my dir" --url
     http://127.0.0.1:9 --target x86_64-unknown-linux-musl --version 0.0.0`.
  3. Afterwards `sp/my/` (with `precious.txt`) and `sp/cwd/dir/tampered/` are deleted.
     The script's own `my dir/empty/` and `my dir/tampered/` are left behind, so every
     later run exits 2 with "left by an earlier run?".

  `$made` is also subject to pathname expansion: a `--dir` containing `*` expands
  against the file system before `rm -rf`. CI paths have no spaces today, but the script
  is documented for local use (task 3 ran it locally), and on macOS a path with a space
  is ordinary.
- **Expected:** only `<dir>/empty` and `<dir>/tampered` are removed, whatever `<dir>` is.
- **Fix:** keep the two paths in two variables (`made_empty`, `made_tampered`) and
  `rm -rf "$var"` each, or track a flag per name and rebuild `"$dir/$name"` quoted in
  `cleanup`. Add a self-test case with a space in `--dir` that checks a sibling survives.

### F2 — should-fix: the new SPEC §14 sentence "After a command it is a usage error" is false for `eval`
- **Where:** `SPEC.md` §14, first paragraph (line ~2502); `tests/cli.rs`
  `version_prints_the_name_and_crate_version`.
- **Scenario (reproduced):**
  - `vinex eval --version` → exit 1, stderr
    `<expr>:1:3: error[unknown-name]: unknown name `version``.
  - `vinex eval -V` → exit 1, `unknown name `V``.

  `eval`'s expression has `allow_hyphen_values`, so `--version` parses as the expression
  `-(-version)`. The spec, the source of truth, promises a usage error (exit 2). The test
  pins only `check --version`, so the contradiction goes unnoticed.

  Also stale: §12 (line ~1943) still says unconditionally that "`--help` and `--version`
  are not errors (they print text and exit 0, `--json` or not)". And "the release's SemVer
  version (`vinex 0.1.0-alpha.1`)" says nothing about a non-release build, which prints
  `Cargo.toml`'s version (today `vinex 0.1.0`, design N10).
- **Expected:** the spec states what happens: either `eval`'s argument is an expression
  (so `--version` there is a name, with an example), or `eval` rejects a leading
  `--version`.
- **Fix:** reword, for example: "After a command it is not the version flag: a usage
  error, except that `eval` reads it as part of its expression." Qualify §12 the same way
  ("before any command"). Say `<version>` is the crate's version, which is the release's
  version for a release build. Add `eval --version` to the test with whatever the spec
  settles on.

### F3 — should-fix: the `release.yml` concurrency group can cancel a push-to-`main` run, contrary to its comment and design §3.2
- **Where:** `.github/workflows/release.yml:14-17`
  (`group: release-${{ github.ref }}`, comment "every push to main gets a complete run").
- **Scenario:** GitHub allows at most one running and one pending run per concurrency
  group, and a newly queued run cancels the existing *pending* one even with
  `cancel-in-progress: false`.
  1. Merge PR A: run A1 starts.
  2. Merge PR B within the ~3 min run: run B1 is pending.
  3. Merge PR C: B1 is cancelled.

  Squash commit B never gets a `release.yml` run, while design §3.2 says "the
  `push`-to-`main` runs check every squash commit too". Phase 6's `workflow_dispatch` on
  `main` has the same `github.ref`, so it would share the group. A release run could be
  cancelled while pending by a later push, or hold up push runs.
- **Expected:** every push to `main` (and, later, each dispatch) gets its own complete run.
- **Fix:** key the group per commit outside pull requests, for example
  `group: release-${{ github.event_name == 'pull_request' && github.ref || github.sha }}`,
  or `github.run_id` for non-PR events. Correct the comment.

### F4 — should-fix: the Handover's account of the Windows perf failure is inaccurate, and the PR tip is red on it
- **Where:** Handover, "`ci.yml` on this branch".
- **Scenario (from the CI logs):** case "10,000 cells each MAX a 100,000-cell column of
  numbers" (`excelmaxnum.vx`, ceiling 30.0 s).
  - It was added by `main`'s last commit, 2769675 (M3b), whose `perf.py` comment says
    "CI baselines pending".
  - `main` has run it once, in 48815657919: **28.51 s, ok** (95 % of the ceiling).
  - `main`'s Windows perf job passed in all five recent runs (48184298936 … 48815657919).
    `main`'s failures were macOS perf (48435545506), a cancelled macOS perf (48576973567)
    and Windows **gates** (`m1b_acceptance` panicked, 48815657919).
  - On this branch the case took 18.58 s (98a63d8, ok), 33.81 s (47443cd, FAIL) and
    42.31 s (5924495, FAIL).

  So "as on `main`" is wrong: `main` never failed this case. The conclusion stands, though:
  the failure is not phase 1's. Phase 1 changes no Rust source, `ci.yml` or
  `rust-toolchain.toml`, and `ci.yml`'s perf builds with `--release`, which
  `[profile.dist]` doesn't touch. The cause is a ceiling set on `main` without a CI
  baseline: 2.3× spread across four samples, with a 5 % margin on the only `main` sample.
  Meanwhile PR #8's tip (`ci.yml` run 48886167771) is red, and workflow.md requires a
  green PR.
- **Expected:** the Handover states the facts above, and the flake is raised as a `main`
  issue with a plan: a fix on `main` (a CI baseline and a ceiling with margin), or phase 2
  re-recording baselines with the PR red until then, which needs the human to agree.
- **Fix:** correct the Handover paragraph. Tell the human the PR is red on a `main`
  ceiling, and record which option was taken.

### F5 — nit: the U9 probe's first refusal doesn't show it was the ruleset
- **Where:** Handover, "The U9 probe"; probe run 48885226649, job 150337116437.
- **Scenario:** the job's token had `Contents: write` (the log's "GITHUB_TOKEN
  Permissions" group). `gh api -X POST …/git/refs` got a generic
  `422 {"message":"Reference update failed"}` with no rule text. A ruleset is one cause,
  but not the only possible one: the SHA was `$GITHUB_SHA`, the pull request's merge
  commit, and there was no positive control. Only the `gh release create` refusal names
  the rule ("Cannot create ref due to creations being restricted"). The conclusion D15
  needs (no workflow token can make a release, which requires a tag) is supported by the
  second command.
- **Fix:** say in the Handover that the second refusal is the one that names the
  ruleset, and that the first is consistent with it but not conclusive. No re-run needed.

### F6 — nit: `pending` mode asserts only the phrase, not the triple and not an untouched `HOME`
- **Where:** `scripts/install-check.sh:316-332`.
- **Scenario:** a stub installer that writes `$HOME/.config/vinex/env.sh` and then prints
  `ERROR: there isn't a download for your platform aarch64-apple-darwin` (exit 1) yields
  `ok pending <any target>`. Design §7 case 11 says each pending target fails "with
  `there isn't a download for your platform <triple>`". The Handover explains why the
  triples differ (`-gnu` on the arm runner, `x86_64-pc-windows-gnu` under Git Bash, even
  on `windows-11-arm`), but the deviation list doesn't include it. The `windows-11-arm`
  row therefore exercises the x64 path only.
- **Fix:** have `pending` also call `refused`'s "nothing installed" check, and list the
  triple mismatch as a deviation (with which triple each row is expected to name).

### F7 — nit: the local server's log is never shown when it fails
- **Where:** `.github/workflows/install-check.yml`, step "Install from a local server".
- **Scenario:** if `http.server` can't start (bad `--directory`, a port race), the step
  fails at `curl -fsS` with "Failed to connect", and `$RUNNER_TEMP/server.log`, the only
  place that says why, is never printed.
- **Fix:** print it in the `EXIT` trap when the step fails (`cat "$RUNNER_TEMP/server.log"`).

### F8 — nit: the E2E acceptance test isn't "written in full" in phase 1
- **Where:** `.claude/rules/design-and-planning.md` ("Phase 1 … writes the feature's E2E
  acceptance test as a failing (red) test … cases not yet delivered sit in a `PENDING`
  list"), and tdd.md.
- **Scenario:** only *targets* are pending. Cases 12–14, 16–24 and 26–29 exist only in
  the design. Case 18, for example (the archive lists exactly the six entries of §1.3),
  could run today and fail as pending, since the archive has no licences or changelog;
  nothing asserts it.
- **Fix:** the signed-off design chose a target-level `PENDING` list, so this is a recorded
  deviation rather than a defect. Note it in the phase's deviations. Consider a pending
  case 18 in phase 2 or 4.

## Verdict

**CHANGES REQUESTED.** One blocker (F1) and three should-fix items (F2, F3, F4).

## Resolution

Fix commits `cf6fc97..7040fc0` (base `0378f44`), then the plan and this file in a docs-only
commit. `git rebase --exec '<gate>' 0378f44` over the four fix commits: 4 × `PASS`,
719 tests each.

- **F1 (blocker), fixed in `cf6fc97`.** Reproduced first: a new `--self-test` check runs
  `run` on `<parent>/my dir` from `<parent>/cwd` (which holds `dir/tampered/precious`) next
  to `<parent>/my/precious`. Before the fix it printed `FAIL self-test cleanup`, with both
  siblings deleted and `my dir/empty` and `my dir/tampered` left behind, and
  `install_check_self_test_inverts_pending` was red. Each served directory now has its own
  quoted variable (`made_tampered`, `made_empty`), and the check passes. No other path in
  the script is word-split: shellcheck is clean, and a grep finds no other unquoted
  `for … in $…` or `rm -rf`. Also checked against a real local build served from
  `/private/tmp/m4 served*dir` (a space and a `*`): `ok 1` … `ok 9`, and the directory was
  left as it was.
- **F2, fixed in `cf3ccc7` (SPEC only, CLI unchanged).** §14 now says that `--version` (or
  `-V`) **before the command** (`vinex --version`, `vinex --json --version`) prints
  `vinex <version>` and exits 0, where `<version>` is the crate's version (the release's
  SemVer version in a release build). It promises nothing after a command. §12 now reads
  "`--help`, and `--version` before the command, are not errors". The test's
  `check --version` assertion stays: it is `check`'s unknown option, a usage error under
  §14's general rule. `eval --version` isn't pinned, since the spec doesn't state it.
  Recorded in the phase file as a deviation from design §1.2 and N3.
- **F3, fixed in `7040fc0`.** The group is
  `release-pr-<number>` for pull requests (`cancel-in-progress: true`) and
  `release-run-<run_id>` for anything else: a push to `main` or phase 6's dispatch is
  never cancelled, pending or running, by another commit's run, and never shares a group.
  The comment is corrected.
- **F4, fixed in the Handover.** The "`ci.yml` on this branch" paragraph now gives the
  reviewer's facts:
  - `main` never failed the MAX case (28.51 s once, at 95 % of the ceiling);
  - this branch's four samples (18.58, 33.81, 42.31 s, plus `main`'s);
  - `main`'s actual failures (macOS perf, Windows gates).

  The Windows MAX flake is being fixed separately on `fix/ci-timing-flakes`, in its own PR
  to `main`. PR #8 stays red on that job until it lands, and is then rebased onto `main`.
- **F5 (nit), recorded in the Handover.** The second refusal names the ruleset; the first
  is consistent with it but not conclusive.
- **F6 (nit), fixed in `0509434` and recorded.** `pending` now also asserts an untouched
  `HOME`. The self-test check (an installer that writes `.config/vinex/env.sh`, then
  refuses) was seen failing first. Matching the triple isn't cheap, because the installer
  names the detected triple, not the target. The expected triple per row, and the fact
  that `windows-11-arm` exercises only x64 Git Bash, are deviation 10 in the phase file.
- **F7 (nit), fixed in `7040fc0`.** The step's `EXIT` trap prints `server.log` when the
  step fails. Seen locally with an empty served directory: the step failed and printed
  the server's 404 lines.
- **F8 (nit), recorded.** Deviation 11 in the phase file: the signed-off design chose a
  target-level `PENDING` list. Case 18 is noted as a candidate pending case for phase 2
  or 4.

## Fix re-review

- **Reviewer:** fresh agent (Claude Opus 5.5), scoped re-review per phases.md step 5d
- **Commits:** `git diff 0378f44..7040fc0` (cf6fc97, 0509434, cf3ccc7, 7040fc0)
- **Date:** 2026-12-11
- **Gates:** author's per-commit result in Resolution (4 × PASS, 719 tests), not re-run.

### Verdict

**No blockers.** F1, F2, F3, F6 and F7 are fixed in the code; F4, F5 and F8 are
documentation items, out of this diff's scope. Two new nits below.

### What was checked

- **F1.** `cleanup` now removes two quoted variables. Run by hand: `run --dir "$T/a*"`
  next to `$T/ab/empty/p` and `$T/ab/tampered/p` (a stub installer that fails). Both
  siblings survive, and `a*/empty` and `a*/tampered` are removed. The new self-test case
  (`my dir` with `my/precious` and `cwd/dir/tampered/precious`) passes locally. A name
  other than `tampered`/`empty` passed to `served` would not be tracked, but there is no
  such caller.
- **F6.** `pending` checks `HOME` only after the phrase, so a refusing installer that
  writes is now caught (the `writes` self-test). `entries` fails only if `cd` fails, which
  `install` would already have hit. PR #8's Release run on the tip (48891204456) shows
  `ok pending` on all five pending rows with the new check, and `ok 1`…`ok 9` on musl.
- **F7.** The trap keeps the step's status: under `bash -eo pipefail`, `false` with this
  trap exits 1 and prints the log (even when `cat` itself fails), `true` exits 0 and prints
  nothing. `$server` is set before the trap, so `set -u` is safe.
- **F3.** Groups are `release-pr-<n>` (cancel in progress) and `release-run-<run_id>`
  otherwise. A push to `main` or a dispatch never shares a group with another run, so it
  can be neither cancelled nor held pending by another commit's run; a re-run keeps its
  run id and its own group. The expression evaluated on CI (run 48891204456, success).
- **F2.** Against the debug binary: `--version`, `-V`, `--json --version` and
  `--version check nofile.vx` print `vinex 0.1.0`, exit 0; `check --version` exits 2 with
  `error[usage]` (JSON with `--json`); `eval --version` exits 1 with `unknown-name`, which
  the spec no longer contradicts. `eval --help` and `check --help` exit 0, as §12 says.

### New findings

#### R1 — nit: `$self` breaks under an exported `CDPATH`, and every `check_self` fails
- **Where:** `scripts/install-check.sh:29`,
  `self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"`.
- **Scenario (reproduced):** `CDPATH=. sh scripts/install-check.sh --self-test`. `cd
  scripts` finds the directory through `CDPATH` and prints it, so `$self` is two lines;
  the four `check_self` cases fail with `exit 127: sh: …/scripts\n…/install-check.sh: No
  such file or directory`. `tests/scripts.rs` runs the relative `scripts/install-check.sh`,
  so a developer with `export CDPATH=.:…` in their profile sees
  `install_check_self_test_inverts_pending` fail. CI doesn't set `CDPATH`.
- **Fix:** `self="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/$(basename -- "$0")"`, or
  `cd … >/dev/null`.

#### R2 — nit: the cleanup self-test passes when the inner run never ran
- **Where:** `scripts/install-check.sh`, `self_test`, the `my dir` case.
- **Scenario (reproduced):** in R1's run, the inner `sh "$self" run …` exits 127 before
  `served` creates anything, yet the line is `ok self-test cleanup`: no sibling deleted,
  nothing left behind. Any change that makes `run` exit before `served` (a wrong `$self`,
  a usage error, a missing archive) passes the same way.
- **Fix:** also require the inner run's exit 1 and its
  `FAIL 1: expected exit 0 / got exit 1: ERROR: something went wrong` line (`has "$out" …`),
  so the case proves `run` reached the installer, after creating both directories.

### Out of scope (not in this diff)

`ci.yml` keeps `group: ci-${{ github.ref }}` with the comment "every push to main gets a
complete run", so F3's scenario (a pending push run on `main` cancelled by a newer one)
still applies to CI. It belongs on `main`, for example with `fix/ci-timing-flakes`.

### Resolution (fix re-review)

Fix commits `4272ebe..36c97f1` (base `d593d29`); `git rebase --exec '<gate>' d593d29` over
the three: 3 × `PASS`, 719 tests each.

- **R2, fixed in `4272ebe`.** The cleanup self-test now also requires the inner run's
  exit 1 and its line `FAIL 1: expected exit 0 / got exit 1: ERROR: something went wrong`.
  Seen failing first: with R1 still present, `CDPATH=. sh scripts/install-check.sh
  --self-test` printed `FAIL self-test cleanup: … the run (exit 127) didn't print …`
  where it had printed `ok self-test cleanup`.
- **R1, fixed in `7ef66a3`.** Reproduced first: with `CDPATH=.`, four `check_self` cases
  failed with exit 127 (`…/scripts/install-check.sh: No such file or directory`). The
  test `install_check_self_test_inverts_pending` now exports `CDPATH=.`, and was seen red
  before the fix. `$self` is now
  `"$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)/$(basename -- "$0")"`. The self-test
  passes under `CDPATH=.` in `sh` and `dash`, and shellcheck is clean.
- **`ci.yml` (out of scope above), fixed in `36c97f1`.** It uses the same group scheme as
  `release.yml`: `ci-pr-<number>` for pull requests (cancel in progress), `ci-run-<run_id>`
  otherwise, and the comment is corrected. Only the `concurrency` block changed, so it
  doesn't conflict with `fix/ci-timing-flakes`'s perf edits.
