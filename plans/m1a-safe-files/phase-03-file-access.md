# Phase 3: Safe file access

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Milestone M1a (design `plans/m1a-safe-files.md`, signed off) makes vinex safe on any
input. Phases 1–2 added CI, the acceptance test `tests/safety.rs` (`PENDING` list) and fixed
evaluation crashes. This phase makes reading and writing files safe (audit C18, the roadmap's
§7 threat model).

Rules: `CLAUDE.md`, `.claude/rules/tdd.md`, `.claude/rules/workflow.md`; commit body ends
with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push. Move cases out of
`PENDING` as delivered. Update `SPEC.md` (§4.4 escape, §12.1 `path`, §14.1, §14.6) in the same
task as the behaviour.

## The rules (design §1.4–§1.6)

**Reading.**
- Readable: regular files whose name ends in `.vx`, `.md` or `.markdown`
  (case-insensitive), and `-` (stdin). Applies to every file argument, including `eval -f`.
- Symlinks are followed for reading; the resolved file must itself be a regular file with an
  allowed extension, and the resolved name decides `.vx` vs Markdown.
- Check the type with `std::fs::metadata` **before** opening (a FIFO named `x.vx` must not
  block), and again on the opened handle.
- Refused: exit 2, `error[path]: vinex reads .vx and Markdown files; refusing `<name>``,
  and nothing from the file printed.
- Size: read at most 50 MB + 1 byte (files and stdin). Larger → exit 1,
  `error[limit]` at line 1, nothing printed from the input, file never written.
- stdin is `.vx` unless `--markdown`; `--markdown` with a file argument → usage error, exit 2.

**Writing** (`calc`, `set --write`).
- Only readable kinds of file; never `-`; never through a symlink (refuse even if nothing would
  change; `calc --check` and read commands may follow symlinks): exit 2, `error[path]:
  refusing to write through the symlink `<name>`; run vinex on its target`.
- Read-only for the current user → exit 2, `error[path]: `<name>` is read-only`, unchanged.
- Atomic replace: create `.<name>.vinex-<random>` in the **same directory** exclusively
  (`create_new`) with mode `0600` (Unix); write; `sync_all`; set permissions **and group**
  to the original's; rename over the original (Unix) or `ReplaceFileW` (Windows, via
  `windows-sys` as a `[target.'cfg(windows)'.dependencies]` entry with only the features
  needed); `fsync` the directory where supported. On Windows, a target locked by another
  program → exit 2, original kept, temporary file removed.
- In place instead (content prepared in full first) when the file has several hard links
  (Unix `nlink`, Windows `GetFileInformationByHandle`), its owner isn't the current user, its
  group can't be kept, or the temporary file can't be created. Document this in SPEC §14.6.
- stdin: `calc -` and `set - --write` print the updated document to stdout; status and
  diagnostics to stderr; with `--json`, stdout is the JSON report with the document in a
  `content` field. The document is not escaped.
- Summary line says what changed, e.g. `model.vx: ok, added the version line` (instead of
  `updated 0 result(s)` when only the version line was added).

**Output escaping.** Diagnostics, file paths and source lines never contain raw C0 controls
(except tab), DEL, or C1 controls (U+0080–U+009F): they're shown as `\u{1b}`-style escapes,
and the caret under a source line aligns to the escaped text. Text values in display use the
same escapes. New string escape `\u{…}` (1–6 hex digits, a valid scalar value) in the lexer,
so displayed text reads back.

## Tasks (≤ 5 files each)

### Task 1: read rules and stdin
**Files:** `src/files.rs`, `src/main.rs`, `SPEC.md`
**Acceptance:** cases 16, 16b, 18, 19 delivered.

### Task 2: write refusals and stdin output
**Files:** `src/files.rs`, `src/main.rs`, `SPEC.md`
**Acceptance:** cases 17, 20, 21, 22 delivered; case 34's summary line.

### Task 3: atomic replace and in-place fallback
**Files:** `src/files.rs` (or a new `src/fsio.rs`), `Cargo.toml`, `SPEC.md`
**Acceptance:** cases 23, 24, 25 delivered; on Windows, a locked target → exit 2 (test it in
`tests/safety.rs` under `#[cfg(windows)]` by holding the file open without share-delete).

### Task 4: output escaping and `\u{…}`
**Files:** `src/value.rs`, `src/report.rs`, `src/lexer.rs`, `src/main.rs`, `SPEC.md`
**Acceptance:** case 40 delivered; `vinex eval '"a\u{1b}b"'` displays `"a\u{1b}b"` and reads
back equal.

## Phase acceptance

- [x] cases 16–25 (incl. 16b) and 40 delivered; `PENDING` updated (a25258b, ae971e9,
      635b1f6, b1d936f, 482a83f, c3496db; 19 and 23–25 already passed and stay green)
- [x] gates green on this machine; Windows-specific code compiles and is clippy-clean
      (`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`); the
      Windows tests (`calc_keeps_a_locked_file`, case 25 via `GetFileInformationByHandle`)
      run only in CI
- [x] SPEC §4.4, §12.1, §14 intro, §14.1, §14.6 updated

## Deviations

Recorded during implementation. Items 3, 4, 5, 6, 8 and 9 change what users see beyond
the design's wording and need the human's sign-off at PR review.

1. **Task splits for the 5-file budget** (test files counted). Task 3 is 3a, Unix replace
   (`files.rs`, `main.rs`, `SPEC.md`, `tests/cli.rs`; a `cfg(not(unix))` stub writes in
   place) and 3b, Windows (`files.rs`, `Cargo.toml`, `Cargo.lock`, `tests/safety.rs`), plus
   a `fuzz/Cargo.lock` follow-up. Task 4 is 4a, `\u{…}` and text display (`lexer.rs`,
   `value.rs`, `SPEC.md`, `tests/cli.rs`) and 4b, output escaping (`report.rs`, `main.rs`,
   `SPEC.md`, `tests/cli.rs`, `tests/safety.rs`).
2. **Case 17** (`calc script.py`) was delivered by task 1: the read rules refuse it before
   any write rule applies.
3. **Read-only is checked up front**, like a symlink: `calc` and `set --write` refuse a
   file the user can't write even when nothing would change. The check opens the file for
   writing without truncating, so ACLs count.
4. **`calc` no longer warns `pragma`** when it adds the version line (it is resolved);
   `check` and `calc --check` still warn. The summary lists `updated N result(s)` only when
   results changed, then `added the version line`.
5. **Too-large input** prints `<name>:1:1: error[limit]: the input is larger than 50 MB,
   the most vinex reads` and exits 1. `check`/`calc` report it as that file's error
   (`<name>: failed, 1 error(s)`, and a JSON entry with `code: "limit"`, line 1); other
   commands print the line and stop.
6. **`--markdown` is a global flag** and is a usage error unless every file argument is `-`
   and there is at least one (so `eval "1" --markdown`, with no `-f -`, is refused too).
7. Both names must be readable: a symlink's own name and its target's need `.vx`, `.md` or
   `.markdown`; the target's decides the kind.
8. **stdin output details.** `set - --write` prints its `name = value` lines to stderr;
   its JSON has `content` at the top level. `calc - --json` puts `content` in the file's
   entry, and `written` is true when the document changed. `path` errors (and unreadable
   files) are text on stderr even with `--json`, as unreadable files already were.
9. **Escaping beyond diagnostics.** JSON output also escapes DEL and C1 (`\u009b`; JSON
   already escapes C0), and `get`'s table output, `inputs` sections and descriptions are
   escaped line by line. A malformed `\u{…}` is a `parse` error with a hint; `\u` not
   followed by `{` keeps its old meaning (the letter `u`).
10. **Windows.** Owner and group checks are Unix-only (`ReplaceFileW` keeps the file's
    attributes and security). When the hard-link count can't be read, the file is written in
    place. A locked target fails with the OS error (`cannot write …: … being used by another
    process`), exit 2.
11. **Observation:** reading is bounded (a 51 MB file is refused without being read; 49 MB of
    1 KB comment lines checks in 0.2 s, 270 MB RSS, debug). A 50 MB file of 52 million blank
    lines takes 32 s to check in debug: that is per-line parse cost, not reading, and is left
    for M1b's performance work.
12. **After review** (`reviews/m1a-safe-files/phase-03-file-access.md`). User-visible:
    missing, unreadable and unwritable files are `error[path]` (text and JSON) and every file
    error has a JSON form under `--json`; stdin output is `"written": false, "stdout": true`;
    bidi controls are escaped; long source lines are shown as a 200-character window. Files
    with ACLs or extended attributes keep them (copied, or written in place). New dependency:
    `libc`, Unix only (`O_NOFOLLOW`, `O_NONBLOCK`, `fcopyfile`, `*xattr`).
