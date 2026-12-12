# Phase 3: Windows x64 and arm64, the PowerShell installer

- **Reviewer:** fresh reviewer agent (Claude Opus 5.5), not the phase's author
- **Commits:** 2c31e22..d1f6143 (base 154077b)
- **Date:** 2026-12-12

## Changes
- `.github/workflows/install-check.yml` (modified: a Windows step under `shell: powershell`)
- `.github/workflows/release.yml` (modified: two Windows `build` rows, dist through
  `Get-FileHash`, the PE machine check, the Windows install rows, a Windows `perf` row)
- `dist-workspace.toml` (modified: two Windows targets, `powershell` installer)
- `scripts/install-check.ps1` (new: cases 15–17)
- `scripts/perf.py` (modified: `x86_64-pc-windows-msvc` `OBSERVED` re-recorded)
- `plans/m4-installable-alpha.md` (modified: §1.1, the PowerShell output)
- `plans/m4-installable-alpha/phase-03-windows.md` (modified: ticks, Handover)

## Gates
- Author's Handover: `git rebase --exec` over 154077b..d3546f9, 17 × `PASS`, 719 tests;
  Windows clippy in the gate; release run 48935472820 on the tip green (19 jobs); ci run
  48935472925 green. Not re-run by the reviewer.

## Checklist
- [x] Delivers what the phase file asks for (both Windows targets built and executed,
      cases 15–17, Windows perf from the zip, `PENDING` empty)
- [x] TDD compliance: each case, the PE check and the perf row seen failing in CI first
      (runs 48930675626, 48931144845, 48931852677, 48932537197, 48934115975)
- [ ] Matches the design: Windows `TEMP` is not under the scratch directory (S1); the sh
      installer's new Windows behaviour is not in the design (S2)
- [x] Edge cases: `-Cases` misuse (`15,,16`, ` 15`, `18`) exits 2; a leftover `empty\` or a
      pre-existing `~\.local\bin\vinex.exe` is refused, not overwritten
- [x] Errors: case 17's text recorded in the Handover and the design
- [x] No panics on user input; no Rust code changed

## What was tried

- **The PE check proves arm64 is native.** I downloaded run 48935472820's `dist` artifact
  and read both zips' PE headers: `vinex-aarch64-pc-windows-msvc.zip` → `PE\0\0`, machine
  `0xAA64`; the x64 zip → `0x8664`. The arm64 install row prints `downloading vinex 0.1.0
  (aarch64-pc-windows-msvc)`, so the installer chose the arm64 zip, and then ran its
  `vinex.exe` (`vinex 0.1.0`, `2`). Windows has no arm64 emulation, so an ARM64 image runs
  natively by definition. The build log shows the toolchain as
  `1.100.1-aarch64-pc-windows-msvc`. dist (x64, emulated) prints `building
  aarch64-pc-windows-msvc target, from x86_64-pc-windows-msvc host`, but the compiler is
  native. No finding.
- **Perf runs on the shipped bytes.** `local-x86_64-pc-windows-msvc`'s zip (the perf
  input) and the `dist` artifact's zip have the same SHA-256 (`3f5bda1f…b643`), which the
  `.sha256` file also gives. The perf log prints `binary: D:\a\_temp/extracted/vinex.exe`,
  extracted from that zip, and "every case within its limit". The limits come from three
  runs, one of them the deliberately red run, re-recorded the way phase 2 did it. The
  author records this as deviation 7. Some limits got looser: `excelmax` 8.43→9.79 and
  `findmany` 24.51→27.21, both driven by two slower samples. Others got tighter
  (`names` 1.50→1.41), but they keep the 24-run spread ratio, and perf.py retries a
  failure. I found no flake or false-pass scenario. No finding.
- **The registry Path restore.** It reads the raw value with
  `DoNotExpandEnvironmentNames` and `GetValueKind`, and writes it back with `-Type` of the
  saved kind. A `REG_SZ` Path that the installer rewrote as `REG_EXPAND_SZ` gets its type
  back. A `%USERPROFILE%\…` entry stays unexpanded. An absent `Path` is deleted again, and
  an empty one is restored as empty. The restore runs in `finally`, which also runs on
  Ctrl+C. I found no way for it to corrupt a user's `Path`, apart from the stale broadcast
  and the race in N2.
- **Can a case pass from stale state?** Case 15 runs `vinex.exe` by full path, never
  from `PATH`. It requires the user `Path` to be exactly `<scratch>\bin` followed by the
  old entries. The installer's `Add-Path` skips a directory that is already present, so a
  stale entry makes the case fail. Case 16 refuses to run over an existing
  `~\.local\bin\vinex.exe`. Case 17 uses a fresh scratch directory. Every inherited
  variable I traced makes a case fail, not pass (N1). No false pass found.
- **5.1 vs 7.** The script launches `$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe`
  by full path, both for the installer and for case 16's `$HOME`. Running the script
  under `pwsh` still tests 5.1. `-ExecutionPolicy Bypass` reaches the installer's
  `Initialize-Environment` check through process scope.
- **Exit codes.** The workflow reads `$LASTEXITCODE` from `& powershell.exe -File`. A
  terminating error in the script exits 1 under `-File`, and `Usage` exits 2. A
  server-start failure throws inside `try`, and `finally` prints the server log. The red
  runs show that a `FAIL` line fails the job.
- **Workflow security vs phase 1.** `permissions: {}` at the top and `contents: read` per
  job are unchanged. No new action or secret. `persist-credentials: false` is on every
  checkout. The dist zip is hashed against `.github/dist-sha256.txt` (`-ceq` on the asset
  name, lower-cased digest) before `Expand-Archive`. The server binds `127.0.0.1` only. No
  tag, release or publish path. No finding.
- **The sh installer under Git Bash.** I ran the tip's `vinex-installer.sh` on this
  machine with a `uname` stub reporting `MINGW64_NT-10.0-20348` / `x86_64`, a scratch
  `HOME` and `LOCALAPPDATA`, served from 127.0.0.1. The result is in S2.

## Findings

### S1 (should-fix): the installer's temporary files go to the real `%TEMP%`, against design §7
- **Where:** `scripts/install-check.ps1` `Install`; design §7 ("Windows: `XDG_BIN_HOME`,
  `LOCALAPPDATA` and `TEMP` under a scratch directory").
- **Scenario:** Case 17's log in 48935472820 shows the installer downloading to
  `C:\Users\runneradmin\AppData\Local\Temp\eca5387e-…\vinex.zip`. That directory is a
  sibling of the script's scratch directory, not inside it. In cases 15 and 16 the
  installer's `New-Temp-Dir` keeps `vinex.zip` (1.9 MB) and `README.md`: only the
  extracted `vinex.exe` is removed. The script's final `Remove-Item $script:scratch`
  doesn't reach those files. A local run of `-Cases 15,16,17` therefore leaves three
  `<guid>\` directories in the user's `%TEMP%`. Case 17's "no `vinex.exe` under `<scratch>`"
  also never looks at the directory the installer actually unpacks into. Neither the
  phase file nor the Handover records this as a deviation from the signed-off design.
- **Fix:** in `Install`, set `TMP` and `TEMP` to a fresh `<scratch>\tmp`, created
  beforehand (`GetTempPath` reads `TMP` first). Or record the deviation in the design and
  the Handover.

### S2 (should-fix): the sh one-liner now installs on Git Bash/MSYS2, untested, and is filed as "not a deviation"
- **Where:** `dist-workspace.toml` (the Windows targets reach `vinex-installer.sh`); the
  Handover's "Observed, for the human".
- **Scenario:** with a `uname` stub reporting `MINGW64_NT-10.0-20348` / `x86_64`,
  `sh vinex-installer.sh` against the tip's artifact exits 0. It prints `downloading vinex
  0.1.0 x86_64-pc-windows-msvc` and writes:
  - `~/.local/bin/vinex.exe`;
  - `~/.profile` and `~/.zshrc`, each holding `. "<LOCALAPPDATA>/vinex/env.sh"`;
  - `~/.config/fish/conf.d/vinex.env.fish`;
  - `env.sh`, `env.fish` and `vinex-receipt.json` in `%LOCALAPPDATA%\vinex`, the same
    receipt path the PowerShell installer uses.

  It does not touch the Windows user `Path`, so `vinex` works in new Git Bash login shells
  but not in cmd or PowerShell. On real Git Bash, `LOCALAPPDATA` is a Windows-style
  `C:\Users\…\AppData\Local`, so the rc line becomes
  `. "C:\Users\…\AppData\Local/vinex/env.sh"`. Whether bash sources that path is unknown.
  Nobody has run it. In phase 2, this platform was refused (`… your platform
  x86_64-pc-windows-gnu`). Now it installs. That is a user-visible change, and the design
  doesn't mention it: neither §1.1, the non-goals nor any case covers Git Bash. No CI row
  runs it. `design-and-planning.md` requires a user-visible deviation to go to the human
  for sign-off. "Not a deviation" routes it away from that.
- **Fix:** record it in the design as a user-visible deviation and list it for the human.
  Then do one of two things:
  - add a smoke row on `windows-2022` under `shell: bash`: `sh vinex-installer.sh` with a
    scratch `HOME` and `LOCALAPPDATA`, then `bash -lc 'vinex --version'`;
  - or have the README say "Git Bash: unsupported, use the PowerShell one-liner".

### N1 (nit): the installer inherits the caller's whole environment except `GITHUB_PATH` and `XDG_*`
- **Where:** `scripts/install-check.ps1` `Install`.
- **Scenario:** a developer whose shell has `$env:VINEX_NO_MODIFY_PATH = '1'` (or
  `VINEX_INSTALL_DIR`, `CARGO_DIST_FORCE_INSTALL_DIR`, `VINEX_UNMANAGED_INSTALL`) runs the
  script, and `FAIL 15: … the user Path gaining …` appears for a reason that isn't the
  installer's. With `HTTPS_PROXY` set, `WebClient` sends `127.0.0.1` through the proxy.
  Case 17 then passes on the proxy's error, not the server's 404, because it only asserts
  that the error names the URL. The sh check starts from `env -i`.
- **Fix:** also remove `VINEX_*` (then set `VINEX_DOWNLOAD_URL`), `CARGO_DIST_*`,
  `INSTALLER_*`, `CARGO_HOME`, `HTTPS_PROXY` and `ALL_PROXY`.

### N2 (nit): the `Path` restore doesn't broadcast, and it clobbers concurrent edits
- **Where:** `scripts/install-check.ps1` `Restore-UserPath`.
- **Scenario:** run locally, the installer's `Add-Path` broadcasts `WM_SETTINGCHANGE`, and
  Explorer reloads a `Path` starting with `<scratch>\bin`. The restore writes the registry
  back but broadcasts nothing. Until the next broadcast or logon, a cmd window opened from
  the Start menu has the deleted scratch directory first on `PATH`. A `Path` change made
  by another program during a case is overwritten by the restore.
- **Fix:** after `Set-ItemProperty`, broadcast with the installer's dummy
  `[Environment]::SetEnvironmentVariable(<name>, 'x', 'User')` / `$null` pair. The race is
  inherent: a comment is enough.

### N3 (nit): case 15 ignores `vinex.exe`'s exit status
- **Where:** `scripts/install-check.ps1` `Case-15`,
  `$got = @(& $exe --version) + @(& $exe eval '1 + 1')`.
- **Scenario:** a binary that prints `vinex 0.1.0` and `2` but exits 3 (a crash during
  teardown, an allocator abort after the flush) still gets `ok 15`. Design case 2, the sh
  equivalent, asserts exit 0.
- **Fix:** check `$LASTEXITCODE -eq 0` after each call.

### N4 (nit): case 16 leaves `~\.local\bin` behind
- **Where:** `scripts/install-check.ps1` `Case-16`'s `finally`.
- **Scenario:** on a machine without `~\.local\bin`, the installer creates it. Case 16
  removes only `vinex.exe`, so an empty `C:\Users\<user>\.local\bin` stays.
- **Fix:** note whether the directory existed before the case, and remove it if case 16
  created it and it is empty.

## Verdict

**CHANGES REQUESTED**: no blockers. Two should-fix items: S1 (scratch `TEMP`, design §7)
and S2 (the Git Bash path, a user-visible deviation for the human). Four nits.

## Resolution

Fix commits `70bff70..93ac209` (base `8739e80`), each made with `<gate> && git commit -s`;
`git rebase --exec '<gate>' 8739e80` over the six: 6 × `PASS`, 719 tests each, HEAD
unchanged.

- **S1: fixed** (`70bff70`, `cccd589`). Seen failing first: `70bff70` makes case 17
  require the installer's line `failed to download <base>/empty/vinex-<target>.zip to
  <case>\tmp\…: The remote server returned an error: (404) …`; its run
  [48937590166](https://github.com/vinexhq/vinex/actions/runs/48937590166) printed `ok 15`,
  `ok 16`, then `FAIL 17: expected the line 'failed to download
  http://127.0.0.1:58853/empty/vinex-x86_64-pc-windows-msvc.zip to
  C:\Users\runneradmin\AppData\Local\Temp\4a887852-…\b169957f\tmp\...` on windows-2022 (the
  download still went to the real `%TEMP%`). `cccd589` gives every installer run `TEMP`
  and `TMP` at `<case>\tmp`, inside the scratch directory removed at the end. Case 17's
  "no `vinex.exe`" search covers the whole case directory, that temporary directory
  included. In [48938167502](https://github.com/vinexhq/vinex/actions/runs/48938167502):
  `… vinex-x86_64-pc-windows-msvc.zip to C:\Users\runneradmin\AppData\Local\Temp\bcdba6b5-…\db508256\tmp\94ce9273-…\vinex.zip …`, `ok 17`.
- **S2: decided by the human, 2026-12-12.** No code change: the sh installer keeps
  dist's behaviour under Git Bash/MSYS2. On Windows the README says to use the PowerShell
  one-liner, and that Git Bash and MSYS2 aren't supported. Recorded as a signed-off
  user-visible deviation in the design (§12, V1) and in phase 3's Handover, and added to
  phase 6's task 6 (the README's Install section), which delivers the README text.
- **N1: fixed** (`c291561`; the 404 part in `70bff70`). The installer starts from a
  cleared environment holding only `$inherited` (the variables Windows and
  `powershell.exe` need, with `HOMEDRIVE`, `HOMEPATH` and `USERPROFILE` for `$HOME`),
  then `VINEX_DOWNLOAD_URL`, `TEMP`, `TMP` and the case's own: no `VINEX_*`,
  `INSTALLER_*`, `CARGO_*`, `HTTPS_PROXY`, `ALL_PROXY`, `GITHUB_PATH` or `XDG_*` of the
  caller's reaches it. Case 17 passes only on the server's `(404)` for its URL. Cases 15
  and 16 still pass on both runners in that environment (48938167502), so nothing it
  needs was dropped. Not seen failing in CI (no caller variable is set there).
- **N2: fixed** (`1396381`). After a case, the saved `Path` is written back only if the
  current one is the saved one with a single entry added in front (the installer's edit),
  then `WM_SETTINGCHANGE` is broadcast with the installer's dummy user variable. Any other
  `Path` is left as it is and the case fails. The remaining window between the check and
  the write is documented in the function's comment. Exercised on every case in
  48938167502 (no `FAIL` from the restore); the "changed by another program" branch was
  not provoked in CI.
- **N3: fixed** (`2ba5850`). Case 15 requires both `vinex.exe` calls to exit 0
  (`… exit 0 twice` / `… exit <a> then <b>`). Not seen failing: the binary exits 0.
- **N4: fixed** (`93ac209`). Case 16 notes which of `~\.local\bin` and `~\.local` don't
  exist before it, and removes each one it created if it is empty, innermost first, after
  removing its `vinex.exe`. On the runners both are created by the case and removed.

CI on `93ac209`: `release.yml` [48938167502](https://github.com/vinexhq/vinex/actions/runs/48938167502)
**success**, every job (19), `ok 15`, `ok 16`, `ok 17` on windows-2022 and `ok 15`,
`ok 16` on windows-11-arm; `ci.yml` [48938167564](https://github.com/vinexhq/vinex/actions/runs/48938167564)
**success** (gates on ubuntu, windows and macos, fuzz).
