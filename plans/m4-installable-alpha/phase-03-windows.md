# Phase 3: Windows x64 and arm64, the PowerShell installer

## Context

Milestone M4, "Installable alpha" (roadmap `plans/roadmap-0.1.md`), makes vinex
installable with one command on six targets from a GitHub Release. The signed-off design
is `plans/m4-installable-alpha.md` (2026-12-11). Phases 1–2 delivered, on
`feat/installable-alpha` with a draft pull request:
- cargo-dist 0.34.0 builds the four Unix targets;
- the sh installer, embedding their checksums;
- `.github/workflows/release.yml` with jobs `build`, `global`, `install-check` (reusable
  `install-check.yml`) and `perf` (on the archives);
- `scripts/install-check.sh`;
- the Windows targets still `PENDING`.

Phase 3 adds `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`, both built **and
executed** on native Windows runners. It adds the PowerShell installer and
`scripts/install-check.ps1` (cases 15–17), and the Windows perf entry. After this phase,
`PENDING` is empty.

**Depends on:** phase 2.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD, one case at a time, each seen
  failing before it passes.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, configured
  identity, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never bare
  `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`: a
  `set -euo pipefail` script, output to a log, steps chained with `&&`:
  `cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all --
  --check && cargo run -q -- calc --check SPEC.md && cargo clippy --all-targets --target
  x86_64-pc-windows-msvc -- -D warnings`. Check the phase with
  `git rebase --exec '<gate>' <phase base>`.
- CI owns the workflow cases. Read each run and record the URL and per-job results in the
  Handover. The POC machine has no PowerShell, so Windows behaviour is learned from CI.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release, or hold a publishing credential.
- `release.yml` rules stay:
  - `permissions: {}` at the top, `contents: read` per job;
  - no secrets, and no `secrets: inherit`;
  - `persist-credentials: false`;
  - actions pinned by SHA;
  - dist checked against `.github/dist-sha256.txt`.

## Reference material (inline)

### Runners

| Target | Runner | dist asset (from `.github/dist-sha256.txt`) |
|--------|--------|---------------------------------------------|
| `x86_64-pc-windows-msvc` | `windows-2022` | `cargo-dist-x86_64-pc-windows-msvc.zip` |
| `aarch64-pc-windows-msvc` | `windows-11-arm` | the same x64 zip, run under emulation. dist publishes no arm64 Windows binary |

On `windows-11-arm`, Rust may be missing from the image. If so, install `rustup-init.exe`
for `aarch64-pc-windows-msvc` from `https://static.rust-lang.org/rustup/dist/`, then let
`rust-toolchain.toml` (`1.100.1`) install the pinned toolchain. **Design U5's
fallback**, only if a native arm64 build can't work:
1. cross-compile on `ubuntu-22.04` with `cargo-xwin`, installed by
   `pip install --require-hashes -r <a requirements file pinning cargo-xwin and its hash>`;
2. still install and run the result on `windows-11-arm`, which "executed in CI"
   requires.

Record the choice in the Handover. The fallback adds a file; list it as a deviation.

dist's default `msvc-crt-static = true` links the CRT statically: keep it.

### The PowerShell installer (dist 0.34.0, from the generated script)

- **Install directory:** the first of `$env:XDG_BIN_HOME`, `$env:XDG_DATA_HOME/../bin`,
  and PowerShell's **automatic `$HOME`** joined with `.local\bin`. Not
  `$env:USERPROFILE`: under Windows PowerShell 5.1, `$HOME` may come from `HOMEDRIVE`
  and `HOMEPATH`.
- **Receipt:** in `$env:XDG_CONFIG_HOME\vinex`, else `$env:LOCALAPPDATA\vinex`.
- **`Path`:** the install directory is added to the user `Path` in
  `HKCU\Environment` (via `Set-ItemProperty`), and appended to `$env:GITHUB_PATH` when
  that variable is set.
- **Checksum:** none.
- `VINEX_DOWNLOAD_URL` works as in sh.
- **The documented one-liner:**
  `powershell -ExecutionPolicy Bypass -c "irm <url>/vinex-installer.ps1 | iex"`.

### E2E cases added in this phase

`scripts/install-check.ps1` runs under **`powershell.exe` (5.1)**, not `pwsh`. It
prints `ok <n>` or `FAIL <n>: expected … / got …`, and exits 1 if any case failed. It
saves the user `Path` (`(Get-ItemProperty HKCU:\Environment).Path`) before each case and
restores it after, even on failure (`try`/`finally`). `GITHUB_PATH` is removed from the
environment for every case. Modes, mirroring the sh script:
- `run -Dir <served> -Url <base> -Target <triple> -Version <v>`;
- `pending -Url <base> -Target <triple>`.

| # | Where | Input | Expected |
|---|-------|-------|----------|
| 15 | `windows-2022`, `windows-11-arm` | the installer from the local server, with `VINEX_DOWNLOAD_URL`, `XDG_BIN_HOME=<scratch>\bin` and `LOCALAPPDATA=<scratch>\appdata` | exit 0; the output names `<scratch>\bin`; `<scratch>\bin\vinex.exe --version` → `vinex <version>`; `eval "1 + 1"` → `2`; a receipt under `<scratch>\appdata\vinex\`; the user `Path` gained exactly `<scratch>\bin` |
| 16 | same | no `XDG_*` set | the install directory the installer prints equals `Join-Path (powershell.exe -NoProfile -Command '$HOME') '.local\bin'`, and `vinex.exe` is there (design U7) |
| 17 | `windows-2022` | case 15 with `VINEX_DOWNLOAD_URL=<base>/empty` | non-zero exit; an error naming the URL; no `vinex.exe` under `<scratch>`. Record the exact text |

## Tasks

### Task 1: Build both Windows targets

**Files:**
- `dist-workspace.toml` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
- `targets` gains the two Windows triples.
- `installers = ["shell", "powershell"]`.
- `build` gets matrix rows for `windows-2022` and `windows-11-arm`. Install dist from
  the checked zip (`Get-FileHash -Algorithm SHA256`, compared with the line in
  `.github/dist-sha256.txt`), and install Rust if missing (above).
- Use `shell: bash` (Git Bash) for the steps shared with Unix.

**Acceptance criteria:**
- [x] Both Windows `build` jobs green. The artifact `dist` holds
      `vinex-x86_64-pc-windows-msvc.zip`, `vinex-aarch64-pc-windows-msvc.zip`, their
      `.sha256` files and `vinex-installer.ps1`.
- [x] `vinex.exe` from the arm64 zip reports `Machine: ARM64` in its PE header. The step
      logs the result of `dumpbin /headers` or a PowerShell PE-header read.
- [x] The gate passes.

### Task 2: `scripts/install-check.ps1` (cases 15–17)

**Files:**
- `scripts/install-check.ps1` (new)
- `.github/workflows/install-check.yml` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
- The script, one case at a time. Write case 15, see it fail against a wrong expected
  version, then see it pass. Then do the same for cases 16 and 17.
- `install-check.yml` runs it with `shell: powershell` (5.1) on Windows rows, after
  starting the local server (`python -I -m http.server`).
- The Windows rows leave `PENDING` in `release.yml`.

**Acceptance criteria:**
- [x] The PR run: `ok 15`, `ok 16` on both Windows runners; `ok 17` on `windows-2022`.
- [x] The install directory and console output of case 15 are recorded in the Handover.
- [x] `PENDING` is empty; `install-check.sh --self-test` still exits 0.
- [x] The gate passes.

### Task 3: Windows perf, and the design's PowerShell output

**Files:**
- `.github/workflows/release.yml` (modified)
- `scripts/perf.py` (modified)
- `plans/m4-installable-alpha.md` (modified)

**What to implement:**
- `perf` gains `windows-latest` running `x86_64-pc-windows-msvc`: extract
  `vinex-x86_64-pc-windows-msvc.zip`, run `python scripts/perf.py <dir>\vinex.exe
  --enforce x86_64-pc-windows-msvc`. Re-record its baseline: the static CRT changed the
  build.
- In the design's §1.1, replace "Its console output is captured in phase 3" with the
  observed output of case 15.

**Acceptance criteria:**
- [x] `perf (x86_64-pc-windows-msvc)` green with `--enforce` on the archived binary; old
      and new baselines in the Handover.
- [x] The design's §1.1 shows the PowerShell installer's real output.
- [x] The gate passes.

## Phase acceptance

- [x] Cases 15–17 pass in CI; `PENDING` is empty; all six `build` jobs and every
      `install-check` row are green.
- [x] The three roadmap perf runners are green on the shipped archives.
- [x] Gate green on every commit; every commit signed off.
- [x] Adversarial review in `reviews/m4-installable-alpha/phase-03-windows.md`, all
      blockers and should-fix items resolved.

## Handover

**Status: done; reviewed, every finding resolved. Phase 3 is closed.**

**Commits** (base `154077b`, the phase 2 close; each signed off once and co-authored, as
`git log --format='%(trailers:key=Signed-off-by)' 154077b..HEAD` shows):

| Commit | What | Gate |
|--------|------|------|
| `2c31e22` | task 1: Windows targets, `powershell` installer, `build` rows, dist via `Get-FileHash`, PE check | PASS, 719 tests |
| `07339a2` | task 1: the expected machine types swapped (temporary, deliberately red) | PASS, 719 tests |
| `a497cff` | task 1: reverts it | PASS, 719 tests |
| `a30d4c1` | task 2: `install-check.ps1` case 15, the Windows step in `install-check.yml`, rows out of pending | PASS, 719 tests |
| `2e6ac7a` | task 2: expected version 0.0.9 (temporary, deliberately red) | PASS, 719 tests |
| `3a0dd26` | task 2: reverts it | PASS, 719 tests |
| `977f35b` | task 2: case 16 | PASS, 719 tests |
| `4f8d607` | task 2: case 16 expects `.local\bin2` (temporary, deliberately red) | PASS, 719 tests |
| `8a82f04` | task 2: reverts it | PASS, 719 tests |
| `d5773b7` | task 2: case 17, `<served-dir>\empty` | PASS, 719 tests |
| `bfe8d64` | task 2: case 17 expects a `.tar.gz` URL (temporary, deliberately red) | PASS, 719 tests |
| `5e54a10` | task 2: reverts it; the PENDING comment says none is pending | PASS, 719 tests |
| `0f265dd` | task 3: `perf` row for `x86_64-pc-windows-msvc` on windows-latest, from the zip | PASS, 719 tests |
| `83fd006` | task 3: the design's §1.1 | (docs only; PASS in the rebase run) |
| `710ecba` | task 3: balance.vx's ceiling at 1 s (temporary, deliberately red) | PASS, 719 tests |
| `eed7b69` | task 3: reverts it | PASS, 719 tests |
| `d3546f9` | task 3: Windows `OBSERVED` re-recorded from the archive | PASS, 719 tests |

Gate: `/private/tmp/m4-gate.sh` (phase 1's, seen failing then): `set -euo pipefail`,
steps chained with `&&`, ending in `&& echo PASS`, output to a log file: `cargo nextest
run`, clippy, fmt, `calc --check SPEC.md`, `python3 -I scripts/oracle.py --check
tests/builtins/`, Windows clippy. Each commit was made with `<gate> && git commit`. Then
`git rebase --exec '<gate>' 154077b` ran it on all 17 commits: 17 × `PASS`, 719 tests
each, HEAD unchanged (`d3546f9`). Test count at the tip: **719** (no Rust test added: the
new cases are PowerShell, run by CI; case 25, `install-check.sh --self-test`, passes in
every gate). `actionlint` is clean.

**U5: native.** `aarch64-pc-windows-msvc` builds natively on `windows-11-arm` with dist's
x64 zip under emulation; no fallback, no `cargo-xwin`, no added file. Rust is on that
image already (rustup 1.28.2, per `actions/partner-runner-images`
`images/arm-windows-11-image.md`), and `rustup toolchain install` installed
`1.100.1-aarch64-pc-windows-msvc` from `rust-toolchain.toml`. Both rows log
`cargo-dist-x86_64-pc-windows-msvc.zip: want 7bb53fbc…80c6, got 7bb53fbc…80c6` before
extracting. In [48933367257](https://github.com/vinexhq/vinex/actions/runs/48933367257):
`Finished dist profile … in 41.67s` (x64), `30.63s` (arm64); the steps print
`vinex.exe in vinex-x86_64-pc-windows-msvc.zip: Machine: AMD64 (0x8664)` and
`vinex.exe in vinex-aarch64-pc-windows-msvc.zip: Machine: ARM64 (0xAA64)`. The `dist`
artifact holds both zips (1,895,635 and 1,782,243 bytes), their `.sha256` files (each
`OK` with `shasum -a 256 -c` here) and `vinex-installer.ps1` (22,680 bytes, no hash in it).
Static CRT kept: `strings -a vinex.exe | grep -ci vcruntime140` and `api-ms-win-crt` are
0 for both binaries (run 48934780035's artifact).

**CI runs** (`release.yml`; every job not named was green):

| Run | Commit | Result |
|-----|--------|--------|
| [48930675626](https://github.com/vinexhq/vinex/actions/runs/48930675626) | `07339a2` (red) | both Windows `build` jobs **failed, as intended**: `Machine: ARM64 (0xAA64)` then `expected Machine: AMD64` on arm64, the reverse on x64; four Unix builds green; the rest skipped |
| [48931144845](https://github.com/vinexhq/vinex/actions/runs/48931144845) | `2e6ac7a` (red) | six builds green; both Windows rows **failed, as intended**: `FAIL 15: expected stdout line 'downloading vinex 0.0.9 (aarch64-pc-windows-msvc)' / got downloading vinex 0.1.0 (aarch64-pc-windows-msvc)` (and x86_64) |
| [48931852677](https://github.com/vinexhq/vinex/actions/runs/48931852677) | `4f8d607` (red) | `ok 15` on both; `FAIL 16: expected stdout line 'installing to C:\Users\runneradmin\.local\bin2'` on both, as intended |
| [48932537197](https://github.com/vinexhq/vinex/actions/runs/48932537197) | `bfe8d64` (red) | first attempt: `build (aarch64-unknown-linux-musl)` failed downloading `channel-rust-1.100.1.toml.sha256` (network; the rest skipped); failed jobs re-run (`gh run rerun --failed`): `ok 15`, `ok 16` on both; `FAIL 17: expected an error naming …/empty/vinex-x86_64-pc-windows-msvc.tar.gz` on windows-2022, as intended |
| [48933367257](https://github.com/vinexhq/vinex/actions/runs/48933367257) | `0f265dd` | **success**, every job: cases 15–17 as below; `perf (x86_64-pc-windows-msvc)` green on the old limits |
| [48934115975](https://github.com/vinexhq/vinex/actions/runs/48934115975) | `710ecba` (red) | the three `perf` jobs **failed, as intended**: Windows `1,000,000-row prev() running balance … 5.88 s (best of 3) \| 1.00 s \| FAIL` (musl 3.39 s, macOS 5.04 s); every other job green |
| [48934780035](https://github.com/vinexhq/vinex/actions/runs/48934780035) | `eed7b69` | **success**, every job |
| [48935472820](https://github.com/vinexhq/vinex/actions/runs/48935472820) | `d3546f9` (tip) | **success**, every job (19): six builds, `global`, three `perf`, nine `install-check` rows |

`ci.yml` on the tip, [48935472925](https://github.com/vinexhq/vinex/actions/runs/48935472925):
**success** (gates on ubuntu, windows and macos, fuzz). Earlier `ci.yml` runs were
cancelled by the next push.

**Cases 15–17** in 48935472820 (`powershell.exe` 5.1.20348.5773 on windows-2022,
5.1.26100.9974 on windows-11-arm): `ok 15`, `ok 16`, `ok 17` on windows-2022; `ok 15`,
`ok 16` on windows-11-arm. Case 15's install directory and output on windows-2022 (the
script drops empty lines; the installer prints one after `everything's installed!` and
around the two `set`/`$env:Path` lines):

```text
# case 15 (exit 0):
    stdout| downloading vinex 0.1.0 (x86_64-pc-windows-msvc)
    stdout| installing to C:\Users\runneradmin\AppData\Local\Temp\f280c30c-42e3-4013-b920-2a5d923f59aa\f1267870\bin
    stdout|   vinex.exe
    stdout| everything's installed!
    stdout| To add C:\Users\runneradmin\AppData\Local\Temp\f280c30c-42e3-4013-b920-2a5d923f59aa\f1267870\bin to your PATH, either restart your shell or run:
    stdout|     set Path=C:\Users\runneradmin\AppData\Local\Temp\f280c30c-42e3-4013-b920-2a5d923f59aa\f1267870\bin;%Path%   (cmd)
    stdout|     $env:Path = "C:\Users\runneradmin\AppData\Local\Temp\f280c30c-42e3-4013-b920-2a5d923f59aa\f1267870\bin;$env:Path"   (powershell)
    user Path entry added: C:\Users\runneradmin\AppData\Local\Temp\f280c30c-42e3-4013-b920-2a5d923f59aa\f1267870\bin
ok 15
```

On windows-11-arm the first line is `downloading vinex 0.1.0 (aarch64-pc-windows-msvc)`:
Windows PowerShell 5.1 there reports `Arm64`, so the arm64 zip is the one installed and
run (`vinex 0.1.0`, `2`). Nothing goes to stderr. The directory is printed and added to
the user `Path` without a trailing `\`. Case 16 (U7): `powershell.exe -NoProfile -Command
'$HOME'` is `C:\Users\runneradmin` on both runners, and the installer printed `installing
to C:\Users\runneradmin\.local\bin`.

Case 17's error (exit 1, no `vinex.exe` under the scratch directory):

```text
downloading vinex 0.1.0 (x86_64-pc-windows-msvc)
failed to download from http://127.0.0.1:62786/empty
  failed to download http://127.0.0.1:62786/empty/vinex-x86_64-pc-windows-msvc.zip to C:\Users\runneradmin\AppData\Local\Temp\eca5387e-d638-49cf-b19a-86f246e02887\vinex.zip: The remote server returned an error: (404) Not Found.
failed to download binaries
```

**Windows perf** (task 3). The perf job prints `binary: D:\a\_temp/extracted/vinex.exe`
(4,622,848 bytes, from `vinex-x86_64-pc-windows-msvc.zip`). Speeds (benchmark; cases
against the old medians): 48933367257 0.703 s, 0.97×; 48934115975 0.578 s, 0.82×;
48934780035 0.719 s, 1.00×; on the new limits, 48935472820 0.578 s, cases at 0.86× the new
medians, "every case within its limit", no retry. Re-recorded as phase 2 did: the median
of the three jobs; the worst, the larger of theirs and the new median × the old worst /
median (24 `ci.yml` runs of `cargo build --release`). The static-CRT archive is level
with the old build: new medians at 0.96× the old (median over cases ≥ 0.5 s).
Windows perf takes 3–4 minutes after `build`.

<details><summary>Old and new (median, worst) → limit, and each run's seconds, by case</summary>

| Case file | old (median, worst) → limit | 48933367257 | 48934115975 | 48934780035 | new (median, worst) → limit | 48935472820 |
|---|---|---:|---:|---:|---|---:|
| `balance.vx` | (6.78, 8.39) → 10.00 | 6.84 | 5.88 | 6.74 | (6.74, 8.34) → 10.00 | 5.88 |
| `concatmany.vx` | (3.05, 3.27) → 4.91 | 2.98 | 2.58 | 3.16 | (2.98, 3.19) → 4.79 | 2.58 |
| `convention.vx` | (1.08, 1.17) → 1.75 | 1.02 | 0.86 | 1.03 | (1.02, 1.1) → 1.65 | 0.86 |
| `countmany.vx` | (5.86, 7.0) → 10.50 | 6.08 | 5.00 | 6.38 | (6.08, 7.26) → 10.89 | 5.02 |
| `datecols.vx` | (7.22, 7.97) → 11.96 | 7.17 | 6.36 | 7.41 | (7.17, 7.91) → 11.87 | 6.36 |
| `decls.vx` | (2.31, 2.56) → 3.00 | 2.28 | 1.80 | 2.23 | (2.23, 2.47) → 3.00 | 1.81 |
| `exceland.vx` | (0.05, 0.05) → 1.00 | 0.05 | 0.03 | 0.03 | (0.03, 0.05) → 1.00 | 0.03 |
| `excelmax.vx` | (4.8, 5.62) → 8.43 | 5.58 | 3.84 | 5.66 | (5.58, 6.53) → 9.79 | 3.81 |
| `excelmaxnum.vx` | (24.22, 42.31) → 63.47 | 32.24 | 18.00 | 25.45 | (25.45, 44.46) → 66.69 | 19.11 |
| `excelmedian.vx` | (4.76, 6.62) → 9.93 | 4.76 | 3.59 | 6.05 | (4.76, 6.62) → 9.93 | 3.92 |
| `excelor.vx` | (5.67, 8.11) → 12.16 | 5.23 | 3.67 | 5.55 | (5.23, 7.48) → 11.22 | 3.70 |
| `excelserials.vx` | (2.81, 3.03) → 4.54 | 2.59 | 2.39 | 2.69 | (2.59, 2.79) → 4.19 | 2.36 |
| `exceltext.vx` | (0.45, 0.5) → 1.00 | 0.44 | 0.41 | 0.47 | (0.44, 0.49) → 1.00 | 0.41 |
| `findmany.vx` | (11.28, 16.34) → 24.51 | 12.52 | 10.34 | 12.97 | (12.52, 18.14) → 27.21 | 10.19 |
| `findneedle.vx` | (5.88, 10.25) → 15.38 | 6.27 | 5.59 | 6.72 | (6.27, 10.93) → 16.39 | 5.69 |
| `grid.vx` | (0.78, 0.95) → 1.42 | 0.75 | 0.66 | 0.80 | (0.75, 0.91) → 1.36 | 0.66 |
| `gridshare.vx` | (1.39, 1.5) → 2.25 | 1.33 | 1.14 | 1.33 | (1.33, 1.44) → 2.16 | 1.14 |
| `gridsparse.vx` | (0.06, 0.08) → 1.00 | 0.06 | 0.05 | 0.06 | (0.06, 0.08) → 1.00 | 0.05 |
| `holders.vx` | (1.55, 1.66) → 2.49 | 1.41 | 1.20 | 1.48 | (1.41, 1.51) → 2.27 | 1.19 |
| `magnitudes.vx` | (1.73, 1.88) → 2.82 | 1.66 | 1.42 | 1.67 | (1.66, 1.8) → 2.70 | 1.42 |
| `magnitudes_json.vx` | (2.96, 3.23) → 4.84 | 2.88 | 2.36 | 2.88 | (2.88, 3.14) → 4.71 | 2.36 |
| `names.vx` | (0.78, 1.0) → 1.50 | 0.73 | 0.62 | 0.76 | (0.73, 0.94) → 1.41 | 0.62 |
| `rates.vx` | (0.11, 0.12) → 1.00 | 0.11 | 0.09 | 0.11 | (0.11, 0.12) → 1.00 | 0.09 |
| `share.vx` | (1.16, 1.25) → 1.88 | 1.17 | 0.91 | 1.09 | (1.09, 1.17) → 1.75 | 0.91 |
| `sorttext.vx` | (6.75, 7.51) → 11.27 | 6.55 | 5.92 | 6.89 | (6.55, 7.29) → 10.94 | 5.91 |
| `summany.vx` | (8.25, 9.39) → 14.09 | 7.89 | 8.19 | 8.66 | (8.19, 9.32) → 13.98 | 8.27 |
| `textlist.vx` | (1.19, 1.25) → 1.88 | 1.12 | 0.84 | 1.11 | (1.11, 1.17) → 1.75 | 0.86 |
| `xlookupearly.vx` | (5.2, 7.11) → 10.67 | 5.01 | 4.44 | 5.22 | (5.01, 6.85) → 10.27 | 4.52 |
| `xlookuplengths.vx` | (3.76, 4.47) → 6.71 | 3.59 | 3.25 | 3.77 | (3.59, 4.27) → 6.40 | 3.36 |
| `xlookupmany.vx` | (4.1, 14.97) → 12.30 | 6.41 | 2.52 | 3.70 | (3.7, 13.51) → 11.10 | 3.17 |

</details>

**Wall-clock CI time** (U12): `release.yml` took 6 min 31 s (48933367257) and 5 min 17 s
(48935472820, the tip); Windows perf (3 min 13 s after `build` on the tip) and macOS perf
are its long poles. `ci.yml` took 13 min 37 s on the tip (fuzz). Both run in parallel: a
pull request's CI takes about 14 minutes, under U12's 15.

**Deviations from this plan** (none user-visible):
1. No "install Rust if missing" step: `windows-11-arm` has rustup 1.28.2 (above), so the
   shared bash step installs the pinned toolchain on both Windows runners. If an image
   drops Rust, that step fails with `rustup: command not found`.
2. `install-check.ps1` has only the `run` mode: no Windows target is pending, so a
   `pending` mode would never run. `install-check.yml` refuses a Windows row that is
   pending or names a container (`::error::`, exit 1).
3. The user `Path` is saved and restored as stored, with its registry type
   (`GetValue('Path', $null, 'DoNotExpandEnvironmentNames')`, `GetValueKind`), not as
   `(Get-ItemProperty HKCU:\Environment).Path`, which expands `%…%` entries and would
   write them back expanded; an absent `Path` is removed again.
4. Case 15 also checks the `downloading vinex <version> (<target>)` line, so the
   arm64 row proves which archive it installed. Directories are compared as full paths
   less a trailing `\` (none was printed). Case 16 sets `LOCALAPPDATA` to the scratch
   directory too (the receipt stays out of the runner's own), removes the `vinex.exe` it
   installed, and refuses to run over an existing one. Case 17 checks the error names the
   archive's URL (`<base>/empty/vinex-<target>.zip`), in stdout, where the installer
   prints it.
5. The Windows rows of `release.yml` name their cases (`15,16,17` and `15,16`) through
   the existing `cases` input; `install-check.ps1 -Cases` validates them (usage error,
   exit 2, otherwise).
6. The design's §1.1 shows case 16's output (the one-liner's own default directory), with
   the user and version substituted, and describes case 15's and case 17's; the plan
   asked for case 15's, whose scratch path a reader would not see.
7. The Windows baselines come from three jobs, one of them the deliberately red run (its
   balance.vx time a best of three), as in phase 2; refresh them from more release runs.
8. Run 48932537197's failed jobs were re-run once, for a network error unrelated to the
   change (above).

**User-visible deviation, signed off 2026-12-12** (review S2; design §12 V1):
`vinex-installer.sh` now lists the two Windows zips (`x86_64-pc-windows-gnu` and `-msvc`
map to the x64 zip), so under Git Bash or MSYS2 it installs the Windows build where phase
2's pending rows saw it refuse the platform. That path is untested: no CI row runs the sh
installer on Windows. The human's decision: no code change, the sh installer keeps
dist's behaviour there; on Windows the README says to use the PowerShell one-liner, and
that Git Bash and MSYS2 aren't supported (added to phase 6's task 6).

**Review:** `reviews/m4-installable-alpha/phase-03-windows.md`, no blockers; S1 and N1–N4
fixed in `70bff70..93ac209` (gate over the six: 6 × `PASS`, 719 tests; release run
48938167502 and ci run 48938167564 green); S2 decided as above.
