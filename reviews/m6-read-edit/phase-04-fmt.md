# Phase 4: `fmt`

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 5456b1a..1d9aa0c (base dad992e; c4b64b3 is plans only)
- **Date:** 2026-12-19

## Changes
- src/fmt.rs (new: rules 1–9, D15 width limits, size bound, line map, meaning check)
- src/doc.rs (`Layout`, `DeclLayout`, `TableLayout`, `GridLayout`, `Align`, `separator`), src/ast.rs (`Expr::nodes`)
- src/commands.rs (`fmt`), src/main.rs, src/tools.rs (`vinex_fmt`, instructions), src/lib.rs
- src/text.rs (`width`), src/edit.rs, src/report.rs (`cell_text` by display width, U6)
- schema/v1.json (`$defs/fmt`), SPEC.md (§14.7 new; §2, §3, §11.1, §12.1, §14.1–§14.4, §14.6, §15, Appendix B, `PREV`/`ROW`)
- CHANGELOG.md, README.md, CLAUDE.md, Cargo.toml/Cargo.lock (0.1.0-alpha.3), examples/pricing.vx
- fuzz/ (target `fmt`, 12 seeds, `fmt.dict`, KNOWN.md), scripts/perf.py (two cases), .gitattributes
- tests/cli.rs, tests/mcp.rs, tests/read_edit.rs, tests/common/mod.rs

## Gates
- Author's Handover: `git rebase --exec` gate PASS on every commit 5456b1a..1d9aa0c, 1029 tests (997 before), `PENDING` empty; fuzz 600 s with no finding; the three fuzz assertions and the two perf cases seen red in CI (runs linked). Not re-run by the reviewer.
- Reviewer ran: `cargo build` (debug), a release build in a scratch target dir (`/tmp/rv4rel`) for the timing suspicion in S1, the binary on scratch copies only, an MCP session over `vinex mcp --root <scratch>` with a scratch `HOME`, and two throwaway random generators (≈1,500 generated tables and declaration blocks, `.vx` and Markdown, LF and CRLF) checking for `internal`, non-idempotent output and changed `check`/`calc --check` results. No fuzz run.

## Checklist
- [x] Delivers what the phase file asks for (with the findings below)
- [x] TDD compliance: each rule has a unit test in src/fmt.rs; the meaning check has a planted-bug test; the E2E cases left `PENDING` as code landed. Not verifiable from the diff alone that each was seen red; the Handover says the ones that passed at once were broken on purpose.
- [ ] Matches SPEC.md: B1 (rule 7 makes a valid file change meaning, so §14.7 contradicts itself), S1 (§14.6's "`--timeout` … reach `fmt`"), S2 (§14.2 still missing design §3.2's lines)
- [x] Edge cases tried and correct: comments everywhere (trailing, inside multi-line expressions, `# <>` and `# sum(` inside a continuation's comment left alone), multi-line declarations with blank and tab-indented lines, annotations on continuation lines and stale ones on first lines, `#=>`/`# =>2`, blocks ended by blank lines, `##` headings (indented `  ##` stays a comment, as the document reads it), `fn`, `unit`; tables without separator, compact `|---|`, `|-|`, all four alignments, escaped pipes, short rows with and without comments, extra separator cells, header and separator row comments, wide CJK and emoji, NBSP and U+3000 in cells, the 40/41 and 80/81 boundaries for names, leads, cells and headers; grids with comment lines, runs and an over-80 lead; text and comments holding `<>`, `PREV`, `sum(`; a value named `sum`; `ıf(…)`, `ſum(…)`, `ﬂoor(…)` (respelled consistently with evaluation); CRLF, mixed endings, BOM, no final newline, lone CR, empty and whitespace-only files; version lines with trailing spaces/tabs, `# Vinex 0.1`, `  # vinex 0.1`, `# vinex 0.2`, a version line after code (same as `calc`); parse errors, `fence-attribute`; Markdown with several shared blocks (alignment never crosses a fence), tilde and 4-backtick fences, a 2- and 3-space indented fence with less-indented content, blocks in a list or blockquote, `skip` and `python` blocks untouched, prose trailing spaces kept, line map through inserted separators with later warnings; nesting 200 deep and 100,000 deep (`limit`, refused)
- [x] Errors: D7 refusals (`parse`, `limit`, `fence-attribute`) exit 1 with nothing written; `--max-steps` → `resource` exit 2, file unchanged; MCP: read-only and symlink refused, `-` refused, `check: "yes"` refused, `--max-output 1K` → `resource` and the file unchanged
- [ ] No panics on user input (none found); no quadratic paths: S1

## Findings

### B1 — blocker: a data cell `#` (written `|#|`) makes `fmt` fail with `internal` on a valid file; rule 7 as specified changes its meaning

SPEC §9.1: an unquoted `#` that is the first non-space character after a pipe starts a row comment "when a space, a tab or the end of the line follows". In `|#|` a pipe follows, so the cell is the text `#`. Rule 7 pads it (`| #   |`), and now a space follows: the cell becomes a row comment and the row loses a cell.

```
# vinex 0.1
table t
| a | b |
|---|---|
| 1 |#|
```

```
$ vinex get h0.vx t          # before
|   a | b   |
| --: | --- |
|   1 | "#" |
$ vinex fmt hash.vx
error[internal]: internal error: formatting would change what table `t` means; nothing was written (please report this)
hash.vx: failed
$ echo $?
2
```

The meaning check works (nothing is written), but `fmt` can't format a valid file and asks the user to report a bug; any alignment (`--:`, `:-:`) and any position of the cell does the same. A random generator over table cells hit it 18 times in 400 tables, always through a cell `#`; with `#` taken out of the token set, 1,200 more tables gave nothing. So §14.7 contradicts itself: rule 7 requires text that "Meaning" forbids. `vinex add t b='#'` already writes such a cell as `"#"` (phase 3), so the repair exists in the code base.

Fix: decide in SPEC §14.7 how rule 7 writes a cell whose text would start a comment once padded (quote it as `add` does, or leave the row as written but for rules 2–4), then a unit test and a fuzz seed (`|#|`) plus a `fmt.dict` entry. The 600 s fuzz run never generated this input: the seeds and dictionary don't put a `#` directly after a pipe.

### S1 — should-fix: wide rows of formula cells are quadratic in `fmt`, and `--timeout`/MCP cancellation don't reach the table phase

`fmt::cell()` filters the whole line's `Rep` list for every cell (`reps.iter().filter(|r| r.0 >= a && r.1 <= b)`), so a row of C formula cells costs O(C²), three times (`plan_table`, `growth`, `render`). `plan_table` and `Table::each_line` never call `limits::step`, so the work is not interruptible: the only step is charged per line in `plan`'s loop before the tables are laid out. Release build, M1 Pro:

| file | `fmt --check` | `check` |
|---|---|---|
| 1 row × 32,000 `=sum(1)` cells (0.6 MB) | 3.08 s | 0.93 s |
| 10 rows × 32,000 `=sum(1)` cells (3.5 MB) | 15.20 s | 1.63 s |
| 10 rows × 32,000 literal cells (1.6 MB) | 2.16 s | 0.99 s |
| 1 row × 128,000 `=sum(1)` cells (2.4 MB) | 60.05 s | 20.52 s |

`fmt --check --timeout 2s` on the 10-row file reports `error[resource]: … took longer than 2s` only after 13.9 s. Over MCP (`vinex mcp --root … --timeout 2s`, `vinex_fmt` with `check` on the same file) the call took 13.6 s of CPU before its `resource` answer; scaled to a 50 MB file of such rows the call runs for many minutes against a 30 s default, blocking the server. SPEC §14.6 now says a laid-out line is a step "so `--max-steps`, `--timeout` and an MCP cancellation reach `fmt`"; policies.md forbids quadratic paths, and none of the Handover's N × M shapes has more than 3 columns. (`check` itself grows quadratically with the column count, 0.23 → 0.93 → 4.43 → 20.5 s for 16k → 128k columns: that is older than this phase and outside it, but `fmt` pays it twice, plus its own.)

Fix: `reps` are sorted, so take each cell's slice with `partition_point` (or walk one cursor along the row); charge a step per table row (or per cell) in `plan_table`/`each_line`; time a 10 × 32,000 formula-cell table and add it to the Handover.

### S2 — should-fix: SPEC §14.2 still lacks the signed-off design's `add` second line and `delete` example

Design §3.2: "The `add` example gains its second line, `saved model.vx; run \`vinex calc model.vx\` to update annotations`. New: one `delete` and one `fmt --check` example". Only the `fmt --check` one is in SPEC. The `add` example shows one line where the command prints two:

```
$ vinex add model.vx customers plan=startup seats=5 seat_price=29
added row 4 to customers (mrr = 145 USD/month)
saved model.vx; run `vinex calc model.vx` to update annotations
```

SPEC is the source of truth (CLAUDE.md), the design was signed off with these lines, and this phase finishes the feature (its definition of done: SPEC updated for every behaviour change). That the lines belonged to phases 1–3 doesn't move them out of this PR. Fix: add both, from a real run.

### N1 — nit: the fuzz target and the meaning check drop `short-row` in both directions

`fmt` only ever removes `short-row` warnings, so a `short-row` that appears after formatting is a lost cell (B1 makes exactly one: `| 1   | #   |` reads as a short row with a comment). Both comparisons filter it from before and after, so only the values comparison stands between such a bug and a pass. Comparing "after ⊆ before" for `short-row` (and `pragma`) would catch it from the diagnostics too.

### N2 — nit: `fuzz/Cargo.lock` still names `vinex 0.1.0-alpha.2`

`git grep` after the bump: `fuzz/Cargo.lock:418: version = "0.1.0-alpha.2"`. M5 updated it with its bump; `cargo fuzz` rewrites it on the next build, so it is harmless but leaves a stale diff for the next person. CONTRIBUTING "Releasing" step 1 mentions only `Cargo.lock`.

### N3 — nit: §14.7 "finds it out before building the text" is looser than the code

The Handover's fourth silent choice builds the lines rules 2–5 change before the size check. That is bounded by the input (rule 5 adds at most a few bytes a declaration), so it is harmless, but SPEC says the size is found "before building the text". Either word it as "before laying out tables and blocks" or keep the deviation recorded in the design's Deviations section.

## Verdict on the internal deviations and the §14.2 gap

- **perf ceilings 3 s/6 s → 6 s/15 s:** accepted. They are `CEILINGS`, the provisional limits `perf.py` uses until `OBSERVED[target]` has the case; the design's 3 s/6 s were targets for the author's laptop and are met there (1.85 s, 3.98 s). CI's first run (Windows 3.77 s/8.81 s) shows 3/6 would have been a flaky gate. Still, 15 s is 2.6× Linux's 5.85 s and 3× macOS's 5.05 s: record the two cases in `OBSERVED` from the next ~20 CI runs, as the module docstring prescribes, so the limits tighten to 3× median / 1.5× worst. Neither case would catch S1 (2 columns).
- **fuzz compares warnings too, except `pragma` and `short-row`:** accepted; it is stricter than design §6 (errors only). See N1 for making the two exclusions one-directional.
- **choices where §14.7 is silent:**
  - a table with a row longer than its header, or no header cells, left as written but for rules 2–4: accepted. Both are `parse` errors, which D7 refuses first; I found no input that reaches the branch, so it is defensive code.
  - separator cells beyond the header's dropped: accepted. Meaning is unchanged (the document ignores them), and GFM doesn't render a table whose delimiter row has more cells than the header, so the output is better Markdown. Worth one sentence in §14.7 rule 7, since it removes text.
  - summaries count warnings as `calc`'s: accepted (`d.md: ok, 2 warning(s), reformatted 8 line(s)`).
  - rules 2–5 lines built before the size check: accepted, see N3.
- **The other recorded deviations** (rule 3's ", D9" dropped, `calc_writes_annotations_and_is_idempotent` ending with `fmt`, `text::width` replacing two copies, KNOWN.md): accepted.
- **§14.2 gap:** not accepted as a gap to leave; it is S2. It is small, user-visible documentation that the signed-off design commits to, and this is the last phase before the PR.

## Resolution

- **B1** fixed in `4d5bdc4`: a data cell that is only `#` is written `"#"` (as `add` and `calc` write it); unit test `a_data_cell_that_is_a_lone_hash_is_written_quoted` seen failing with `internal`; SPEC §14.7 rule 7 amended; design §16 records it as user-visible. Other contents checked: 4,338 generated two-cell rows (`#x`, `##`, `#=>`, `a\`, `\`, `\|`, `:`, `-`, `---`, `:-:`, `=`, `= #`, spaces, tab, NBSP, U+3000, with and without separator and closing pipe) all format and stay formatted: only a lone `#` changes meaning. Seed `fuzz/seeds/fmt/hash.vx`; `fmt.dict` gains `|#|`, `|#`, `| #`.
- **S1** fixed in `7d03b12`: `cell()` takes its slice of the sorted respellings by `partition_point`; plan and layout charge a step per table cell (`cell_steps`), test `each_table_cell_is_a_step` seen failing (`Ok` under a 1,000-step limit). 10 × 32,000 `=sum(1)`, release: `fmt --check` 2.96 s (15.2 s in the review), `check` 1.73 s; `--timeout 2s` stops at 2.47 s. 1 × 32,000: 1.87 s (`check` 0.95 s). 1 × 128,000: 41.1 s against `check`'s 21.0 s; `--timeout 2s` takes 20.4 s there, as `check --timeout 2s` does (20.8 s): the document's parse of a 128,000-cell row, older than this phase, not interruptible. perf.py gains `fmt_cols.vx` (ceiling 10 s; 2.92 s locally). SPEC §14.6: "a line or table cell `fmt` lays out".
- **S2** fixed in `e625de4`: §14.2's `add` example prints its `saved …` line and a `delete` example follows, both from runs on a copy of `examples/pricing.vx`.
- **N1** fixed in `af9b426`: `fmt`'s meaning check and the fuzz target compare `pragma` and `short-row` one way (after within before); unit test `a_short_row_or_pragma_may_go_but_not_come`, seen failing (and again with the one-way part broken). Fuzz 150 s after: 59,408 runs, no finding.
- **N2** fixed in `21fc70c`: `fuzz/Cargo.lock` names `0.1.0-alpha.3`.
- **N3** fixed in `4d5bdc4`: §14.7 "Size" and §14.6 say `fmt` finds a too-large result before laying out blocks and tables (rules 6–8); design §16 records it.
- **Verdict, separator cells** in `4d5bdc4`: §14.7 rule 7 says separator cells beyond the header's are dropped.
- **Verdict, perf `OBSERVED`**: not done here; the CI times of the three `fmt` cases from Release run 50492904670 are in the phase Handover for when `OBSERVED` is collected from ~20 runs.

## Fix re-review

- **Reviewer:** the same reviewer agent, scoped to `git diff a135613..21fc70c` (4d5bdc4..21fc70c) and the Resolution above; about 15 minutes.
- **Ran:** `cargo build` (debug) and a release build in a scratch target dir; the original scenarios through the binary on scratch copies; the table generator again (800 tables, now with `#`, `=sum(1)`, `=prev(a)<>1`, `=a<>b` cells written compactly against the pipes): no `internal`, no non-idempotent output, no changed `check` result.

### Original findings

- **B1: closed for data cells, but one case is left (R1).** `|#|` in plain, `excel` and typed (`b: USD`) columns, padded or compact, with a row comment, as a short row's only cell, and in an indented Markdown block: written `"#"`, idempotent, `check`/`calc --check` unchanged. An already-quoted `"#"` is left alone. Round trip `fmt` → `calc` → `add b='#'` → `fmt`: `fmt --check` exit 0.
- **S1: closed.** On the release build, 10 × 32,000 `=sum(1)` takes `fmt --check` 3.36 s (it was 15.2 s), and with `--timeout 2s` it stops at 2.43 s. 1 × 32,000 takes 1.85 s. The `partition_point` slice is right at cell boundaries: the reps don't overlap and are sorted, so their ends rise with their starts and both predicates are monotone. The compact-cell generator found no difference.
- **S2: closed.** The §14.2 `add` example now has its `saved …` line. The `delete` example matches a real run on a copy of `examples/pricing.vx`: `deleted row 3 of customers` then `saved …`.
- **N1: closed.** A `short-row` or `pragma` that appears after formatting is now reported. A cell lost from a row that was already short keeps the same `short-row` at the same line, so the diagnostics can't see it. The cell hash still catches it (`Blank` against the lost text, in both `meaning` and the fuzz values), so a lost cell can't go unnoticed.
- **N2: closed.** `fuzz/Cargo.lock:418` now reads `0.1.0-alpha.3`.
- **N3: closed.** §14.6 and §14.7 now say "before laying out blocks and tables (rules 6–8)", and the design records it.

### New findings

#### R1 — should-fix: a lone `#` in a computed column's cell still fails with `internal`

`data_cell` quotes any `#` cell, but a computed column's cell is calc output (`CellContent::Output`), which the meaning check compares by its text. `#` and `"#"` are different texts there, so the check fails on a valid file:

```
# vinex 0.1
table t
| a | b = a * 2 |
|---|---|
| 1 |#|
```

```
$ vinex fmt hq.vx
error[internal]: internal error: formatting would change what table `t` means; nothing was written (please report this)
hq.vx: failed
$ echo $?
2
```

`check` passes, and `calc` would replace the cell with `2`. This is B1's class, narrower: a hand-written or stale `#` in a computed column. The generator missed it because it has no computed columns.

Possible fixes:
- compare an output cell's text with surrounding quotes ignored (it is display text that `calc` rewrites);
- or quote only data cells and leave a computed cell `#` as written.

Either way, add a unit test and a fuzz seed for this table.

### Parse time of a 128,000-cell row

`fmt --check --timeout 2s` on 1 × 128,000 `=sum(1)` reports `resource` after 19.7 s. `check` behaves the same; the Resolution measured 20.8 s for `check --timeout 2s`. The time is spent in the document's parse, which predates M6 and is quadratic in a row's cell count. `fmt` no longer adds a quadratic term of its own and stops at the first step after the parse.

That is acceptable for this PR, but it should be recorded as a known issue rather than left implicit:
- add it to the roadmap's risks or to a tracked issue, with the shape and the times;
- note that it also lets one MCP call overrun the 30 s default on a file of a few MB with one very wide row;
- schedule a fix (charge or bound the parse per cell) before the 0.1 contract freezes.

### Fix re-review resolution

- **R1** fixed in `67b479f`: a table with a computed cell that is only `#` keeps its layout, rules 2–4 aside, until `calc` rewrites the cell. Quoting it as `"#"`, the reviewer's first option, would make a stale cell up to date where its column gives the text `#` (`| a | b = "#" |` with `|#|`: `calc --check` exit 3 before, 0 with `"#"`), so data cells alone are quoted. Unit test `a_computed_cell_that_is_a_lone_hash_keeps_its_tables_layout`, seen failing with `internal`; seed `fuzz/seeds/fmt/hash-computed.vx`; SPEC §14.7 rule 7 and design §16 updated.
- **Wide-row parse time** recorded in `e958188`: `fuzz/KNOWN.md` ("Known issues found outside fuzzing", with the shape, the times and the MCP overrun) and roadmap §13's risks, to fix before the 0.1 contract freezes. Not fixed here.
- Gate: `git rebase --exec '<gate> …' b7aff6a`: `67b479f` PASS (1033 tests), `e958188` PASS (1033), rebase exit 0.
