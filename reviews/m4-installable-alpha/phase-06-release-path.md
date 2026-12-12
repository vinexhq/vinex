# Phase 6: The release path and `0.1.0-alpha.1`

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 83ca3f9..b7d495e (`git diff 43e4c3a..b7d495e`; b7d495e is the docs-only Handover)
- **Date:** 2026-12-12

## Changes
- .github/workflows/ci.yml (modified: `package`)
- .github/workflows/install-check.yml (modified: cases 26 and 28 on every run)
- .github/workflows/publish.yml (new)
- .github/workflows/release.yml (modified: `workflow_dispatch`, `release-scripts`, `release-check`, `draft-release`)
- CHANGELOG.md, CONTRIBUTING.md, README.md (modified)
- Cargo.toml, Cargo.lock (modified: `0.1.0-alpha.1`, `include`, `publish = false` removed)
- scripts/release-check.sh, scripts/draft-release.sh, scripts/crate-published.sh (new)
- scripts/install-check.sh, scripts/install-check.ps1 (modified: `release`, `unknown-version`)
- scripts/perf.py (modified: `OBSERVED`, `BENCH_REF`)
- tests/scripts.rs, tests/release_files.rs (modified)
- plans/m4-installable-alpha/phase-06-release-path.md (Handover)

## Gates
- Author's Handover: full gate (nextest, clippy, fmt, `calc --check SPEC.md`, oracle,
  Windows clippy) PASS on each of the seven code commits via `git rebase 43e4c3a --exec`,
  760 tests at the tip (736 at the base); CI runs 48987568946 / 48987568837 / 48987568812
  green on d3cf1b8; each new CI check seen red once (10be092, c27b7a1). Not re-run by the
  reviewer.
- Reviewer ran only focused things: the phase's 24 tests (`release_check`, `draft_release`,
  `crate_published`, `install_check_release`, `install_check_unknown`,
  `readme_installs`), two mutations, a packaging scenario, and read-only `gh api` lookups
  of the action pins.

## Checklist
- [x] Delivers what the phase file asks for (tasks 1–7; task 8 waits for this review)
- [x] TDD compliance: every script behaviour has a test; a mutation of
      `crate-published.sh` (version match without its closing quote) is caught by
      `crate_published_reads_the_versions_from_the_index`
- [x] Matches SPEC.md (the only spec mention, §14's `vinex 0.1.0-alpha.1`, agrees)
- [ ] Edge cases: S1 (asset swaps), S2 (alpha.1's two sources)
- [ ] Errors: S3 (recovery for a red check)
- [x] No panics on user input; no unbounded paths (shell scripts, bounded loops over 18 files)

## Findings

### S1 (should-fix): `verify-attestations` doesn't tie an asset to its name or to the tag's commit, so the draft swap §5.3 says is detected passes every check

**Where:** `.github/workflows/publish.yml` `verify-attestations` (lines 107–123);
`scripts/draft-release.sh` step 4; design §5.3 ("replace an asset of the real draft …
detected after publishing by `verify-release`: a binary from elsewhere fails `vinex
--version` = `<version>` or the attestation check (case 27)").

`gh attestation verify <file>` looks the attestation up **by the file's digest**. It
checks neither the subject name nor the source commit (no `--source-digest`). Nothing in
`publish.yml` reads `sha256.sum` or the `.sha256` files, and the PowerShell installer
checks no checksum. So any file attested by *any* `release.yml` run on `main` passes,
under any name.

**Scenario 1 (wrong architecture):**
1. Between `draft-release` and the human's publish, a job with `contents: write` (§5.3's
   accepted actor) replaces the draft's `vinex-aarch64-pc-windows-msvc.zip` with the same
   draft's `vinex-x86_64-pc-windows-msvc.zip` bytes, under the arm64 name. The `.sha256`
   files stay as they are.
2. The human publishes. The checks then run:
   - `verify-attestations`: the bytes are attested by this very run, so it passes;
   - `verify-release (windows-11-arm)`: Windows 11 on arm64 runs the x64 `vinex.exe`
     under emulation, so `vinex 0.1.0-alpha.N` and `2` print and it passes;
   - the manifest's `app_version` check passes.
3. `crates-io` gets approved. arm64 Windows users install an x64 binary.

**Expected:** a red check.

**Scenario 2 (another build of the same version):**
1. The human dispatches alpha.2, deletes the draft after spotting a bug (the recovery
   allows that), fixes the bug on `main` without bumping the version, and dispatches
   again. Two attested builds of `0.1.0-alpha.2` now exist, from commits C1 and C2.
2. Swapping C1's Windows zip into C2's draft passes all three checks, the same way:
   - its attestation is valid (`release.yml` on `main`);
   - `--version` matches;
   - the PowerShell installer checks nothing.
3. The published alpha.2 ships the code with the bug on Windows.
4. A user who checks by hand with the README's `gh attestation verify … --source-ref
   refs/heads/main` passes too.

**Fix:**
- In `verify-attestations`:
  - `sha256sum -c sha256.sum`, which binds the seven archives' names to their digests
    (`sha256.sum` is itself attested). Also compare each `<f>.sha256` with `<f>`.
  - Pass `--source-digest "$(git rev-parse "refs/tags/$TAG^{commit}")"` to every
    `gh attestation verify` (gh 2.76 has the flag), so each asset comes from the tag's
    commit.
- In `draft-release.sh`, pass `--source-digest "$sha"` the same way.
- Update §5.3's claim to match.

### S2 (should-fix): nothing ensures the crates.io alpha.1 (H6) and the GitHub release alpha.1 (H7) are the same commit

**Where:** H6 step 2 and H7 step 1 (Handover, CONTRIBUTING "The first crates.io version"
and "Making the release"); `publish.yml` `publish-crates` (skip path) and `verify-crate`.

**Scenario:**
1. H6 publishes `vinex 0.1.0-alpha.1` from `<merge commit>` M.
2. Before H7, another pull request merges to `main` (a fix, or the docs pull request
   Task 11 mentions). `Cargo.toml` still says `0.1.0-alpha.1`: design N10 keeps the
   version until the next release pull request.
3. H7 step 1 dispatches `release.yml` "on `main`": it builds and tags commit M′ ≠ M.
4. Nothing notices:
   - `publish-crates` sees alpha.1 on crates.io and skips;
   - `verify-crate` checks only that `--version` prints `vinex 0.1.0-alpha.1`.
5. Result: two different programs, both calling themselves `0.1.0-alpha.1`, on the two
   channels, permanently (crates.io can't replace a version; the tag name can't be
   reused).

**Expected:** H7 refuses, or the human is told to check first.

**Fix:**
- H7 step 1: dispatch only while `main`'s head is still the H6 commit
  (`git ls-remote origin refs/heads/main`).
- And/or `verify-crate` compares the published crate's `.cargo_vcs_info.json` `git.sha1`
  (cargo writes it into every package) with `git rev-parse "refs/tags/$TAG^{commit}"`.
  That also guards later versions.

### S3 (should-fix): the recovery treats any red check as a broken release, and says nothing about a red `verify-attestations` or `verify-unknown-version`

**Where:** Handover H7 "Recovery"; CONTRIBUTING "Recovery".

None of `publish.yml`'s jobs has ever run (by design: their first run is H7, on the real
release). The recovery has only one branch for a red check: "A red `verify-release`: …
Delete the release … **For alpha.1, also `cargo yank`** … release the next alpha".

**Scenario:**
1. At H7, `verify-release (macos-15-intel)` fails on a runner-image or queue problem, or
   `verify-attestations` fails on a bug in its own shell (the first time it runs).
2. Following the procedure as written, the human deletes a good, immutable release
   (whose tag name can then never be reused) and yanks alpha.1 from crates.io. The
   version is burnt, though nothing was wrong with it.
3. A red `verify-attestations` or `verify-unknown-version` isn't covered at all. The
   latter checks a 404 for `v0.1.0-alpha.99` and says nothing about this release, yet it
   also blocks `publish-crates`.

**Expected:** read the failure first, and treat a red check as two cases:
- the release is wrong (wrong bytes or version, a failed attestation): the current
  recovery;
- the check or the runner is wrong: "Re-run failed jobs", or fix the workflow on `main`
  and dispatch `publish.yml` with the tag. The release stays and nothing is yanked.

**Fix:** add that split to both copies of the recovery, and name all four verify jobs.

### N1 (nit): `publish.yml`'s concurrency comment "none is cancelled" is false

**Where:** `publish.yml:24–27`.

**Scenario:**
1. Run A (`release: published`) sits in progress, waiting for the `crates-io` approval.
2. The human dispatches `publish.yml` for the same tag twice: B, then C.
3. GitHub cancels pending B when C queues: a group holds one running and one pending run.

**Effect:** harmless, but the comment promises otherwise. **Fix:** reword.

### N2 (nit): two `release.yml` dispatches can race to two drafts of one tag

**Where:** `release.yml` concurrency (each dispatch is its own group `run-<id>`);
`draft-release.sh`, between `gh release view` and `gh release create`.

**Scenario:**
1. `gh workflow run release.yml --ref main` runs twice (a double click, or a retry); both
   runs reach `draft-release` close together.
2. Both see "release not found", and both create a draft `v0.1.0-alpha.1`.
3. Each run's `gh release download <tag>` resolves to whichever draft gh finds first. One
   run then reports `digest mismatch` against the other's draft, and the human has two
   drafts of one tag.

**Fix:** dispatches share one concurrency group (`release-dispatch`, not cancelled).

### N3 (nit): `publish-crates` never checks that `Cargo.toml` at the tag says `$VERSION` before `cargo publish`

**Where:** `publish.yml` `publish-crates`.

Today it holds only indirectly: the draft targets the run's commit, and
`verify-attestations` compares the manifest's `app_version`. That indirect path has the
S1 gap.

**Scenario:** a release on tag `v0.1.0-alpha.3` whose commit has `version =
"0.1.0-alpha.4"`, with alpha.3's attested assets attached (possible because of S1).
- `crate-published.sh vinex 0.1.0-alpha.3` → 1;
- `cargo publish` uploads **0.1.0-alpha.4** under the alpha.3 release.

**Fix:** compare `cargo metadata --no-deps` with `$VERSION` before publishing.

### N4 (nit): README "Verifying a download" uses `sha256sum -c`, which macOS doesn't have

**Where:** README.md, "Verifying a download".

**Scenario:** on macOS, `sha256sum -c vinex-aarch64-apple-darwin.tar.gz.sha256` →
`command not found`.

**Fix:** add `shasum -a 256 -c …`. dist's `<hash> *<name>` format works with both.

### N5 (nit): from H5 until H7 the README on `main` installs a release that doesn't exist yet

**Where:** README.md, Install.

**Scenario:** after the squash-merge and before H7, a visitor runs the README's pipe
form. It exits 0 and installs nothing (the README's own caveat). The other forms exit 22.

**Fix:** H5→H7 should be short, or the Install section says the alpha is "being
released". Note it in the PR description.

### N6 (nit): CONTRIBUTING says the ruleset covers `v*` tags; D15 and H3 say all tags

**Where:** CONTRIBUTING.md "Releasing", first paragraph: "a tag ruleset lets only the
repository admin create `v*` tags".

**Effect:** a reader may assume that a non-`v` tag can be created by a workflow.

**Fix:** "any tag".

### N7 (nit): `draft-release.sh`'s header names only "2 on a usage error"

**Where:** `scripts/draft-release.sh:15`.

**Scenario:** `gh release view` fails with HTTP 502 → exit 2, which isn't a usage error
(the deviation 4 path, tested by
`draft_release_stops_when_github_cannot_say_whether_the_release_exists`).

**Fix:** document both meanings of 2.

### N8 (nit): `release-scripts` reaches crates.io on every pull request, and H5 makes it required

**Where:** `release.yml` `release-scripts`; H5 step 1.

**Scenario:** an outage of `index.crates.io` → `crate-published.sh serde 1.0.0` exits 2
→ the required check is red → no pull request can merge. This is N5's network concern
(design review) in a new form.

**Fix:** the phase file asks for the job on pull requests. Consider not listing it as
required, or retrying once.

### N9 (nit): task 6 touched six files

**Where:** deviation 5; phases.md rule 1.

Rule 1 allows an exception only for a type change that can't compile in fewer files.
Adding `tests/release_files.rs` made task 6 six files. It is recorded, and harmless.

### Deviations (Handover) judged
1. `tag` job: fine. It validates with `grep -Eqx` plus a one-line check, and hands the
   tag to the other jobs through `env:`, never interpolated into shell. Injection through
   `inputs.tag` is closed.
2. `gh workflow view` only after merge: fine. Moved to H5 step 4.
3. Cases 26 and 28 on every pull request: **accepted. The claim holds.**
   - `install-check.yml` passes `--github-base "$url/gh"`, so `fetch()` builds the curl
     URL on the 127.0.0.1 server.
   - `released()` runs under `env -i` with only `HOME`, `PATH`, `SHELL` and
     `VINEX_INSTALLER_GITHUB_BASE_URL` (the local base).
   - Case 28 never reaches the installer: curl gets the local 404.
   - No request goes to github.com. Only `publish.yml`'s `verify-unknown-version` uses
     the real host.
   - N5's reason (network dependence) doesn't apply. What it adds on pull requests is
     mostly a check of curl's behaviour, but it is cheap.
4. Stricter scripts: fine, each with its test (N7 for the header).
5. Six files: N9.
6. `verify-crate` reads `rust-toolchain.toml`: fine (`channel = "1.100.1"`; an empty
   match fails under `set -e`).
7. Windows re-recorded, and macOS worsts on one `BENCH_REF` basis: fine.
8. `cargo-deny` uncached on release runs: fine.

### Tried and held (no finding)
- **Packaging:**
  - With an ignored `src/__pycache__/x.pyc`, `src/.DS_Store` and `src/notes.txt` present,
    `cargo package --list --locked` refuses all three as uncommitted. H6 can't ship
    stray files from the human's checkout.
  - Nothing under `src/` includes a file outside the package except `SPEC.md`, in
    `#[cfg(test)]` code.
  - The `package` grep covers `.claude/`.
- **Pins:** `actions/attest-build-provenance` v4.2.2 `4d10147…`,
  `rust-lang/crates-io-auth-action` v1.0.6 `3268eb4…` and `actions/checkout` v7.0.1
  `3d3c42e…` match the upstream tags (read-only `gh api …/tags`). v4.2.2's
  `create-storage-record` needs `push-to-registry`, so no extra permission is missing.
- **Who can reach what:**
  - Fork pull requests: `draft-release` is gated on `workflow_dispatch` and on main; a
    fork's token is read-only and gets no `id-token`.
  - `publish.yml` has no `pull_request` trigger. A dispatch from a branch can't enter
    `crates-io`: its deployment refs are `main` and `v*`.
  - Every checkout sets `persist-credentials: false`. The top-level `permissions: {}`
    holds, each job has least privilege, and `publish.yml` has no `secrets`.
- **Versions:** `cargo metadata --no-deps` lists only `vinex 0.1.0-alpha.1`. `fuzz/` is
  its own workspace, so `packages[0]` in `release-check` is right.
- **Version consistency:** `0.1.0-alpha.1` matches across:
  - `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md`;
  - the README's four pinned lines and its `VINEX_UNMANAGED_INSTALL` line;
  - SPEC §14 and the installer URLs.
- **`crate-published.sh`:**
  - A prefix version (`0.1.0-alpha` against `0.1.0-alpha.1`) isn't matched, and the
    mutation test shows that is pinned.
  - A redirect, or any status but 200 and 404, gives 2.
  - A curl failure gives 2.
- **`draft-release.sh`:**
  - Verifying the local files instead of the downloaded ones survives the tests, but it
    is an equivalent mutant: digests are compared first. Not a finding.
- **Perf:**
  - The run lists in `perf.py` give exactly 20 musl, 20 macOS and 17 Windows jobs, with
    48924275738 and 48934115975 left out.
  - Each limit is min(3×median, 1.5×worst), floored at 1 s and capped by the roadmap
    ceiling, as the docstring says.
  - The loosened musl limits come from higher medians (findneedle 0.86 → 1.69 s).
    `src/` hasn't changed since the phase 2 baseline (`git diff babe91a..HEAD -- src` is
    empty), so the rise is runner noise, not an absorbed regression.

## Verdict

**CHANGES REQUESTED:** no blockers, three should-fix (S1–S3), nine nits.

## Resolution

Fixed without a re-review (no blockers). The fix commits' gate and evidence are in the
phase file's Handover, "Review fixes".

- **S1, fixed in `bd40aa3`.**
  - New `scripts/verify-assets.sh`, now publish.yml's `verify-attestations`. It checks:
    - the 18 files, exactly;
    - `sha256sum -c sha256.sum` (`shasum -a 256 -c` where there's no `sha256sum`);
    - each `<f>.sha256` names `<f>` and gives its digest;
    - every `gh attestation verify` with `--source-digest <tag commit>`, the tag
      fetched and `git rev-parse "refs/tags/$TAG^{commit}"`;
    - the manifest's version.
  - `draft-release.sh` passes `--source-digest "$sha"`.
  - Tests:
    - `verify_assets_fails_on_an_attested_asset_under_another_name` is scenario 1, the
      x64 Windows zip as the arm64 one, with a valid attestation;
    - `verify_assets_fails_on_a_checksum_file_for_another_archive`;
    - the flag is in `ATTESTATION_FLAGS`, which the draft-release and verify-assets
      tests both assert.
  - Scenario 2 (another build of the version) fails in gh itself through
    `--source-digest`; the tests assert the flag is passed.
  - Also run on the real `dist` artifact, as is and with scenario 1's swap.
  - Design §5.3 updated in the docs commit that records this resolution.
- **S2, fixed in `bd40aa3` and `5491c00`.**
  - New `scripts/crate-commit.sh <name> <version>` prints the `git.sha1` of the
    published package's `.cargo_vcs_info.json`. It exits 1 when there is none or the
    package is dirty, and 2 when the package can't be downloaded. Two tests.
  - `verify-crate` compares it with the tag's commit.
  - `release-check` refuses to release a version already on crates.io from another
    commit, so the dispatch fails before any draft.
  - H7 step 1, in CONTRIBUTING and the phase file: compare
    `crate-commit.sh vinex 0.1.0-alpha.1` with `git ls-remote … refs/heads/main` before
    dispatching.
  - `release-scripts` runs `crate-commit.sh` against crates.io (`serde 1.0.219` →
    `49d098de…`).
- **S3, fixed in `5491c00`, and in the phase file's task 11 and Handover.**
  - The recovery names all four verify jobs and says to read the log first.
  - **The release is wrong:** what was written before, plus a crate from another
    commit.
  - **The check is wrong:** a runner or network failure, a bug in a job's first run,
    and a red `verify-unknown-version` always.
    - Keep the release and yank nothing.
    - Re-run the failed jobs, or fix on `main` and dispatch `publish.yml` with the tag.
  - The design's H7 row points to it.
- **N1, fixed in `bd40aa3`.** The comment says a run in progress is never cancelled,
  and a waiting dispatch can be replaced by a newer one.
- **N2, fixed in `bd40aa3`.** Dispatches share the group `release-dispatch`, which is
  not cancelled, so one release run goes at a time.
- **N3, fixed in `bd40aa3`.** `publish-crates` compares `cargo metadata --no-deps` at
  the tag with `$VERSION` before anything else.
- **N4, fixed in `5491c00`.** The README adds `shasum -a 256 -c …` for macOS. It was
  run on the real artifact: `OK`. dist's trailing empty line only makes shasum warn,
  and the exit stays 0.
- **N5, kept (recorded).**
  - H5 → H6 → H7 are the human's consecutive steps, and H5 step 4 now says to go
    straight on.
  - Task 8's PR description will say so.
  - Changing the README to "being released" would need another pull request after H7.
- **N6, fixed in `5491c00`.** "a ruleset on all tags lets only the repository admin
  create, update or delete any tag", as in D15 and H3.
- **N7, fixed in `bd40aa3`.** The header gives both meanings of exit 2.
- **N8, kept on the network (recorded); `release-scripts` taken off H5's required
  checks.**
  - Its point is that crates.io's real index paths and package layout are still what
    the scripts read, which a local server can't show.
  - The scripts' logic is tested offline in `gates`, which are required.
  - The job's comment says why.
- **N9, recorded** in task 6 of the phase file and in deviation 5.

