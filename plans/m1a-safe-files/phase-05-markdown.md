# Phase 5: Markdown per CommonMark

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Markdown files are supported by evaluating their ```` ```vinex ```` code blocks
(SPEC §14.5). Milestone M1a (design `plans/m1a-safe-files.md`, signed off) makes vinex safe
on any input; phases 1–4 are done. This phase replaces the hand-written fence matching in
`src/files.rs` with a CommonMark parser (audit A8, A16, A27, A37). It's the last M1a phase:
at its end `PENDING` in `tests/safety.rs` must be empty.

Rules: `CLAUDE.md`, `.claude/rules/tdd.md`, `.claude/rules/workflow.md`; commit body ends
with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push.

## The rules (design §1.9)

- Use `pulldown-cmark` (`default-features = false`) with its offset iterator to find fenced
  code blocks. Backtick and tilde fences; an info string whose first word is `vinex` opens a
  vinex block; attributes: none (shared namespace), `isolated`, `skip`.
- Unknown attribute (```` ```vinex isolate ````) → error `fence-attribute`, exit 1.
- Only top-level blocks are evaluated. A vinex fence inside a list item or blockquote →
  warning `fence-container`; not evaluated or written.
- Unclosed fence → runs to the end of the document (CommonMark) with warning
  `unclosed-fence`.
- Code inside other fences, HTML blocks and indented code is never a vinex block.
- Content indentation per CommonMark; every content line maps back to its original byte
  range so writes land in the right place. Tabs: CommonMark expands partial tabs, so a content
  line isn't always a substring of the source — the POC must cover this; if a block's content
  can't be mapped exactly, evaluate it but refuse to write into it (warning) rather than
  guess.
- Each block is a syntactic unit: a bracket still open at the end of a block is a `parse`
  error at the block's last line; expressions never continue into the next block.
- Extensions `.md` and `.markdown`, case-insensitive (phase 3 already routes them).

## Tasks (≤ 5 files each)

### Task 1: POC — offsets and indentation
**Files:** `plans/m1a-safe-files.md` (§5 POC results), a scratch test in `src/files.rs` or a
new `src/markdown.rs`
Map content lines of fenced blocks back to source bytes for: plain fences, fences indented 1–3
spaces, tilde fences, tab-indented fences, a fence inside a list item, an unclosed fence.
Record what works and the decision for unmappable content.

### Task 2: block extraction with pulldown-cmark
**Files:** `src/markdown.rs` (new), `src/files.rs`, `src/lib.rs`, `Cargo.toml`, `SPEC.md`
**Acceptance:** cases 35, 36, 38 delivered.

### Task 3: attributes, unclosed fences, blocks as units
**Files:** `src/markdown.rs`, `src/doc.rs`, `src/report.rs`, `SPEC.md`
**Acceptance:** cases 37, 39 delivered; `unclosed-fence` warning tested.

### Task 4: Markdown fuzz target and SPEC §10 note
**Files:** `fuzz/Cargo.toml`, `fuzz/fuzz_targets/markdown.rs`, `SPEC.md`
Target: arbitrary input → block extraction → apply `calc` edits → re-extract: no panic, edits
land only inside vinex blocks (bytes outside blocks unchanged). SPEC §10: grids and
`table … excel` marked "unstable in 0.1".

## Phase acceptance

- [ ] cases 35–39 delivered; `PENDING` in `tests/safety.rs` is **empty**
- [ ] gates green; `cargo run -q -- calc --check SPEC.md` and `README.md` pass
- [ ] SPEC §10, §12.1 (new codes), §14.5 updated
- [ ] `CLAUDE.md` layout table mentions `tests/safety.rs`, `fuzz/` and any new module
