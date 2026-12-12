# M4 — Installable alpha

- **Status:** **signed off 2026-12-11** (draft 3; every recommendation accepted, D9 = yes;
  see "Sign-off" below). Reviewed adversarially twice
  (`reviews/m4-installable-alpha/design.md`: B1, S1–S13, N1–N12, then R1–R7; how each was
  handled is in that file's "Changes after review" and "Changes after re-review").
- **Date:** 2026-12-11
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M4. Release criteria it delivers or starts
  (§3): *Distribution*: binaries for the six targets, each executed in CI; the install
  script (sh and PowerShell); artifact attestations on every release artifact.
  *Robustness and security*: `cargo deny` clean; third-party notices bundled.
  *Performance*: measured on the shipped release artifacts (§3 here).
  *Docs and proof*: LICENSE, CHANGELOG, CONTRIBUTING (with roadmap D2's DCO), SECURITY.
  Not here: Homebrew and npm (D6), the signing part of roadmap D9 (D7), minisign (D8).
- **Roadmap preconditions:** met. D2 decided (MIT OR Apache-2.0, spec CC BY 4.0, DCO). D3
  decided; its trademark screening and npm scope check were done on 2026-12-11 and the
  name kept (roadmap D3; npm scope `@vinexhq`). D6 (docs domain) moved to M10 (D14). D8
  records the repository as public since creation (D13). D9 decided (macOS notarisation,
  Windows signing deferred); its timing is D7. The roadmap amendments of §11 were applied
  on 2026-12-11.
- **Verified against:** `2769675` (M3b merged), debug build; POCs on an Apple M1 Pro
  (10 cores, 16 GB), macOS 26.7.3, toolchain 1.100.1, 2026-12-11 (§6). Repository state
  (`gh api`): `vinexhq/vinex` public since creation (`PublicEvent` 2026-12-07T23:19:31Z);
  no branch protection and no rulesets on `main`; every merge to `main` is a squash.
- **Decision numbering:** `D1`–`D15` are this design's (§9). The roadmap's are written
  "roadmap D9".

## Sign-off

Signed off by the human on **2026-12-11**: every recommendation of §9, with an explicit
**yes** to D9.

| # | Decision taken |
|---|----------------|
| D1 | (b) a draft pull request from phase 1; each phase's CI run is its evidence |
| D2 | (c) a hand-written `release.yml` that calls `dist build` and `dist plan` |
| D3 | (a) the human dispatches `release.yml`, then publishes the checked draft; publishing starts `publish.yml` (checks, then `crates-io` approval) |
| D4 | (b) `$XDG_BIN_HOME`, `$XDG_DATA_HOME/../bin`, `~/.local/bin`; env scripts in `~/.config/vinex/` |
| D5 | (b) `.tar.gz` Unix archives |
| D6 | (b) GitHub Releases, the two scripts and crates.io (first version by hand, then trusted publishing); the Homebrew tap moves to M5 |
| D7 | (b) macOS notarisation after M4, before M12; the alpha ships unsigned |
| D8 | (b) minisign-signed checksums at M12 |
| D9 | (a) **yes**: every non-merge pull-request commit carries a `Signed-off-by` matching its author, checked by `scripts/dco-check.sh`; M4's existing commits signed off by one rebase (below); every later commit uses `-s` |
| D10 | (a) `Copyright (c) 2026 The vinex contributors` |
| D11 | (a) GitHub private vulnerability reporting only, acknowledged within 7 days, best effort |
| D12 | (a) `THIRD-PARTY-NOTICES.txt` checked in; CI fails when stale |
| D13 | (a) the repository stays public; `reviews/` absent from `main` at every release |
| D14 | (a) trademark search and npm scope check before phase 1 (done); docs domain waived to M10 |
| D15 | (a) a ruleset on all tags with only Repository admin bypassing; workflows draft, the human publishes |

Human gates done:
- **H1** (2026-12-11): trademark screening recorded in roadmap D3; the human kept the name
  "vinex". The npm scope is `@vinexhq` (`@vinex` was taken).
- **H2** (2026-12-11): this sign-off. The sign-off rebase of D9 follows.

### DCO sign-off rebase

`git rebase --signoff $(git merge-base HEAD origin/main)` over every commit since the merge
base (`2769675`); old → new SHAs below. Every later commit on this branch uses `git commit
-s`.

Run on 2026-12-11; each commit now ends with
`Signed-off-by: Vinicius Dacal <viniciusldacal@gmail.com>`, its author.

| Old | New | Commit |
|-----|-----|--------|
| `5c9c8f3` | `842a75d` | docs(plans): M4 installable alpha design |
| `da9afc2` | `9d25130` | docs(reviews): M4 design adversarial review |
| `d8699a2` | `8a2798c` | docs(plans): M4 design revised after review |
| `2c09f0e` | `1d96633` | docs(reviews): M4 design re-review |
| `82bd904` | `e306a4e` | docs(plans): M4 design draft 3 |
| `d6c7777` | `2b0bc55` | docs(plans): npm scope is @vinexhq (the @vinex scope was taken) |
| `818fd1e` | `edb784f` | docs(plans): record the VINEX trademark screening |
| `483ee4e` | `2e85c24` | docs(plans): M4 signed off; roadmap amendments |

SHAs quoted in `reviews/m4-installable-alpha/design.md` are the old ones.

## Goal

1. **One command installs vinex** on macOS (Apple Silicon and Intel), Linux (x86_64 and
   arm64, glibc or musl hosts: the binary is static) and Windows (x64 and arm64), from a
   GitHub Release, with no Rust toolchain.
2. **Nothing is tested by publishing.** Every pull request, every push to `main` and every
   release run builds the six targets and installs them on a clean runner of each. A
   release publishes **the bytes its own run built and checked**, from the commit on `main`
   it ran on.
3. **Publishing needs the human, technically, for workflows.** A GitHub Release becomes
   public only when the human publishes the draft a release run built and checked: a
   ruleset lets no workflow create a tag (D15), and immutable releases lock a published
   release's assets and tag. crates.io accepts only a job in the `crates-io` environment,
   which waits for the human's approval. No job holds a token it doesn't need. What this
   doesn't stop, and the human's own credentials, which agents use, are in §5.3.
4. **The project can take contributions**: licences, DCO, security policy, changelog, and
   the notices of the code vinex bundles.

Installer wording below is cargo-dist's, quoted as observed; vinex's own CLI changes in one
sentence of the spec (§2).

## 1. Surface

### 1.1 Installing

macOS and Linux. The README shows the form that fails loudly first, since agents run it in
scripts (N1):

```console
$ curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/vinex-installer.sh -o vinex-installer.sh && sh vinex-installer.sh
downloading vinex 0.1.0-alpha.1 aarch64-apple-darwin
installing to /Users/alice/.local/bin
  vinex
everything's installed!

To add $HOME/.local/bin to your PATH, either restart your shell or run:

    source $HOME/.config/vinex/env.sh (sh, bash, zsh)
    source $HOME/.config/vinex/env.fish (fish)
$ vinex --version
vinex 0.1.0-alpha.1
$ vinex eval "1 + 1"
2
```

and then the familiar pipe, with its caveat:

```console
$ curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/vinex-installer.sh | sh
```

The output above was observed in the POC on macOS (§6, D4's install path, a local server
standing in for GitHub). On Linux the first line names the static build,
`downloading vinex 0.1.0-alpha.1 x86_64-unknown-linux-musl-static` (from the generated
script; recorded by case 1 in phase 1). The `downloading` line goes to stderr, the rest to
stdout. When the install directory is already on `PATH`, the lines after
`everything's installed!` are not printed (from the script). A second run reinstalls and
adds no line twice (observed).

**What the sh installer writes** (from the generated script, every line confirmed in the
POC; §7 cases 1, 3–6 assert it). In an empty `HOME`:

```
~/.local/bin/vinex
~/.config/vinex/env.sh
~/.config/vinex/env.fish
~/.config/vinex/vinex-receipt.json
~/.profile                              (created)
~/.zshrc                                (created, whatever the user's shell)
~/.config/fish/conf.d/vinex.env.fish    (always)
```

In general, with `PATH` editing on (the default):
- the binary goes to the first of `$XDG_BIN_HOME`, `$XDG_DATA_HOME/../bin`,
  `~/.local/bin` that is set (D4); `env.sh`, `env.fish` and the receipt go to
  `${XDG_CONFIG_HOME:-~/.config}/vinex/`;
- one line, `. "$HOME/.config/vinex/env.sh"`, is added (once) to `~/.profile` (created if
  missing), to **every existing** one of `.bashrc`, `.bash_profile`, `.bash_login`, and to
  the first existing of `.zshrc`, `.zshenv`, creating `.zshrc` if neither exists;
- `~/.config/fish/conf.d/vinex.env.fish` is always written;
- when `GITHUB_PATH` is set (GitHub Actions), the install directory is appended to that
  file.

With `VINEX_NO_MODIFY_PATH=1`: only the binary and the receipt. With
`VINEX_UNMANAGED_INSTALL=<dir>`: only `<dir>/vinex` (observed); this is the form for
agents and CI, and the README gives it.

Windows (PowerShell installer, run by Windows PowerShell 5.1 as `powershell.exe`):

```console
> powershell -ExecutionPolicy Bypass -c "irm https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.1/vinex-installer.ps1 | iex"
downloading vinex 0.1.0-alpha.1 (x86_64-pc-windows-msvc)
installing to C:\Users\alice\.local\bin
  vinex.exe
everything's installed!

To add C:\Users\alice\.local\bin to your PATH, either restart your shell or run:

    set Path=C:\Users\alice\.local\bin;%Path%   (cmd)
    $env:Path = "C:\Users\alice\.local\bin;$env:Path"   (powershell)
> vinex --version
vinex 0.1.0-alpha.1
> vinex eval "1 + 1"
2
```

From the generated script: the binary goes to `$env:XDG_BIN_HOME`, else
`$env:XDG_DATA_HOME/../bin`, else **PowerShell's `$HOME` automatic variable** joined with
`.local\bin` (not `$env:USERPROFILE`; under 5.1, `$HOME` may come from `HOMEDRIVE` and
`HOMEPATH`); the receipt goes to `$env:XDG_CONFIG_HOME\vinex`, else `$env:LOCALAPPDATA\vinex`;
the directory is added to the user `Path` in `HKCU\Environment`, and to `GITHUB_PATH` when
set. The output above is case 16's in phase 3 (run 48932537197, `powershell.exe` 5.1 on
windows-2022, a local server standing in for GitHub, the user and version substituted):
every line goes to stdout, the first names the target detected (`aarch64-pc-windows-msvc`
on windows-11-arm, whose 5.1 reports the OS architecture). With `XDG_BIN_HOME` set (case
15), the same lines name that directory, without a trailing `\`, and so does the entry
added to the user `Path`. The `Path` edit reaches new shells only; the current one needs
the line printed. A missing archive (case 17, `VINEX_DOWNLOAD_URL` at an empty directory)
exits 1, nothing installed:

```console
downloading vinex 0.1.0 (x86_64-pc-windows-msvc)
failed to download from http://127.0.0.1:58622/empty
  failed to download http://127.0.0.1:58622/empty/vinex-x86_64-pc-windows-msvc.zip to C:\Users\runneradmin\AppData\Local\Temp\b04a69b6-faf9-43b2-beb3-8d1cef34b466\vinex.zip: The remote server returned an error: (404) Not Found.
failed to download binaries
```

`%USERPROFILE%\.local\bin` is an unusual place on Windows (D4); the README says where the
binary went and how to remove it.

**Alphas are pinned by tag.** A `0.1.0-alpha.N` release is a GitHub *prerelease*, which
`releases/latest/download/…` never serves, so every alpha one-liner names its tag.

**Installer environment** (dist's; README lists all of them, N2):

| Variable | Effect |
|----------|--------|
| `VINEX_INSTALL_DIR`, `CARGO_DIST_FORCE_INSTALL_DIR` | install there |
| `VINEX_UNMANAGED_INSTALL=<dir>` | install only the binary there: no receipt, no `PATH` edits |
| `VINEX_NO_MODIFY_PATH=1`, `INSTALLER_NO_MODIFY_PATH=1` | no `PATH` edits |
| `XDG_BIN_HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME` | move the binary, the env scripts and the receipt |
| `VINEX_DOWNLOAD_URL`, `INSTALLER_DOWNLOAD_URL` | download from another base URL. **`INSTALLER_DOWNLOAD_URL` is generic**: a value set for another dist-built tool also redirects vinex |
| `VINEX_INSTALLER_GITHUB_BASE_URL` | another GitHub host |
| `VINEX_GITHUB_TOKEN` | sent as `Authorization: Bearer` to **whatever download URL is in use**, mirrors included; don't set it with a mirror |
| `HTTPS_PROXY`, `ALL_PROXY` | proxy |

The installer doesn't insist on HTTPS for an overridden URL (the POC served `http://`).

**Uninstalling** (README, N12): delete the binary, `~/.config/vinex/` (Windows:
`%LOCALAPPDATA%\vinex\`), the `. "$HOME/.config/vinex/env.sh"` lines in the rc files listed
above and the fish `conf.d` file, or on Windows the `Path` entry.

**Errors** (observed in the POC with the sh installer; §7 cases 7–9 and 28):

```console
$ curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.99/vinex-installer.sh | sh
curl: (22) The requested URL returned error: 404
$ echo $?
0
```

With the pipe, an unknown version fails in `curl` and `sh` runs an empty script: exit 0,
nothing installed. The download-then-run form above exits 22 at `curl`; so does the pipe
under `set -o pipefail`.

```console
$ VINEX_DOWNLOAD_URL=http://127.0.0.1:8765 sh vinex-installer.sh   # archive altered by one byte
downloading vinex 0.1.0-alpha.1 aarch64-apple-darwin
ERROR: checksum mismatch
            want: ba7624702e589d1c4fdeab08646e80604843279cd2e8f31109e214c36baf6a8d
            got:  8b9e01e98ceb55266c1ff4b170dc9c9ed9504db71e2d2ce2098b51a77d34530c
$ echo $?
1
$ sh vinex-installer.sh                                            # on FreeBSD
ERROR: there isn't a download for your platform x86_64-unknown-freebsd
$ echo $?
1
```

What these checks do and don't guarantee is §5.3.

### 1.2 `vinex --version`

```console
$ vinex --version
vinex 0.1.0-alpha.1
$ vinex -V
vinex 0.1.0-alpha.1
$ vinex --json --version
vinex 0.1.0-alpha.1
$ vinex check --version
error[usage]: …
$ echo $?
2
```

Unchanged in behaviour (clap prints `vinex <CARGO_PKG_VERSION>`; `vinex 0.1.0` today); the
version becomes `0.1.0-alpha.1` in phase 6, and the spec pins the format (§2). The flag
belongs to `vinex` itself, before any command; after a command it is a usage error as
today (N3).

### 1.3 Release assets

For release `v0.1.0-alpha.1` (from `dist build` and `dist plan` in the POC, §6):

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

18 files. `dist-manifest.json` is the merged manifest: dist prints it on stdout and the
`global` job writes it to that file (§3.2; POC: no build step writes it). Each
archive holds, inside its `vinex-<target>/` directory:

```
CHANGELOG.md
LICENSE-APACHE
LICENSE-MIT
README.md
THIRD-PARTY-NOTICES.txt
vinex            (vinex.exe on Windows)
```

Every one of the 18 files has a GitHub artifact attestation made by `release.yml` in the
release run, on `main`. A user who downloads by hand checks provenance with:

```console
$ gh attestation verify vinex-x86_64-unknown-linux-musl.tar.gz --repo vinexhq/vinex \
    --signer-workflow vinexhq/vinex/.github/workflows/release.yml \
    --source-ref refs/heads/main
$ sha256sum -c vinex-x86_64-unknown-linux-musl.tar.gz.sha256
vinex-x86_64-unknown-linux-musl.tar.gz: OK
```

(`gh` prints its own report; the tests check its exit code.) The release is titled from the
changelog heading (`0.1.0-alpha.1 - <date>`, as dist renders `## [0.1.0-alpha.1] - <date>`)
and its body is that section followed by dist's install and download tables.

### 1.4 Cargo

With D6, `cargo install vinex --version 0.1.0-alpha.1 --locked` builds from crates.io
(cargo never picks a prerelease without `--version`). The package holds `src/`,
`Cargo.toml`, `Cargo.lock`, `README.md`, `CHANGELOG.md`, the licences and the notices; not
`tests/`, `plans/`, `reviews/`, `fuzz/`, `scripts/`, `examples/` or `SPEC.md` (`SPEC.md` is
read only inside `#[cfg(test)]`, `src/text.rs:754`).

### 1.5 Repository files

| File | Content |
|------|---------|
| `LICENSE-MIT`, `LICENSE-APACHE` | the code licences (roadmap D2); copyright line per D10 |
| `SPEC.md` (header) | "This specification is licensed under CC BY 4.0" with the licence URL (§2) |
| `CONTRIBUTING.md` | build and test commands (from CLAUDE.md), the DCO 1.1 text and `git commit -s`, what a pull request needs, and **Releasing** (the human steps of §10) |
| `SECURITY.md` | supported versions (the latest 0.1 prerelease, then 0.1.x), how to report (D11), scope (the threat model of SPEC §14.6), and the integrity guarantees of §5.3 |
| `CHANGELOG.md` | Keep a Changelog 1.1.0 (`## [Unreleased]`, `## [0.1.0-alpha.1] - 2026-12-…`; dist reads the bracketed form, §6) |
| `THIRD-PARTY-NOTICES.txt` | generated by `cargo-about` (§4), checked in |
| `dist-workspace.toml` | dist's config (§3) |
| `.github/workflows/release.yml` | the hand-written build, check and draft-release workflow (D2, §3.2) |
| `.github/workflows/publish.yml` | runs when the human publishes a release (or by dispatch with a tag): checks it, then crates.io (§3.2) |
| `.github/workflows/install-check.yml` | reusable: the install checks on a run's artifacts |
| `.github/dist-sha256.txt` | the SHA-256 of each dist 0.34.0 binary the workflow downloads (§5.3) |
| `scripts/install-check.sh`, `scripts/install-check.ps1` | the install checks (§7) |
| `scripts/dco-check.sh`, `scripts/release-check.sh`, `scripts/crate-published.sh` and their tests in `tests/scripts/` | small checks with fixture tests (§7) |
| `about.toml`, `about.hbs`, `deny.toml` | notices and dependency policy |

README: the "Build" section becomes **Install** (§1.1's forms for the current alpha, the
unmanaged form for agents, `cargo install` per D6, the variables, uninstalling, manual
verification with `gh attestation verify`), then Build; "Prototype status" names the alpha.

## 2. Spec changes

- **§14 (CLI), first paragraph:** after "`--help` and `--version` print text and exit 0",
  add: "`vinex --version` (or `-V`), given before any command, prints `vinex <version>`
  and a newline, where `<version>` is the release's SemVer version
  (`vinex 0.1.0-alpha.1`); `--json` doesn't change it. After a command it is a usage
  error." The behaviour exists; the sentence makes the format part of the CLI contract
  (roadmap §2 item 2), because installers, the E2E test and agents read it.
- **Header:** one line stating the specification's licence, CC BY 4.0 (roadmap D2), with
  the licence's URL. Not behaviour.
- Nothing else. Installers are not vinex and don't touch §14.6 (evaluation still never
  reaches the network); no command, flag, exit code, JSON shape or file semantics change.

## 3. Pipeline

### 3.1 dist's role

dist 0.34.0 builds the archives, the installers, the checksums, the manifests and the
release notes. Its **generated** CI is not used (D2): the review showed it can't be gated
by an environment, passes `secrets: inherit` to every custom job, keeps
`contents: write` at the top level, downloads dist unverified (on Windows with no checksum
at all), publishes on a tag push in parallel with the checks, and runs custom publish jobs
after a check job in a way that skips them silently (review S2, S3, S5, S6, S12).
`release.yml` is written by hand and calls dist's CLI, mirroring the steps dist's own
workflow runs (`dist build --artifacts=local`, copying each manifest, then
`--artifacts=global`), which the POC reproduced locally.

`dist-workspace.toml`:

```toml
[workspace]
members = ["cargo:."]

[dist]
cargo-dist-version = "0.34.0"
hosting = "github"            # no `ci`: dist generates no workflow (POC: without either, dist panics)
installers = ["shell", "powershell"]
targets = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-musl",
           "aarch64-unknown-linux-musl", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"]
unix-archive = ".tar.gz"                                                   # D5
install-path = ["$XDG_BIN_HOME/", "$XDG_DATA_HOME/../bin", "~/.local/bin"] # D4
install-updater = false
include = ["THIRD-PARTY-NOTICES.txt"]
```

In `Cargo.toml`: `[profile.dist]` (`inherits = "release"`, `lto = "thin"`, dist's
default); `[package.metadata.dist] dist = true` while `publish = false` stays (removed with
it in phase 6 under D6). `msvc-crt-static` stays dist's default (static CRT on Windows).

### 3.2 `release.yml`

Two workflows. `release.yml` runs on `pull_request`, `push` to `main` and
`workflow_dispatch` (the release, D3); it builds, checks and, on dispatch, prepares a
draft release. `publish.yml` runs on `release: published` (an event only the human's
publish can cause, D15) and on `workflow_dispatch` with a tag (to re-run the checks); it
checks the published release, then publishes the crate. No workflow has a tag trigger. Top level `permissions: {}`; each job lists its
own. No job uses `secrets:` other than its own `GITHUB_TOKEN`; reusable workflows are
called without `secrets: inherit`. Every `actions/checkout` has
`persist-credentials: false`; actions are pinned by SHA (roadmap §10). Workflow artifacts
of pull-request runs keep 7 days (N6).

| Job | Needs | Runs on | Events | Permissions | What it does |
|-----|-------|---------|--------|-------------|--------------|
| `build` (×6) | — | macos-15 (aarch64-apple-darwin), macos-15-intel (x86_64-apple-darwin), ubuntu-22.04 (x86_64 musl), ubuntu-22.04-arm (arm64 musl), windows-2022 (x64), windows-11-arm (arm64) | all | `contents: read` | download dist for the runner and check it against `.github/dist-sha256.txt`; install `musl-tools` on Linux; `dist build --artifacts=local --target <t> [--tag v<version>]`; upload the archive, its `.sha256` and the manifest |
| `global` | `build` | ubuntu-22.04 | all | `contents: read` | `dist build --artifacts=global --output-format=json > target/distrib/dist-manifest.json`: installers with embedded checksums, `sha256.sum`, source tarball, and the merged manifest (title and notes in it) |
| `install-check` (reusable, ×9) | `global` | §7's runners and containers | all | `contents: read` | §7 cases 1–9, 11–18 on this run's artifacts, served from 127.0.0.1 |
| `perf` (×3) | `build` | ubuntu-latest (x86_64 musl), macos-15 (aarch64-apple-darwin), windows-latest (x64) | all | `contents: read` | `scripts/perf.py` on the binary **from that target's archive**, `--enforce` (S7) |
| `release-check` | — | ubuntu-latest | dispatch | `contents: read` | `scripts/release-check.sh`: run on `main`; tag `v<version>` absent; changelog section present; `cargo deny check advisories` |
| `draft-release` | all above | ubuntu-latest | dispatch on `main` | `contents: write`, `id-token: write`, `attestations: write` | create a **draft** release `v<version>` targeting `github.sha` with the 18 files, titled and described from the manifest; attest all 18; download the draft's assets and compare each digest with the run artifact's; `gh attestation verify` each (`--source-ref refs/heads/main`); write the draft's URL and the 18 digests to the run summary. A draft creates no tag |

`publish.yml`:

| Job | Needs | Runs on | Permissions | What it does |
|-----|-------|---------|-------------|--------------|
| `verify-release` (×7) | — | six clean runners, one more for case 28 | `contents: read` | §7 cases 26–28 against the published release |
| `publish-crates` | `verify-release` | ubuntu-latest | `id-token: write`; **environment `crates-io`** | waits for the human's approval; `scripts/crate-published.sh vinex <version>`: published → skip, not published → `cargo publish --locked` via trusted publishing from the tag's checkout, error → fail |
| `verify-crate` | `publish-crates` | ubuntu-latest (no Rust cache) | `contents: read` | §7 case 29 |

**The same bytes.** A release run builds `main`'s head at dispatch time, checks those
artifacts in its own `install-check` and `perf` jobs, and `draft-release` uploads exactly
those artifacts (downloaded from the run) into the draft the human then publishes. The squash commit is therefore
both what was checked and what is tagged; no tree comparison is needed (review S5). The
`push`-to-`main` runs check every squash commit too, and the `main` ruleset (H3) requires
pull requests to be up to date before merging.

**Failure handling.** Any job failing stops everything after it (`needs`). Before the
human publishes the draft, nothing is public; a failed or unwanted draft is deleted. If
`verify-release` fails, the release is public and `publish-crates` doesn't run; the human
follows §10's recovery. `publish.yml` can be dispatched with a tag to re-run the checks at
any time (S3); a re-run reaches `publish-crates` only through another approval, and skips
a version already published.

**Who can publish** (D15, H3). A ruleset on **all** tags restricts creation, update and
deletion, with **Repository admin** the only bypass (the human). No workflow token can
create a tag, so no workflow can publish a release; `draft-release` makes only a draft,
and the human's "Publish release" creates the tag `v<version>` at the run's commit.
**Immutable releases** are on: once published, a release's assets and tag can't be
changed. Draft releases stay editable by any job with `contents: write` (§5.3).

**The `crates-io` environment** (H3): required reviewer the human; administrators can't
bypass it; "prevent self-review" off (the human publishes the release and approves);
deployment refs `main` and tags `v*` (`release: published` runs on the tag's ref, which
only the human can create); no secrets. crates.io's trusted publisher is registered with
workflow `publish.yml` **and** environment `crates-io` (H6), so an OIDC token from any
other workflow or job is refused (review S2 (a)). Future publish secrets (Apple, npm) go
into environments, never repository secrets.

**dist itself.** Each runner downloads the dist 0.34.0 archive for its host from
`https://github.com/axodotdev/cargo-dist/releases/download/v0.34.0/` and checks its
SHA-256 against `.github/dist-sha256.txt`, which holds the digests of dist's `sha256.sum`
after `gh attestation verify --repo axodotdev/cargo-dist` passed on each asset (POC: done
for `cargo-dist-aarch64-apple-darwin.tar.xz`; phase 1 does the rest). `windows-11-arm`
runs the x64 dist under emulation (dist publishes no arm64 Windows binary). No `pip
install cargo-xwin`: Windows arm64 is built natively (U5's fallback pins it by hash).

**musl allocator.** `mimalloc` becomes a dependency for `target_env = "musl"` only, and the
global allocator is chosen by `cfg(target_env = "musl")`; the `mimalloc` feature and the
perf job's report-only musl entry are deleted (M1a POC: about 25% faster on the
allocation-heavy cases; M1b's sign-off "musl ships with `mimalloc`, to be confirmed in
M4").

**Performance on the shipped artifacts** (S7). `perf` moves from `ci.yml` into
`release.yml` and times the binary taken from the archive the same run built: on a release
run, the bytes published. Roadmap §3's criterion holds as written. Baselines are
re-recorded in phase 2 (thin LTO, static CRT on Windows).

**Versions** (N10). `Cargo.toml` carries the version of the release being prepared or last
made: after alpha.N ships, `main` reports `vinex 0.1.0-alpha.N` until the next release
pull request bumps it (a non-goal: telling development builds apart by `--version`). The
release tag is always `v` + that version; `release-check` refuses a version whose tag
exists, and `draft-release` names the draft after the manifest's `announcement_tag`.

## 4. Third-party notices and dependency policy

- **Notices:** `cargo-about` 0.9.3 (a tool installed in CI and by contributors who change
  dependencies, not a crate dependency) renders `about.hbs` into `THIRD-PARTY-NOTICES.txt`
  from the crates' own licence files, for the six targets (`about.toml`: `targets`,
  `ignore-dev-dependencies`, `ignore-build-dependencies`, accepted licences as
  `deny.toml`). The template omits vinex itself and adds fixed sections no crate provides:
  the Rust standard library (MIT OR Apache-2.0), musl libc (MIT, in the Linux binaries)
  and, if U11 says so, the MSVC runtime. `mimalloc`'s C code comes in through its crate
  (MIT). The file is checked in (D12); CI regenerates it with `--frozen` and fails on any
  difference. POC: 39 crates, 14 licence sections, 446 lines, identical offline (§6).
- **`cargo deny`** 0.22.3. `deny.toml`: licences `MIT`, `Apache-2.0`, `Unicode-3.0`,
  `Zlib`, `Unlicense`; `yanked = "deny"`; unknown registries and git sources denied;
  wildcard versions denied; duplicate versions warn. In CI (N8): `bans`, `licenses` and
  `sources` on every pull request and push to `main` (they change only with the
  dependency graph); `advisories` on pushes to `main`, on a daily schedule, on pull
  requests that change `Cargo.toml` or `Cargo.lock`, and in `release-check` (blocking a
  release). So a new advisory doesn't turn unrelated pull requests red, but it is seen
  within a day and can't ship. POC: licences, bans and sources pass today; advisories find
  no vulnerability but two **yanked** crates, `serde` and `serde_core` 1.0.229
  (`serde_core` is in the shipped binary through `serde_json`), fixed by
  `cargo update -p serde` to 1.0.230 in phase 4.
- **No new crate dependency.** `mimalloc` already is one (now target-gated). Tools added,
  CI-installed at pinned versions with `--locked`: `cargo-about`, `cargo-deny`; dist as a
  verified binary (§3.2).

## 5. Non-goals, unknowns and accepted risks

### 5.1 Non-goals

- **Homebrew tap and npm** (roadmap D3 channels): npm is M5's by the roadmap; the tap goes
  with it (D6).
- **Signing**: macOS notarisation (roadmap D9) is not in M4 (D7); Windows signing stays
  deferred (roadmap D9). The one-liners use `curl` and `irm`, which don't set the
  quarantine attribute or Mark of the Web, so Gatekeeper and SmartScreen don't stop them;
  a binary downloaded with a browser is stopped, and the README says how to clear it.
- **minisign-signed checksums** (roadmap §10): M12 (D8).
- **Changing dist's installers** (a PowerShell checksum check, a `shasum` fallback,
  HTTPS-only mirrors): they are used as generated; the gaps are §5.3.
- **dist's generated CI** (D2).
- **Other targets** (glibc builds, 32-bit, FreeBSD, RISC-V) and **other package managers**
  (winget, Scoop, apt, Nix); **a self-updater**; **a custom install domain** (roadmap D6,
  D14); **SBOM, `cargo-auditable`, reproducible-build checks** (M12 may take
  them; immutable releases are on from M4, H3); **the release-candidate process** (M12).
- **A rehearsal release in a throwaway repository** (draft 1's D2 (b)): every job except
  the drafting and the crate publish runs on each pull request and on `main`, and the
  GitHub release is a draft, checked, until the human publishes it (§3.2).

### 5.2 Unknowns

| # | Unknown | Resolution |
|---|---------|------------|
| U1 | cargo-dist version and config | **Resolved by POC (§6):** 0.34.0 (crates.io `max_version`, 2026-11-02), §3.1. An upgrade is its own pull request: new digests in `.github/dist-sha256.txt` (each asset attestation-verified), and the CI run as evidence |
| U2 | Testing without publishing | **Resolved by design (§3.2, D2, D3):** every job but the drafting and the crate publish runs on pull requests, `main` and the release run; the GitHub release is a checked draft until the human publishes it; post-publish checks are re-runnable |
| U3 | Licence | **Decided by roadmap D2.** Left: the copyright line (D10) and the DCO's reach (D9); CC BY is a SPEC header line, so archives carry no unrelated licence file |
| U4 | Signing and notarisation | Roadmap D9 decided *what*; D7 proposes *when*. dist 0.34.0 codesigns macOS binaries experimentally (`CODESIGN_*` variables) but doesn't notarise (`src/sign/macos.rs`: "in the future, this module will also support notarization"); notarising a bare binary is a custom job (`notarytool submit`; a bare Mach-O can't be stapled), designed with its own POC once the Apple account exists |
| U5 | `aarch64-pc-windows-msvc` built natively on `windows-11-arm` | Phase 3 runs it: the x64 dist under emulation, Rust from `rustup` if the image lacks it (pinned toolchain from `rust-toolchain.toml`). Fallback: cross-compile on `ubuntu-22.04` with `cargo-xwin` installed by `pip install --require-hashes` at a pinned version, still installed and run on `windows-11-arm` (which "executed in CI" requires) |
| U6 | `mimalloc` on `aarch64-unknown-linux-musl` (native arm runner, `musl-tools`) | Phase 2 CI. Fallback: system allocator on arm64 musl, timings reported by `perf` |
| U7 | PowerShell installer: output, a missing artifact, and how `$HOME` resolves under 5.1 on the runner | Phase 3: case 15 isolates by `XDG_BIN_HOME` and `LOCALAPPDATA`; case 16 asserts the path the installer *reports* equals `powershell.exe`'s own `$HOME` + `\.local\bin`; the output goes into §1.1 |
| U8 | Linux output; slim containers | Phase 1 records the Linux output (case 1); phase 2 runs `debian:bookworm-slim` with `curl` only and `alpine:3` with busybox only (cases 12–13), with a `.tar.xz` control in case 12 |
| U9 | Whether the tag ruleset refuses a tag a workflow token creates **through the API** (a git ref, and a release published on a new tag), not only by `git push` | Phase 1, after H3: a one-off job in the draft pull request, `contents: write`, tries `gh api -X POST repos/vinexhq/vinex/git/refs -f ref=refs/tags/ruleset-probe-1 -f sha=<sha>` and `gh release create ruleset-probe-2 --target <sha> --prerelease --notes probe`; both must be refused. The job is removed in the next commit; the run URL goes in the Handover. If either succeeds, the probe tag or release is deleted, and the human chooses between D15 (b) and (c) before phase 2 |
| U10 | crates.io trusted publishing for a crate's first version | **Resolved by the review**: the first version is published by hand (H6); the publisher matches the caller workflow (`publish.yml`) and, when configured, the environment |
| U11 | Whether the statically linked MSVC runtime needs a notice | Phase 4 reads Visual Studio's distributable-code terms; the template gets a section if they require one |
| U12 | Pull-request CI time (six release builds, nine install checks, three perf runs) | Measured in phases 2–3, recorded in the Handover; past about 15 minutes of wall time, raised with the human |

### 5.3 Integrity guarantees and accepted risks (S12, R1, R2)

What a user gets, exactly:
- **One-liners** trust HTTPS to `github.com` and GitHub's release storage. The sh
  installer then checks the archive's SHA-256 against the value embedded in the installer
  **from the same release**: this catches corruption and a tampered mirror
  (`VINEX_DOWNLOAD_URL`), not a tampered release; it is skipped, with a message, when
  `sha256sum` is missing (no `shasum` fallback). The PowerShell installer checks nothing.
- **Published releases don't change**: immutable releases lock the assets and the tag.
- **Manual downloads** can be verified with `gh attestation verify … --signer-workflow
  vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` (§1.3): proof
  that `release.yml`, run on `main`, produced those bytes. No installer does this for the
  user.
- **crates.io** builds from source with the user's toolchain; `--locked` uses the packaged
  lock file.

Accepted risks, recorded:
- **Anyone who can push a workflow file** (the human, and agents under D1) can, from a
  branch, run a job with `contents: write` and `id-token: write`. Such a job can't create a
  tag (D15), so it can't publish a release, and can't change a published one. It can:
  - create draft releases, which the public doesn't see. The human publishes only the
    draft whose URL the release run printed;
  - make attestations, but from a branch: they fail `--source-ref refs/heads/main`;
  - **replace an asset of the real draft** between `draft-release` and the human's
    publish (minutes). This isn't prevented. It is detected after publishing, before
    crates.io: a binary from elsewhere fails `vinex --version` = `<version>` (case 26)
    or the attestation check (case 27). An attestation binds an asset to neither a
    name nor, alone, a commit, so case 27 also checks the archives against `sha256.sum`
    and their `.sha256` files (an attested archive under another one's name fails), and
    verifies each attestation with `--source-digest <tag commit>` (another build of the
    same version fails) (`scripts/verify-assets.sh`, phase 6 review S1). Recovery is
    §10's.
- **The human's credentials.** Agents act with the human's GitHub identity, which is
  Repository admin and so bypasses the tag ruleset. With it, an agent could push a `v*`
  tag, publish a draft, dispatch a release or approve `crates-io` (admin bypass is off on
  the environment, but the human is its reviewer). `workflow.md` forbids all four. H4's
  narrower token technically removes dispatching and approving. Tag creation and
  publishing still bypass the ruleset, because they act as the human. Only a separate
  non-admin identity for agents (a machine account the human would create) would close
  that; it isn't proposed for M4.
- **The build trusts** GitHub's runner images, `rustup` and crates.io (downloads over
  HTTPS; `Cargo.lock` pins crate checksums), and dist 0.34.0 (pinned by digest, verified
  once by attestation).
- **Installer gaps** above (same-release checksum, no PowerShell check, no `shasum`
  fallback, mirrors over HTTP, `VINEX_GITHUB_TOKEN` sent to any download URL) are dist's;
  documented in README and SECURITY, not patched.
- **Pull-request artifacts** (binaries and installers built from a branch) can be
  downloaded by any signed-in GitHub user for their 7-day retention. They are not
  releases, are not attested, and their installers point at a release URL that doesn't
  exist until a release is made.

## 6. POC results

All in `/private/tmp/m4-poc` (a `git clone` of `2769675`), never in the repository; no
push, tag or release. Tools installed with `--root /private/tmp/m4-poc/tools`.

**Question 1: which cargo-dist, and what does `dist init` produce for vinex?**
*Tried:* `cargo install cargo-dist --version 0.34.0 --locked` (latest on crates.io;
0.33.1 the same day, 0.32.0 in May) — **1 min 18 s**. `dist init --yes`: **0.8 s**, then
fails: "This workspace doesn't have anything for dist to Release!", because
`publish = false` hides the binary; `[package.metadata.dist] dist = true` fixes it.
`dist init --yes -t … -i shell -i powershell` *adds* the requested targets to its defaults
(eight targets, including two glibc ones). Generated: `dist-workspace.toml`,
`[profile.dist]` (thin LTO), and a 304-line `.github/workflows/release.yml`.
*Learned:* the generated workflow's defaults: runners macos-15, macos-15-intel,
ubuntu-22.04 (x86_64 musl, `apt-get install musl-tools`), ubuntu-22.04-arm, windows-2022,
and **ubuntu-22.04 for arm64 Windows** (cross-compiled with `cargo-xwin`, never executed);
actions on floating tags; dist installed by `curl | sh` (and `irm | iex` on Windows).
The review then generated the full draft-1 config and found the problems listed in §3.1,
which led to D2.

**Question 2: what does a release contain, and what does dist refuse?**
*Tried:* `dist plan`; `dist plan --tag v0.1.0-alpha.1` with `Cargo.toml` at
`0.1.0-alpha.1`; `dist plan --tag v0.1.0-alpha.2` against it; `CHANGELOG.md` with
`## 0.1.0-alpha.1 - 2026-12-11`, then with `## [0.1.0-alpha.1] - 2026-12-11`.
*Learned:* the asset list of §1.3; `announcement_is_prerelease: true` for an alpha; a tag
that doesn't match the crate version **exits 255** ("This workspace doesn't have anything
for dist to Release!"); both changelog forms give the title `0.1.0-alpha.1 - 2026-12-11`
and the section as the notes; archives auto-include `README.md`, `LICENSE*`,
`CHANGELOG*`, plus `include`.

**Question 3: can the installers be tested without publishing?**
*Tried:* `dist build --artifacts=local --target aarch64-apple-darwin` (cold: **15.5 s**,
13.2 s compiling; warm 11.0 s), its JSON manifest copied into `target/distrib` as dist's
CI does, then `dist build --artifacts=global` (**1.3 s**). Served `target/distrib` with
`python3 -I -m http.server` on 127.0.0.1; ran the sh installer with `VINEX_DOWNLOAD_URL`,
`env -i`, a scratch `HOME`, the default macOS `PATH`.
*Learned:*
- Installs in **0.18 s**; `vinex --version` → `vinex 0.1.0-alpha.1`; `vinex eval "1 + 1"`
  → `2`; a rerun adds no line twice.
- Checksums are embedded only when the global build sees the per-target manifests; then a
  one-byte change fails with `ERROR: checksum mismatch`, exit 1, nothing installed.
  Without `sha256sum` on `PATH` (macOS keeps it in `/sbin`) verification is skipped with a
  message.
- Missing archive: exit 1, `failed to download …`; fake `uname` reporting FreeBSD:
  exit 1, `ERROR: there isn't a download for your platform x86_64-unknown-freebsd`;
  unknown version through the pipe: exit 0 (22 with `pipefail`).
- `vinex-installer.ps1` contains no hash check; it resolves the install directory from
  PowerShell's `$HOME` and the receipt from `XDG_CONFIG_HOME` or `LOCALAPPDATA`.
- Writes: in an empty `HOME`, exactly the seven files of §1.1; with `.bashrc` and
  `.zshenv` present, `.profile` (created), `.bashrc` and `.zshenv` get the line and no
  `.zshrc` is created; `GITHUB_PATH` receives the install directory;
  `VINEX_UNMANAGED_INSTALL=<dir>` writes only `<dir>/vinex`. dist's default `CARGO_HOME`
  layout writes `~/.cargo/env`, the file rustup also owns (D4).
- Sizes (aarch64 macOS): binary 4.69 MB; `.tar.xz` 1.25 MB; `.tar.gz` 1.83 MB (D5).

**Question 4: can dist build without its generated CI, and is its own download
verifiable?** (after the review)
*Tried:* the §3.1 config without `ci`: first with no `hosting`, then `hosting = "github"`;
local and global builds and `dist plan --tag`; `gh release download v0.34.0 --repo
axodotdev/cargo-dist`, `sha256.sum`, `gh attestation verify --repo axodotdev/cargo-dist`.
*Learned:* without `ci` and `hosting`, `dist build` panics ("couldn't find the release!?");
with `hosting = "github"` local and global builds, embedded checksums, the GitHub URLs in
the installers and the release notes all work, and dist checks no workflow file. dist's
release has archives for `aarch64-apple-darwin`, `x86_64-apple-darwin`,
`{x86_64,aarch64}-unknown-linux-{gnu,musl}` and `x86_64-pc-windows-msvc` (no arm64
Windows); `cargo-dist-aarch64-apple-darwin.tar.xz` matches its `sha256.sum` line
(`d1eec30e…1890`) and its attestation verifies (exit 0).

**Question 5: notices and dependency policy.**
*Tried:* `cargo install cargo-about --version 0.9.3 --locked --features cli` (**59 s**;
without `--features cli` no binary) and `cargo install cargo-deny --version 0.22.3
--locked` (**1 min 9 s**); `cargo deny --locked check licenses bans sources` (0.28 s),
`check advisories` (1.75 s); `cargo about generate --locked` (1.4 s), then `--offline`.
*Learned:* the shipped graph (40 crates) is MIT, Apache-2.0, Unicode-3.0, Zlib or
Unlicense alternatives; the policy passes; `serde`/`serde_core` 1.0.229 are yanked;
notices cover 39 crates (proc-macro crates and vinex itself included; the template drops
vinex), byte-identical offline.

**Timings** (M1 Pro, wall clock):

| Step | Time |
|------|-----:|
| `cargo install cargo-dist 0.34.0 --locked` | 78 s |
| `dist init --yes` / `dist generate` / `dist plan` | 0.8 / 0.4 / 1.7 s |
| `dist build` host target, cold / warm | 15.5 / 11.0 s |
| `dist build --artifacts=global` | 1.3 s |
| sh installer from a local server | 0.18 s |
| `cargo install cargo-about` / `cargo-deny` | 59 / 69 s |
| `cargo about generate` / `cargo deny check` (all four) | 1.4 / 2.0 s |

No POC needs hours of machine time; none is proposed. Not tried here: Linux and Windows
runs (no Docker daemon, no PowerShell on the POC machine), anything needing a release.

## 7. E2E acceptance test

`scripts/install-check.sh` (POSIX `sh`) and `scripts/install-check.ps1`, run by the
reusable `install-check.yml` (on the run's artifacts, served from 127.0.0.1 and selected
with `VINEX_DOWNLOAD_URL`) and by `publish.yml`'s `verify-release` (on a published release,
with the exact one-liners of §1.1). Each case runs in a fresh scratch `HOME` (Windows: `XDG_BIN_HOME`,
`LOCALAPPDATA` and `TEMP` under a scratch directory) with **`GITHUB_PATH` unset** unless the
case says otherwise, `XDG_*` unset, `SHELL=/bin/bash`, on a GitHub-hosted runner that never
builds vinex. Each prints `ok <case>` or `FAIL <case>: expected … / got …` and the job fails
on any `FAIL`. The expected version is the crate's (from the run's `dist-manifest.json`).

The matrix carries a `PENDING` list of targets. For a pending target the script asserts
the install **fails** (no download for the platform, or no installer yet); a pending target
that installs fails the job until it leaves `PENDING`. `scripts/install-check.sh
--self-test` checks that inversion with a stub installer (case 25). The script cases run
in CI (the owner); cases 10 and 19–25 also run as tests.

| # | Ph | Where | Input | Expected |
|---|---:|-------|-------|----------|
| 1 | 1 | ubuntu-22.04 (x86_64-unknown-linux-musl) | `sh vinex-installer.sh`, empty `HOME` | exit 0; stdout has `installing to <HOME>/.local/bin` and `everything's installed!`; the files under `HOME` are exactly the seven of §1.1 |
| 2 | 1 | same | after case 1, a new login shell with no inherited `PATH`: `env -i HOME=<HOME> PATH=/usr/bin:/bin bash -lc 'command -v vinex && vinex --version && vinex eval "1 + 1"'` | `<HOME>/.local/bin/vinex`, `vinex <version>`, `2`; exit 0 (`PATH` comes from `.profile` only, so a broken rc edit fails this) |
| 3 | 1 | same | `HOME` holding empty `.bashrc` and `.zshenv`; install twice | `.profile` (created), `.bashrc`, `.zshenv` each contain `. "$HOME/.config/vinex/env.sh"` exactly once; no `.zshrc` |
| 4 | 1 | same | `GITHUB_PATH` set to an empty scratch file | that file's only line is `<HOME>/.local/bin` |
| 5 | 1 | same | `VINEX_NO_MODIFY_PATH=1` | files under `HOME`: exactly `.local/bin/vinex`, `.config/vinex/vinex-receipt.json` |
| 6 | 1 | same | `VINEX_UNMANAGED_INSTALL=<dir>` | `<dir>/vinex` only; `HOME` empty |
| 7 | 1 | same | the archive altered by one appended byte | exit 1; stderr has `ERROR: checksum mismatch`, then `want:` and `got:` lines; nothing installed |
| 8 | 1 | same | `VINEX_DOWNLOAD_URL` pointing at an empty directory | exit 1; stderr has `failed to download http://127.0.0.1:<port>/empty/vinex-x86_64-unknown-linux-musl.tar.gz`; nothing installed |
| 9 | 1 | same | a `uname` on `PATH` reporting `FreeBSD` / `amd64` | exit 1; stderr `ERROR: there isn't a download for your platform x86_64-unknown-freebsd`; nothing installed |
| 10 | 1 | `tests/cli.rs` | `vinex --version`; `vinex -V`; `vinex --json --version`; `vinex check --version` | `vinex <CARGO_PKG_VERSION>\n` ×3, exit 0, stderr empty; `error[usage]`, exit 2 |
| 11 | 2 | macos-15 (aarch64-apple-darwin), macos-15-intel (x86_64-apple-darwin), ubuntu-22.04-arm (aarch64-unknown-linux-musl) | cases 1–9 (case 9 with that runner's triple) | as cases 1–9. `PENDING` in phase 1, where each fails with `there isn't a download for your platform <triple>` |
| 12 | 2 | ubuntu-22.04, container `debian:bookworm-slim` with only `curl` and `ca-certificates` added | cases 1–2; control: `tar xf` of a `.tar.xz` | as cases 1–2; the control's exit status and message recorded in the Handover (it settles D5's premise) |
| 13 | 2 | ubuntu-22.04 and ubuntu-22.04-arm, container `alpine:3` with nothing added (busybox `sh`, `wget`, `tar`, `sha256sum`) | `wget -O vinex-installer.sh <url> && sh vinex-installer.sh`, then case 2 with `sh -lc` | installs the musl-static archive; `vinex --version`, `eval` → `2` (S11) |
| 14 | 2 | both Linux runners | `file <HOME>/.local/bin/vinex` | reports `statically linked` or `static-pie linked` |
| 15 | 3 | windows-2022 (x64), windows-11-arm (arm64), under `powershell.exe` (5.1) | the PowerShell installer with `VINEX_DOWNLOAD_URL`, `XDG_BIN_HOME=<scratch>\bin`, `LOCALAPPDATA=<scratch>\appdata`; user `Path` saved before and restored after | exit 0; output names `<scratch>\bin`; `<scratch>\bin\vinex.exe --version` → `vinex <version>`, `eval "1 + 1"` → `2`; receipt at `<scratch>\appdata\vinex\`; the user `Path` gained exactly `<scratch>\bin`. `PENDING` in phases 1–2 |
| 16 | 3 | same | no `XDG_*` set | the install directory the installer prints equals `Join-Path (powershell.exe -NoProfile -Command '$HOME') '.local\bin'`, and `vinex.exe` is there (U7, S8) |
| 17 | 3 | windows-2022 | case 15 with `VINEX_DOWNLOAD_URL` pointing at an empty directory | non-zero exit; an error naming the URL (exact text recorded in phase 3); no `vinex.exe` |
| 18 | 4–5 | each of the six build runners | the archive's listing | exactly the six entries of §1.3 (phase 4 adds the licences and notices, phase 5 `CHANGELOG.md`) |
| 19 | 4 | CI `deny` job | `cargo deny --locked check bans licenses sources`; once, locally, a branch adding a `GPL-3.0-only` crate | `bans ok, licenses ok, sources ok`; then `licenses FAILED` naming the crate (recorded in the Handover) |
| 20 | 4 | CI `notices` step | `cargo about generate --frozen`, `git diff --exit-code`; once, locally, with a dependency added and the file stale | exit 0; then non-zero, naming `THIRD-PARTY-NOTICES.txt` |
| 21 | 5 | `tests/scripts/dco-check.sh` (CI and local) | a fixture repository: a signed commit; an unsigned one; a sign-off with a different name or email than the author; a sign-off differing only in case or extra spaces; two trailers, one matching; a merge commit; a commit whose committer is `GitHub <noreply@github.com>` (web UI) with a matching author sign-off | exit 0 when every non-merge commit has a `Signed-off-by` equal to its author (name and email, compared after trimming, emails case-insensitively); otherwise exit 1 naming each failing short SHA and `missing Signed-off-by` or `Signed-off-by does not match the author`; merge commits skipped |
| 22 | 6 | `tests/scripts/release-check.sh` | fixtures: version with a changelog section and no tag; section missing; tag already present; run on a branch other than `main` | pass; fail `no CHANGELOG section for 0.1.0-alpha.1`; fail `tag v0.1.0-alpha.1 already exists`; fail `releases run on main only` |
| 23 | 6 | `tests/scripts/crate-published.sh` (CI, network) | `serde 1.0.0`; `serde 999.0.0`; an unreachable index URL | exit 0 (published); exit 1 (not published); exit 2 with the error (never read as "not published") |
| 24 | 6 | CI (D6) | `cargo publish --dry-run --locked`; `cargo package --list --locked` | exit 0 (a warning only once the version exists); no path under `tests/`, `plans/`, `reviews/`, `fuzz/`, `scripts/`, `examples/` |
| 25 | 1 | `scripts/install-check.sh --self-test` | a stub installer that succeeds for a target listed `PENDING`; one that fails for a target not listed | both reported `FAIL`, exit 1 |
| 26 | 6 | `publish.yml` `verify-release`, after the human publishes (H7) | the one-liners of §1.1 against `v<version>` on the six runners (Windows under `powershell.exe`) | `vinex <version>` and `2` on each |
| 27 | 6 | same | `gh attestation verify <file> --repo vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` for the 18 assets downloaded from the published release; the version in `dist-manifest.json` | 18 × exit 0; `<version>` |
| 28 | 6 | same, one Linux runner | the pipe with `v0.1.0-alpha.99`, with and without `set -o pipefail` | exit 22 and 0; stderr `curl: (22) The requested URL returned error: 404`; nothing installed either way (documents §1.1; runs only here, not on every pull request, N5) |
| 29 | 6 | `verify-crate`, after `publish-crates` | on a clean ubuntu runner: `cargo install vinex --version <version> --locked`, then `vinex --version` | exit 0; `vinex <version>` (S13) |

Inside `draft-release`, before the human can publish: each draft asset's SHA-256 equals
the run artifact's, and `gh attestation verify` passes for each (as case 27). A failure
leaves only a draft. Phase 1 also runs U9's one-off probe (refused tag creation), recorded
in the Handover.

The roadmap's acceptance ("on a clean runner per target, the installer installs
`0.1.0-alpha.N` and `vinex eval "1 + 1"` prints `2`") is case 26 on the published release,
and cases 1–2, 11 and 15 on the same bytes before the human publishes.

## 8. Phases

Every phase: strict TDD where there is Rust or script logic (each script case seen failing
before it passes, each `PENDING` entry included); the full gate before every commit; every
commit green on its own (`git rebase --exec`); under D9 (a) every commit signed off
(`git commit -s`) from the start. Per D1 the branch is pushed with a **draft pull request**
from phase 1, because the runner checks exist only in GitHub Actions: **CI owns the
workflow cases** (one owner per check), the author records each phase's run URL and
per-job results in the Handover, and reviewers read them. The author also runs the host
target locally (`dist build` and the script against a local server) before pushing.

### Phase 1 — The thinnest path: Linux x86_64, the sh installer, a red E2E

Depends on: H1, H2 and H3 (and, under D9 (a), the sign-off rebase of §10). `dist-workspace.toml` with
one target and `installers = ["shell"]`; `[profile.dist]`; `[package.metadata.dist]`;
`.github/dist-sha256.txt` (each digest attestation-verified); `release.yml` with `build`,
`global`, `install-check` (all six targets, five `PENDING`), least-privilege permissions,
pinned actions, 7-day retention; `scripts/install-check.sh` with `--self-test`; the
`--version` test and SPEC §14 sentence; U9's probe (one commit adds it, the next removes
it). Acceptance: cases 1–10, 25; case 11's and 15's targets fail as pending; the probe's
two attempts refused.

### Phase 2 — Every Unix target

Depends on: phase 1. Adds `aarch64-unknown-linux-musl`, `aarch64-apple-darwin`,
`x86_64-apple-darwin`; `mimalloc` gated on `target_env = "musl"` (feature removed); `perf`
moved into `release.yml` on the shipped archives, `ci.yml`'s perf job removed, baselines
re-recorded; the Debian and Alpine containers. Acceptance: cases 11–14; perf ceilings hold
on the archived binaries.

### Phase 3 — Windows

Depends on: phase 2. Both Windows targets (`windows-11-arm` native, or U5's fallback),
`installers = ["shell", "powershell"]`, `scripts/install-check.ps1`, the PowerShell output
in §1.1. Acceptance: cases 15–17; `PENDING` empty.

### Phase 4 — Licences, notices, dependency policy

Depends on: phase 1. `LICENSE-MIT` (D10), `LICENSE-APACHE`; `license`, `repository` and
`rust-version = "1.100"` (the pinned toolchain's minor version; nothing is tested below
it, N7) in `Cargo.toml`; the SPEC header line; `about.toml`, `about.hbs`,
`THIRD-PARTY-NOTICES.txt` (U11), `include`; `deny.toml`; CI `deny` jobs (§4) and the
`notices` step; `cargo update -p serde`. Acceptance: cases 18 (licences and notices), 19,
20.

### Phase 5 — Contributing, security, changelog

Depends on: phase 4. `CONTRIBUTING.md` (DCO, D9), `SECURITY.md` (D11, §5.3),
`CHANGELOG.md` (`## [Unreleased]` listing M1a–M4's user-visible work);
`scripts/dco-check.sh`, its fixture test, and the CI `dco` job over the pull request's
commits (`base..head`); `.claude/rules/workflow.md` updated (§11). Acceptance: cases 18
(`CHANGELOG.md`), 21.

### Phase 6 — The release path and the alpha

Depends on: phases 3–5. `workflow_dispatch`, `release-check`, `draft-release` (draft,
attest, verify, summary); `publish.yml` (`release: published` and dispatch with a tag):
`verify-release`, `publish-crates` with `scripts/crate-published.sh`, `verify-crate`;
their script tests;
D6's packaging (`publish = false` and `[package.metadata.dist]` removed, `include` list,
dry run in CI); version `0.1.0-alpha.1` and its changelog section; README Install section;
CONTRIBUTING "Releasing". Acceptance: cases 22–24 on the pull request; `release-check` and
`draft-release` present and skipped on pull requests and `main` (checked in the run's job
list); cases 26–29 after H7.

After phase 6: rebase on `main`, gates, mark the pull request ready, CI green, stop. Then
the human gates of §10 in order.

## 9. Decisions for the human

| # | Decision | Options | Recommendation |
|---|----------|---------|----------------|
| D1 | When the branch reaches GitHub | (a) as phases.md says, only the finished feature; the runner checks then run for the first time at the end; (b) a **draft** pull request from phase 1, each phase's CI run its evidence | **(b)**: the install, perf and container checks exist only on GitHub's runners. A draft publishes no release; its workflow artifacts are downloadable by signed-in users for 7 days (§5.3). A one-milestone deviation from phases.md, recorded in the retrospective |
| D2 | The release workflow | (a) dist's generated `release.yml`, unmodified; (b) generated, then hand-patched (`allow-dirty = ["ci"]`), re-patched on each dist upgrade; (c) hand-written `release.yml` calling `dist build` and `dist plan` | **(c)**: (a) can't put publishing behind an environment, passes `secrets: inherit`, gives build jobs a write token, downloads dist unverified, and publishes on a tag push before its checks finish (review S2, S3, S5, S6, S12). (b) fixes that but every upgrade means re-applying a patch to a 300-line file. (c) owns about as many lines, uses only dist's stable CLI, and every job and permission is visible in review |
| D3 | How a release starts and is approved | (a) the human dispatches `release.yml` on `main`; the run builds, checks and leaves a checked draft; the human publishes that draft, which creates the tag at the run's commit; publishing starts `publish.yml`, which checks the release and waits at `crates-io` for the human's approval; (b) the human pushes tag `v<version>`; a tag-triggered run builds, checks and publishes | **(a)**: the tag exists only on a commit whose run has passed, and only the human creates it; a pushed tag does nothing. (b) puts the tag on a commit before it is checked |
| D4 | Where the installers put `vinex` | (a) dist's default, `~/.cargo/bin` (shares rustup's `~/.cargo/env`); (b) `$XDG_BIN_HOME`, `$XDG_DATA_HOME/../bin`, `~/.local/bin` (env scripts in `~/.config/vinex/`); (c) `~/.vinex/bin` | **(b)**: the audience isn't Rust developers; `~/.local/bin` is on `PATH` on many Linux systems; no file shared with rustup. On Windows this gives `%USERPROFILE%\.local\bin` (strictly PowerShell's `$HOME`), which is unusual there; the installer prints it and README explains it and how to uninstall. dist has one `install-path` for both |
| D5 | Unix archive format | (a) `.tar.xz` (dist's default; 1.25 MB); (b) `.tar.gz` (1.83 MB) | **(b)**: extracting `.tar.xz` needs the `xz` program, which minimal containers often lack; case 12's control records whether `debian:bookworm-slim` does |
| D6 | Channels in M4 | (a) GitHub Releases and the two scripts only; (b) also crates.io: the human publishes `0.1.0-alpha.1` by hand (reserving the name; roadmap D3 "names get reserved by publishing the real alpha"), later versions by trusted publishing from the `crates-io` environment; (c) (b) and the Homebrew tap | **(b)**: the repository is public, so the name is visible; crates.io needs no binaries; case 29 checks the channel. The tap goes with M5's npm work (Homebrew has no prereleases; a tap under `vinexhq` can't be squatted) |
| D7 | When to notarise for macOS (roadmap D9) | (a) M4's last phase, blocked until an Apple Developer account and certificate exist; (b) after M4, as its own small feature before M12, with a POC once the account exists; the alpha ships unsigned | **(b)**: the one-liners don't quarantine; dist doesn't notarise, so it is custom work that needs real credentials to test; (a) would stall the loop on an account. Start enrolment now (H8) |
| D8 | minisign-signed checksums (roadmap §10) | (a) M4; (b) M12, with the public key published at launch in places not deployed from this repository | **(b)**: the key's value comes from those independent places, which exist at launch; attestations cover the alphas |
| D9 | The DCO: whose commits, and M4's existing ones | (a) every non-merge commit of every pull request carries a `Signed-off-by` matching its author, checked by `scripts/dco-check.sh`; agents commit with `-s` as the human under a standing instruction in `workflow.md`; **M4's existing commits**, every commit since the merge base (the design, its reviews and revisions: `plans/` and `reviews/` only, all read by the human at sign-off), get one `git rebase --signoff $(git merge-base origin/main HEAD)` right after H2, before phase 1; (b) as (a), but the check starts after a cutoff commit recorded in the workflow, leaving earlier commits unsigned; (c) only commits by outside contributors; (d) policy text only | **(a)**: one rule with no exceptions in the code. The rebase touches only documentation commits the human has read, before any implementation exists, and the review file records the old and new SHAs. (b)'s cutoff is a SHA that the final rebase on `main` would change. **Needs the human's explicit yes**: the sign-off is the human's statement. With anything but (a), no rebase and no `-s`; with (c) or (d), no `dco` job either |
| D10 | Copyright line in `LICENSE-MIT` (Apache-2.0 needs none) | (a) `Copyright (c) 2026 The vinex contributors`; (b) the maintainer's name; (c) a company, if one exists | **(a)**: accurate under the DCO without a CLA, where each contributor keeps their copyright; needs no legal entity. A business reason for (b) or (c) wins |
| D11 | Security reports | (a) GitHub private vulnerability reporting only, acknowledged within 7 days on a best-effort basis; (b) (a) plus an email address | **(a)**: no address to publish or monitor. The human enables it (H3) and confirms the 7-day promise |
| D12 | Third-party notices | (a) `THIRD-PARTY-NOTICES.txt` checked in, regenerated by whoever changes dependencies, CI fails when stale; (b) generated in each release build | **(a)**: reviewable in the pull request that changes it, identical in every archive and the crate |
| D13 | The repository is public (S1) | (a) keep it public, and treat `plans/` and `reviews/` as public working artifacts: the roadmap's criterion becomes "`reviews/` absent from `main` at every release"; (b) make it private until M12 | **(a)**: it has been public since it was created, so every pull request's history, review files included, already is; a private repository can't serve public release downloads or attestations without GitHub Enterprise, so (b) means no alpha. Amendment text in §11 |
| D14 | Timing of roadmap D3's trademark search and D6's docs domain (S9) | (a) the trademark search (USPTO, EUIPO, INPI) and npm scope check **now**, before phase 1 (H1); the docs domain waived to M10, since M4's URLs are GitHub's; (b) both waived to "before the first publish" (H6) | **(a)**: M4 builds the name into contracts (`VINEX_*` variables, `~/.config/vinex`, binary, crate, URLs); a conflict found after phase 6 means redoing them. The domain changes no M4 artifact. Amendment text in §11 |
| D15 | Stopping workflows from creating `v*` tags and releases (R1) | (a) a ruleset on all tags (no creation, update or deletion) with only Repository admin bypassing; workflows make drafts, and **the human publishes** the checked draft; no new credential; (b) a GitHub App, created by the human, whose private key is a secret of a `release` environment with the human as reviewer; only the App bypasses the ruleset; the job publishes after approval; (c) no tag restriction; anyone who can push a workflow file can publish a release, recorded as accepted risk | **(a)**: closes the gap for workflows with no new credential to create, store or rotate. The human's click on the draft replaces the environment approval. Its residual risks (a draft asset replaced before the publish, the human's own credentials) are in §5.3. (b) also lets the job publish, but adds an App key. (c) leaves Goal 3 untrue. Immutable releases are on in every option (H3) |

### Settled (done as described unless you object)

- dist 0.34.0 as a pinned, digest-checked binary; the config of §3.1; exactly the
  roadmap's six targets; static musl for Linux; static CRT for Windows.
- `mimalloc` for musl by target, the feature removed; `perf` on the shipped archives.
- Attestations for all 18 files, made by `release.yml`'s `draft-release` on `main`.
- Versions `0.1.0-alpha.N`, tags `v0.1.0-alpha.N`; Keep a Changelog 1.1.0 with bracketed
  headings; the spec licence as a header line; no updater.
- `cargo deny` as in §4, advisories on schedule, `main`, dependency changes and releases.

## 10. Human gates

In order. Agents prepare everything else, and never dispatch a workflow, approve an
environment, push a tag, publish a release or hold a publishing credential.

| # | When | Step |
|---|------|------|
| H1 | now, before phase 1 (D14) | Roadmap D3's trademark search (USPTO, EUIPO, INPI), or confirm it was done; record the result. *The npm part is done (2026-12-11): `@vinex` was taken, the human created the `vinexhq` organisation (scope `@vinexhq`), and the unscoped `vinex` package name was free.* |
| H2 | now | Sign off this design: D1–D15, with an explicit yes or no to D9. Under D9 (a) the agent then runs `git rebase --signoff $(git merge-base origin/main HEAD)`, signing off every commit on the branch since the merge base, and records the old and new SHA of each in this design's "Sign-off" section |
| H3 | before phase 1 | GitHub settings: (1) **immutable releases** on; (2) Actions → workflow permissions "read repository contents"; (3) a ruleset on **all tags**: restrict creations, updates and deletions; bypass list **Repository admin** only, "always" (D15); (4) a ruleset on `main`: pull request required, required checks (`ci.yml`'s `gates` ×3 and `fuzz` now; the agent lists `deny`, `notices`, `dco`, `release.yml`'s `build` ×6, `global`, `install-check`, `perf` ×3 in the pull request, to add before H5), branches up to date, no force push, no deletion; (5) environment `crates-io`: required reviewer you, "Allow administrators to bypass" **off**, "Prevent self-review" off, deployment refs branch `main` and tags `v*`, no secrets; (6) private vulnerability reporting on (D11) |
| H4 | optional, recommended, before phase 1 | Give agents a fine-grained token for `vinexhq/vinex` with **Contents**, **Pull requests** and **Workflows** write (Workflows is required to push `.github/workflows/`), Metadata read, and **no** Actions, Deployments, Environments or Administration permission. It can push branches and open pull requests; it can't dispatch workflows or approve deployments. It still acts as you, an admin, so it could push a tag or publish a draft (§5.3); only `workflow.md` forbids that. The ruleset (D15), not H4, is what stops workflows from publishing |
| H5 | after phase 6 | Add the remaining required checks (H3 (4)); review and merge (squash) the M4 pull request |
| H6 | after H5, before H7 (D6) | crates.io: sign in, create a token on your machine only, `cargo publish --locked` from a checkout of the merge commit, register trusted publishing for `vinexhq/vinex`, workflow `publish.yml`, environment `crates-io`, then delete the token |
| H7 | after H5 (and H6) | **Release:** Actions → `release.yml` → Run workflow on `main` (or `gh workflow run release.yml --ref main`). When it is green, open the draft **linked in the run summary**, check its 18 assets against the summary's digests, and **Publish release** (as a prerelease). `publish.yml` then runs `verify-release` (cases 26–28); if green, approve `crates-io` (alpha.1 is skipped as already published) and watch `verify-crate` (case 29). **Recovery:** a red run or a draft you don't publish leaves nothing public (delete the draft). A red `verify-release` means the release is public and no crate was published by the run: delete the release, or mark it broken in its notes if GitHub keeps the immutable release's tag. **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since H6 published it. Then fix and release the next alpha; a version number is never reused. A red `verify-crate` means `cargo yank` that version and release the next alpha. `publish.yml` can be dispatched with a tag to re-run the checks. (Phase 6 review: before dispatching a version already on crates.io, check that `main` is still the commit it was packaged from (S2); the recovery above is for a wrong release, while a wrong check (runner, network, a bug in a job's first run; a red `verify-unknown-version` always) is re-run, or fixed on `main` and `publish.yml` dispatched with the tag, keeping the release and yanking nothing (S3). CONTRIBUTING.md, "Releasing", has the steps.) |
| H8 | now, for D7 | Start Apple Developer Program enrolment (paid, yearly). Its certificate and notarisation key later go into an environment's secrets, never repository secrets |

M4 adds no secret. With D6 (a), H6, H3 (5) and `publish.yml`'s crate jobs disappear.
What GitHub allows for an immutable release (deleting it, reusing its tag) is checked in
phase 6 against GitHub's documentation and written into CONTRIBUTING's recovery.

## 11. Process changes and roadmap amendments

Process (applied in phase 5; `workflow.md` and `CLAUDE.md` are updated in the same commit
as the `dco` job):
- `workflow.md`: commits with `git commit -s` (D9 (a)); every feature adds its user-visible
  changes under `## [Unreleased]`; releasing follows CONTRIBUTING's "Releasing"; agents
  never dispatch workflows, approve environments, push tags or publish releases.
- `CLAUDE.md`: `cargo-about` and `cargo-deny` as development tools for dependency changes;
  `perf` runs on the release workflow's archives.
- `phases.md`: D1's draft pull request, if the human wants it beyond M4.

Roadmap amendments, proposed for sign-off with this design and applied only after it:
- **D8 row (D13):** "**Outcome: done 2026-12-08** — moved to the `vinexhq` organisation:
  `github.com/vinexhq/vinex` (still private)." becomes "… `github.com/vinexhq/vinex`,
  public since creation; `plans/` and `reviews/` on branches and in pull-request history
  are public working artifacts (M4 design D13)."
- **§3, Docs and proof (D13):** "`REVIEW.md` and all `reviews/` files removed from the repo
  before it goes public" becomes "`REVIEW.md` and all `reviews/` files absent from `main`
  at every release".
- **D3 row (D14):** append "*(Amended 2026-12-…, M4 design D14: the trademark search and
  npm scope check are done before M4's phase 1.)*"
- **D6 row (D14):** "**Outcome: domain still open** — choose before M4" becomes
  "**Outcome: domain still open** — choose before M10 (M4 uses GitHub Release URLs; M4
  design D14)."
- **§8, milestone table, M4 row (D14):** "M3b; D2, D3, D6, D8, D9 decided" becomes "M3b;
  D2, D3, D8, D9 decided; D3's search done (D6 moved to M10 by M4 design D14)".
- **§13, Risks (D3, D15):** "One tag drives every channel; drop a channel rather than let
  it rot" becomes "One release drives every channel: the human publishes the draft a
  checked run prepared, and that publish starts crates.io (M4 design D3); drop a channel
  rather than let it rot". §13's "D3 search before M4" stays.
- **§3, Distribution, and M5 (D6):** M5 gains "the Homebrew tap (moved from 0.1's
  channel list in M4's scope; M4 design D6)"; M4 gains "crates.io (first version by hand,
  then trusted publishing)".
- **§10 and D9 row (D7, D8, D15):** "macOS notarisation and Windows signing per D9" gains "macOS
  notarisation: its own feature after M4, before M12 (M4 design D7)"; "Checksums signed
  with minisign" gains "at M12 (M4 design D8)"; the supply-chain list gains "GitHub
  immutable releases, on from M4 (M4 design D15)".

## 12. Deviations during implementation

User-visible deviations, each with the human's sign-off:

| # | Phase | Deviation | Decision |
|---|-------|-----------|----------|
| V1 | 3 | With the Windows targets in `dist-workspace.toml`, `vinex-installer.sh` lists the two Windows zips: under Git Bash or MSYS2 it installs `vinex.exe` to `~/.local/bin`, writes the rc lines and `%LOCALAPPDATA%\vinex\` (env scripts, receipt) and leaves the Windows user `Path` alone, where phase 2 saw it refuse the platform (`x86_64-pc-windows-gnu`). Untested: no CI row runs it (phase 3 review S2) | **Signed off 2026-12-12**: no code change, the sh installer keeps dist's behaviour there; on Windows the README says to use the PowerShell one-liner, and that Git Bash and MSYS2 aren't supported (phase 6, task 6) |

Internal deviations are recorded in each phase file's Handover.
