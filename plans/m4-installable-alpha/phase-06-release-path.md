# Phase 6: The release path and `0.1.0-alpha.1`

## Context

Milestone M4, "Installable alpha" (roadmap `plans/roadmap-0.1.md`), makes vinex
installable with one command on six targets from a GitHub Release, and on crates.io.
Nothing is tested by publishing. The signed-off design is `plans/m4-installable-alpha.md`
(2026-12-11). Phases 1–5 delivered, on `feat/installable-alpha` with a draft pull
request:
- `.github/workflows/release.yml` (`build` ×6, `global`, `install-check`, `perf` ×3),
  running on `pull_request` and `push` to `main`;
- the reusable `install-check.yml`, with `scripts/install-check.sh` and
  `scripts/install-check.ps1`;
- `ci.yml` (gates, fuzz, `dco`) and `deny.yml` (`deny`, `advisories`, `notices`);
- `scripts/archive-check.sh` and `scripts/dco-check.sh`, tested in `tests/scripts.rs`;
- licences, notices, `CHANGELOG.md` (`## [Unreleased]`), `CONTRIBUTING.md`,
  `SECURITY.md`.

Phase 6 builds the **release path** and prepares the first alpha. The flow (design D3 (a),
D15 (a)):
1. **The human** dispatches `release.yml` on `main`.
2. The run builds and checks the six targets, as on every pull request, and runs
   `release-check`.
3. `draft-release` attests the 18 files and creates a **draft** release targeting the
   run's commit. It re-downloads the draft's assets, compares digests, verifies
   attestations, and prints the draft's URL and digests in the run summary. A draft
   creates no tag.
4. **The human** publishes that draft. The tag `v<version>` is created then, by the
   human: a ruleset lets no workflow token create tags. Immutable releases lock it.
5. Publishing fires `release: published`, which starts `publish.yml`:
   - `verify-release` runs the real one-liners on six clean runners, verifies the 18
     attestations, and records the unknown-version behaviour;
   - `publish-crates` waits in environment `crates-io` for **the human's** approval, and
     publishes through crates.io trusted publishing (OIDC). It skips a version already
     on crates.io;
   - `verify-crate` runs `cargo install vinex --version <v> --locked` on a clean runner.

The phase ends at the human gates H5 (merge), H6 (the first crates.io publish, by hand)
and H7 (the release). **Agents stop there.**

**Depends on:** phases 3, 4 and 5.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD: every script behaviour is one test,
  seen failing first.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, configured
  identity, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never bare
  `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`: a
  `set -euo pipefail` script, output to a log, steps chained with `&&`:
  `cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all --
  --check && cargo run -q -- calc --check SPEC.md && cargo clippy --all-targets --target
  x86_64-pc-windows-msvc -- -D warnings`. Check the phase with
  `git rebase --exec '<gate>' <phase base>`.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release (or a draft), create a crates.io token, or hold any publishing credential. The
  release jobs' first real run is the human's, at H7. Everything before it is tested
  offline, with stubs and local servers.
- Workflow rules:
  - `permissions: {}` at the top; each job lists only what the table below gives it;
  - no `secrets:` other than the job's own token; no `secrets: inherit`;
  - `persist-credentials: false`;
  - actions pinned by SHA. Resolve new actions' SHAs from their latest release tag
    (`gh api repos/<owner>/<repo>/releases/latest`, then `…/git/ref/tags/<tag>`):
    `actions/attest-build-provenance`, `rust-lang/crates-io-auth-action`,
    `actions/download-artifact`.

## Reference material (inline)

### The 18 release files

```
dist-manifest.json
sha256.sum
source.tar.gz
source.tar.gz.sha256
vinex-installer.ps1
vinex-installer.sh
vinex-aarch64-apple-darwin.tar.gz          vinex-aarch64-apple-darwin.tar.gz.sha256
vinex-x86_64-apple-darwin.tar.gz           vinex-x86_64-apple-darwin.tar.gz.sha256
vinex-aarch64-unknown-linux-musl.tar.gz    vinex-aarch64-unknown-linux-musl.tar.gz.sha256
vinex-x86_64-unknown-linux-musl.tar.gz     vinex-x86_64-unknown-linux-musl.tar.gz.sha256
vinex-aarch64-pc-windows-msvc.zip          vinex-aarch64-pc-windows-msvc.zip.sha256
vinex-x86_64-pc-windows-msvc.zip           vinex-x86_64-pc-windows-msvc.zip.sha256
```

`dist-manifest.json` (written by `global` from `dist build --artifacts=global
--output-format=json`) has these fields:
- `announcement_tag` (`v0.1.0-alpha.1`);
- `announcement_title` (`0.1.0-alpha.1 - <date>`, from the changelog heading);
- `announcement_is_prerelease` (`true` for an alpha);
- `announcement_github_body` (the changelog section, then dist's install tables);
- `releases[0].app_version` (`0.1.0-alpha.1`).

### Jobs added

`release.yml` (`workflow_dispatch` added to its triggers):

| Job | Needs | Runs on | Events | Permissions | What it does |
|-----|-------|---------|--------|-------------|--------------|
| `release-check` | — | `ubuntu-latest` | dispatch | `contents: read` | `scripts/release-check.sh`; `cargo deny --locked check advisories` |
| `draft-release` | `build`, `global`, `install-check`, `perf`, `release-check` | `ubuntu-latest` | dispatch on `main` (`if: github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'`) | `contents: write`, `id-token: write`, `attestations: write` | download artifact `dist`; `actions/attest-build-provenance` over the 18 files; `scripts/draft-release.sh` |
| `release-scripts` | — | `ubuntu-latest` | `pull_request`, `push` | `contents: read` | case 23's network cases |

`publish.yml` (new). It is triggered on `release: types: [published]` and on
`workflow_dispatch` with input `tag` (to re-run the checks). The tag is
`github.event.release.tag_name` or `inputs.tag`, and must match
`^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$`; the version is the tag without `v`.

| Job | Needs | Runs on | Permissions | What it does |
|-----|-------|---------|-------------|--------------|
| `verify-release` (×6) | — | `ubuntu-22.04`, `ubuntu-22.04-arm`, `macos-15`, `macos-15-intel`, `windows-2022`, `windows-11-arm` | `contents: read` | case 26 |
| `verify-attestations` | — | `ubuntu-latest` | `contents: read`, `attestations: read` | case 27 |
| `verify-unknown-version` | — | `ubuntu-latest` | `contents: read` | case 28 |
| `publish-crates` | the three above | `ubuntu-latest`, **`environment: crates-io`** | `contents: read`, `id-token: write` | check out the tag; `scripts/crate-published.sh vinex <v>`: 0 → skip; 1 → `rust-lang/crates-io-auth-action` (OIDC) and `cargo publish --locked`; 2 → fail |
| `verify-crate` | `publish-crates` | `ubuntu-latest`, no cache | `contents: read` | case 29 |

The `crates-io` environment (configured by the human in H3): the human is the required
reviewer, administrators can't bypass it, deployment refs are `main` and tags `v*`, and
it has no secrets. crates.io's trusted publisher (H6) names workflow `publish.yml` and
environment `crates-io`.

### E2E cases added in this phase

| # | Where | Input | Expected |
|---|-------|-------|----------|
| 22 | `tests/scripts.rs` → `scripts/release-check.sh --ref <ref> --version <v> --changelog <file> --remote <git-url>` | fixtures: a changelog with `## [0.1.0-alpha.1] - …` and no tag; the section missing; the tag present on the remote (a fixture bare repository); `--ref refs/heads/feature` | prints `release-check: ok v0.1.0-alpha.1` and exits 0; then exit 1 with, respectively, `no CHANGELOG section for 0.1.0-alpha.1`, `tag v0.1.0-alpha.1 already exists`, `releases run on main only` |
| 23 | `scripts/crate-published.sh <name> <version> [<index-base>]` (default `https://index.crates.io`; the sparse-index path is `1/<n>`, `2/<n>`, `3/<c>/<n>` or `<ab>/<cd>/<name>`). Offline cases in `tests/scripts.rs`, network cases in `release-scripts` | `serde 1.0.0`; `serde 999.0.0`; the index base `http://127.0.0.1:9` (unreachable) | exit 0 (published); exit 1 (not published); exit 2 with the error on stderr. An error never means "not published" |
| 24 | CI job `package` in `ci.yml` | `cargo publish --dry-run --locked`; `cargo package --list --locked` | exit 0; the list has no path under `tests/`, `plans/`, `reviews/`, `fuzz/`, `scripts/`, `examples/`, `schema/`, `.github/`, and no `SPEC.md` |
| 26 | `publish.yml` `verify-release`, at H7 | the README's one-liner for `<tag>` (sh: download, then `sh`; Windows: `powershell -ExecutionPolicy Bypass -c "irm … \| iex"`), in a scratch `HOME` (Windows: `XDG_BIN_HOME` and `LOCALAPPDATA` scratch) | `vinex <version>`, and `vinex eval "1 + 1"` → `2`, on each of the six runners |
| 27 | `verify-attestations`, at H7 | `gh release download <tag>`; `gh attestation verify <f> --repo vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` for each of the 18; the manifest's `releases[0].app_version` | 18 × exit 0; `<version>` |
| 28 | `verify-unknown-version`, at H7 | the pipe form with `v0.1.0-alpha.99`, with and without `set -o pipefail` | exit 22 and exit 0; stderr has `curl: (22) The requested URL returned error: 404`; nothing installed either way |
| 29 | `verify-crate`, after `publish-crates` | the pinned toolchain (`rustup toolchain install 1.100.1 --profile minimal`), then `cargo +1.100.1 install vinex --version <version> --locked --root <scratch>` and `<scratch>/bin/vinex --version` | exit 0; `vinex <version>` |

## Tasks

### Task 1: `release-check` (case 22)

**Files:**
- `scripts/release-check.sh` (new)
- `tests/scripts.rs` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
- Write the script one behaviour at a time: ok, then the missing section, the existing
  tag, and the wrong ref.
- Add `workflow_dispatch` (no inputs) to `release.yml`, and the `release-check` job
  with `--ref "$GITHUB_REF"`, the version from `cargo metadata --no-deps`, and
  `--remote https://github.com/vinexhq/vinex.git`.

**Acceptance criteria:**
- [x] `cargo nextest run release_check` passes: four tests, each seen failing first.
- [x] The PR run lists `release-check` and `draft-release` as **skipped**.
- [x] The gate passes.

### Task 2: `draft-release`

**Files:**
- `scripts/draft-release.sh` (new)
- `tests/scripts.rs` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
`sh scripts/draft-release.sh --dir <dist-dir> --sha <commit> --repo vinexhq/vinex
--summary <file>`, which:
1. reads the tag, title, prerelease flag and body from `<dist-dir>/dist-manifest.json`
   (with `python3 -I`);
2. checks that `<dist-dir>` holds exactly the 18 files, else `missing asset <f>` /
   `unexpected asset <f>` and exit 1, before calling GitHub;
3. fails with `release <tag> already exists` if `gh release view <tag>` succeeds;
4. runs `gh release create <tag> --draft [--prerelease] --target <commit> --title
   <title> --notes-file <body> <18 files>`;
5. runs `gh release download <tag> --dir <tmp>` and compares each SHA-256 with the
   local file: `digest mismatch <f>`, exit 1;
6. runs `gh attestation verify` on each (the case-27 flags): `attestation failed <f>`,
   exit 1;
7. appends the draft's URL (`gh release view <tag> --json url`) and the 18
   `<sha256>  <file>` lines to `<summary>`.

After step 4, a failure leaves the draft for the human to delete. The script never
deletes or publishes.

Tests use a **stub `gh`** first on `PATH`: a shell script that logs its arguments and
behaves according to environment variables (the release exists; a corrupted download;
an attestation failure). Fixture: 18 small files and a manifest. One test per behaviour:
1. success: the calls happen in order, and the summary has a URL and 18 digests;
2. missing asset: no `gh` call;
3. existing release: no `create`;
4. digest mismatch;
5. attestation failure;
6. `--prerelease` passed only when the manifest says so;
7. `--draft` always passed, and no call that publishes (`gh release edit … --draft=false`
   never appears).

The job runs `actions/attest-build-provenance` with `subject-path` listing the 18
files, then the script with `GH_TOKEN: ${{ github.token }}` and
`--summary "$GITHUB_STEP_SUMMARY"`.

**Acceptance criteria:**
- [x] `cargo nextest run draft_release` passes: seven tests, each seen failing first.
- [x] The PR run still lists `draft-release` as skipped.
- [x] The gate passes.

### Task 3: `crate-published` (case 23)

**Files:**
- `scripts/crate-published.sh` (new)
- `tests/scripts.rs` (modified)
- `.github/workflows/release.yml` (modified: job `release-scripts`)

**What to implement:** the script (`curl -sSf`; exit 2 on any curl failure other than an
HTTP 404 for the crate file, which means "no such crate": exit 1). The offline tests:
- the unreachable index → exit 2;
- a local fixture index served by `python3 -I -m http.server`, holding a `se/rd/serde`
  file with `{"name":"serde","vers":"1.0.0",…}` lines → 0 for `1.0.0` and 1 for
  `999.0.0`;
- the path rule, for 1-, 2-, 3- and 4-letter names.

`release-scripts` runs the two real crates.io cases.

**Acceptance criteria:**
- [x] `cargo nextest run crate_published` passes; each test seen failing first.
- [x] The PR run's `release-scripts` prints exit 0 for `serde 1.0.0` and exit 1 for
      `serde 999.0.0`.
- [x] The gate passes.

### Task 4: `publish.yml` and the release mode of the install checks

**Files:**
- `.github/workflows/publish.yml` (new)
- `scripts/install-check.sh` (modified)
- `scripts/install-check.ps1` (modified)

**What to implement:**
- `install-check.sh release --tag <tag> --version <v>`: case 26 with the README's exact
  sh one-liner, in a scratch `HOME`. Then `unknown-version --tag <tag>`: case 28.
- `install-check.ps1 release -Tag <tag> -Version <v>`: case 26 under `powershell.exe`.
- The release URL base is `https://github.com`. For a local test, `--github-base <url>`
  replaces it, and also sets `VINEX_INSTALLER_GITHUB_BASE_URL` (both default to
  GitHub).
- `publish.yml` as in the table above.

**Acceptance criteria:**
- [x] Locally, with the host target's local build, serve the tree
      `<root>/vinexhq/vinex/releases/download/v<version>/` with `python3 -I -m
      http.server` and run `install-check.sh release --github-base http://127.0.0.1:<port>`.
      It prints `ok 26`; a wrong `--version` prints `FAIL 26`. Record both.
- [ ] After push, `gh workflow view publish.yml` shows the workflow parsed. It has no run
      until H7.
      _Not possible before merge (HTTP 404: GitHub lists a workflow from the default
      branch); checked with `actionlint`, moved to H5 step 4. Handover, deviation 2._
- [x] `grep -n 'secrets' .github/workflows/publish.yml` matches nothing.
- [x] The gate passes.

### Task 5: The crate package (design D6, case 24)

**Files:**
- `Cargo.toml` (modified)
- `.github/workflows/ci.yml` (modified)

**What to implement:**
- Remove `publish = false` and `[package.metadata.dist]` (no longer needed once the crate
  is publishable).
- Add `include = ["src/**/*", "Cargo.toml", "Cargo.lock", "README.md", "CHANGELOG.md",
  "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt"]`. `SPEC.md` is read only
  by `#[cfg(test)]` code (`src/text.rs`), so the package builds without it.
- A `package` job in `ci.yml` runs case 24.

**Acceptance criteria:**
- [x] `cargo package --list --locked` locally prints only the included paths (list in the
      Handover).
- [x] `cargo publish --dry-run --locked` exits 0 locally and in the PR's `package` job.
- [x] `dist plan` still lists vinex.
- [x] The gate passes.

### Task 6: `0.1.0-alpha.1`, the README's Install section, CONTRIBUTING's "Releasing"

_Implemented in six files, one over rule 1's limit: `tests/release_files.rs` gained the
test that pins the README's install lines to `Cargo.toml`'s version (review N9). Not a
type change; recorded as a deviation (Handover, 5)._

**Files:**
- `Cargo.toml` (modified: `version = "0.1.0-alpha.1"`)
- `Cargo.lock` (modified)
- `CHANGELOG.md` (modified: `## [Unreleased]` becomes `## [0.1.0-alpha.1] - <today>`,
  above a new empty `## [Unreleased]`)
- `README.md` (modified)
- `CONTRIBUTING.md` (modified)

**What to implement:**

README: "Build" becomes **Install**, then Build. Install shows, for `v0.1.0-alpha.1`:
- the download-then-run form first:
  `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/vinex-installer.sh -o vinex-installer.sh && sh vinex-installer.sh`;
- then the `| sh` form, with the caveat that it exits 0 when the tag doesn't exist;
- the Windows one-liner, as the way to install on Windows, and that Git Bash and MSYS2
  aren't supported (the sh installer would install there; human decision on M4 phase 3
  review S2, design §12 V1);
- `VINEX_UNMANAGED_INSTALL=<dir>` for agents and CI;
- the variables table:
  - `VINEX_INSTALL_DIR`, `CARGO_DIST_FORCE_INSTALL_DIR`;
  - `VINEX_UNMANAGED_INSTALL`;
  - `VINEX_NO_MODIFY_PATH`, `INSTALLER_NO_MODIFY_PATH`;
  - `XDG_BIN_HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`;
  - `VINEX_DOWNLOAD_URL`, `INSTALLER_DOWNLOAD_URL` (generic: another dist-built tool's
    value also redirects vinex);
  - `VINEX_INSTALLER_GITHUB_BASE_URL`, `VINEX_INSTALLER_GHE_BASE_URL` (another GitHub
    host; the release path `/vinexhq/vinex/releases/download/<tag>` is appended);
  - `VINEX_GITHUB_TOKEN` (sent to whatever download URL is in use);
  - `HTTPS_PROXY`, `ALL_PROXY`;
- what the installer writes (the seven files in an empty `HOME`, and the rc-file rules);
- uninstalling (the binary, `~/.config/vinex/` or `%LOCALAPPDATA%\vinex\`, the
  `. "$HOME/.config/vinex/env.sh"` lines, the fish `conf.d` file, or the Windows user
  `Path` entry);
- manual verification with the `gh attestation verify … --source-ref refs/heads/main`
  command;
- `cargo install vinex --version 0.1.0-alpha.1 --locked`;
- that alphas are pinned by tag (`releases/latest` never serves a prerelease);
- "Prototype status" names the alpha.

CONTRIBUTING's "Releasing" is the human's procedure, the H6 and H7 steps below
verbatim, including the recovery.

**Acceptance criteria:**
- [x] `cargo run -q -- --version` prints `vinex 0.1.0-alpha.1`.
- [x] In a scratch clone, `dist plan --tag v0.1.0-alpha.1` exits 0, with the title
      `0.1.0-alpha.1 - <today>`.
- [x] `sh scripts/release-check.sh --ref refs/heads/main --version 0.1.0-alpha.1
      --changelog CHANGELOG.md --remote https://github.com/vinexhq/vinex.git` prints
      `release-check: ok v0.1.0-alpha.1`.
- [x] The gate passes (the README is read by tests in `tests/contract.rs` and
      `tests/text.rs`).

### Task 7: Refresh the musl and macOS perf limits from the release runs

**Files:**
- `scripts/perf.py` (modified)

**What to implement:** phase 2 recorded `OBSERVED["x86_64-unknown-linux-musl"]`,
`OBSERVED["aarch64-apple-darwin"]` and `BENCH_REF["aarch64-apple-darwin"]` from only
three `release.yml` perf jobs (runs 48923614809, 48924275738, 48924921023), widening
each worst by the spread of the earlier `ci.yml` runs (phase 2 Handover, review N5).
Before H5, re-record them as `perf.py`'s docstring says, from the `release.yml` perf jobs
accumulated on this branch since then (up to the last ~20): for each case the median and the worst (on macOS the worst of time / the speed applied, at
least 1), and `BENCH_REF` as the median of benchmark / the cases' speed. Replace the
comment above `OBSERVED` with the runs used. Leave the Windows entries to phase 3's
record, unless they also come from `release.yml` by then.

**Acceptance criteria:**
- [x] The comment above `OBSERVED` names the runs used, at least 10 per target.
- [x] The PR run after the commit: both `perf` jobs green with `--enforce`; the old and new
      values in the Handover.
- [x] The gate passes.

### Task 8: Finish the feature; hand over to the human

**Files:**
- `plans/retrospectives/m4-installable-alpha.md` (new)
- `plans/m4-installable-alpha.md` (modified: any deviation recorded)
- `reviews/m4-installable-alpha/` (deleted in the last commit before merge)

**What to implement:**
1. The retrospective: what went well, what went wrong, concrete actions, and process
   changes.
2. `git fetch origin main && git rebase origin/main` (with `--signoff` if any commit
   lacks it). Gate over the whole range, push (`--force-with-lease`).
3. The PR description covers:
   - the user-visible changes (`--version` contract, installers, release assets);
   - the spec changes (§14 sentence, header licence line);
   - each phase's review findings and resolutions;
   - the E2E status (cases 1–25 green in CI; 26–29 run at H7);
   - the new tools (dist, cargo-about, cargo-deny), with the reason for each;
   - the **exact names of every required check** to add in H5 (task 9's list, plus this
     phase's new jobs), and the web-commit sign-off setting of task 9, step 2;
   - the attribution line.
4. `gh pr ready`, then `gh pr checks <n> --watch` until green.
5. Stop and tell the human the pull request is ready.

**Acceptance criteria:**
- [x] Every CI check on the pull request is green, and the PR is marked ready.
- [x] `sh scripts/dco-check.sh $(git merge-base HEAD origin/main) HEAD` exits 0.
- [x] `reviews/m4-installable-alpha/` is absent at the PR head (design D13: absent from
      `main` at every release).

### Task 9 — HUMAN GATE H5: required checks and merge (agents stop)

**Files:** none (agent).

**The human:**
1. adds the remaining required checks listed in the PR description to the `main`
   ruleset (Settings → Rules → Rulesets → the `main` ruleset → "Require status checks
   to pass"). The ruleset requires `gates (ubuntu-latest)`, `gates (macos-latest)`,
   `gates (windows-latest)` and `fuzz` today; the checks to add, by their exact names
   on the pull request (phase 5 review N4; this phase's own jobs, such as a packaging dry
   run, are added to the list by task 8):
   - `dco` (`ci.yml`; D9 is not enforced until it is required);
   - `deny` and `notices` (`deny.yml`; not `advisories`, which a new advisory would turn
     red on unrelated pull requests);
   - `build (aarch64-apple-darwin)`, `build (aarch64-pc-windows-msvc)`,
     `build (aarch64-unknown-linux-musl)`, `build (x86_64-apple-darwin)`,
     `build (x86_64-pc-windows-msvc)`, `build (x86_64-unknown-linux-musl)`, `global`;
   - `perf (aarch64-apple-darwin)`, `perf (x86_64-pc-windows-msvc)`,
     `perf (x86_64-unknown-linux-musl)`;
   - the nine `install-check (…) / run` checks:
     `install-check (macos-15, aarch64-apple-darwin) / run`,
     `install-check (macos-15-intel, x86_64-apple-darwin) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl, alpine:3) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl, debian:bookworm-slim) / run`,
     `install-check (ubuntu-22.04-arm, aarch64-unknown-linux-musl) / run`,
     `install-check (ubuntu-22.04-arm, aarch64-unknown-linux-musl, alpine:3) / run`,
     `install-check (windows-11-arm, aarch64-pc-windows-msvc) / run`,
     `install-check (windows-2022, x86_64-pc-windows-msvc) / run`;
2. turns on **"Require contributors to sign off on web-based commits"** (Settings →
   General), so a commit made in GitHub's web UI (an edit, "Commit suggestion") carries
   the `Signed-off-by` the `dco` check asks for (phase 5 review N5). The API equivalent:
   `gh api -X PATCH repos/vinexhq/vinex -F web_commit_signoff_required=true`
   (`gh api repos/vinexhq/vinex --jq .web_commit_signoff_required` → `true`). A repository
   setting: agents never change it;
3. reviews the pull request;
4. squash-merges it.

The agent does nothing until asked.

### Task 10 — HUMAN GATE H6: the first crates.io version, by hand (agents stop)

**Files:** none (agent).

**The human**, on their own machine:
1. signs in to crates.io and creates an API token (scope `publish-new`);
2. `git checkout <merge commit> && cargo publish --locked`;
3. on crates.io: vinex → Settings → Trusted Publishing → add GitHub: owner `vinexhq`,
   repository `vinex`, workflow `publish.yml`, environment `crates-io`;
4. deletes the token.

The agent never sees the token.

### Task 11 — HUMAN GATE H7: the release (agents stop)

**Files:** none (agent).

**The human:**
1. For a version already on crates.io (alpha.1, published at H6): check that `main` is
   still the commit it was packaged from. These print the same commit:
   `sh scripts/crate-commit.sh vinex 0.1.0-alpha.1` and
   `git ls-remote https://github.com/vinexhq/vinex.git refs/heads/main`. If `main` has
   moved on, don't release it as alpha.1: prepare the next alpha. (`release-check`
   refuses it too; review S2.)
2. Actions → `release.yml` → **Run workflow** on `main` (or
   `gh workflow run release.yml --ref main`).
3. When the run is green, open the draft **linked in the run summary**, check its 18
   assets against the summary's digests, and click **Publish release** (as a
   prerelease).
4. Watch `publish.yml`: `verify-release`, `verify-attestations` and
   `verify-unknown-version` (cases 26–28).
5. If they are green, approve `crates-io`. alpha.1 is skipped as already published (H6).
6. Watch `verify-crate` (case 29: installs, reports the version, and crates.io's package
   is the tag's commit).

**Recovery:**
- A red release run, or a draft not published, leaves nothing public: delete the draft.
- A red check in `publish.yml` (`verify-release`, `verify-attestations`,
  `verify-unknown-version`, `verify-crate`) blocks the crates.io publish. Read its log
  first: it says whether the release is wrong or the check is (review S3).
- **The release is wrong** (a `vinex` that reports another version or doesn't run, an
  asset that fails its checksum or attestation, the manifest's version, a crate from
  another commit):
  - Delete the release, or mark it broken in its notes (title and notes stay editable;
    after deleting the release its tag can be deleted, but the tag name can never be
    used again).
  - **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since H6
    published it; after a red `verify-crate`, `cargo yank` that version.
  - Fix, then release the next alpha. Version numbers are never reused.
- **The check is wrong** (a runner or network failure; a bug in a job running for the
  first time; a red `verify-unknown-version` always, since it checks a tag that doesn't
  exist): keep the release and yank nothing. **Re-run failed jobs**, or fix the bug on
  `main` through a pull request and dispatch `publish.yml` with the tag (Actions →
  `publish.yml` → Run workflow, tag `v<version>`). `crates-io` needs approval again; a
  version already published is skipped.

**After H7** (only if the human asks): an agent reads the `publish.yml` run
(`gh run view`), and records cases 26–29 in the retrospective through a follow-up docs
pull request.

## Phase acceptance

- [x] Cases 22–24 pass in CI; `release-check` and `draft-release` are present and
      skipped on pull requests and `main`.
- [x] `draft-release`'s logic and the release mode of the install checks are tested
      offline (tasks 2 and 4).
- [x] Gate green on every commit; every commit signed off.
- [x] Adversarial review in `reviews/m4-installable-alpha/phase-06-release-path.md`, all
      blockers and should-fix items resolved, before task 7 deletes the directory.
      Its summary goes into the PR description.
- [ ] Cases 26–29 pass at H7 (the human's run).

## Handover

**Status: tasks 1–7 done, reviewed, and the review's should-fix items and nits fixed
(`reviews/m4-installable-alpha/phase-06-release-path.md`, "Resolution"; below, "Review
fixes"). Task 8 (retrospective, rebase on `main`, PR description, `gh pr ready`,
deleting `reviews/`) is next. Tasks 9–11 are the human's (below).**

**Commits** (base `43e4c3a`, the phase 5 close; each made with `<gate> && git commit -s`,
co-authored):

| Commit | What | Gate |
|--------|------|------|
| `83ca3f9` | task 1: `scripts/release-check.sh`, five tests; `workflow_dispatch` and `release-check` in `release.yml` | PASS, 741 tests |
| `98dd904` | task 2: `scripts/draft-release.sh`, ten tests against a stub `gh`; `draft-release` | PASS, 751 tests |
| `b39f251` | task 3: `scripts/crate-published.sh`, four tests against a local index; `release-scripts` | PASS, 755 tests |
| `0adc923` | task 4: `publish.yml`; `install-check.sh release` / `unknown-version`, `install-check.ps1 release`; four tests; cases 26 and 28 in `install-check.yml` | PASS, 759 tests |
| `8593fce` | task 5: `Cargo.toml` `include`, `publish = false` and `[package.metadata.dist]` removed; `package` in `ci.yml` | PASS, 759 tests |
| `f7f9c59` | task 6: `0.1.0-alpha.1`, `CHANGELOG.md`, README Install, CONTRIBUTING Releasing; one test | PASS, 760 tests |
| `d3cf1b8` | task 7: `perf.py` `OBSERVED` and `BENCH_REF` re-recorded | PASS, 760 tests |

Gate: `/private/tmp/m4p6/gate.sh`, `set -euo pipefail`, one `&&` chain ending in `&& echo
PASS`, output to a log: `cargo nextest run`, clippy, fmt, `calc --check SPEC.md`,
`python3 -I scripts/oracle.py --check tests/builtins/`, Windows clippy. Seen failing
first (exit 1, no `PASS`, with a stub `cargo` whose `fmt` fails). Each commit was made
with `<gate> && git commit -s`; then the whole range re-run with `git rebase 43e4c3a --exec '<gate>'` (log per commit under `/private/tmp/m4p6/rebase/`): exit 0, `PASS` on all seven, test counts as in the table, commit SHAs unchanged. Test count at the tip: **760** (736 at
`43e4c3a`; 24 added). `actionlint` is clean on the four workflows; `shellcheck` on the
three new scripts and `install-check.sh`.

**Task 1.** Tests (`cargo nextest run release_check`, 5): ok; no section (an
`[Unreleased]` section, `[0.1.0-alpha.10]` and a mention in passing don't count); the tag
on a fixture bare remote; `refs/heads/feature`, `refs/heads/main-2` and a tag ref; and an
unreadable remote → exit 2, never "no tag" (an addition). The first four failed against
the missing or partial script; the fifth was written after its code and seen failing with
that branch broken. Fixtures run git through `isolated()` (no inherited `GIT_*`). Against
the real remote with the alpha: `release-check: ok v0.1.0-alpha.1`.

**Task 2.** Tests (`cargo nextest run draft_release`, 10): the seven of the phase file,
plus an error from `gh release view` other than `release not found` → exit 2 before any
create (the real `gh` 2.76.0 prints `release not found`, exit 1, for a missing release:
checked read-only on `v999.0.0`); an asset in the draft that the run didn't make →
`unexpected asset`; a manifest tag that isn't `v<app_version>` in the release tag form
(`--clobber`, `v0.1.0-alpha.2` for `0.1.0-alpha.1`, a space, no `v`) → refused before any
`gh` call. Tests 6 and 7 passed at once and were seen failing with `--prerelease` always
passed and `--draft` removed. Run by hand on the real `dist` artifact of run 48983280057
with the stub: exit 0, the 18 digests in the summary. dist infers the tag
`v0.1.0-alpha.1` and the title `0.1.0-alpha.1 - 2026-12-12` from `Cargo.toml` and the
changelog without `--tag` (checked with `dist plan` with and without it), so `build` and
`global` are unchanged.
Actions pinned (latest release tags): `actions/attest-build-provenance` v4.2.2
`4d101475d8b20a2381f78447822ac1eab6504dd8`, `rust-lang/crates-io-auth-action` v1.0.6
`3268eb413133e2960fa4ae0e963ca76380c54cd9`, `actions/download-artifact` v8.0.2
`9000827ccba6bdab643e8b6fd33ac0654aef8333` (the pin already in use). All three tags are
commits, not annotated tags.

**Task 3.** Tests (`cargo nextest run crate_published`, 4): unreachable index → 2
(`curl: (7)`); a fixture index served by `python3 -I -m http.server` → 0 for `serde
1.0.0`, 1 for `999.0.0`, `1.0`, `1.0.0-rc` and a crate it lacks (404); the path rule for
`a`, `ab`, `abc`, `abcd`, `vinex`, `ViNeX`; a redirect (HTTP 301) → 2 (seen failing with
any status read as "not published"). Against crates.io locally: `serde 1.0.0` 0,
`serde 999.0.0` 1, `vinex 0.1.0-alpha.1` 1, a missing crate 1.

**Task 4.** Tests (4): `release` → `ok 26` against a stub installer served as release
`v1.2.3`, which also shows the installer got `VINEX_INSTALLER_GITHUB_BASE_URL`; a wrong
`--version` → `FAIL 26: expected vinex 1.2.4 2, exit 0 / got vinex 1.2.3 2, exit 0`;
`unknown-version` → `ok 28`; a tag that exists → `FAIL 28` (seen failing with the check
disabled). Local acceptance, the host's real build (`dist build` in a scratch clone at
`0.1.0-alpha.1`, aarch64-apple-darwin), served as
`<root>/vinexhq/vinex/releases/download/v0.1.0-alpha.1/`:
- `install-check.sh release --tag v0.1.0-alpha.1 --version 0.1.0-alpha.1 --github-base
  http://127.0.0.1:60034` → `downloading vinex 0.1.0-alpha.1 aarch64-apple-darwin`,
  `ok 26`, exit 0;
- `--version 0.1.0-alpha.2` → `FAIL 26: expected vinex 0.1.0-alpha.2 2, exit 0 / got vinex
  0.1.0-alpha.1 2, exit 0`, exit 1;
- `unknown-version --tag v0.1.0-alpha.99` → sh exit 0, pipefail exit 22, both with
  `curl: (22) The requested URL returned error: 404`, `ok 28`.
On every pull request, `install-check.yml` now runs case 26 (sh on the four Unix hosts,
PowerShell on both Windows runners) and case 28 (Unix hosts) against the run's own
artifacts laid out under `<url>/gh` as GitHub's release downloads: run 48986445084 printed
`ok 26` on all six and `ok 28` on all four.
`grep -n 'secrets' .github/workflows/publish.yml` matches nothing.
`gh workflow view publish.yml` → `HTTP 404: workflow publish.yml not found on the default
branch`: GitHub registers a workflow from the default branch, or from a branch once one
of its events fires there, and neither `release` nor `workflow_dispatch` fires from a pull
request. Checked with `actionlint` instead; the human sees it listed after H5 (deviation 2).

**Task 5.** `cargo package --list --locked` (32 entries): `.cargo_vcs_info.json`,
`CHANGELOG.md`, `Cargo.lock`, `Cargo.toml`, `Cargo.toml.orig`, `LICENSE-APACHE`,
`LICENSE-MIT`, `README.md`, `THIRD-PARTY-NOTICES.txt` and 23 files under `src/`. Nothing
under `tests/`, `plans/`, `reviews/`, `fuzz/`, `scripts/`, `examples/`, `schema/`,
`.github/`, `.claude/`, and no `SPEC.md`. `cargo publish --dry-run --locked` exits 0
locally (`Packaged 32 files, 1.2MiB (315.1KiB compressed)`, `Verifying`, `aborting upload
due to dry run`; one warning per integration test left out) and in the PR's `package`
job (job 150674548026). `dist plan` still lists vinex (`announcing v0.1.0-alpha.1`,
`vinex 0.1.0-alpha.1`, the 18 files).

**Task 6.** `cargo run -q -- --version` → `vinex 0.1.0-alpha.1`. In a scratch clone at
`f7f9c59`, `dist plan --tag v0.1.0-alpha.1` exits 0: tag `v0.1.0-alpha.1`, title
`0.1.0-alpha.1 - 2026-12-12`, prerelease `true`. `sh scripts/release-check.sh --ref
refs/heads/main --version 0.1.0-alpha.1 --changelog CHANGELOG.md --remote
https://github.com/vinexhq/vinex.git` → `release-check: ok v0.1.0-alpha.1`. A new test,
`the_readme_installs_the_crates_version`, red first, pins the README's download-then-run,
pipe, PowerShell and `cargo install` lines to `CARGO_PKG_VERSION`. Checked by running
them: an unmanaged install creates its directory and writes nothing to `GITHUB_PATH` (the
README says so). GitHub's immutable releases page: a published immutable release can be
deleted, its tag then deleted, but "you cannot reuse the same tag name"; title and notes
stay editable, assets can't change (written into CONTRIBUTING's recovery).

**Task 7.** The last 20 `release.yml` perf jobs per target on this branch (17 on
Windows, all it had), leaving out the deliberately red runs 48924275738 and 48934115975
(balance.vx's time there is a best of three). Runs: musl 48931852677 to 48986445084;
macOS the same without 48985949175 (cancelled) and with 48931144845; Windows
48933367257 to 48986445084. `BENCH_REF` 0.63 → 0.6 (benchmarks 0.467 to 0.841 s). The
PR run after the commit, 48987568837: the three `perf` jobs green with `--enforce`
(`cases at 0.99` musl, `0.96` macOS, `1.02` Windows; macOS `limits scaled by 1.00`).
Old → new (median, worst) and limit:

`x86_64-unknown-linux-musl`, seconds:

| Case | Old (median, worst) | Old limit | New (median, worst) | New limit |
|------|------|------|------|------|
| `balance.vx` | (3.39, 4.14) | 6.21 | (3.58, 4.48) | 6.72 |
| `concatmany.vx` | (1.47, 2.02) | 3.03 | (1.47, 1.95) | 2.92 |
| `convention.vx` | (0.58, 0.71) | 1.06 | (0.61, 0.77) | 1.16 |
| `countmany.vx` | (3.28, 4.58) | 6.87 | (4.27, 5.22) | 7.83 |
| `datecols.vx` | (4.06, 4.42) | 6.63 | (3.96, 4.93) | 7.39 |
| `decls.vx` | (1.16, 1.46) | 2.19 | (1.33, 1.7) | 2.55 |
| `exceland.vx` | (0.02, 0.03) | 1.00 | (0.02, 0.03) | 1.00 |
| `excelmax.vx` | (3.01, 4.32) | 6.48 | (3.0, 4.52) | 6.78 |
| `excelmaxnum.vx` | (17.15, 22.26) | 33.39 | (15.27, 22.71) | 34.06 |
| `excelmedian.vx` | (4.03, 5.08) | 7.62 | (4.35, 5.14) | 7.71 |
| `excelor.vx` | (3.86, 5.59) | 8.38 | (3.78, 5.77) | 8.65 |
| `excelserials.vx` | (1.48, 1.89) | 2.83 | (1.73, 2.02) | 3.03 |
| `exceltext.vx` | (0.22, 0.27) | 1.00 | (0.23, 0.29) | 1.00 |
| `findmany.vx` | (4.84, 6.56) | 9.84 | (5.65, 6.88) | 10.32 |
| `findneedle.vx` | (0.86, 2.24) | 2.58 | (1.69, 2.38) | 3.57 |
| `grid.vx` | (0.38, 0.49) | 1.00 | (0.43, 0.55) | 1.00 |
| `gridshare.vx` | (0.71, 0.89) | 1.33 | (0.8, 1.0) | 1.50 |
| `gridsparse.vx` | (0.03, 0.04) | 1.00 | (0.03, 0.04) | 1.00 |
| `holders.vx` | (1.02, 1.95) | 2.92 | (1.31, 2.03) | 3.04 |
| `magnitudes.vx` | (0.93, 1.1) | 1.65 | (1.03, 1.27) | 1.91 |
| `magnitudes_json.vx` | (1.66, 1.96) | 2.94 | (1.85, 2.24) | 3.36 |
| `names.vx` | (0.37, 0.5) | 1.00 | (0.42, 0.56) | 1.00 |
| `rates.vx` | (0.06, 0.09) | 1.00 | (0.08, 0.11) | 1.00 |
| `share.vx` | (0.57, 0.73) | 1.09 | (0.61, 0.79) | 1.19 |
| `sorttext.vx` | (2.84, 3.56) | 5.34 | (3.2, 3.75) | 5.62 |
| `summany.vx` | (2.96, 4.42) | 6.63 | (3.79, 5.07) | 7.61 |
| `textlist.vx` | (0.58, 0.98) | 1.47 | (0.79, 1.16) | 1.74 |
| `xlookupearly.vx` | (2.57, 3.91) | 5.87 | (2.67, 3.4) | 5.10 |
| `xlookuplengths.vx` | (1.64, 2.06) | 3.09 | (1.8, 2.26) | 3.39 |
| `xlookupmany.vx` | (1.89, 4.42) | 5.67 | (1.69, 2.39) | 3.58 |

`aarch64-apple-darwin`, seconds:

| Case | Old (median, worst) | Old limit | New (median, worst) | New limit |
|------|------|------|------|------|
| `balance.vx` | (6.76, 8.96) | 10.00 | (7.71, 9.01) | 10.00 |
| `concatmany.vx` | (2.85, 3.33) | 5.00 | (2.4, 2.91) | 4.37 |
| `convention.vx` | (0.71, 1.53) | 2.13 | (0.7, 1.28) | 1.92 |
| `countmany.vx` | (6.08, 8.02) | 12.03 | (5.13, 7.22) | 10.83 |
| `datecols.vx` | (8.35, 10.75) | 16.12 | (7.05, 10.21) | 15.32 |
| `decls.vx` | (1.64, 2.48) | 3.00 | (1.65, 2.1) | 3.00 |
| `exceland.vx` | (0.03, 0.04) | 1.00 | (0.03, 0.07) | 1.00 |
| `excelmax.vx` | (4.69, 5.14) | 7.71 | (3.56, 4.95) | 7.43 |
| `excelmaxnum.vx` | (18.94, 23.9) | 35.85 | (17.52, 21.58) | 32.37 |
| `excelmedian.vx` | (4.86, 5.65) | 8.48 | (4.96, 6.24) | 9.36 |
| `excelor.vx` | (3.97, 7.8) | 11.70 | (3.79, 4.36) | 6.54 |
| `excelserials.vx` | (3.72, 4.36) | 6.54 | (2.25, 3.17) | 4.75 |
| `exceltext.vx` | (0.32, 0.35) | 1.00 | (0.29, 0.38) | 1.00 |
| `findmany.vx` | (9.09, 10.14) | 15.21 | (8.47, 10.27) | 15.40 |
| `findneedle.vx` | (2.01, 2.44) | 3.66 | (1.82, 2.25) | 3.38 |
| `grid.vx` | (0.7, 0.96) | 1.44 | (0.54, 0.73) | 1.09 |
| `gridshare.vx` | (0.99, 1.33) | 2.00 | (1.1, 1.8) | 2.70 |
| `gridsparse.vx` | (0.07, 0.13) | 1.00 | (0.05, 0.08) | 1.00 |
| `holders.vx` | (1.19, 1.57) | 2.35 | (1.13, 1.48) | 2.22 |
| `magnitudes.vx` | (1.9, 2.36) | 3.54 | (1.96, 2.72) | 4.08 |
| `magnitudes_json.vx` | (3.19, 3.74) | 5.61 | (3.46, 5.17) | 7.75 |
| `names.vx` | (0.61, 0.98) | 1.47 | (0.55, 0.78) | 1.17 |
| `rates.vx` | (0.07, 0.17) | 1.00 | (0.08, 0.15) | 1.00 |
| `share.vx` | (0.87, 1.03) | 1.54 | (0.86, 1.44) | 2.00 |
| `sorttext.vx` | (9.41, 11.77) | 17.66 | (6.83, 8.9) | 13.35 |
| `summany.vx` | (9.15, 12.36) | 18.54 | (6.7, 8.68) | 13.02 |
| `textlist.vx` | (0.78, 0.96) | 1.44 | (0.79, 1.12) | 1.68 |
| `xlookupearly.vx` | (4.07, 6.12) | 9.18 | (4.12, 6.48) | 9.72 |
| `xlookuplengths.vx` | (2.87, 4.35) | 6.52 | (2.85, 5.2) | 7.80 |
| `xlookupmany.vx` | (3.67, 5.11) | 7.67 | (3.55, 4.76) | 7.14 |

`x86_64-pc-windows-msvc`, seconds:

| Case | Old (median, worst) | Old limit | New (median, worst) | New limit |
|------|------|------|------|------|
| `balance.vx` | (6.74, 8.34) | 10.00 | (6.66, 7.42) | 10.00 |
| `concatmany.vx` | (2.98, 3.19) | 4.79 | (2.98, 3.16) | 4.74 |
| `convention.vx` | (1.02, 1.1) | 1.65 | (1.0, 1.08) | 1.62 |
| `countmany.vx` | (6.08, 7.26) | 10.89 | (5.8, 7.67) | 11.50 |
| `datecols.vx` | (7.17, 7.91) | 11.87 | (6.97, 7.73) | 11.60 |
| `decls.vx` | (2.23, 2.47) | 3.00 | (2.23, 2.69) | 3.00 |
| `exceland.vx` | (0.03, 0.05) | 1.00 | (0.03, 0.05) | 1.00 |
| `excelmax.vx` | (5.58, 6.53) | 9.79 | (4.84, 5.66) | 8.49 |
| `excelmaxnum.vx` | (25.45, 44.46) | 66.69 | (23.23, 33.62) | 50.43 |
| `excelmedian.vx` | (4.76, 6.62) | 9.93 | (4.67, 6.12) | 9.18 |
| `excelor.vx` | (5.23, 7.48) | 11.22 | (4.73, 5.75) | 8.62 |
| `excelserials.vx` | (2.59, 2.79) | 4.19 | (2.59, 3.09) | 4.63 |
| `exceltext.vx` | (0.44, 0.49) | 1.00 | (0.44, 0.55) | 1.00 |
| `findmany.vx` | (12.52, 18.14) | 27.21 | (12.31, 17.11) | 25.66 |
| `findneedle.vx` | (6.27, 10.93) | 16.39 | (6.2, 10.22) | 15.33 |
| `grid.vx` | (0.75, 0.91) | 1.36 | (0.75, 0.91) | 1.36 |
| `gridshare.vx` | (1.33, 1.44) | 2.16 | (1.31, 1.36) | 2.04 |
| `gridsparse.vx` | (0.06, 0.08) | 1.00 | (0.05, 0.06) | 1.00 |
| `holders.vx` | (1.41, 1.51) | 2.27 | (1.41, 1.55) | 2.33 |
| `magnitudes.vx` | (1.66, 1.8) | 2.70 | (1.64, 1.81) | 2.71 |
| `magnitudes_json.vx` | (2.88, 3.14) | 4.71 | (2.84, 3.08) | 4.62 |
| `names.vx` | (0.73, 0.94) | 1.41 | (0.73, 0.83) | 1.24 |
| `rates.vx` | (0.11, 0.12) | 1.00 | (0.11, 0.12) | 1.00 |
| `share.vx` | (1.09, 1.17) | 1.75 | (1.05, 1.27) | 1.91 |
| `sorttext.vx` | (6.55, 7.29) | 10.94 | (6.45, 7.16) | 10.74 |
| `summany.vx` | (8.19, 9.32) | 13.98 | (7.89, 8.66) | 12.99 |
| `textlist.vx` | (1.11, 1.17) | 1.75 | (1.11, 1.28) | 1.92 |
| `xlookupearly.vx` | (5.01, 6.85) | 10.27 | (5.0, 5.45) | 8.18 |
| `xlookuplengths.vx` | (3.59, 4.27) | 6.40 | (3.59, 4.03) | 6.04 |
| `xlookupmany.vx` | (3.7, 13.51) | 11.10 | (3.39, 7.31) | 10.17 |

**CI on `d3cf1b8`** (all green):
- CI <https://github.com/vinexhq/vinex/actions/runs/48987568946>: `gates` ×3, `fuzz`,
  `dco`, `package`.
- Release <https://github.com/vinexhq/vinex/actions/runs/48987568837>: `build` ×6,
  `global`, `perf` ×3, `install-check` ×9, `release-scripts` success; `release-check` and
  `draft-release` **skipped**.
- Dependencies <https://github.com/vinexhq/vinex/actions/runs/48987568812>: `deny`,
  `notices`, `advisories`.
- `release-scripts` (run 48986445084): `crate-published.sh serde 1.0.0: exit 0 (expected
  0)`, `crate-published.sh serde 999.0.0: exit 1 (expected 1)`.

**Red, once each** (temporary commit `10be092`, dropped next; not in the branch):
Each new check was seen red in CI, failing for its own reason, then the commit was dropped
(`git reset --hard d3cf1b8`, force-pushed with a lease). Both temporary commits change
only workflow lines and `Cargo.toml`'s `include`, were never gated, and are not in the
branch.
- `10be092`, CI <https://github.com/vinexhq/vinex/actions/runs/48989166283>, Release
  <https://github.com/vinexhq/vinex/actions/runs/48989166299>:
  - `release-scripts` (expects exit 0 for `serde 999.0.0`): `crate-published.sh serde
    999.0.0: exit 1 (expected 0)`, job failure.
  - `package` (`include` gains `tests/cli.rs`): the list ends in `tests/cli.rs`, the grep
    prints the match, then `the package holds the paths above`; job failure. `gates` ×3 and `dco` stay green (`fuzz` was cancelled by the next push).
  - `install-check`, case 26 with `--version "$version-wrong"`: `FAIL 26: expected vinex
    0.1.0-alpha.1-wrong 2, exit 0 / got vinex 0.1.0-alpha.1 2, exit 0` on the four Unix
    hosts. On both Windows runners: `FAIL 26: expected vinex 0.1.0-alpha.1-wrong, 2, exit 0
    twice / got vinex 0.1.0-alpha.1, 2, exit 0 then 0`. The three container rows stay
    green: they run neither case. `build`, `global` and `perf` stay green.
  - Case 28 didn't run there: case 26 ended the step first.
- `c27b7a1`, case 28 alone, given the existing tag `v$version`: Release
  <https://github.com/vinexhq/vinex/actions/runs/48989943882>: on the four Unix hosts
  `ok 26`, then `FAIL 28: expected exit 0 (sh) and 22 (pipefail), curl's 404, nothing
  installed / got  sh: no curl 404 on stderr; sh: installed .config … .local/bin/vinex …;
  pipefail: exit 0, not 22; …`. Job failure. The Windows and container rows (no case 28),
  `release-scripts` and the whole CI run
  (<https://github.com/vinexhq/vinex/actions/runs/48989943853>) stay green.

**Deviations** (none user-visible):
1. `publish.yml` has a `tag` job that checks the tag against the release tag form and
   gives the others the tag and the version; the phase's jobs `need` it (internal).
2. `gh workflow view publish.yml` can't show the workflow before it is on `main`
   (task 4); checked with `actionlint`, and added to H5's steps.
3. Cases 26 (both installers) and 28 also run on every pull request, in
   `install-check.yml`, against the run's artifacts served locally as a release (an
   addition; task 4 touched five files). The design's case 28 row says "runs only
   here, not on every pull request, N5"; N5's reason was that it "depends on the
   network" (GitHub). The pull-request runs never reach GitHub: they use the local
   server, so they add no network dependency. `verify-unknown-version` still runs case
   28 against GitHub at H7. For the reviewer to judge.
4. Stricter scripts than the phase file asks: `release-check.sh` exits 2 on an unreadable
   remote; `draft-release.sh` exits 2 when `gh` can't say whether the release exists,
   refuses an unexpected asset in the draft, and checks the manifest's tag; and
   `crate-published.sh` exits 2 on any HTTP status but 200 and 404. Each has its test.
5. Task 6 touched six files (`tests/release_files.rs`: the README test).
6. `verify-crate` reads the toolchain from the tag's `rust-toolchain.toml` (1.100.1 today)
   instead of naming 1.100.1.
7. Task 7 also re-recorded Windows (as instructed). On macOS, each job's speed for the
   worst is recomputed from its benchmark and the new `BENCH_REF`, not the "limits scaled
   by" it printed under the old one (0.63): one basis for all 20 jobs.
8. `release-check` and the `release.yml` jobs install `cargo-deny` without a cache (a
   release run restores nothing a pull request could have written).

### Review fixes

The review (no blockers; S1–S3 should-fix, N1–N9 nits) was fixed without a re-review
(no blockers), in two commits on `b7d495e`, each made with `<gate> && git commit -s`,
then re-run with `git rebase b7d495e --exec '<gate>'` (fix commits only; the docs commit
skipped), after the quoting below was folded into the first:

| Commit | What | Gate |
|--------|------|------|
| `bd40aa3` | S1, S2, N1, N2, N3, N7, N8: `scripts/verify-assets.sh` (new; publish.yml's `verify-attestations`), `scripts/crate-commit.sh` (new), `--source-digest` in `draft-release.sh`, `release-check`'s crates.io commit check, `verify-crate`'s commit check, `publish-crates`' version check, dispatch concurrency; seven tests | PASS, 767 tests |
| `5491c00` | S2, S3, N4, N6: CONTRIBUTING's check of `main` before a release and its two kinds of recovery; the README's `shasum` line | PASS, 767 tests |

Test count: **767** (760 + 7: `verify_assets` ×5, `crate_commit` ×2), each seen red
first: the passing path against a missing script; a swapped archive and a swapped
`.sha256` before their checks existed; the attestation and version failures by
removing each `status=1` in turn; the missing or unexpected asset before that check;
`crate_commit` against a missing script, then a traceback where the message belongs.
The fixture's checksums were then made byte-for-byte dist 0.34's (each file ends in an
empty line), which turned the passing path red on the one-line check (fixed: one
non-empty line). One gate run on `bd40aa3`'s tree failed once on
`calc_keeps_acls_and_extended_attributes` (`ls -le` printed nobody's UUID instead of
`user:nobody` under load; passed alone three times and in the next full run): a host
flake in a test this work doesn't touch.

By hand:
- `verify-assets.sh` on the real `dist` artifact of run 48983280057 with a `gh` that
  passes: exit 0, with `sha256sum` and, `PATH` without it, with macOS's `shasum`. The
  same with the x64 Windows zip copied over the arm64 one (review S1's scenario):
  `checksum failed vinex-aarch64-pc-windows-msvc.zip` (from `sha256.sum` and from its
  `.sha256`), exit 1.
- `crate-commit.sh serde 1.0.219` → `49d098debdf8b5c38bfb6868f455c6ce542c422c` (exit
  0); `crate-commit.sh vinex 0.1.0-alpha.1` → `HTTP 404`, exit 2 (not yet published).
- `shasum -a 256 -c vinex-aarch64-apple-darwin.tar.gz.sha256` on that artifact: `OK`,
  exit 0 (the README's macOS line).
- `actionlint` and `shellcheck scripts/*.sh` clean; `grep -n secrets publish.yml`
  matches nothing.

Not run: publish.yml's new steps (`git fetch` of the tag, the version check before
`cargo publish`, `verify-crate`'s comparison) and `release-check`'s crates.io commit
check run only on a release or a dispatch; their scripts are tested above.

CI, the new check seen red once: the fix commits with a temporary commit on top
(`952e1d8` on the fix commits as first made, `SERDE_COMMIT` all zeros; dropped, never in
the branch).
- Release <https://github.com/vinexhq/vinex/actions/runs/48995027192>: `release-scripts`
  `crate-commit.sh serde 1.0.219: 49d098debdf8b5c38bfb6868f455c6ce542c422c (expected
  0)`, job failure. (YAML read the forty zeros as the number 0; the real value, a
  hex string, is now quoted too.) Every other job green: `build` ×6, `global`, `perf`
  ×3, `install-check` ×9; `release-check` and `draft-release` skipped.
- CI <https://github.com/vinexhq/vinex/actions/runs/48995027146> and Dependencies
  <https://github.com/vinexhq/vinex/actions/runs/48995027142>: all green.
The head's run, after the drop: in the reply that hands this over.

Decisions on the "your call" nits:
- **N2** (two dispatches, two drafts): fixed cheaply, one concurrency group for
  dispatches.
- **N5** (README advertises alpha.1 before H7): kept. The window is the human's H5 → H6
  → H7, consecutive steps; H5 step 4 now says to go straight on, and task 8's PR
  description will say so. A README that says "being released" would need a second pull request after
  H7 to undo it.
- **N8** (`release-scripts` reaches crates.io): kept on the network, because only
  crates.io itself shows that the index paths and the package layout are still what
  the scripts read (the offline tests use fixtures the tests wrote). Taken off H5's
  required checks instead, so an outage can't block merging; the job's comment says so.

### Task 8

- Retrospective: `plans/retrospectives/m4-installable-alpha.md`, with three rules it
  called for (`phases.md`: a new CI check is seen red once; `tdd.md`: tests clear
  inherited `GIT_*` and run scripts in a scratch environment; `design-and-planning.md`:
  gate-only jobs keep their logic in scripts tested against stubs).
- Design §12 holds the one user-visible deviation (V1, signed off); §5.3 and the H7 row
  follow the phase 6 fixes. `CHANGELOG.md`'s `[0.1.0-alpha.1]` section and the README's
  Install section cover M4's changes.
- `git fetch origin main && git rebase --signoff origin/main`: `main` is still
  `a6812dc`, the branch's base, and every commit was already signed off, so the rebase (forced by
  `--signoff`) rewrote all 114 commits with identical trees (`git range-diff`: no content
  change). The original commits were kept (`git reset --hard` back) so that the SHAs these
  Handovers cite stay valid.
- The full gate on the tip: PASS, 767 tests (log `/private/tmp/m4p6/gate-tip.log`). `sh scripts/dco-check.sh origin/main HEAD`: every
  commit signed off.
- `reviews/m4-installable-alpha/` deleted in the last commit, after its summary went into
  the pull request's description (design D13).

### Human steps (tasks 9–11), ready to hand over

**H5 — required checks and merge.** After task 8 marks the pull request ready and it is
green:
1. Settings → Rules → Rulesets → the `main` ruleset → "Require status checks to pass":
   it requires `gates (ubuntu-latest)`, `gates (macos-latest)`, `gates (windows-latest)`
   and `fuzz` today. Add, by these exact names:
   - `dco`, `package` (`ci.yml`);
   - `deny`, `notices` (`deny.yml`; not `advisories`);
   - `build (aarch64-apple-darwin)`, `build (aarch64-pc-windows-msvc)`,
     `build (aarch64-unknown-linux-musl)`, `build (x86_64-apple-darwin)`,
     `build (x86_64-pc-windows-msvc)`, `build (x86_64-unknown-linux-musl)`, `global`;
   - `perf (aarch64-apple-darwin)`, `perf (x86_64-pc-windows-msvc)`,
     `perf (x86_64-unknown-linux-musl)`;
   - `install-check (macos-15, aarch64-apple-darwin) / run`,
     `install-check (macos-15-intel, x86_64-apple-darwin) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl, alpine:3) / run`,
     `install-check (ubuntu-22.04, x86_64-unknown-linux-musl, debian:bookworm-slim) / run`,
     `install-check (ubuntu-22.04-arm, aarch64-unknown-linux-musl) / run`,
     `install-check (ubuntu-22.04-arm, aarch64-unknown-linux-musl, alpine:3) / run`,
     `install-check (windows-11-arm, aarch64-pc-windows-msvc) / run`,
     `install-check (windows-2022, x86_64-pc-windows-msvc) / run`.
   Not `release-check` or `draft-release`: they run only on a release dispatch. Not
   `release-scripts` either: it reads crates.io itself, and an outage of crates.io
   mustn't block merging (its logic is tested offline by `gates`; review N8).
2. Settings → General → turn on **"Require contributors to sign off on web-based
   commits"** (or `gh api -X PATCH repos/vinexhq/vinex -F web_commit_signoff_required=true`;
   `gh api repos/vinexhq/vinex --jq .web_commit_signoff_required` → `true`).
3. Review the pull request.
4. Squash-merge it. Then `gh workflow view publish.yml` lists the workflow (it can't
   before; deviation 2). Go on to H6 and H7 straight after: until H7 publishes the
   release, the README on `main` installs a release that doesn't exist yet (review N5).

**H6 — the first crates.io version, by hand** (after H5, before H7), on your machine:
1. Sign in to crates.io and create an API token (scope `publish-new`).
2. `git checkout <merge commit> && cargo publish --locked`.
3. On crates.io: vinex → Settings → Trusted Publishing → add GitHub: owner `vinexhq`,
   repository `vinex`, workflow `publish.yml`, environment `crates-io`.
4. Delete the token.

**H7 — the release** (after H5 and H6):
1. For a version already on crates.io (alpha.1, published at H6): check that `main` is
   still the commit it was packaged from. These print the same commit:
   `sh scripts/crate-commit.sh vinex 0.1.0-alpha.1` and
   `git ls-remote https://github.com/vinexhq/vinex.git refs/heads/main`. If `main` has
   moved on, don't release it as alpha.1: prepare the next alpha. (`release-check`
   refuses it too; review S2.)
2. Actions → `release.yml` → **Run workflow** on `main` (or
   `gh workflow run release.yml --ref main`).
3. When the run is green, open the draft **linked in the run summary**, check its 18
   assets against the summary's digests, and click **Publish release** (as a
   prerelease).
4. Watch `publish.yml`: `verify-release`, `verify-attestations` and
   `verify-unknown-version` (cases 26–28).
5. If they are green, approve `crates-io`. alpha.1 is skipped as already published (H6).
6. Watch `verify-crate` (case 29: installs, reports the version, and crates.io's package
   is the tag's commit).

Recovery:
- A red release run, or a draft not published, leaves nothing public: delete the draft.
- A red check in `publish.yml` (`verify-release`, `verify-attestations`,
  `verify-unknown-version`, `verify-crate`) blocks the crates.io publish. Read its log
  first: it says whether the release is wrong or the check is (review S3).
- **The release is wrong** (a `vinex` that reports another version or doesn't run, an
  asset that fails its checksum or attestation, the manifest's version, a crate from
  another commit):
  - Delete the release, or mark it broken in its notes (title and notes stay editable;
    after deleting the release its tag can be deleted, but the tag name can never be
    used again).
  - **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since H6
    published it; after a red `verify-crate`, `cargo yank` that version.
  - Fix, then release the next alpha. Version numbers are never reused.
- **The check is wrong** (a runner or network failure; a bug in a job running for the
  first time; a red `verify-unknown-version` always, since it checks a tag that doesn't
  exist): keep the release and yank nothing. **Re-run failed jobs**, or fix the bug on
  `main` through a pull request and dispatch `publish.yml` with the tag (Actions →
  `publish.yml` → Run workflow, tag `v<version>`). `crates-io` needs approval again; a
  version already published is skipped.

The same steps are CONTRIBUTING.md's "Releasing".
