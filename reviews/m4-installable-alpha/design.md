# Design review: M4, the installable alpha

- **Reviewer:** a fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** `5c9c8f3` (`plans/m4-installable-alpha.md`, draft 1)
- **Date:** 2026-12-11

## Changes
- plans/m4-installable-alpha.md (added)

## Gates
- [x] Not applicable. This is a design doc and nothing is built.

## Material read
- `plans/m4-installable-alpha.md`; `plans/roadmap-0.1.md` (M4, §3, §9, §10, §11)
- `.claude/rules/design-and-planning.md`, `phases.md`, `workflow.md`, `policies.md`;
  `.claude/templates/adversarial-review.md`
- SPEC §14 (intro, §14.4, §14.6); `.github/workflows/ci.yml`; `Cargo.toml`;
  `rust-toolchain.toml`

## What was verified, and how
All scratch work was in `/private/tmp/m4-review`, a copy of the author's POC clone. Nothing
was pushed, tagged or published.

- **`dist generate` with the design's full §3 config** (`host-jobs`, `post-announce-jobs`,
  `publish-jobs`, `publish-prereleases`, stub reusable workflows), using the author's dist
  0.34.0. Result: `custom-install-check-run` has no `if:`, so it runs on pull requests and
  on tags. `custom-publish-crates` **needs `custom-install-check-run`** and gets
  `permissions: id-token: write, packages: write`. `announce` needs both, and its `if` is
  `always() && host == success && publish-crates ∈ {success, skipped}`.
  `custom-install-check-release` needs `announce`. Every reusable call uses
  `secrets: inherit`. The workflow keeps `permissions: contents: write` at the top level,
  so build jobs get a write `GH_TOKEN` on same-repository pull requests.
- **`github-action-commits`** pins checkout, upload-artifact, download-artifact, attest and
  `swatinem/rust-cache` (verified by regenerating). It does **not** pin the dist download:
  `curl … cargo-dist/releases/download/v0.34.0/cargo-dist-installer.sh | sh`, and
  `irm … cargo-dist-installer.ps1 | iex` on Windows, which has no checksum at all.
- **`$/.github/workflows/…`**: GitHub's self-repository syntax is real (axodotdev/cargo-dist
  issue #2456, GitHub changelog 2026-07-30). The claim holds.
- **`dist plan` on a stale `release.yml`**: exit 255, "run 'dist init' to update the file".
  The claim holds.
- **cargo-dist 0.34.0** is the crates.io `max_version` (2026-11-02). The claim holds.
- **crates.io trusted publishing** (source of `rust-lang/crates.io`): the publisher matches
  the **`workflow_ref`** claim. That is the caller (`release.yml`), not the reusable
  workflow, so registering `release.yml` is right. `environment` is matched only if one is
  configured. Only the `pull_request_target` and `workflow_run` events are rejected:
  `push` to any branch and same-repository `pull_request` runs are accepted. The first
  version has to be published by hand (crates.io development update, July 2025). U10's
  assumption holds.
- **`cargo publish --dry-run` on a version that already exists** prints only a warning
  (cargo 1.100.1, tried with `anyhow@1.0.0`). So case 19 stays green after alpha.1 is
  published.
- **The generated sh installer**, read in full where it edits the shell environment. With
  `NO_MODIFY_PATH=0` it:
  - appends the install directory to `$GITHUB_PATH` whenever that variable is set
  - writes to **every existing** file among `.profile .bashrc .bash_profile .bash_login`
  - writes to the first of `.zshrc .zshenv` that exists, **creating `.zshrc` when neither
    does**, whatever the user's shell
  - always creates `~/.config/fish/conf.d/vinex.env.fish`

  It honours `INSTALLER_DOWNLOAD_URL`, `INSTALLER_NO_MODIFY_PATH`,
  `CARGO_DIST_FORCE_INSTALL_DIR`, `VINEX_INSTALLER_GITHUB_BASE_URL` and
  `VINEX_GITHUB_TOKEN`; the last is sent as a Bearer token to whatever download URL is in
  use. Checksum verification needs `sha256sum` and falls back to nothing (it never tries
  `shasum -a 256`). The script ends in `download_binary_and_run_installer "$@" || exit 1`,
  so a truncated download runs nothing. The POC's `xdg-home` (an empty `HOME`) holds
  `.profile`, `.zshrc` and the fish `conf.d` file, which confirms the reading.
- **Repository state** (`gh api`): `vinexhq/vinex` has been public since it was created
  (its `PublicEvent` is at 2026-12-07T23:19:31Z). `main` has no branch protection and no
  rulesets. Every merge to `main` is a **squash** (all commits have one parent: `#2`–`#7`).
- **`vinex --version`** prints `vinex 0.1.0` today, and so does `--json --version`. But
  `vinex check --version` is a usage error (exit 2), and the top-level flag is also
  available as `-V`.
- **`src/text.rs:754`**: the `include_str!("../SPEC.md")` is inside `#[cfg(test)]`, so
  leaving `SPEC.md` out of the crate package doesn't break `cargo package`.

## Checklist
- [ ] Consistent with the roadmap and the rules (B1, S1, S2, S3, S9)
- [ ] Claims the design can deliver (S4, S5, S6, S7)
- [ ] Acceptance tests are concrete and can fail (S4, S8, S10, S11)
- [x] Phases are vertical slices; phase 1 is the thinnest path (one target, sh installer,
      red E2E with `PENDING`)
- [ ] Every publish or credentialed step is a human gate, and the gates are enforced (S2)
- [ ] Supply chain: verification gaps stated, residual risks recorded (S2, S12)
- [x] Roadmap-required files: LICENSE-MIT/APACHE, CONTRIBUTING (DCO), SECURITY, CHANGELOG,
      notices, `cargo deny` are all planned

## Findings

### B1 (blocker): the DCO job fails on M4's own pull request

- **Where:** §7 case 16; §8 phase 5; §9 D9 (a); §11
- **Scenario:** D9 (a) checks "every commit in every pull request" for `Signed-off-by`. The
  job and the `workflow.md` rule to commit with `-s` both arrive in **phase 5**. By then
  the M4 branch already holds commits without a sign-off:
  - `5c9c8f3` (the design doc; its body has only `Co-Authored-By`)
  - this review's commit, made without `-s` as instructed
  - every phase 1–4 commit

  Once phase 5 pushes (D1's draft pull request), the `dco` job goes red and names those
  SHAs. The two ways out both cost something:
  - `git rebase --signoff` rewrites every SHA, which breaks the commit ranges in each
    review file, and has an agent sign the DCO for commits the human hasn't seen.
  - Limiting the check to "commits after X" contradicts D9 (a)'s "one rule, every commit".

  As written, the end of the autonomous loop ("CI green, stop") can't be reached.
- **Fix:** decide D9 at H2 and, if (a), commit with `-s` **from phase 1**. Write in the
  design how the M4 branch's existing commits are handled: one sign-off rebase before
  phase 1 with the human's yes, or a check that starts at the merge base plus the first
  phase-1 commit, stated explicitly. Note that squash merges make the check meaningful
  only on pull-request commits, never on `main` (see S5).

### S1 (should-fix): the repository is public, but the design doesn't raise what that breaks in the roadmap

- **Where:** header "Verified against"; roadmap §3 "`REVIEW.md` and all `reviews/` files
  removed from the repo before it goes public"; roadmap D8 ("still private")
- **Scenario:** the design notes the repository is public and builds on it (attestations
  need a public repository). It doesn't say:
  - The repository was public **from creation**, so every pull request's history (#1–#7,
    review files included) has been public all along. Roadmap §3's criterion is already
    impossible as worded.
  - D1 now pushes this milestone's `reviews/` files publicly from phase 1.

  Whether "public" was intended is the human's call, and the design treats it as settled.
- **Fix:** add it as a decision or gate (H0: "confirm the repository is meant to be
  public"). Amend roadmap §3's criterion (for example "`reviews/` absent from `main` at
  each release") in §11's roadmap amendments.

### S2 (should-fix): human gates are honour-system; publishing has no technical guard

- **Where:** §3, §10 H3/H5/H6, §9 D1/D6
- **Scenario (a), crates.io:** H5 registers `release.yml` as trusted publisher with no
  `environment`. crates.io then accepts an OIDC token from **any** run of a file named
  `release.yml` in `vinexhq/vinex`: a push to any branch, or a same-repository
  `pull_request` run (only `pull_request_target` and `workflow_run` are refused). Under D1,
  agents push branches from phase 1. One commit adding `id-token: write` and
  `cargo publish` to `release.yml` on a branch publishes to crates.io without any human
  step or credential.
- **Scenario (b), GitHub Release:** `main` and tags are unprotected (no rulesets), and the
  `v*` tag pattern triggers a publish. An agent with push access that runs
  `git push origin v0.1.0-alpha.1` publishes the GitHub Release; nothing but `workflow.md`
  stops it. A tag that doesn't match `Cargo.toml` is refused by dist (exit 255), which
  helps only before phase 6.
- **Scenario (c), tokens and secrets:**
  - `release.yml` keeps `contents: write` at the top level and puts
    `GH_TOKEN: secrets.GITHUB_TOKEN` in every build job. On same-repository pull requests,
    every dependency's `build.rs` runs with a token that can push to the unprotected `main`.
  - Every dist-generated reusable call has `secrets: inherit`. When H7's Apple keys or M5's
    npm token become **repository** secrets, every same-repository pull request's
    `install-check-run` job receives them.
- **Fix:**
  - In H3, add a ruleset that restricts creating `refs/tags/v*` to the human.
  - In H3, protect `main`: pull request required, the release workflow's checks required,
    and branch up to date (also fixes S5).
  - Add a `release` GitHub environment, limited to `v*` tags (optionally with a required
    reviewer). Use it in `publish-crates.yml` and register it in H5, as crates.io and the
    Rust Forge recommend.
  - Put future publish secrets in that environment, never in repository secrets.
  - Give `install-check-*.yml`, which are hand-written, `permissions: contents: read`.
  - Record the parts of the generated workflow that can't be fixed without hand-editing as
    accepted risks in §5.

### S3 (should-fix): D2's recommendation contradicts workflow.md's rule against testing by publishing, and doesn't say so

- **Where:** §9 D2; U2; U9; `workflow.md` "never by publishing a real version to see what
  happens"
- **Scenario:** under D2 (a), these never run before the human's real publish of
  `v0.1.0-alpha.1`:
  - the `host` job (attest, `gh release create`)
  - `custom-publish-crates` (including its "skip if already on crates.io" logic, which is
    custom code)
  - `announce` and `custom-install-check-release`

  Each is a separate failure point. For example, if the skip check errors (network, API
  change, a parsing bug), `publish-crates` fails. `announce` is then **skipped** (its `if`
  needs success or skipped), so `install-check-release` never runs and case 17 is never
  reported, while the GitHub prerelease is already public. That is the "see what happens"
  the rule forbids. "It costs one more alpha" is a reason to waive the rule, not a reason
  the rule doesn't apply.
- **Fix:** either recommend D2 (b) (the rehearsal repository exercises `host`,
  attestations, the job graph and real URLs), or present D2 (a) explicitly as a rule
  waiver for the human. In both cases:
  - Put the crates.io skip check in a script that pull-request CI runs against a known
    published crate and a known unpublished version.
  - Give `install-check-release.yml` a `workflow_dispatch` trigger with a tag input, so the
    human can run case 17 when `announce` was skipped, and re-run it later.

### S4 (should-fix): the "writes, and nothing else" table is wrong, and no case checks it

- **Where:** §1.1 table; D4's rationale; §7 cases 1–2
- **Scenario:** in an empty `HOME`, the generated installer creates `~/.zshrc` and
  `~/.config/fish/conf.d/vinex.env.fish` whatever the shell (the table says ".zshrc (if
  zsh)"). It also writes to every existing `.bashrc`, `.bash_profile` and `.bash_login`,
  falls back to `.zshenv`, and appends to `$GITHUB_PATH` under Actions. None of this is in
  the table, and D4 is signed off on the table.

  Case 1 asserts only that `sh -lc 'command -v vinex'` finds the binary. If the script
  installs in one step and checks in a later one, the `$GITHUB_PATH` entry puts vinex on
  `PATH` even if every rc-file edit is broken, so the check can't fail.
- **Fix:** list the real writes (taken from the generated script) in §1.1 and the README,
  including `VINEX_NO_MODIFY_PATH=1` / `VINEX_UNMANAGED_INSTALL` for agents. Add a case
  asserting the exact set of files under the scratch `HOME` after install. Run case 1's
  checks with `GITHUB_PATH` unset (or assert its contents separately).

### S5 (should-fix): the tagged commit is never what the pre-publish check ran on

- **Where:** §3 ("the tagged commit is a merge commit of a pull request whose run passed");
  H6
- **Scenario:** merges to `main` are squashes, so the tagged commit is a new commit created
  by GitHub. `release.yml` doesn't run on pushes to `main`, and nothing requires branches
  to be up to date. Suppose `main` gains a commit after the M4 pull request's last run.
  The squash commit's tree has then never been built or installed by `install-check-run`,
  and on the tag `host` publishes in parallel with that check, not after it.
- **Fix:** require up-to-date branches (H3, S2), and correct §3's sentence. Have H6 check
  that `git rev-parse origin/main^{tree}` equals the tree of the pull request head whose
  run passed.

### S6 (should-fix): §3's job table doesn't match the generated graph

- **Where:** §3 table and the paragraph after it
- **Scenario:** dist makes `custom-publish-crates` **depend on `custom-install-check-run`**.
  Take alpha.2 with a red `install-check-run` on the tag: `host` has already published the
  GitHub prerelease, `publish-crates` is **skipped** (not failed), `announce` succeeds, and
  `install-check-release` runs. The GitHub Release then exists at alpha.2 while crates.io
  stays at alpha.1, with no red publish job. The table says only "doesn't block the
  release", and H6's recovery ("delete the release and its tag") doesn't mention the crate.
- **Fix:** describe the generated graph as it is, and add "crate not published" to H6's
  checks and recovery. Drop `packages: write` if dist allows it (nit).

### S7 (should-fix): the perf job won't measure the shipped artifacts

- **Where:** §3 "Performance on the shipped recipe"; roadmap §3 ("measured on the shipped
  release artifacts")
- **Scenario:** `cargo build --profile dist` in `ci.yml` is a different build from dist's:
  - dist builds Windows with the static CRT (`msvc-crt-static`, its default:
    `+crt-static`); a plain `cargo build` doesn't.
  - the runners differ (ubuntu-latest vs ubuntu-22.04), and so do the caches.

  The binary timed on Windows is therefore not the one shipped. The claim "so roadmap §3
  holds" is false as designed.
- **Fix:** run `scripts/perf.py` as a dist host job (`host-jobs` see the run's artifacts)
  on the three roadmap runners. It then times the exact archives a tag would publish.
  Otherwise, state the gap and let the human accept it.

### S8 (should-fix): case 11's isolation premise is unverified

- **Where:** §7 case 11; U7
- **Scenario:** the PowerShell installer resolves `$HOME/.local/bin` through PowerShell's
  `$HOME` automatic variable, not `$env:USERPROFILE`. The documented one-liner uses
  Windows PowerShell 5.1 (`powershell …`), where `$HOME` has historically come from
  `HOMEDRIVE`+`HOMEPATH`. If so, setting only `USERPROFILE` to an empty directory installs
  into the runner's real profile. Case 11's check of `%USERPROFILE%\.local\bin\vinex.exe`
  then fails, or passes against a stale file. The `Path` check reads the runner's real
  `HKCU\Environment` whatever the scratch directory.
- **Fix:** add this to U7. Say which variables case 11 overrides, run it under
  `powershell.exe` 5.1 as documented, and assert the path the installer *reports*.

### S9 (should-fix): H1, the trademark search, moved from "before M4" to "before H5" without a roadmap amendment

- **Where:** header "Roadmap preconditions"; §10 H1; roadmap D3 and §13 ("D3 search
  before M4")
- **Scenario:** M4 builds the name into user-facing contracts: the installer variables
  `VINEX_*`, `~/.config/vinex`, the binary and crate names, and the install URLs. If the
  search finds a conflict after phase 6, all of it is renamed and the work is redone. The
  roadmap made the search a precondition for exactly this reason. D6, the docs domain, is
  also a roadmap precondition for M4 ("choose before M4") that the design waives in prose,
  outside the decisions table.
- **Fix:** make H1 "now", alongside H2, or list both waivers in §11's roadmap amendments
  for sign-off.

### S10 (should-fix): case 16 can't fail again once seen

- **Where:** §7 case 16
- **Scenario:** case 16 is "a pull request … then one commit without it → fail". That is a
  one-off manual event, not a test. The checker's logic isn't pinned anywhere: the commit
  range, merge commits, matching author against `Signed-off-by` (case, extra spaces),
  several trailers, and web-UI commits. A later edit that makes it always pass goes
  unnoticed.
- **Fix:** put the check in `scripts/dco-check.sh`, with a test that builds a fixture repo
  (signed, unsigned, mismatched name, a merge commit) and asserts the output and exit codes
  in CI. Do the same for the PENDING logic of `install-check.sh`, if practical.

### S11 (should-fix): "any libc" is claimed but never tested on a musl host

- **Where:** Goal 1 ("Linux … any libc"); §7 cases 8–10
- **Scenario:** every Linux case runs on glibc: the Ubuntu runners and `debian:bookworm-slim`.
  The minimal containers agents use are often Alpine, which brings three differences:
  - musl libc, so the installer takes its libc-detection branch
  - busybox `sh`
  - busybox `wget` instead of `curl`

  Nothing shows that `wget -qO- …/vinex-installer.sh | sh` works in `alpine:3`. Case 9 also
  doesn't settle D5's premise "either way" as claimed: it tests only `.tar.gz` and never
  shows `.tar.xz` failing without `xz`.
- **Fix:** add an `alpine` container case (busybox only, `wget`) in phase 2. Optionally add
  a control in case 9 that extracts a `.tar.xz` and records whether it fails.

### S12 (should-fix): the integrity claims overstate what users get, and residual supply-chain risks aren't recorded

- **Where:** §1.1 ("attestations … are the integrity check that covers Windows"); §5.1;
  roadmap §10
- **Scenario:**
  - No install path checks an attestation. `irm | iex` installs whatever the server
    returns, unless the user runs `gh attestation verify` by hand, which the one-liner
    can't do.
  - The sh installer's embedded checksum comes from the same release as the archive. It
    guards against corruption and a tampered mirror (`VINEX_DOWNLOAD_URL`), not against a
    tampered release, and it is silently skipped without `sha256sum` (no `shasum` fallback).
  - The release pipeline itself downloads dist by mutable URL: `curl | sh` on Unix, and
    `irm | iex` with **no checksum** on the Windows build runner, so the Windows artifacts
    are built by an unverified binary.
  - The U5 fallback installs `cargo-xwin` with an unpinned `pip3 install`.

  None of this is stated, so the "supply chain" box of roadmap §10 reads as fuller than it
  is.
- **Fix:**
  - Reword §1.1 and README/SECURITY: attestations let a user who downloads manually verify
    provenance; the one-liners rely on HTTPS to GitHub.
  - Have README's verification use `gh attestation verify --repo vinexhq/vinex
    --signer-workflow vinexhq/vinex/.github/workflows/release.yml`.
  - List the dist-download and `cargo-xwin` risks in §5 as accepted, or mitigate them: dist
    releases carry attestations, so the human can check the 0.34.0 assets once and record
    their digests.

### S13 (should-fix): the crates.io channel is published but never checked

- **Where:** §1.4, D6, §7 case 17; roadmap §3 ("every channel installs the same version,
  checked in CI from a clean runner")
- **Scenario:** D6 (b) makes crates.io a channel, but only `cargo publish --dry-run` is
  tested. Nothing runs `cargo install vinex --version 0.1.0-alpha.1 --locked` after H5. A
  package that misses a file the build needs only at install time (or a `--locked` failure
  from the packaged lock file) would go unnoticed until a user reports it.
- **Fix:** add to case 17, on one Linux runner: `cargo install vinex --version <v>
  --locked`, then `vinex --version` prints `vinex <v>`.

### Nits

- **N1 (§1.1, README):** the one-liner shown first exits 0 when the tag doesn't exist (the
  design records it). Since the audience is agents, show the `pipefail` (or download, then
  `sh`) form first rather than as a footnote.
- **N2 (§1.1, installer environment):** the list leaves out `INSTALLER_DOWNLOAD_URL` (a
  generic name that a mirror set for another dist-built tool also redirects vinex to),
  `INSTALLER_NO_MODIFY_PATH`, `CARGO_DIST_FORCE_INSTALL_DIR`, `XDG_CONFIG_HOME` (moves
  `~/.config/vinex`) and `VINEX_GITHUB_TOKEN` (sent as a Bearer token to any download URL,
  mirrors included).
- **N3 (§2):** the new sentence should say `vinex --version` before any command (and
  `-V`). `vinex check --version` is a usage error (exit 2), and `vinex eval --version`
  without a command-level flag would be read as an expression.
- **N4 (§1.5):** "Keep a Changelog format", but the headings drop the brackets
  (`## 0.1.0-alpha.1 - …` vs `## [0.1.0-alpha.1] - …`). Either say "Keep a Changelog
  style" or check that dist's parser accepts the bracketed form.
- **N5 (§7 case 6):** this tests `curl` and GitHub, not vinex, and depends on the network
  on every pull request. Keep it as a documented observation, or run it only in
  `install-check-release`.
- **N6 (D1):** "a draft pull request publishes nothing": on a public repository, its
  workflow artifacts (binaries and installers) can be downloaded by any signed-in user for
  90 days. That is not a publish, but say so.
- **N7 (§8 phase 4):** the value of `rust-version` isn't given. Nothing tests below the
  pinned 1.100.1, so state that it is the pinned toolchain.
- **N8 (§4):** `cargo deny check advisories` on every pull request turns unrelated pull
  requests red when an advisory lands, and nothing runs it between pull requests. Say that
  this is intended, or move advisories to a scheduled job plus `main`.
- **N9 (§10 H3):** "before phase 5 merges". Phases don't merge; only the pull request does
  (H4).
- **N10 (§3 Versions):** "`Cargo.toml` carries the next release's version" is false
  between releases: after alpha.1, `main` builds report `vinex 0.1.0-alpha.1`, the same as
  the release.
- **N11 (§11):** says "notarisation's milestone named (D7)", but D7 names none ("its own
  phase or small feature before M12").
- **N12 (D4):** the rationale is Unix-only. On Windows, `%USERPROFILE%\.local\bin` is
  unusual, and README should tell users how to uninstall (the binary, `~/.config/vinex`,
  and the rc-file lines).

## Verdict

**CHANGES REQUESTED.** 1 blocker (B1), 13 should-fix (S1–S13), 12 nits.

## Resolution
All findings accepted; none rejected. How each was handled is in "Changes after review"
below (design draft 2, committed with this section).

## Changes after review

Design draft 2 (`plans/m4-installable-alpha.md`). The main change addresses S2, S3, S5, S6
and S12 together. dist's generated `release.yml` is replaced by a hand-written workflow
that calls `dist build` and `dist plan` (new **D2 (c)**, §3). It runs on pull requests, on
pushes to `main` and on `workflow_dispatch`, with no tag trigger. Its two publish jobs run
in protected environments. POC question 4 checked that dist builds, embeds checksums and
writes release notes with `hosting = "github"` and no `ci`.

| Finding | How it was handled |
|---------|--------------------|
| **B1** | **D9 (a)** now covers M4's own branch. Right after H2, and only with the human's explicit yes to D9, the agent runs `git rebase --signoff` over M4's three existing commits: the design, this review, and the revision. All three are `plans/`/`reviews/` only and the human has read them at H2. The old and new SHAs are recorded here. From phase 1 on, every commit uses `-s` (§8), so phase 5's `dco` job meets no unsigned commit. A cutoff (D9 (b)) is rejected in the rationale, because the final rebase on `main` would change the cutoff SHA. If D9 is not (a), there is no rebase and no `-s`. The check runs only on pull-request commits (`base..head`), never on squashed `main`. H2 states the dependency |
| **S1** | New **D13**: keep the repository public (recommended), or make it private until M12. A private repository can't serve public release downloads or attestations, so that option means no alpha. §11 gives the exact amendments to roadmap D8 ("still private") and roadmap §3 ("`reviews/` absent from `main` at every release"), to be applied only after sign-off. The header records the repository as public since creation |
| **S2** | (a) crates.io trusted publishing is registered with workflow `release.yml` **and** environment `crates-io` (H6). That environment requires the human as reviewer and allows deployment from `main` only. (b) No tag trigger, so a pushed tag runs nothing. Publishing happens only in `publish-github` (environment `release`, same protections) after a human dispatch and approval. H3 adds a ruleset on `main` (pull request required, required checks, up to date, no force push or deletion) and a `v*` tag ruleset (U9 covers exempting Actions). (c) `permissions: {}` at the top, least privilege per job (§3.2 table), no secrets other than each job's own token, no `secrets: inherit`, `persist-credentials: false`, and Actions' default token set to read (H3). Future secrets go only into environments. The remaining risk, that agents hold the human's credentials, is recorded in §5.3. Optional H4 (a narrower credential for agents) closes it, and `workflow.md` forbids dispatching or approving (§11) |
| **S3** | Nothing is tested by publishing. Build, install checks and perf run on every pull request, on every push to `main`, and in the release run before approval. The GitHub publish creates a **draft**, attests it, re-downloads and compares digests, and runs `gh attestation verify` before publishing. A failure leaves only a draft. The crates.io skip check is `scripts/crate-published.sh`, tested in CI against `serde 1.0.0`, a nonexistent version and an unreachable index (case 23). An error is never read as "not published". `verify-release.yml` can also be dispatched alone with a tag. The rehearsal repository is now a non-goal, with its reason (§5.1) |
| **S4** | §1.1 lists the real writes: the seven files in an empty `HOME`, the rule for each rc file, fish always, and `GITHUB_PATH`. Each was confirmed in a new POC run (pre-existing `.bashrc` and `.zshenv`, `GITHUB_PATH`, `NO_MODIFY_PATH`, `UNMANAGED_INSTALL`). Cases run with `GITHUB_PATH` unset in a scratch `HOME`. Case 1 asserts the exact file set. Case 2 starts a login shell with `env -i`. Cases 3–6 cover the rc rules, `GITHUB_PATH`, `NO_MODIFY_PATH` and unmanaged installs. The README gives the unmanaged form for agents |
| **S5** | The release run builds `main`'s head itself (the squash commit), checks those artifacts and publishes exactly them. The tag is created when the draft is published, at `github.sha`. Pushes to `main` also run the checks, and H3 requires branches to be up to date. No tree comparison is needed (§3.2, "The same bytes") |
| **S6** | The generated graph is gone, and §3.2's table *is* the job graph, with `needs` for each job. "Failure handling" and H7's recovery cover each outcome: nothing public, a draft left, GitHub public but crate not published, and crate published but `verify-crate` red. No `packages: write` |
| **S7** | `perf` moves from `ci.yml` into `release.yml`. It runs on the three roadmap runners and times the binary taken from that run's archive: the bytes published on a release run. The roadmap criterion holds unamended (§3.2, phase 2) |
| **S8** | Case 15 runs under `powershell.exe` 5.1 with `XDG_BIN_HOME` and `LOCALAPPDATA` set to a scratch directory. It asserts the path the installer *reports*, and saves and restores the user `Path`, asserting the exact entry added. Case 16 checks the default against `powershell.exe`'s own `$HOME`. U7 and §1.1 describe the `$HOME` cascade |
| **S9** | New **D14**: do the trademark search and the npm scope check **now** (H1, before phase 1), and waive the docs domain to M10 (M4's URLs are GitHub's). §11 has the amendment text for the roadmap's D3 and D6 rows. The roadmap is not edited until sign-off |
| **S10** | `scripts/dco-check.sh` with a fixture-repository test (case 21): signed, unsigned, mismatched name or email, case and space variants, two trailers, merge commits, a web-UI committer. It asserts exit codes and messages. The PENDING inversion of `install-check.sh` has its own `--self-test` (case 25). `release-check.sh` (case 22) and `crate-published.sh` (case 23) are tested the same way |
| **S11** | Case 13: `alpine:3` with nothing added (busybox `sh`, `wget`, `tar`, `sha256sum`), on both Linux architectures. Case 12 adds a `.tar.xz` control in `debian:bookworm-slim`. Goal 1 now says "glibc or musl hosts: the binary is static" |
| **S12** | New §5.3 states the guarantees exactly. The one-liners rely on HTTPS. The sh checksum comes from the same release, so it guards against corruption and mirrors only, and is skipped without `sha256sum`. The ps1 installer has no check. `gh attestation verify --signer-workflow …` is the user's own check (§1.3, README, SECURITY). dist is downloaded by URL and checked against digests in `.github/dist-sha256.txt`; each digest is verified once by attestation (done in the POC for aarch64 macOS). There is no `pip install cargo-xwin`, and the U5 fallback pins it with `--require-hashes`. The remaining supply-chain trust is listed as accepted risk. The claim that "attestations cover Windows" is dropped |
| **S13** | `verify-crate` runs after `publish-crates`: `cargo install vinex --version <v> --locked`, then `vinex --version` (case 29). It is part of H7's human-triggered release, and its failure has a recovery path (yank, then alpha.2) |
| **N1** | §1.1 shows download-then-`sh` first, then the pipe with its caveat |
| **N2** | The environment table lists all the variables, with warnings for `INSTALLER_DOWNLOAD_URL` and `VINEX_GITHUB_TOKEN` and the HTTP-mirror note |
| **N3** | §2's sentence says "given before any command", includes `-V`, and says a later `--version` is a usage error. Case 10 tests `vinex check --version` → exit 2 |
| **N4** | Bracketed Keep a Changelog headings. POC question 2 verified that dist parses `## [0.1.0-alpha.1] - …` |
| **N5** | The unknown-version observation is case 28, run only in `verify-release` |
| **N6** | D1 and §5.3 say that pull-request artifacts can be downloaded by signed-in users. Retention is 7 days |
| **N7** | `rust-version = "1.100"`, the pinned toolchain's minor version (phase 4) |
| **N8** | Advisories run on pushes to `main`, daily, on pull requests that change `Cargo.*`, and in `release-check` (blocking). Bans, licences and sources run on every pull request (§4) |
| **N9** | H3 is "before H5" |
| **N10** | §3.2 "Versions" says `main` reports the last release's version between releases |
| **N11** | §11's amendment names notarisation's timing as "its own feature after M4, before M12" |
| **N12** | D4 covers Windows (PowerShell's `$HOME`). §1.1 and the README give uninstall steps |

New in draft 2, for sign-off:
- D2 changed meaning: rehearsal → workflow architecture.
- D3 changed meaning: tag push → dispatch plus approval.
- D13 and D14 are new.
- U9 (tag-ruleset bypass) and U12 (pull-request CI time) are new unknowns.
- H4 (a narrower agent credential) and H8 (Apple enrolment, formerly H7) are new gates.

Rejected: none.
