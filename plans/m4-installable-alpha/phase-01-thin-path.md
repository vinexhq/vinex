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
- [ ] `cargo nextest run version_prints_the_name_and_crate_version` passes, and was seen
      failing.
- [ ] `cargo run -q -- calc --check SPEC.md` passes.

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
- [ ] In the scratch clone: `target/distrib/` holds `vinex-<host>.tar.gz`, its
      `.sha256`, `vinex-installer.sh`, `sha256.sum`, `source.tar.gz` and
      `dist-manifest.json`. `grep -c '"x86_64-unknown-linux-musl-static")'
      vinex-installer.sh` is non-zero with the real config.
- [ ] Every line of `.github/dist-sha256.txt` was checked against the asset and its
      attestation (7 × exit 0, in the Handover).
- [ ] The gate passes.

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
- [ ] Locally on the host target: `run` prints `ok 1` … `ok 9` and exits 0. Case 9 uses
      the host's own triple in its message.
- [ ] `--self-test` exits 0. Making `pending` mode accept a success makes it exit 1
      (seen once).
- [ ] `cargo nextest run install_check_self_test_inverts_pending` passes.
- [ ] The gate passes.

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
- [ ] In the PR's `release.yml` run:
  - `build` and `global` are green;
  - `install-check (ubuntu-22.04, x86_64-unknown-linux-musl)` prints `ok 1` … `ok 9`;
  - the five pending rows are green, each having seen the expected failure.
- [ ] The run's artifact `dist` contains exactly: `dist-manifest.json`, `sha256.sum`,
      `source.tar.gz`, `source.tar.gz.sha256`, `vinex-installer.sh`,
      `vinex-x86_64-unknown-linux-musl.tar.gz` and its `.sha256`.
- [ ] Case 1's exact stdout and stderr are recorded in the Handover. If the Linux
      `downloading` line differs from the design's §1.1, that is recorded as a design
      correction.
- [ ] A one-off check that the cases can fail in CI: a temporary commit that sets a wrong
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
- [ ] The probe run shows both commands refused, with GitHub's error text pasted into the
      Handover.
- [ ] `gh api repos/vinexhq/vinex/git/matching-refs/tags/ruleset-probe` returns `[]`, and
      `gh release view ruleset-probe-2 --repo vinexhq/vinex` fails (not found).
- [ ] If either command **succeeded**: **stop**. Tell the human, who deletes the probe
      tag or release. Under the design they then choose D15 (b) (a GitHub App) or (c)
      (accept the risk) before phase 2. Agents don't delete tags or releases.
- [ ] The job is gone from `release.yml` at the end of the phase.

## Phase acceptance

- [ ] Task 0's settings verified; cases 1–10 and 25 pass; cases 11 and 15 fail as pending
      in CI.
- [ ] The U9 probe was refused.
- [ ] Gate green on every commit (`git rebase --exec`); every commit signed off
      (`git log --format='%(trailers:key=Signed-off-by)' <base>..HEAD` shows one per
      commit).
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-01-thin-path.md`, all
      blockers and should-fix items resolved.

## Handover

_Filled in by the author: the commit range, the gate result per commit, the test count,
the 7 dist digest and attestation checks, task 0's verify output, case 1's exact output,
the CI run URLs (normal, deliberately red, probe) with per-job results, the probe's error
texts, and deviations._
