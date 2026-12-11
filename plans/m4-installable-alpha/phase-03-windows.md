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
- [ ] Both Windows `build` jobs green. The artifact `dist` holds
      `vinex-x86_64-pc-windows-msvc.zip`, `vinex-aarch64-pc-windows-msvc.zip`, their
      `.sha256` files and `vinex-installer.ps1`.
- [ ] `vinex.exe` from the arm64 zip reports `Machine: ARM64` in its PE header. The step
      logs the result of `dumpbin /headers` or a PowerShell PE-header read.
- [ ] The gate passes.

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
- [ ] The PR run: `ok 15`, `ok 16` on both Windows runners; `ok 17` on `windows-2022`.
- [ ] The install directory and console output of case 15 are recorded in the Handover.
- [ ] `PENDING` is empty; `install-check.sh --self-test` still exits 0.
- [ ] The gate passes.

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
- [ ] `perf (x86_64-pc-windows-msvc)` green with `--enforce` on the archived binary; old
      and new baselines in the Handover.
- [ ] The design's §1.1 shows the PowerShell installer's real output.
- [ ] The gate passes.

## Phase acceptance

- [ ] Cases 15–17 pass in CI; `PENDING` is empty; all six `build` jobs and every
      `install-check` row are green.
- [ ] The three roadmap perf runners are green on the shipped archives.
- [ ] Gate green on every commit; every commit signed off.
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-03-windows.md`, all
      blockers and should-fix items resolved.

## Handover

_Filled in by the author: the commit range, the gate result per commit, the test count,
the run URLs and per-job results, U5's outcome (native or fallback), case 15's output,
case 17's error text, the Windows perf baselines, the PR's CI wall-clock time, and
deviations._
