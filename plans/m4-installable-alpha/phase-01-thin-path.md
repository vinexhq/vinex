# Phase 1: The thinnest path — Linux x86_64, the sh installer, a red E2E

## Context

Milestone M4, "Installable alpha" (roadmap `plans/roadmap-0.1.md`), makes vinex
installable with one command on six targets from a GitHub Release, without a Rust
toolchain. Nothing is tested by publishing. The signed-off design is
`plans/m4-installable-alpha.md` (signed off 2026-12-11, every recommendation taken). This
file holds everything phase 1 needs.

Phase 1 is the thinnest end-to-end path:
- [cargo-dist](https://github.com/axodotdev/cargo-dist) 0.34.0 builds the
  `x86_64-unknown-linux-musl` archive and the sh installer;
- a hand-written `.github/workflows/release.yml` builds them on every pull request and
  every push to `main`;
- a reusable `.github/workflows/install-check.yml` installs them on a clean runner from a
  local HTTP server and runs the E2E cases (`scripts/install-check.sh`);
- the other five targets sit in a `PENDING` list that asserts they still fail;
- `vinex --version` gets its contract sentence in SPEC §14;
- a one-off probe (U9) confirms that no workflow token can create a tag.

Per design D1, the branch goes to GitHub as a **draft pull request** in this phase. The
runner checks exist only in GitHub Actions, so **CI owns the workflow cases**. The author
records each run's URL and per-job results in the Handover.

**Depends on:** design sign-off (H2, done 2026-12-11), H1 (done), the DCO sign-off
rebase (done; see the design's "Sign-off"), and **H3 (human gate, task 0)**.
**Base:** the commit that adds the phase plans on `feat/installable-alpha`.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD, one test at a time, applies to the
  Rust test and to each script case: each case is seen failing before it passes.
- **Every commit is signed off:** `git commit -s` (design D9 (a)). Message format
  `<type>(<scope>): <description>`, configured identity (Vinicius Dacal), trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Save it as a script outside the repository and see it
  exit non-zero once with a step made to fail before relying on it:

  ```bash
  #!/usr/bin/env bash
  set -euo pipefail
  log=/private/tmp/m4-gate.log
  cargo nextest run >"$log" 2>&1 \
    && cargo clippy --all-targets -- -D warnings >>"$log" 2>&1 \
    && cargo fmt --all -- --check >>"$log" 2>&1 \
    && cargo run -q -- calc --check SPEC.md >>"$log" 2>&1 \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings >>"$log" 2>&1
  ```

  Commit with `<gate> && git commit -s …`. Before review, check every commit of the phase
  with `git rebase --exec '<gate>' <phase base>`.
- Workflow files can't be tested locally. Each push is followed by reading the run
  (`gh run view <id> --log-failed`), and the result goes in the Handover. Before pushing,
  also run the host-target part locally (`dist build` and the install script against a
  local server; see task 2 and task 3).
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release, or hold a publishing credential. Human gates are marked **HUMAN GATE**, and
  agents stop there.
- No new crate dependency in this phase. dist is a tool, downloaded as a binary and
  checked by digest.
- List user-visible deviations from this plan at the end of the phase.

## Reference material (inline)

### Targets and runners (whole milestone)

| Target | Build and install runner | Phase |
|--------|--------------------------|------:|
| `x86_64-unknown-linux-musl` | `ubuntu-22.04` (+ `apt-get install musl-tools`) | 1 |
| `aarch64-unknown-linux-musl` | `ubuntu-22.04-arm` (+ `musl-tools`) | 2 |
| `aarch64-apple-darwin` | `macos-15` | 2 |
| `x86_64-apple-darwin` | `macos-15-intel` | 2 |
| `x86_64-pc-windows-msvc` | `windows-2022` | 3 |
| `aarch64-pc-windows-msvc` | `windows-11-arm` | 3 |

In phase 1, `PENDING` = every target except `x86_64-unknown-linux-musl`.

### dist configuration for phase 1

`dist-workspace.toml` (new):

```toml
[workspace]
members = ["cargo:."]

[dist]
cargo-dist-version = "0.34.0"
hosting = "github"            # no `ci`: dist generates no workflow; without either key `dist build` panics
installers = ["shell"]
targets = ["x86_64-unknown-linux-musl"]
unix-archive = ".tar.gz"
install-path = ["$XDG_BIN_HOME/", "$XDG_DATA_HOME/../bin", "~/.local/bin"]
install-updater = false
```

`Cargo.toml` additions (keep `publish = false` until phase 6):

```toml
[package.metadata.dist]
dist = true          # `publish = false` otherwise hides the binary from dist

[profile.dist]
inherits = "release"
lto = "thin"
```

Never run `dist init` or `dist generate` in the repository. They write dist's own CI
workflow, which design D2 rejects. Edit the files by hand.

### Installing dist in CI, checked by digest

Each job downloads the archive for its host from
`https://github.com/axodotdev/cargo-dist/releases/download/v0.34.0/<asset>` and checks
its SHA-256 against `.github/dist-sha256.txt` (new), before extracting it. The file holds
these lines, copied from dist's `sha256.sum`:

```
d1eec30e63eed23e5a5bd48fe96eae314799811bffca254ec1d2264638ba1890  cargo-dist-aarch64-apple-darwin.tar.xz
58efb33edf01342875bfd0c3ce2befa9d73075579ca1b3e5dd75b98c88f92e83  cargo-dist-aarch64-unknown-linux-gnu.tar.xz
aac7d48901f5283b53e136dd0498782c88a3350dfa4a5e88f4c3e0ba7e486eea  cargo-dist-aarch64-unknown-linux-musl.tar.xz
6aa89bb1e7c18f51ae8b148ce2fc6ab00ac46ed8173d4f2ed9afa12101218773  cargo-dist-x86_64-apple-darwin.tar.xz
7bb53fbc998321f77a3bbb044084a52747c8ed041cf6d6a604802aa57b9c80c6  cargo-dist-x86_64-pc-windows-msvc.zip
7fee44ff3ff71ed0064b32d4ec62fee6b58bd37c5887b12a86aedddc5af0c7b5  cargo-dist-x86_64-unknown-linux-gnu.tar.xz
f274b9889e93333a52cdcab86b93ab04b875b8ef4eebc7f8589514e0aff827e6  cargo-dist-x86_64-unknown-linux-musl.tar.xz
```

Before committing the file, the author downloads each of the 7 assets and checks it two
ways. `gh attestation verify <asset> --repo axodotdev/cargo-dist` must exit 0, and
`shasum -a 256 <asset>` must equal the line. Downloads go into a fresh empty directory
outside the repository. The design's POC already verified the aarch64-apple-darwin
asset. Record all 7 results in the Handover.

### `release.yml` rules (whole milestone)

- Triggers: `pull_request`, `push: branches: [main]`; `workflow_dispatch` comes in
  phase 6. No tag trigger.
- Top level `permissions: {}`; each job lists its own (`contents: read` for every job in
  this phase). No `secrets:` other than the job's own token; a reusable workflow is never
  called with `secrets: inherit`.
- Every `actions/checkout` has `persist-credentials: false`.
- Actions pinned by SHA, as in `ci.yml`:
  - `actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1`
  - `actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2`
  - `Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3`

  `actions/download-artifact` is pinned the same way: resolve the SHA of its latest
  release tag with `gh api repos/actions/download-artifact/releases/latest` and
  `gh api repos/actions/download-artifact/git/ref/tags/<tag>`.
- Workflow artifacts of `pull_request` runs: `retention-days: 7`.
- The pinned toolchain comes from `rust-toolchain.toml` (`1.100.1`):
  `rustup toolchain install --profile minimal`, then `rustup target add <target>`.

Jobs in this phase:

| Job | Needs | Runs on | What it does |
|-----|-------|---------|--------------|
| `build` (matrix; phase 1: one entry) | — | `ubuntu-22.04` | install dist (checked); `musl-tools`; `dist build --artifacts=local --target x86_64-unknown-linux-musl`; copy `target/distrib/*-dist-manifest.json`; upload `target/distrib/vinex-<target>.tar.gz`, its `.sha256` and the manifest as artifact `local-<target>` |
| `global` | `build` | `ubuntu-22.04` | install dist; download every `local-*` artifact into `target/distrib/`; `dist build --artifacts=global --output-format=json > target/distrib/dist-manifest.json`; upload `target/distrib/` (archives, `.sha256` files, `vinex-installer.sh`, `sha256.sum`, `source.tar.gz`, `dist-manifest.json`) as artifact `dist` |
| `install-check` | `global` | calls `install-check.yml` once per row of a matrix of the six runners, each with `pending: true/false` | see the E2E section |

The POC learned that the per-target manifests **must** be in `target/distrib/` when the
global build runs. Otherwise the installer embeds no checksums, and case 7 can't fail.

### What the sh installer does (dist 0.34.0, verified in the design's POC)

Output on success (stdout, except the first line, which goes to stderr):

```
downloading vinex 0.1.0 x86_64-unknown-linux-musl-static
installing to <HOME>/.local/bin
  vinex
everything's installed!
```

It then prints the `To add $HOME/.local/bin to your PATH…` lines, unless the directory is
already on `PATH`. The Linux `downloading` line is taken from the generated script, and
case 1 records the exact output in the Handover.

Files written in an **empty `HOME`**, with `GITHUB_PATH` and `XDG_*` unset (exactly
these seven):

```
.local/bin/vinex
.config/vinex/env.sh
.config/vinex/env.fish
.config/vinex/vinex-receipt.json
.profile
.zshrc
.config/fish/conf.d/vinex.env.fish
```

Rules:
- The line `. "$HOME/.config/vinex/env.sh"` is added once each to:
  - `.profile` (created if missing);
  - every existing one of `.bashrc`, `.bash_profile` and `.bash_login`;
  - the first existing of `.zshrc` and `.zshenv`. If neither exists, `.zshrc` is created.
- The fish `conf.d` file is always written.
- When `GITHUB_PATH` is set, the install directory is appended to that file.
- `VINEX_NO_MODIFY_PATH=1`: only `.local/bin/vinex` and `.config/vinex/vinex-receipt.json`.
- `VINEX_UNMANAGED_INSTALL=<dir>`: only `<dir>/vinex`.
- `VINEX_DOWNLOAD_URL=<base>` downloads `<base>/vinex-<target>.tar.gz`.

Errors:
- Altered archive: exit 1, stderr `ERROR: checksum mismatch`, then `want: <hex>` and
  `got: <hex>` lines.
- Missing archive: exit 1, stderr `failed to download <url>`.
- Unknown platform: exit 1, stderr
  `ERROR: there isn't a download for your platform <triple>`.
- Checksums are checked only when `sha256sum` is on `PATH`.

## E2E acceptance test (phase 1 part)

`scripts/install-check.sh` (POSIX `sh`, no bashisms; it must later run under busybox) is
written in task 3. Interface:

```
sh scripts/install-check.sh run     --dir <served-dir> --url <base-url> --target <triple> --version <v>
sh scripts/install-check.sh pending --dir <served-dir> --url <base-url> --target <triple>
sh scripts/install-check.sh --self-test
```

- `<served-dir>` is the directory a local server (started by the workflow job:
  `python3 -I -m http.server --bind 127.0.0.1 <port> --directory <served-dir>`) serves at
  `<base-url>`. It holds `vinex-installer.sh` and the archives. The script itself creates
  `<served-dir>/empty/` and `<served-dir>/tampered/` (the archive plus one appended byte).
- Each case runs in a fresh scratch `HOME` (`mktemp -d`), with `GITHUB_PATH` and every
  `XDG_*` unset unless the case says otherwise, and `SHELL=/bin/bash`. It prints
  `ok <n>` or `FAIL <n>: expected … / got …`. The script exits 1 if any case failed.
- `pending` asserts that the installer **fails** (non-zero exit, stderr names
  `there isn't a download for your platform`). It prints
  `FAIL pending <triple>: installed` if it succeeds.
- The expected version is passed by the job, read from `dist-manifest.json`
  (`.releases[0].app_version`).

| # | Where | Input | Expected |
|---|-------|-------|----------|
| 1 | `ubuntu-22.04` | `sh vinex-installer.sh` with `VINEX_DOWNLOAD_URL=<base-url>`, empty `HOME` | exit 0; stdout has `installing to <HOME>/.local/bin` and `everything's installed!`; the files under `HOME` are exactly the seven above |
| 2 | same | after case 1: `env -i HOME=<HOME> PATH=/usr/bin:/bin bash -lc 'command -v vinex && vinex --version && vinex eval "1 + 1"'` | prints `<HOME>/.local/bin/vinex`, `vinex <version>`, `2`; exit 0 |
| 3 | same | `HOME` holding empty `.bashrc` and `.zshenv`; install twice | `.profile` (created), `.bashrc`, `.zshenv` each contain `. "$HOME/.config/vinex/env.sh"` exactly once; no `.zshrc` |
| 4 | same | `GITHUB_PATH` set to an empty scratch file | that file's only line is `<HOME>/.local/bin` |
| 5 | same | `VINEX_NO_MODIFY_PATH=1` | files under `HOME`: exactly `.local/bin/vinex`, `.config/vinex/vinex-receipt.json` |
| 6 | same | `VINEX_UNMANAGED_INSTALL=<dir>` | `<dir>/vinex` only; `HOME` stays empty |
| 7 | same | `VINEX_DOWNLOAD_URL=<base-url>/tampered` | exit 1; stderr has `ERROR: checksum mismatch`, `want:` and `got:`; no `vinex` anywhere under `HOME` |
| 8 | same | `VINEX_DOWNLOAD_URL=<base-url>/empty` | exit 1; stderr has `failed to download <base-url>/empty/vinex-x86_64-unknown-linux-musl.tar.gz`; nothing installed |
| 9 | same | a stub `uname` first on `PATH` (`-s` → `FreeBSD`, `-m` → `amd64`) | exit 1; stderr `ERROR: there isn't a download for your platform x86_64-unknown-freebsd`; nothing installed |
| 10 | `tests/cli.rs` | `vinex --version`; `vinex -V`; `vinex --json --version`; `vinex check --version` | `vinex <CARGO_PKG_VERSION>\n` three times, exit 0, stderr empty; then `error[usage]` on stderr, exit 2 |
| 25 | `tests/scripts.rs` → `sh scripts/install-check.sh --self-test` | a stub installer that succeeds for a target run in `pending` mode; a stub that fails for a target run in `run` mode | both reported `FAIL`, and the self-test exits 0 only if both were |
| 11 (pending) | `macos-15`, `macos-15-intel`, `ubuntu-22.04-arm` | `pending` mode | the installer fails with `there isn't a download for your platform <triple>` |
| 15 (pending) | `windows-2022`, `windows-11-arm` | `pending` mode, in Git Bash's `sh` (the PowerShell installer arrives in phase 3) | the sh installer fails: no download for a Windows platform. Record the exact message in the Handover |

Cases 11–24 and 26–29 arrive in later phases.

## Tasks

### Task 0 — HUMAN GATE H3: GitHub settings (agents stop here until done)

**Files:** none.

**What happens:** the human applies H3 from
`plans/m4-installable-alpha/h3-github-settings.md`:
1. immutable releases;
2. Actions' read-only default token;
3. a ruleset on all tags, with only Repository admin bypassing;
4. a ruleset on `main` (`ci.yml`'s required checks for now);
5. the `crates-io` environment;
6. private vulnerability reporting.

The agent then runs that file's read-only "Verify" block. **If any item is missing, the
agent stops and asks; it changes no setting itself.**

**Done 2026-12-11.** The human asked the orchestrating agent to apply H3 with their `gh`
login (admin `viniciusdacal`); it ran the checklist's `gh api` commands (rulesets `tags`
29323014 and `main` 29323022) and then the Verify block, whose output matched every
expected value:

```text
1 immutable releases: {"enabled":true,"enforced_by_owner":false}
2 workflow token: {"default_workflow_permissions":"read","can_approve_pull_request_reviews":false}
3 tags: target tag, active, include ["~ALL"], rules creation/update/deletion,
  bypass [{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"always"}]
4 main: target branch, active, include ["~DEFAULT_BRANCH"],
  rules deletion/non_fast_forward/pull_request/required_status_checks, merge [squash],
  checks gates (ubuntu-latest), gates (macos-latest), gates (windows-latest), fuzz; strict true; bypass []
5 crates-io: can_admins_bypass false, required_reviewers [viniciusdacal] (prevent_self_review false),
  custom_branch_policies true, policies main (branch) and v* (tag), secrets 0, environments ["crates-io"]
6 private vulnerability reporting: {"enabled":true}
```

**Acceptance criteria:**
- [x] The "Verify" block's output shows each of the six items, pasted into the Handover.

### Task 1: The `--version` contract (case 10) and SPEC §14

**Files:**
- `tests/cli.rs` (modified)
- `SPEC.md` (modified)

**What to implement:** one test, `version_prints_the_name_and_crate_version`, with case
10's four invocations. The behaviour exists today: `vinex --version` prints
`vinex 0.1.0`, and `vinex check --version` exits 2 with
`error[usage]: unexpected argument '--version' found`. So the test passes at once, and
must be seen failing once by breaking it temporarily (for example by expecting
`vinex 0.0.0`). In SPEC §14's first paragraph, after "`--help` and `--version` print
text and exit 0", add:

> `vinex --version` (or `-V`), given before any command, prints `vinex <version>` and a
> newline, where `<version>` is the release's SemVer version (`vinex 0.1.0-alpha.1`);
> `--json` doesn't change it. After a command it is a usage error.

**Acceptance criteria:**
- [x] `cargo nextest run version_prints_the_name_and_crate_version` passes, and was seen
      failing.
- [x] `cargo run -q -- calc --check SPEC.md` passes.

### Task 2: dist builds the Linux archive and the sh installer locally

**Files:**
- `dist-workspace.toml` (new)
- `Cargo.toml` (modified)
- `Cargo.lock` (modified only if cargo rewrites it)
- `.github/dist-sha256.txt` (new)

**What to implement:** the configuration above. Then, locally, with dist 0.34.0 from the
checked download (not `cargo install`, so the binary is the one CI runs), build in a
scratch clone under `/private/tmp`, never in the working tree. On macOS the musl target
can't be built locally, so the local check uses the host target with a temporary
`--target` override in the scratch clone only:
1. `dist build --artifacts=local --target <host>`;
2. copy the manifest into `target/distrib/`;
3. `dist build --artifacts=global --output-format=json > target/distrib/dist-manifest.json`.

**Acceptance criteria:**
- [x] In the scratch clone: `target/distrib/` holds `vinex-<host>.tar.gz`, its
      `.sha256`, `vinex-installer.sh`, `sha256.sum`, `source.tar.gz` and
      `dist-manifest.json`. `grep -c '"x86_64-unknown-linux-musl-static")'
      vinex-installer.sh` is non-zero with the real config.
- [x] Every line of `.github/dist-sha256.txt` was checked against the asset and its
      attestation (7 × exit 0, in the Handover).
- [x] The gate passes.

### Task 3: `scripts/install-check.sh` and its self-test (cases 1–9, 25)

**Files:**
- `scripts/install-check.sh` (new)
- `tests/scripts.rs` (new)

**What to implement:** the script, as specified in the E2E section, and one Rust test,
`install_check_self_test_inverts_pending`. The test runs
`sh scripts/install-check.sh --self-test` and asserts exit 0. It is compiled for Unix
only, with `#![cfg(unix)]` at the top of the file. Write the cases one at a time:
1. Write the case.
2. Run it against a local build (task 2's scratch output, served by `python3 -I -m
   http.server` on 127.0.0.1) and see it pass.
3. Break the expectation and see it print `FAIL`.

Case 9's stub and the `tampered/` and `empty/` directories are created by the script in
temporary directories it removes on exit (`trap`).

**Acceptance criteria:**
- [x] Locally on the host target: `run` prints `ok 1` … `ok 9` and exits 0. Case 9 uses
      the host's own triple in its message.
- [x] `--self-test` exits 0. Making `pending` mode accept a success makes it exit 1
      (seen once).
- [x] `cargo nextest run install_check_self_test_inverts_pending` passes.
- [x] The gate passes.

### Task 4: `release.yml` and `install-check.yml`; the draft pull request

**Files:**
- `.github/workflows/release.yml` (new)
- `.github/workflows/install-check.yml` (new)

**What to implement:**
- The jobs of the table above. `install-check.yml` is `on: workflow_call` with these
  inputs:
  - `runner`
  - `target`
  - `pending` (boolean)
  - `container` (string, empty in this phase)

  It has `permissions: contents: read` and no secrets. Its steps:
  1. check out the repository (`persist-credentials: false`);
  2. download artifact `dist` into a scratch directory;
  3. start the local server in the background on a free port;
  4. run `scripts/install-check.sh` in `run` or `pending` mode.
- The matrix in `release.yml` lists all six targets, with `pending: true` for the five
  of phase 1.

Then push the branch and open the **draft** pull request (design D1):
`gh pr create --draft --title "feat: M4 — installable alpha" --body <summary of the
design and phase status>`. End the PR body with the attribution line from the commit
rules. Read every job's result.

**Acceptance criteria:**
- [x] In the PR's `release.yml` run:
  - `build` and `global` are green;
  - `install-check (ubuntu-22.04, x86_64-unknown-linux-musl)` prints `ok 1` … `ok 9`;
  - the five pending rows are green, each having seen the expected failure.
- [x] The run's artifact `dist` contains exactly: `dist-manifest.json`, `sha256.sum`,
      `source.tar.gz`, `source.tar.gz.sha256`, `vinex-installer.sh`,
      `vinex-x86_64-unknown-linux-musl.tar.gz` and its `.sha256`.
- [x] Case 1's exact stdout and stderr are recorded in the Handover. If the Linux
      `downloading` line differs from the design's §1.1, that is recorded as a design
      correction.
- [x] A one-off check that the cases can fail in CI: a temporary commit that sets a wrong
      expected version makes `install-check` red; the next commit reverts it. Both run
      URLs go in the Handover.

### Task 5: The tag-creation probe (U9, design D15)

**Files:**
- `.github/workflows/release.yml` (modified twice: added, then removed)

**What to implement:** one commit adds a job `ruleset-probe` (on `pull_request` only,
`permissions: contents: write`, no other permission) that runs, with the job's
`GITHUB_TOKEN`:

```bash
gh api -X POST repos/vinexhq/vinex/git/refs -f ref=refs/tags/ruleset-probe-1 -f sha="$GITHUB_SHA"
gh release create ruleset-probe-2 --repo vinexhq/vinex --target "$GITHUB_SHA" --prerelease --notes probe
```

The job **succeeds only if both commands fail** (each refused by the tag ruleset). Push,
read the run, then the next commit removes the job, and push again.

**Acceptance criteria:**
- [x] The probe run shows both commands refused, with GitHub's error text pasted into the
      Handover.
- [x] `gh api repos/vinexhq/vinex/git/matching-refs/tags/ruleset-probe` returns `[]`, and
      `gh release view ruleset-probe-2 --repo vinexhq/vinex` fails (not found).
- [x] (Not triggered: both were refused.) If either command **succeeded**: **stop**. Tell the human, who deletes the probe
      tag or release. Under the design they then choose D15 (b) (a GitHub App) or (c)
      (accept the risk) before phase 2. Agents don't delete tags or releases.
- [x] The job is gone from `release.yml` at the end of the phase.

## Phase acceptance

- [x] Task 0's settings verified; cases 1–10 and 25 pass; cases 11 and 15 fail as pending
      in CI.
- [x] The U9 probe was refused.
- [x] Gate green on every commit (`git rebase --exec`); every commit signed off
      (`git log --format='%(trailers:key=Signed-off-by)' <base>..HEAD` shows one per
      commit).
- [x] Adversarial review in `reviews/m4-installable-alpha/phase-01-thin-path.md`, all
      blockers and should-fix items resolved.

## Handover

**Commits** (base `173ea6b`, the H3 record; every one signed off once, as
`git log --format='%(trailers:key=Signed-off-by)' 173ea6b..HEAD` shows):

| Commit | What | Gate |
|--------|------|------|
| `cbc09f6` | task 1: `--version` test, SPEC §14 | PASS, 718 tests |
| `cb2fb53` | task 2: dist config, `.github/dist-sha256.txt` | PASS, 718 tests |
| `bb15ecb` | task 3: `scripts/install-check.sh`, `tests/scripts.rs` | PASS, 719 tests |
| `1f66e4c` | task 4: `release.yml`, `install-check.yml` | PASS, 719 tests |
| `98a63d8` | task 4: deliberately wrong expected version (temporary) | PASS, 719 tests |
| `47443cd` | task 4: reverts it | PASS, 719 tests |
| `3523118` | task 5: the tag-creation probe (temporary) | PASS, 719 tests |
| `5924495` | task 5: removes it | PASS, 719 tests |

Gate: `/private/tmp/m4-gate.sh`, `set -euo pipefail`, steps chained with `&&`, ending in
`&& echo PASS`, output to a log file: `cargo nextest run`, clippy, fmt,
`calc --check SPEC.md`, `python3 -I scripts/oracle.py --check tests/builtins/`, Windows
clippy (`--target x86_64-pc-windows-msvc`). Seen failing once before use (a badly formatted
dead function appended to `tests/cli.rs`: clippy failed, exit 101, no `PASS`).
`git rebase --exec '<gate>' 173ea6b` ran it on all eight commits: eight × `PASS`, HEAD
unchanged. Test count at the tip: **719** (717 before the phase, + case 10, + case 25).

**Task 0** (H3): the verify output is pasted in task 0 above; all six items present.

**dist digests and attestations** (task 2): the 7 assets of dist v0.34.0, downloaded with
`gh release download` into the empty `/private/tmp/m4-dist-assets`:

| Asset | `shasum -a 256` = line | `gh attestation verify --repo axodotdev/cargo-dist` |
|-------|:---:|:---:|
| `cargo-dist-aarch64-apple-darwin.tar.xz` | OK | exit 0 |
| `cargo-dist-aarch64-unknown-linux-gnu.tar.xz` | OK | exit 0 |
| `cargo-dist-aarch64-unknown-linux-musl.tar.xz` | OK | exit 0 |
| `cargo-dist-x86_64-apple-darwin.tar.xz` | OK | exit 0 |
| `cargo-dist-x86_64-pc-windows-msvc.zip` | OK | exit 0 |
| `cargo-dist-x86_64-unknown-linux-gnu.tar.xz` | OK | exit 0 |
| `cargo-dist-x86_64-unknown-linux-musl.tar.xz` | OK | exit 0 |

The lines also match dist's own `sha256.sum`.

**Local host-target build** (task 2, scratch clone `/private/tmp/m4-scratch`, dist from the
checked aarch64-apple-darwin download, `targets` overridden to `aarch64-apple-darwin` in the
clone only): `dist build --artifacts=local` 15 s cold (13.6 s compiling), 2 s warm; the
global build 1 s. `target/distrib/` then held `vinex-aarch64-apple-darwin.tar.gz`, its
`.sha256`, `vinex-installer.sh`, `sha256.sum`, `source.tar.gz` (+ `.sha256`) and
`dist-manifest.json`; the installer embeds the archive's checksum. With the real config,
`dist plan` lists exactly the phase-1 assets and
`grep -c '"x86_64-unknown-linux-musl-static")' vinex-installer.sh` is 3.

**Script, locally** (task 3, served by `python3 -I -m http.server` on 127.0.0.1): `run`
prints `ok 1` … `ok 9`, exit 0, in 2.1 s, under both `sh` (bash) and `dash`; case 9 expects
`aarch64-unknown-freebsd`, the host's CPU. Each case was seen printing `FAIL <n>` with its
expectation broken (a sed-edited copy of the script). `--self-test` exits 0 in 0.35 s; with
`pending` made to accept a success it exits 1. `shellcheck -s sh` is clean; actionlint is
clean on both workflows.

**CI runs** (draft PR https://github.com/vinexhq/vinex/pull/8; `release.yml`):

| Run | Commit | Result |
|-----|--------|--------|
| [48877916475](https://github.com/vinexhq/vinex/actions/runs/48877916475) | `1f66e4c` | **success**: build 69 s (cold cache), global 16 s, `install-check (ubuntu-22.04, x86_64-unknown-linux-musl) / run` `ok 1` … `ok 9` (9 s), the five pending rows green |
| [48879324723](https://github.com/vinexhq/vinex/actions/runs/48879324723) | `98a63d8` (wrong version) | **failure, as intended**: the run row printed `FAIL 2: expected … vinex 0.1.0-wrong 2, exit 0 / got … vinex 0.1.0 2, exit 0`, cases 1, 3–9 ok, exit 1. build, global and four pending rows green; macos-15 cancelled, never started ("The job was not acquired by Runner of type hosted even after multiple attempts"; GitHub: "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times") |
| [48882244828](https://github.com/vinexhq/vinex/actions/runs/48882244828) | `47443cd` (revert) | run row and four pending rows green, build and global green; macos-15 cancelled again for runner capacity (same annotation), so the run reads "failure" |
| [48885226649](https://github.com/vinexhq/vinex/actions/runs/48885226649) | `3523118` (probe) | **success**, every job, macos-15 included; `ruleset-probe` green (both commands refused) |
| [48886167803](https://github.com/vinexhq/vinex/actions/runs/48886167803) | `5924495` (probe removed; the code tip) | **success**, every job: build, global, the run row `ok 1` … `ok 9`, the five pending rows |

Pending rows, the installer's message in each (cases 11 and 15):

| Row | stderr |
|-----|--------|
| `ubuntu-22.04-arm` (aarch64-unknown-linux-musl) | `ERROR: there isn't a download for your platform aarch64-unknown-linux-gnu` |
| `macos-15` (aarch64-apple-darwin) | `ERROR: there isn't a download for your platform aarch64-apple-darwin` |
| `macos-15-intel` (x86_64-apple-darwin) | `ERROR: there isn't a download for your platform x86_64-apple-darwin` |
| `windows-2022` (x86_64-pc-windows-msvc), Git Bash `sh` | `ERROR: there isn't a download for your platform x86_64-pc-windows-gnu` |
| `windows-11-arm` (aarch64-pc-windows-msvc), Git Bash `sh` | `ERROR: there isn't a download for your platform x86_64-pc-windows-gnu` (Git Bash is x64, emulated) |

The installer names the triple it detects, not the target: the arm64 Linux runner is
glibc, so `-gnu`; Git Bash reports MINGW, so `-pc-windows-gnu`. `pending` asserts the
`there isn't a download for your platform` part only.

**The `dist` artifact** of run 48877916475 (`gh run download -n dist`): exactly
`dist-manifest.json`, `sha256.sum`, `source.tar.gz`, `source.tar.gz.sha256`,
`vinex-installer.sh`, `vinex-x86_64-unknown-linux-musl.tar.gz` (2.2 MB) and its `.sha256`.

**Case 1's exact output** (run 48877916475; `<HOME>` = `/tmp/tmp.yBqn6f1gLc/HQWdKG`).
stderr:

```text
downloading vinex 0.1.0 x86_64-unknown-linux-musl-static
```

stdout:

```text
installing to <HOME>/.local/bin
  vinex
everything's installed!

To add $HOME/.local/bin to your PATH, either restart your shell or run:

    source $HOME/.config/vinex/env.sh (sh, bash, zsh)
    source $HOME/.config/vinex/env.fish (fish)
```

The Linux `downloading` line is the design's §1.1 (`…x86_64-unknown-linux-musl-static`):
no correction.

**The U9 probe** (task 5, run 48885226649, job `ruleset-probe`, `contents: write`, the job's
`GITHUB_TOKEN`): both commands refused, the job printed `refused: 2 of 2`. GitHub's text:

```text
gh: Reference update failed (HTTP 422)
{"message":"Reference update failed","documentation_url":"https://docs.github.com/rest/git/refs#create-a-reference","status":"422"}
```

for `gh api -X POST …/git/refs` (ref `refs/tags/ruleset-probe-1`), and

```text
HTTP 422: Validation Failed (https://api.github.com/repos/vinexhq/vinex/releases)
pre_receive Repository rule violations found

Cannot create ref due to creations being restricted.


Published releases must have a valid tag
```

for `gh release create ruleset-probe-2 … --prerelease`. Afterwards
`gh api repos/vinexhq/vinex/git/matching-refs/tags/ruleset-probe` returned `[]` and
`gh release view ruleset-probe-2 --repo vinexhq/vinex` failed with `release not found`
(exit 1). `5924495` removed the job; `release.yml` has no `ruleset-probe`. Of the two refusals, the
**second** is the one that names the ruleset ("Cannot create ref due to creations being
restricted"). The first, a bare `422 Reference update failed` with no rule text, is
consistent with it but not conclusive on its own: the SHA was the pull request's merge
commit and the probe had no positive control (review F5). The conclusion D15 needs, that
no workflow token can publish a release (which requires a tag), rests on the second.

**`ci.yml` on this branch** (not phase 1's checks; corrected after review F4). The gates
and fuzz jobs pass on every run. The perf failures:
- **Windows, "10,000 cells each MAX a 100,000-cell column of numbers"**
  (`excelmaxnum.vx`, ceiling 30.0 s). The case came with `main`'s last commit, `2769675`
  (M3b), whose `perf.py` says "CI baselines pending". `main` has run it once
  (48815657919): 28.51 s, ok, at 95 % of the ceiling. `main`'s Windows perf job passed in
  all five of its recent runs; `main` never failed this case. On this branch: 18.58 s
  (`98a63d8`, ok), 33.81 s (`47443cd`, run 48882244839, FAIL) and 42.31 s (`5924495`, run
  48886167771, FAIL), a 2.3× spread over four samples. The cause is a ceiling set on
  `main` without a CI baseline, not phase 1: phase 1 changes no Rust source, `ci.yml` or
  `rust-toolchain.toml`, and `ci.yml`'s perf builds with `--release`, which
  `[profile.dist]` doesn't touch.
- **macOS perf** failed once, in 48879324713 (`98a63d8`), e.g. the 1,000,000-row prev()
  running balance at 9.94 s against 7.56 s. `main`'s macOS perf also failed in
  48435545506 and was cancelled in 48576973567. `main`'s other failure, 48815657919, was
  Windows **gates** (`m1b_acceptance` panicked), not perf.

The Windows MAX flake is being fixed separately, on `fix/ci-timing-flakes` (its own pull
request to `main`). PR #8 is red on it until then, and is rebased onto `main` once that
lands. The `main` ruleset requires only the gates and fuzz, which pass.

**Deviations from this plan** (all internal; none is user-visible):
1. `Cargo.toml` also gets `repository = "https://github.com/vinexhq/vinex"`: with
   `hosting = "github"` and no `ci`, dist 0.34.0 refuses to plan without it ("Github CI
   support requires you to specify the URL of your repository"). The POC's `dist init` had
   added it.
2. The per-target manifest is dist's JSON **stdout** of the local build
   (`--output-format=json`), saved as `target/distrib/<target>-dist-manifest.json`, as
   dist's own CI does. `dist build --artifacts=local` writes no manifest file into
   `target/distrib/` to copy. The global job deletes the per-target manifests before
   uploading `dist`, so the artifact holds exactly the seven files.
3. In `install-check.yml` the server and the script run in one step (the server is
   killed by a `trap` when the step ends), rather than a background server step: nothing
   outlives the step on any runner. The free port comes from binding port 0 in Python.
4. Case 9's stub reports FreeBSD on the target's CPU in FreeBSD's words (`amd64` for
   x86_64, `arm64` for aarch64), so the expected triple follows the target
   (`x86_64-unknown-freebsd` on the phase-1 runner, as the table says; the host's own CPU
   locally, as task 3 asks).
5. `--self-test` checks a third thing besides case 25's two: a pending target the
   installer refuses is reported `ok` (exit 0), so a script that fails everything can't
   pass the self-test.
6. The gate also runs the oracle (`python3 -I scripts/oracle.py --check tests/builtins/`).
7. The deliberately red commit expects `"$version-wrong"` rather than a literal, which
   actionlint's shellcheck would flag as an unused variable.
8. Artifacts of `push` runs keep the repository's default retention (`retention-days: 0`);
   pull-request runs keep 7 days.
9. dist runs from its `x86_64-unknown-linux-musl` build on the Linux runners (static; its
   digest is in the checked file like the others).
10. `pending` checks the refusal phrase and an untouched `HOME` (review F6), not the
    triple: the installer names the triple it **detects**, which isn't the row's target.
    Expected per row: `ubuntu-22.04-arm` → `aarch64-unknown-linux-gnu` (a glibc runner);
    `macos-15` → `aarch64-apple-darwin`; `macos-15-intel` → `x86_64-apple-darwin`;
    `windows-2022` and `windows-11-arm` → `x86_64-pc-windows-gnu` (Git Bash reports MINGW,
    and is x64, emulated on arm64). So the `windows-11-arm` row exercises the x64 Git Bash
    path only; its real check is phase 3's PowerShell case 15.
11. The E2E acceptance test isn't "written in full" in phase 1 (review F8): the signed-off
    design chose a **target**-level `PENDING` list (§7), so only targets are pending. Cases
    12–14, 16–24 and 26–29 exist only in the design and arrive with their phases. Case 18
    (the archive lists exactly the entries of §1.3) could run now and fail as pending; it is
    a candidate for phase 2 or 4.
12. SPEC §14 doesn't say what `--version` does **after** a command (review F2), unlike
    design §1.2 and N3 ("after a command it is a usage error"): `vinex eval --version`
    reads `--version` as an expression (`unknown name`, exit 1), and after `check` it is an
    unknown option (`error[usage]`, exit 2). The spec states `--version`/`-V` before the
    command only, and `<version>` as the crate's version. No behaviour changed.

**Review fixes** (review in `reviews/m4-installable-alpha/phase-01-thin-path.md`, base
`0378f44`): `cf6fc97` F1, `0509434` F6, `cf3ccc7` F2, `7040fc0` F3 and F7. Gate:
`git rebase --exec '<gate>' 0378f44` over the four, 4 × `PASS`, 719 tests each. F1 was
reproduced first: the new self-test check failed (siblings `my/precious` and
`cwd/dir/tampered/precious` deleted, `my dir/empty` and `my dir/tampered` left behind),
and `install_check_self_test_inverts_pending` was red. Afterwards `run` against a local
host build served from `/private/tmp/m4 served*dir` printed `ok 1` … `ok 9` and left the
directory as it was. F6's self-test check (an installer that writes to `HOME`, then
refuses) was seen failing first. F7 was checked locally: with an empty served directory
the step fails and prints the server's 404 log.

**Fix re-review fixes** (base `d593d29`): `4272ebe` R2, `7ef66a3` R1, `36c97f1` the same
concurrency fix in `ci.yml`. Gate over the three with `git rebase --exec`: 3 × `PASS`,
719 tests each. Phase 1 is closed.
