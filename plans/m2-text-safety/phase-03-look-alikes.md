# Phase 3: Look-alike names

## Context
Milestone M2, design `plans/m2-text-safety.md` — read §1.3, §4, §6. Phases 1–2 decode files
and normalise identifiers. This phase adds `confusable-name` and `case-name`. Rules: `CLAUDE.md`, `.claude/rules/` (strict TDD; gates green before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, Windows clippy). Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare `git stash`. Update SPEC with the behaviour. Time adversarial inputs (huge files of the new error/warning cases) and report them. List user-visible deviations at the end.

## Tasks
1. `confusable-name`: UTS #39 skeletons over every declared name (values, functions, tables,
   grids, units, parameters, all columns) and the built-in functions (lowercase skeleton) and
   units; only pairs with a non-ASCII name; one warning per group, members capped at 20.
   Dependency `unicode-security` pinned with `=` (version test extended). Files: new
   `src/lookalike.rs`, `src/report.rs`, `Cargo.toml`, `SPEC.md` §4.3, §12.1.
2. `case-name`: same scope, Unicode default case folding after NFKC. Files:
   `src/lookalike.rs`, `SPEC.md`.
3. Noise check: run `check` over SPEC, README, examples and the fuzz corpus; show the hit
   list in the phase report. Timing: case 22 against the recorded pre-M2 time.

## Phase acceptance
- [ ] cases 16–22 delivered; `PENDING` empty
- [ ] noise report in the phase file; gates green; deviations listed

## Carried over from the phase 2 fix re-review (nits)

4. R1: one form for a file name across a `check --json` report (the per-file `file` and each
   error's `file` agree), and every JSON `message` follows SPEC §14.3 (`\u{…}` in messages).
5. R2: a ZWJ between two emoji that don't form a recognised emoji ZWJ sequence (`"👍‍👍"`)
   warns `invisible-text` (use the emoji-zwj-sequences list, or an RGI check).
6. A fence whose info word is `vinex` in another case (```` ```Vinex ````) is a
   `fence-attribute` error (pre-existing; a typo must not silently turn a block off).
