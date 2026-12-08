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

- [x] cases 35–39 delivered; `PENDING` in `tests/safety.rs` is **empty**
- [x] gates green; `cargo run -q -- calc --check SPEC.md` and `README.md` pass
- [x] SPEC §10, §12.1 (new codes), §14.5 updated
- [x] `CLAUDE.md` layout table mentions `tests/safety.rs`, `fuzz/` and any new module

## Implementation notes

Status: tasks 1–4 done.

**How the tasks were split** (the 5-files rule): task 1 → POC in design §5; task 2 →
`feat(markdown): find vinex blocks` (module + dependency), `read and write Markdown blocks
as CommonMark finds them` (cases 35, 36), `warn about vinex fences inside lists` (case 38),
`evaluate but never write a block that can't be mapped back`; task 3 → `fence-attribute
errors and unclosed-fence warnings` (case 37), `refactor(doc): SrcLine::new`, `each vinex
block is a syntactic unit` (case 39), `messages give file columns inside indented fences`;
task 4 → the `markdown` fuzz target and SPEC §10. The `SrcLine::new` refactor touched six
files (five callers plus `fuzz/Cargo.lock`, refreshed for the new dependency).

**Deviations** (user-visible ones marked ⚠):
- ⚠ New warning code `fence-indent` for a block whose content CommonMark reads differently
  from the file's bytes (a tab in the indentation an indented fence removes). The phase asked
  for "a warning"; the code name is new. Such a block is evaluated; `calc` leaves it
  unchanged (`check` and `calc --check` still report its stale results, so `calc --check`
  exits 3 on it); `set --write` into it exits 2 with "line N is in a block vinex can't write
  into (see `vinex check`)".
- ⚠ Rules the design left open: `skip` blocks inside a container get no `fence-container`
  warning; an unknown attribute is a `fence-attribute` error wherever the fence is (also
  nested); `unclosed-fence` is reported for top-level vinex blocks only (including `skip`),
  not for other languages' fences or nested ones. The info string is CommonMark's
  (entity-decoded: `vin&#101;x` is `vinex`); the first word is split on any whitespace.
- ⚠ The fence diagnostics (`fence-attribute`, `fence-container`, `unclosed-fence`,
  `fence-indent`) are reported by `check` and `calc` (text and JSON). `get`, `set`, `eval -f`
  and `inputs` don't print them, as they don't print other static errors.
- SPEC §12.1 gained a warnings table (`pragma`, `short-row` and the new codes).
- Fixed on the way: `set --write` on a cell in an indented fence placed the cell by the file
  line instead of the block's text (panic on a multibyte cell); error columns inside an
  indented fence were short by the indentation (text, JSON and `eval -f`); a grid followed
  by many blank lines and an indented cell was quadratic (100,000 blank lines: 4 minutes →
  0.05 s).
- A blank separator line still joins the shared blocks in one unit; block boundaries are
  carried by `SrcLine::block` (internal).

