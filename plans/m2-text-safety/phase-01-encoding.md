# Phase 1: Encoding

## Context
Milestone M2 (text safety), signed-off design `plans/m2-text-safety.md` — read §1.4, §5, §6
and §7. This phase handles how files are decoded. Rules: `CLAUDE.md`, `.claude/rules/` (strict TDD; gates green before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, Windows clippy). Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare `git stash`. Update SPEC with the behaviour. Time adversarial inputs (huge files of the new error/warning cases) and report them. List user-visible deviations at the end.

## Tasks
1. `tests/text.rs` with **every** case of design §6 (1–23 incl. 15b–15d) and a `PENDING`
   list (same pattern as `tests/safety.rs`). Record the pre-M2 time of case 22 on this
   machine in the test or the phase file, for the relative bound.
2. UTF-8 BOM accepted in `.vx`, Markdown and stdin; kept on write; the version line `calc`
   inserts goes after it. Files: `src/files.rs`, `src/report.rs`, `src/main.rs`, `SPEC.md` §4.1.
3. UTF-16 detection (BOM, or the BOM-less 4-byte rule) and invalid UTF-8 as `error[parse]`
   at the first bad byte; source line not printed; file never written; exit 1; `path` no
   longer used for encoding. Files: `src/files.rs`, `src/main.rs`, `src/report.rs`,
   `SPEC.md` §4.1, §14.6.

## Phase acceptance
- [x] cases 1–5 and 23 delivered; others pending (14, 15, 18, 21, 22 delivered as guards)
- [x] gates green; SPEC updated; deviations listed

## Notes (implementation)

- **Task 1 done.** Case 22's pre-M2 time, recorded at 7469f3f on an Apple M1 Pro:
  `check` on 100,000 distinct names (half `v<i>`, half `α<i>`) takes 1.63 s with the debug
  binary (release: 0.23 s); `check` on a 100,000-row table of numbers, the reference, takes
  0.55 s (release: 0.07 s). The case asserts the ratio (2.96 before M2, debug) grows at most
  1.5×, so the bound is relative and holds on CI machines too.
- **Deviation (internal):** cases that already hold before M2 — 14, 15, 18, 21, 22 (besides
  23) — are delivered from phase 1 as guards rather than listed in `PENDING`, because the
  pattern requires a pending case to fail. They start guarding against regressions now.
- Case 6 declares `café` precomposed and reads it decomposed (`cafe` + U+0301), the
  behaviour §1.2 describes; case 17 puts each function in its own file, so the two aren't
  one look-alike group.
- **Task 2 done.** `files::from_text` strips the BOM into `File::bom` and `files::apply` puts it
  back first, so every reader (`.vx`, Markdown, stdin) and writer (`calc`, `calc -`,
  `set --write`) gets it from one place, and columns on line 1 don't count it. Files: not
  `src/report.rs`/`src/main.rs` as planned (no change needed there) but `src/markdown.rs`,
  whose own BOM skip became dead code and was removed (internal).
- **Task 3 done.** `files::decode` replaces `String::from_utf8`: a new `FileError::Encoding`
  (line, column in characters, message, hint) is rendered by `file_error` as
  `file:line:col: error[parse]: …` (plus `hint:`), JSON with `line`/`col`/`hint`, exit 1, no
  source line; `check`/`calc` go on to the other files. The old `path` (exit 2) report is gone.
  SPEC §4.1 (rules and an example), §12.1 (`parse` row), §14.6 (not `path`). Files:
  `src/files.rs`, `src/main.rs`, `SPEC.md`, `tests/text.rs` (not `src/report.rs`: no change
  needed).
- **Timing** (`check`, Apple M1 Pro, debug / release): 50 MB of `x = 1` lines with `0xFF` at
  the end (line 8,738,132) 0.27 s / 0.44 s (cold cache); one 50 MB line of `é` with `0xFF` at
  the end (column 26,214,396) 0.07 s / 0.07 s; a 50 MB file with a BOM 0.13 s / 0.07 s.
  UTF-16 is decided on the first four bytes.
- **Deviation (user-visible, minor):** a UTF-32 little-endian file (`FF FE 00 00`) starts
  like UTF-16's byte order mark and is reported as UTF-16 (hint still "save it as UTF-8");
  the design's non-goal said encodings other than UTF-8/16 are reported as invalid UTF-8.
  UTF-32 big-endian is reported as invalid UTF-8 (`byte 0xFE` at 1:3).
