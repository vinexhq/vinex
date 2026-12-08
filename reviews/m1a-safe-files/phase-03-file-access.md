# Phase 3: Safe file access

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** a25258b..3aed2b7 (diff `eab986f..3aed2b7`)
- **Date:** 2026-12-08

## Changes
- SPEC.md (§4.4, §12.1, §14 intro, §14.1, §14.6)
- src/files.rs, src/main.rs, src/report.rs, src/value.rs, src/lexer.rs (modified)
- Cargo.toml, Cargo.lock, fuzz/Cargo.lock (`windows-sys`, Windows only)
- tests/cli.rs, tests/safety.rs (modified)
- plans/m1a-safe-files/phase-03-file-access.md

## Gates
- [x] test + clippy + fmt passed at f427962 (contains 3aed2b7)
- [x] `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings` clean
  (compile only; the Windows tests were not run)

## Checklist
- [x] Delivers what the phase file asks for: cases 16–25, 16b and 40 pass and are out of `PENDING`
- [~] TDD compliance: each behaviour has a test; `calc_replaces_the_file_atomically` (inode
  changes) fails on the old code. Red-first can't be checked from history. No test for the
  races (S1, S2) or ACLs (S3)
- [~] Matches SPEC.md: S3 (permissions claim), S6 (wording contradicts behaviour)
- [~] Edge cases: names, types, sizes and escapes hold up; races (S1, S2) and Windows
  error paths (B1) don't
- [~] Errors: right codes in text; nothing structured in `--json` for `path` (S4)
- [x] No panics on user input: malformed `\u{…}` forms all give `parse` errors; reading stops
  at 50 MB + 1 byte on files and stdin (`yes | vinex check -` ends at once)

What I tried and found working: symlinks to `secret.txt`, `/dev/zero` (via the case),
directories and FIFOs named `.vx` (refused; FIFO doesn't block for `check`, `calc`,
`eval -f`); `s.vx.`, `s.vx ` (trailing space), `../../etc/passwd`, `/dev/stdin`, `/dev/fd/0`
(all refused); `s.VX` accepted. Writes: symlink refused (`calc` and `set --write`, also when
up to date), `chmod 444` refused, mode 640/600 kept, group `staff` kept in a `wheel`
directory (fchown), hard links both updated (in place), read-only directory falls back to
in place, CRLF kept, nothing written when nothing changed (same inode), no temp files left.
`calc -`, `calc - --json`, `set - --write [--json]`, `--markdown` on stdin and its usage
errors. Escaping: ESC/BEL/DEL/U+009B in file names, section headers, descriptions, inline
comments, table headers and cells, text values, rows, `get`, `inputs`, `check`,
`calc --check`, JSON (C1 as `\u009b`), CLI arguments to `get`/`set`/`eval`/`--rate`/
`--get` (no raw control byte in any output); clap's own errors strip them. Malformed
`\u{`, `\u{1`, `\u{}`, `\u{ 1b}`, `\u{1b }`, `\u{D800}`, `\u{FFFFFF}`, `\u{12345678}`:
`parse` with hint; `\u{0}`, `\u{000000}`, `\u{1F600}` read back. 50 MB exactly is read;
50 MB + 1 byte is `error[limit]` at 1:1 (text and JSON).

## Findings

### B1 — blocker: Windows can delete both the original and the new content
- **Where:** src/files.rs:118–126 (`Err(e) => remove_file(&tmp)`) with `replace` for
  Windows, src/files.rs:244–278.
- **Scenario:** `ReplaceFileW` is called without a backup name. Per its documentation,
  `ERROR_UNABLE_TO_MOVE_REPLACEMENT` (1176) means "the replaced file no longer exists and
  the replacement file exists under its original name". That happens when the temporary
  file can't be renamed after the original was removed, e.g. Defender or the indexer has
  just opened the freshly written `.a.vx.vinex-…` without share-delete. `replace` returns
  `Err`, `save` deletes the temporary file → `a.vx` no longer exists anywhere; `calc` prints
  `cannot write a.vx` and exits 2. Expected: the original or the new content survives.
  (Read from the code and the API docs; not run.)
- **Fix:** map the error codes: on 1176 (and 1177), move the temporary file into place
  (`MoveFileExW(tmp, path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`, retrying
  briefly), and if that fails keep it and name it in the error. Delete the temporary file
  only for errors that leave the original in place (1175 `ERROR_UNABLE_TO_REMOVE_REPLACED`,
  32 sharing violation, 5 access denied). See also N1 (retry).

### S1 — should-fix: a file swapped for a symlink between the checks and `open` is read and printed
- **Where:** src/files.rs:278–306 (`load`): `metadata` / `symlink_metadata` /
  `canonicalize`, then `File::open(&resolved)` follows symlinks again; the handle check is
  only `is_file()`.
- **Scenario:** a directory holds `secret.txt` (`TOPSECRET=hunter2`); another process keeps
  replacing `x.vx` alternately with a regular `.vx` file and a symlink to `secret.txt`
  (`os.replace`, script `racer.py`). 3000 runs of `vinex check x.vx`: 29 printed
  ` 1 | TOPSECRET=hunter2` and `unknown name \`hunter2\``. Expected: always refused or read
  the `.vx` file. Swapping in a FIFO at the same moment makes `open` block forever (same
  window).
- **Fix:** compare identity: `symlink_metadata(&resolved)` must be a regular file, and the
  opened handle's `(dev, ino)` (Unix) / volume serial + file index (Windows) must equal it;
  otherwise refuse. That needs only std. For the FIFO hang, open non-blocking on Unix
  (`custom_flags(O_NONBLOCK)`; per-OS constant or `libc`) and check before reading.

### S2 — should-fix: the in-place fallback writes through a symlink swapped in after the check
- **Where:** src/files.rs:133–143 (`write_in_place` opens `path` following symlinks); reached
  from `save` when `nlink > 1`, the owner differs, the group can't be kept or no temp file
  can be created.
- **Scenario:** `victim.md` contains `VICTIM`. A process loops: write `x.vx` (`x = 1`) with a
  second hard link (so `nlink == 2`), then replace `x.vx` with a symlink to `victim.md`
  (script `wracer.py`). Run `vinex calc x.vx` repeatedly: at run 1600 `victim.md` became
  `# vinex 0.1\nx = 1\n`. Expected: never write through a symlink (SPEC §14.6).
- **Fix:** open for writing without truncating, `fstat` the handle and compare `(dev, ino)`
  with the `symlink_metadata` taken in `save`; mismatch → `error[path]` symlink refusal or
  `Write` error, nothing written. (Or `O_NOFOLLOW` on Unix.) The atomic path is safe: the
  rename replaces a swapped-in symlink itself.

### S3 — should-fix: atomic replace drops ACLs and extended attributes (access can widen)
- **Where:** src/files.rs:193–220 (`replace`, Unix); SPEC §14.6 "given the original's
  permissions and group".
- **Scenario (macOS):** `chmod +a "user:nobody allow write" m.vx; xattr -w com.example.tag
  hello m.vx; vinex calc m.vx; ls -le@ m.vx` → the ACL entry and `com.example.tag` are gone.
  A `deny` entry (e.g. `group:staff deny write`) disappears the same way, so the file
  becomes writable by people it excluded. Linux POSIX ACLs and SELinux labels behave the
  same. Before this phase, writes were in place and kept them.
- **Fix:** copy ACLs/xattrs to the temporary file, or write in place when the file has any
  (both need `libc` or a small crate, which policies.md allows with a reason); at minimum
  state in SPEC §14.6 that ACLs and extended attributes are not kept and get sign-off.

### S4 — should-fix: `path` and read errors produce no JSON (deviation 8)
- **Where:** src/main.rs:168–180 (`load_failed` prints text), callers in `cmd_check`
  (src/main.rs:720–728), `cmd_get`, `cmd_eval`, `cmd_set`, `cmd_inputs`.
- **Scenario:**
  `vinex check secrets.env --json` → stdout `{"files":[],"ok":false}` with no reason;
  `vinex calc link.vx --json` → same; `vinex get secrets.env x --json`,
  `vinex eval 1 -f secrets.env --json`, `vinex set ro.vx x=3 --write --json` → **empty
  stdout**, so an agent's JSON parse fails. Meanwhile a too-large file does get a JSON entry
  with `code: "limit"`, and `set --json` already reports its own errors as
  `{"ok":false,"errors":[{code,message}]}`. SPEC §12.1 lists `path` as an error code and
  §14 says every command accepts `--json`.
- **Fix:** in `--json` mode, `check`/`calc` add the file's entry with
  `errors: [{"code":"path","message":…,"line":null,…}]`, `written: false`; single-file
  commands print `{"ok":false,"errors":[{"code":"path","message":…}]}`. Keep the text on
  stderr too if wanted.

### S5 — should-fix: computed-column output writes raw control characters into the file and to stdout
- **Where:** src/value.rs:268–274 (`display_cell` returns text raw), used by
  src/report.rs:144 for `calc`.
- **Scenario:** an all-ASCII file
  `table t` / `| a | b = "x\u{1b}[2Jy" | c = "p\nq" |` / `| - | - | - |` / `| 1 | | |`;
  `vinex calc t.vx` exits 0 and writes `| 1 | x<ESC>[2Jy | p` + newline + `q |`: a raw ESC in
  the file (`cat t.vx` clears the screen) and a broken row (`check` now reports
  `error[parse]` at 6:3). `printf '…' | vinex calc -` prints the raw ESC to stdout. `\n`
  was reachable before; raw C0/C1 from ASCII sources is new with `\u{…}`. SPEC §4.4 now
  says "Text is displayed with the same escapes, control characters included".
- **Fix:** phase 4 plans this encoding (quote when the text contains a control character).
  Acceptable to defer there if phase 4's tests include this exact file (`\u{1b}` and `\n`
  in a computed column) for both `calc file` and `calc -`.

### S6 — should-fix: SPEC wording contradicts behaviour
- **Where:** SPEC.md:880 and SPEC.md:1138.
- **Scenario:** §12.1 says request-level errors "stop the command", but
  `vinex check secrets.env m.vx` reports `error[path]` and then checks `m.vx` (its entry is
  in the JSON). §14.6 opens "A write never leaves a half-written file" and two sentences
  later says an in-place write after a crash "can leave the file incomplete".
- **Fix:** "stop work on that file (exit 2); other files are still processed"; "A replace
  never leaves a half-written file" (or qualify the first sentence).

### N1 — nit: no retry on transient Windows sharing violations
- **Where:** src/files.rs:244–278.
- **Scenario:** an indexer, antivirus or OneDrive opens `a.vx` for a few milliseconds while
  `calc` runs → `ReplaceFileW` fails with error 32 → exit 2 "being used by another process"
  for a file nobody is editing. (Static reading.)
- **Fix:** retry a few times (e.g. 5 × 50–200 ms) on 32/33/5 before reporting the lock;
  still exit 2 for a file held for longer, as the design asks.

### N2 — nit: `written: true` for stdin is ambiguous
- **Scenario:** `printf 'x = 1\n' | vinex calc - --json` → `"file":"-", "written":true`;
  nothing was written to disk. An agent may look for a file.
- **Fix:** document in the JSON schema/SPEC that for `-` it means "the document changed",
  or name it `changed`.

### N3 — nit: a hard link named `.vx` to any file is read
- **Scenario:** `ln secret.txt h.vx; vinex check h.vx` prints `secret line here` in the
  diagnostic. Inherent to a name-based rule (a hard link is the file), but §14.6 should say
  so, like it documents symlinks.

### N4 — nit: read-only tests assume a non-root user
- **Scenario:** case 22 run as root (some CI containers): root opens a `0444` file for
  writing, `check_writable` passes, `calc` writes it and the case fails.
- **Fix:** skip/NotApplicable when the effective uid is 0, or note that CI must not run as
  root.

### N5 — nit (out of scope, for M1b/M2): diagnostics print the whole source line
- **Scenario:** a 50 MB single-line `.vx` file: `vinex check` prints the 50 MB line for the
  `pragma` warning. Not a safety failure, but an agent's context gets flooded. Bidi
  controls (U+202E, U+2066–2069) also pass through unescaped; §1.6 doesn't cover them.

**CHANGES REQUESTED**

## Resolution

Gates after the fixes (at ebe87c9): `cargo test` (62 unit, 40 CLI, 2 safety), clippy
`-D warnings` for aarch64-apple-darwin, x86_64-pc-windows-msvc and x86_64-unknown-linux-gnu,
fmt, `calc --check SPEC.md` ok. Race scripts at the final head (debug build):
`racer.py` 3000 runs, 0 leaks (36 before); FIFO-swap variant 2000 runs, 0 hangs;
`wracer.py` 4000 runs, 0 victims overwritten (5 before).

- **B1** fixed (6d8ff36): `ReplaceFileW` errors are classified (unit test): 1176/1177 move the
  temporary file into place with `MoveFileExW` (retried), else keep it and name it in the
  error; it is removed only when the original is untouched. Windows-only, compiled, not run.
- **S1** fixed (78e7b3f): open with `O_NOFOLLOW | O_NONBLOCK` (`FILE_FLAG_OPEN_REPARSE_POINT`
  on Windows) and require the handle to be the checked regular file (same dev/inode on Unix;
  on Windows a non-reparse regular handle). New Unix-only dependency `libc`.
- **S2** fixed (6f6138f): in-place writes and the writability probe open the same way and
  check the handle's identity against the metadata taken in `save`; mismatch → `error[path]`,
  nothing written.
- **S3** fixed (3d9eb1d): macOS copies ACL and xattrs with `fcopyfile`; Linux copies every
  xattr (POSIX ACLs, labels); failure, or inherited extras on the new file, → in place; other
  Unix always in place. Tests: macOS ACL + xattr kept (run here); Linux xattr kept (CI).
- **S4** fixed (bddf993): every file error is JSON under `--json` (`check`/`calc` file entry;
  others `{"ok":false,"errors":[…]}`); missing/unreadable/unwritable files are `path` too.
- **S5** deferred to phase 4 (ebe87c9): the exact file is an acceptance case of phase 4 task 2
  for `calc` and `calc -`.
- **S6** fixed: §12.1 "stops work on that file; other files are still processed" (bddf993);
  §14.6 says a replace is atomic, an in-place write isn't, and when each is taken (3d9eb1d).
- **N1** fixed with B1: 5 attempts with 50–800 ms backoff on 5/32/33/1175.
- **N2** fixed (d9122a0): stdin output has `"written": false, "stdout": true`; SPEC §14.1.
- **N3** fixed (d9122a0): §14.6 says a hard link named `.vx` is read and written in place.
- **N4** fixed (fa3ecd1): case 22 is `NotApplicable` and the read-only-directory test returns
  early when the effective uid is 0.
- **N5** fixed: bidi controls U+202A–U+202E, U+2066–U+2069 escaped (3baa3ae); source lines over
  200 characters shown as a window around the caret (0c0af86; a 48 MB one-line file's
  `check` prints 675 bytes in 0.16 s).
