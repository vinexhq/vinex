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
- [ ] `cargo nextest run release_check` passes: four tests, each seen failing first.
- [ ] The PR run lists `release-check` and `draft-release` as **skipped**.
- [ ] The gate passes.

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
- [ ] `cargo nextest run draft_release` passes: seven tests, each seen failing first.
- [ ] The PR run still lists `draft-release` as skipped.
- [ ] The gate passes.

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
- [ ] `cargo nextest run crate_published` passes; each test seen failing first.
- [ ] The PR run's `release-scripts` prints exit 0 for `serde 1.0.0` and exit 1 for
      `serde 999.0.0`.
- [ ] The gate passes.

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
- [ ] Locally, with the host target's local build, serve the tree
      `<root>/vinexhq/vinex/releases/download/v<version>/` with `python3 -I -m
      http.server` and run `install-check.sh release --github-base http://127.0.0.1:<port>`.
      It prints `ok 26`; a wrong `--version` prints `FAIL 26`. Record both.
- [ ] After push, `gh workflow view publish.yml` shows the workflow parsed. It has no run
      until H7.
- [ ] `grep -n 'secrets' .github/workflows/publish.yml` matches nothing.
- [ ] The gate passes.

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
- [ ] `cargo package --list --locked` locally prints only the included paths (list in the
      Handover).
- [ ] `cargo publish --dry-run --locked` exits 0 locally and in the PR's `package` job.
- [ ] `dist plan` still lists vinex.
- [ ] The gate passes.

### Task 6: `0.1.0-alpha.1`, the README's Install section, CONTRIBUTING's "Releasing"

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
- [ ] `cargo run -q -- --version` prints `vinex 0.1.0-alpha.1`.
- [ ] In a scratch clone, `dist plan --tag v0.1.0-alpha.1` exits 0, with the title
      `0.1.0-alpha.1 - <today>`.
- [ ] `sh scripts/release-check.sh --ref refs/heads/main --version 0.1.0-alpha.1
      --changelog CHANGELOG.md --remote https://github.com/vinexhq/vinex.git` prints
      `release-check: ok v0.1.0-alpha.1`.
- [ ] The gate passes (the README is read by tests in `tests/contract.rs` and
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
- [ ] The comment above `OBSERVED` names the runs used, at least 10 per target.
- [ ] The PR run after the commit: both `perf` jobs green with `--enforce`; the old and new
      values in the Handover.
- [ ] The gate passes.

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
- [ ] Every CI check on the pull request is green, and the PR is marked ready.
- [ ] `sh scripts/dco-check.sh $(git merge-base HEAD origin/main) HEAD` exits 0.
- [ ] `reviews/m4-installable-alpha/` is absent at the PR head (design D13: absent from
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
1. Actions → `release.yml` → **Run workflow** on `main` (or
   `gh workflow run release.yml --ref main`).
2. When the run is green, opens the draft **linked in the run summary**, checks its 18
   assets against the summary's digests, and clicks **Publish release** (as a
   prerelease).
3. Watches `publish.yml`: `verify-release`, `verify-attestations` and
   `verify-unknown-version` (cases 26–28).
4. If they are green, approves `crates-io`. alpha.1 is skipped as already published (H6).
5. Watches `verify-crate` (case 29).

**Recovery:**
- A red release run, or a draft not published, leaves nothing public: delete the draft.
- A red `verify-release`: the release is public, and the run published no crate.
  - Delete the release, or mark it broken in its notes if GitHub keeps an immutable
    release's tag.
  - **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since H6
    published it.
  - Fix, then release the next alpha. Version numbers are never reused.
- A red `verify-crate`: `cargo yank` that version, and release the next alpha.
- `publish.yml` can be dispatched with a tag to re-run the checks.

**After H7** (only if the human asks): an agent reads the `publish.yml` run
(`gh run view`), and records cases 26–29 in the retrospective through a follow-up docs
pull request.

## Phase acceptance

- [ ] Cases 22–24 pass in CI; `release-check` and `draft-release` are present and
      skipped on pull requests and `main`.
- [ ] `draft-release`'s logic and the release mode of the install checks are tested
      offline (tasks 2 and 4).
- [ ] Gate green on every commit; every commit signed off.
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-06-release-path.md`, all
      blockers and should-fix items resolved, before task 7 deletes the directory.
      Its summary goes into the PR description.
- [ ] Cases 26–29 pass at H7 (the human's run).

## Handover

_Filled in by the author: the commit range, the gate result per commit, the test count,
the run URLs and per-job results, the package file list, `dist plan`'s output for the
tag, the local `ok 26` / `FAIL 26` runs, and deviations. After H7, if asked: the
`publish.yml` run URL with cases 26–29._
