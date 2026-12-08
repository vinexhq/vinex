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

- [ ] cases 16–25 (incl. 16b) and 40 delivered; `PENDING` updated
- [ ] gates green on this machine; Windows-specific code compiles (`cargo check --target
      x86_64-pc-windows-msvc` if the target is installed; otherwise say so)
- [ ] SPEC §4.4, §12.1, §14.1, §14.6 updated
