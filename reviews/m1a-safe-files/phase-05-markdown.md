# Phase 5: Markdown per CommonMark

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 35598cf..0f2d9a3
- **Date:** 2026-12-08

## Changes
- Cargo.toml, Cargo.lock (pulldown-cmark 0.13, `default-features = false`; adds bitflags, unicase)
- src/markdown.rs (new), src/files.rs, src/doc.rs, src/main.rs, src/report.rs, src/lib.rs, src/value.rs
- tests/cli.rs, tests/safety.rs (`PENDING` emptied)
- fuzz/Cargo.toml, fuzz/Cargo.lock, fuzz/fuzz_targets/{markdown (new), calc, document}.rs
- SPEC.md (§9 excel note, §10 unstable note, §12.1 `fence-attribute` + warnings table, §14.5), CLAUDE.md, plans

## Gates
- [x] test + clippy + fmt passed at 0f2d9a3; `calc --check SPEC.md README.md` ok
- [x] `cargo +nightly fuzz run markdown` 240 s (seeded with ~40 hand-made edge cases + existing corpus): 198,895 runs, no crash

## Checklist
- [x] Delivers what the phase file asks for (cases 35–39, fence codes, §10 note, fuzz target)
- [x] TDD compliance — unit tests in markdown.rs/files.rs/doc.rs and CLI tests cover each behaviour; safety cases 35–39 would fail against the old matcher (checked by reading the old `markdown_units`: 35 evaluates the inner example, 36 finds 1 error, 37 exits 0, 39 continues `SUM(1,` into `2)`)
- [x] Matches SPEC.md — except the BOM case below, which contradicts "blocks are found as CommonMark finds them" in practice
- [ ] Edge cases — BOM-prefixed Markdown silently misread (should-fix)
- [x] Errors: right code, location and hint (columns inside indented fences correct in text, JSON, `eval -f`)
- [x] No panics on user input; no quadratic paths found (see performance)

## What was tried (all behaved correctly unless listed in Findings)

`calc` run twice on each, diffing original → after first run → after second run (all idempotent):
four-backtick block containing a vinex example; tilde fence containing ```` ``` ````;
longer closing fence; shorter "closing" fence (correctly content, then parse error);
fence at EOF with no newline (unclosed-fence warning, write keeps no-newline); CRLF;
backtick in a backtick-fence info string (not a block, per CommonMark); backtick in a tilde
info string (`fence-attribute`); fences indented 1–3 spaces with content less/more indented;
4-space fence (indented code, not a block); tab-indented content under a 2-space fence
(`fence-indent`, not written); tab mid-line (written fine); list item, blockquote, lazy
continuation after blockquote, fence right after a list item without blank line (top level,
correct); HTML block with blank line (evaluated, correct per CommonMark) and HTML comment
(not); link reference definition; setext `===` under a closing fence; YAML front matter;
`VINEX`, `vinex-foo`, `vinexx`, `{vinex}` (not blocks); `vin&#101;x` (block, as documented);
`vinex isolated skip` (`fence-attribute`); extra whitespace around attributes; NUL in a
comment; open bracket / continuation / table rows across blocks (each a parse error in its
own block, next block afresh); computed table column in a shared block read from a later
block; computed column in an indented fence with a multibyte header (written in place);
`set --write` into an indented fence, an isolated-only document, a nested block, a
multi-line value.

Performance (debug build, `check`): 20,000 blocks 0.5 s; 50,000-line block 1.0 s;
100,000 empty blocks 0.24 s; 3,000/6,500-deep nested lists 0.3/1.5 s; 200,000 `[` 0.03 s;
50,000 `<div>` 0.02 s; 20M-deep blockquote (40 MB) 7.3 s; 1,000,000 nested vinex fences
(1M warnings) 14.7 s — dominated by printing 1M warnings; 100,000 blocks each with an open
bracket 1.4 s. All linear.

## Findings

### F1 — should-fix: a UTF-8 BOM makes vinex misread the whole document, and `check`/`calc --check` pass

- **Where:** src/markdown.rs:58 (`Parser::new(src)` on the raw text); SPEC §14.5.
- **Scenario:** a file saved by a Windows editor with a BOM:
  `\xEF\xBB\xBF```vinex\nx = 1 + 1  # => 7\n```\n\nProse.\n\n```vinex\ny = 2 + 2  # => 5\n```\n`
  → `vinex calc` prints `ok`, writes nothing; `vinex calc --check` exits **0**. pulldown-cmark
  doesn't skip the BOM, so line 1 becomes a paragraph, the closing ```` ``` ```` on line 3 opens
  an anonymous fence that swallows the second vinex block. Both stale annotations are
  "verified". cmark/cmark-gfm (GitHub) strip a leading BOM and render two vinex blocks, so
  this is not "as CommonMark finds them" in practice. (Not a regression: the old line
  matcher also lost both blocks. It is a gap in what this phase promises.)
- **Expected:** both blocks evaluated (`calc` writes `# => 2` and `# => 4`; `calc --check` exits 3).
- **Fix:** strip a leading U+FEFF before parsing and add 3 to every offset (or parse
  `&src[3..]` and shift `starts`); `places`/columns for line 0 then account for the 3 bytes.
  Add a unit test and a fuzz-dictionary entry. (For `.vx` a BOM is already a visible
  `parse` error, so only Markdown is silent.)

### F2 — nit: a tab on a whitespace-only line makes the whole block unwritable, permanently failing `calc --check`

- **Where:** src/markdown.rs:96–99 (`exact` compares every line, including blank ones).
- **Scenario:** `  ```vinex\n  x = 1 + 1\n\t\n  ```\n` → `fence-indent` warning, `calc` writes
  nothing and says `ok`, `calc --check` exits 3 (`would change: missing → 2`) and no
  `calc` run can ever fix it. The tab is invisible; the line is blank and never receives
  an edit.
- **Fix:** treat a line whose CommonMark text and file remainder are both whitespace-only
  as exact (vinex never writes into blank lines). Optionally have `calc` say how many
  results it did not write (`… 1 result(s) not written, see fence-indent`) so `ok` + exit-3
  isn't confusing.

### F3 — nit: `fence-indent` diagnostics point at the expanded text, not the file

- **Where:** src/markdown.rs:47–53 (`col` of an unmapped line), src/doc.rs `file_col`.
- **Scenario:** `  ```vinex\n\tx = 1 + 1\n  ```\n` → `2:2: error[parse]: unexpected indentation`
  with snippet `  x = 1 + 1`; the file line is `\tx = 1 + 1` and the offending indentation
  is column 1. Columns/snippets for unmapped lines are approximations.
- **Fix:** for unmapped blocks report column 1 and show the file line, or note in the
  `fence-indent` hint that positions in the block are approximate.

### F4 — nit: a lone CR (classic Mac line ending) after a fence's info string hides the block

- **Where:** src/files.rs:641 (`from_text` splits on `\n` only) vs pulldown-cmark.
- **Scenario:** ```` ```vinex\rx = 1 + 1\ny = 3 + 3\n```\n ```` → `calc` prints `ok`, nothing
  evaluated, no warning (pulldown keeps the CR in the info string, so the first word isn't
  `vinex`). With a lone CR inside content (`x = 1\ry = 2 + 2`) the line is one vinex line and
  errors with `unknown-unit y`. No unsafe write in any variant tried (mismatched lines fall to
  `Unmapped`/`Outside`). Pre-existing in spirit; CR-only files are rare.
- **Fix:** either document that lone CR isn't a line ending in vinex files (SPEC §14.5/§3), or
  refuse/warn on a lone `\r` in Markdown.

### F5 — nit: the Markdown fuzz target doesn't check idempotency and has no dictionary

- **Where:** fuzz/fuzz_targets/markdown.rs.
- **Scenario:** a calc edit that changes a line so that a second `calc` rewrites it again
  (e.g. an annotation that re-parses differently) would pass every assertion today. With
  `-max_len=4096` and no seed corpus in git (corpus is gitignored, cached in CI only), a fresh
  CI cache starts from nothing and needs a long time to discover ```` ``` ````/`~~~`/`vinex`.
  No failing input found in 4 minutes, so this is about strength, not a bug.
- **Fix:** assert that a second pass yields no edits (`analyze(...).edits` empty on `after`
  units, or `apply` result equal); add `fuzz/markdown.dict` with ```` ``` ````, `~~~`, `vinex`,
  ` isolated`, ` skip`, `> `, `- `, `\t`, `\r\n`, `# => `, `| `, `\xEF\xBB\xBF`.

## Milestone state

- `PENDING` in tests/safety.rs is `&[]`; all safety cases pass. Cases 35–39 genuinely
  assert their behaviour (each would fail with the pre-phase matcher, see Checklist); case
  38 doesn't check `calc`'s exit code, only that the file is unchanged — sufficient for the
  safety claim.

## User-visible deviations

- **`fence-indent` code:** sensible; refusing to write beats guessing. See F2 for the one
  over-strict case.
- **skip-in-container no warning / unknown attribute is an error even nested /
  `unclosed-fence` top-level vinex only / entity-decoded info / whitespace split:** all
  sensible and consistent with CommonMark and with the "a typo must not turn a block off"
  goal.
- **Fence diagnostics only from `check`/`calc`:** acceptable and consistent with other static
  errors; `get x -f` on a ```` ```vinex isolate ```` block just says `x` isn't a value, which
  `check` explains.
- **§12.1 warnings table:** good addition.

**CHANGES REQUESTED** — F1 (should-fix). No blockers.

## Resolution

- **F1** fixed in `ca35301`: a leading BOM is skipped before parsing, offsets shifted by 3, BOM kept on write; CLI test with the reviewer's file (`calc --check` exits 3, `calc` writes `# => 2` and `# => 4`); SPEC §14.5.
- **F2** fixed in `f3189f7`: blank lines count as matching the file (never written), so a tab on a blank line leaves the block writable; unit test.
- **F3** resolved in SPEC (`01628d7`): §14.5 says columns and quoted lines in messages about a `fence-indent` block follow CommonMark's text, not the file's bytes. Mapping them back was not worth the code for a case that is already warned about.
- **F4** fixed in `01628d7`: a lone CR on a ```` ```vinex ```` fence line is a `fence-attribute` error ("a lone carriage return on a vinex fence line…", hint: use `\n` or `\r\n`), block not evaluated; unit test, SPEC §12.1 and §14.5. A lone CR inside block content is unchanged (not a line ending; the reviewer found no unsafe write).
- **F5** fixed in `e31ca36`: the markdown target asserts a second calc makes no edits; `fuzz/markdown.dict`, passed by CI as `-dict=` for any `fuzz/<target>.dict`; `fuzz/KNOWN.md` notes corpora are CI-cached, not in git. Re-run: markdown target 150 s with the dictionary, 62,351 runs, no findings.
