# Phase 2: Characters and identifiers

## Context
Milestone M2, design `plans/m2-text-safety.md` — read §1.1, §1.2, §2, §4. Phase 1 handled
encoding. This phase decides which code points are allowed where, normalises identifiers and
escapes invisible characters in all output. Rules: `CLAUDE.md`, `.claude/rules/` (strict TDD; gates green before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, Windows clippy). Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare `git stash`. Update SPEC with the behaviour. Time adversarial inputs (huge files of the new error/warning cases) and report them. List user-visible deviations at the end.

## Tasks
1. Character classes (reordering, line-structure, tags, invisible, middle dots) and their
   rules in code, comments and strings/bare cells (design §1.1 table); `warning[invisible-text]`
   (ZWJ and variation selectors exempt). U+FEFF after the start of the file (a second BOM, or
   one mid-file) is an invisible character like any other: `error[parse]` naming U+FEFF in
   code, shown as `\u{feff}` (case 15c pins both). Files: `src/lexer.rs`, `src/doc.rs`, new
   `src/text.rs`, `SPEC.md` §4.2, §4.4, §12.1.
2. Escaping of every class in diagnostics, annotations, cells and JSON text fields (not JSON
   `value`). Files: `src/value.rs`, `src/report.rs`, `SPEC.md` §11, §14.3.
3. Identifiers: normalise to NFKC first, then UAX #31 XID minus invisible/middle dots;
   keywords ASCII-only (a name normalising to one is a parse error); every comparison sees
   the normalised form. Dependencies `unicode-ident`, `unicode-normalization` pinned with
   `=`; a test that their Unicode version is 18.0 and matches SPEC §4.1. Files:
   `src/lexer.rs`, `src/util.rs`, `Cargo.toml`, `SPEC.md` §4.3.

## Phase acceptance
- [ ] cases 6–15d delivered
- [ ] no change on SPEC, README, examples; differential run vs the pre-phase commit over
      the fuzz corpus shows only the documented breaking changes
- [ ] gates green; deviations listed
