# Phase 5: Tables, grids and annotations

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 7b047e1..5672e64 (12b454a, e7750e5: phase 4 nits N10–N12; 2b5cce0..5672e64: phase 5)
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §7.2, §7.4, §8.2, §9.1–9.4, §10.1, §11.1, §12.1, §14.1, §14.3, Appendix A)
- schema/v1.json (modified: `check.overrides`, `Change.new` description)
- src/ast.rs, src/doc.rs, src/eval.rs, src/functions.rs, src/main.rs, src/ops.rs,
  src/parser.rs, src/report.rs, src/resolve.rs, src/util.rs, src/value.rs (modified)
- tests/cli.rs, tests/contract.rs (modified)
- scripts/perf.py (modified)
- plans/m3a-language-core/phase-05-tables-grids-annotations.md,
  reviews/m3a-language-core/phase-04-parsing-and-declarations.md (modified)

## Gates
- [x] `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md` passed at 5672e64 (lib 274, cli 109, contract, safety, text, evaluator, order: all green; `SPEC.md: ok`)
- Windows-target clippy not re-run by the reviewer.

## What was tried (release build, aarch64)
- Typed columns: `dozen`, `bp`, `%`, `‰`, `‰/month`, `%/month` (with `4%`, `4%/year`, `5‰`), `m` with `1 km` / `3 ft`, `USD` with `5 EUR` (with and without a declared rate), `USD/month` with `12 USD/year` and `10 EUR/month`, grouping (`1,000 bp`, `01,000`, `0,001`, `1,000.123,456`), `(500)`, `( 500 )`, `-(500)`, `(-5)`, `(5%)`, `(500 USD)` in every column type, literal-limit cells scaled by `%`/`‰`. All as the spec says except finding N1.
- Table structure: missing closing pipes on header/separator/data rows, `|a|b|c` with no spaces, tab- and space-indented rows (including an indented header), `|`, `| |  |`, `|  # note`, empty column name, `\|` as a header, extra cells, CRLF file, Markdown block in a list item. All as specified.
- Annotations: marker rule (tab, `#=>`, `#  =>`, `# =>` with nothing after, markers inside strings), literal inputs (`-5 USD`, `5%`, dates, `blank`, `[1, 2]` across lines, `-(5)`, `+5`, `(5)`), stray markers on first and middle lines (including a comment-only line inside brackets), `set --write` then `check` (audit C10 scenario), Markdown files, CRLF. `calc` twice → identical, and `calc` over all 27,913 `fuzz/corpus/{calc,document}` inputs run twice → **0** non-idempotent, 0 crashes, 0 timeouts.
- `check --overrides`: text and `--json` (stdout only JSON, stderr empty), several files, unicode before the cell (column 18 correct), Markdown (line mapping correct), formula errors, self-referencing override (`= b` → cycle), header formula that doesn't parse. JSON of `check --overrides`, `calc --check`, `eval`, `get` validated against `schema/v1.json` (jsonschema, Draft 2020-12): all valid.
- Index vs condition: `t[ISBLANK(since)]`, `t[n]`, `t[$n]`, `t[true]`, `t[ROWS(t)]`, `t[IF(k == 2, …)]`, nested `u[k]` inside `t[…]`, cross-table `u[k].x` in a computed column, `fn pick(u, n) = u[n].x` with another table having column `n`, the parent-row pattern `t[parent].name`.
- Grids: `A:A`, `1:1`, `A:B`, `ZZZ:ZZZ`, `1:2000000`, `g.XFE1`, `g.A9999999`, `g.1:1`, `$B$2:`, `A1: 12:30`, `A1:7`, `XFD1048576`, cells above row 1,000,000, empty grids.
- Timings: see S3 and N8.

## Checklist
- [ ] Delivers what the phase file asks for — yes for cases 31–45, but see S1 (grid references past Excel's limits in expressions) and N7 (case 42's text)
- [x] TDD compliance — each task's behaviours have tests (unit + contract cases + CLI); untested: the `(N)` hint outside number/unit columns (N1), the expression side of the Excel limits (S1)
- [ ] Matches SPEC.md — S1 (§10.1 / Appendix A), S4 (§7.4 "outside conditions nested in it")
- [ ] Edge cases — S2, S3, S7
- [ ] Errors: right code, location and hint — S5, N1, N3
- [ ] No panics on user input; no unbounded recursion or quadratic paths on large files — no panic found; quadratic whole-column ranges (S3)

## Findings

### S1 — should-fix: grid references past XFD / row 1,048,576 are accepted in expressions and read as `blank`
- **Where:** `src/util.rs` (`is_col_ref`, `parse_cell_ref`, `range_bounds`: no upper bound), `src/eval.rs` `range`; SPEC §10.1 ("Columns go up to `XFD` and rows up to 1,048,576 … a reference past them is a `parse` error"), Appendix A ("CELL_REF is a column of 1-3 letters up to XFD and a row up to 1,048,576").
- **Scenario:**
  ```
  # vinex 0.1
  grid g
    A1: 1
    A2: = SUM(ZZZ:ZZZ)
    A3: = g.XFE1
    A5: = A2000000
  x = g.XFE1
  y = g.A9999999
  ```
  `check` → no error for any of them; `get` → `g.A2 = 0`, `g.A3 = blank`, `g.A5 = blank`, `x = blank`, `y = blank`; `COUNT(g.A1:XFE1)` → `1`. Only the grid *line* `XFE1: 5` is refused.
  **Expected:** the same `parse` error ("`XFE1` is past column XFD", "`A2000000` is past row 1,048,576") wherever a reference is written: grid formulas, `grid.REF`, both ends of `A1:B2`, `A:C`, `1:3`. A typo'd reference silently summing as 0 is the failure the limit exists to catch.
- **Fix:** check the bounds in the parser where a cell, column or row reference becomes a `Node::Ref`/`Node::Range` (one helper shared with the grid-line check), with tests for each form.

### S2 — should-fix: `COUNTA(A:A)` / `COUNT(A:A)` give a wrong count, with `check: ok`, when the whole column passes the range limit
- **Where:** `src/eval.rs` `range` (limit error) + `COUNT`/`COUNTA` (the error is counted or skipped, not propagated); reachable now that `A:A` exists and grid lines accept rows to 1,048,576.
- **Scenario:**
  ```
  # vinex 0.1
  grid g
    A1: 1
    A2: 2
    A1000001: 3
    B1: = COUNTA(A:A)
    B2: = COUNT(A:A)
  ```
  `get` → `g.B1 = 1`, `g.B2 = 0`; `check` → `ok`. (`SUM(A:A)` in the same grid is a `limit` error.) The root cause predates the phase (`COUNTA(g.A1:A2000000)` → `1` on 7b047e1 too), but this phase made it reachable from a valid grid with Excel's most common counting idiom.
  **Expected:** `limit` "range too large" for both (a range that couldn't be built is not a value to count), or `3` and `3` if whole columns are aggregated over declared cells only (see S3).
- **Fix:** a range-construction error is the call's error in every function, not an element; test `COUNT`, `COUNTA`, `COUNTBLANK`, `ISERROR` over an over-limit range.

### S3 — should-fix: whole-column ranges are quadratic and materialise every position, blank or not
- **Where:** `src/eval.rs` `range` → `Gather` over `Many::Range` (every cell position of the range, per formula); policies.md "no quadratic paths".
- **Scenario A** (the standard "share of total" sheet):
  `grid g` with `A1..An: i` and `B1..Bn: = Ai / SUM(A:A)`:
  n = 2,000 → 1.2 s / 110 MB; n = 5,000 → 7.6 s / 810 MB; n = 10,000 → `error[resource]: needs more than 2G of memory` after 17 s. The same with `SUM(A1:An)` behaves identically (pre-existing), but `A:A` is the form imported and hand-written sheets use.
  **Scenario B** (sparse): a 4-line grid `A1: 1`, `A1000000: 2` plus 100 cells `= SUM(A:A)` → `error[resource]` (2 GB) after 5.3 s; 20 such cells → 0.85 s / 520 MB. Two declared numbers.
  **Expected:** linear in declared cells: a 10,000-row share-of-total grid checks in well under a second.
- **Fix:** memoise the gathered list per (grid, bounds) so every `SUM(A:A)` in a grid shares one, and/or iterate a range over the grid's `BTreeMap` (declared cells in bounds) instead of every position, producing blanks only where something needs positions (`INDEX`, `ROWS`, list display). Add the share-of-total grid to `scripts/perf.py` with an enforced limit.

### S4 — should-fix: an index nested in the bracket hides its names, so `t[u[k].x == 20]` is read as an index
- **Where:** `src/ast.rs` `bracket_names` (`Node::Where(a, ..) | Node::Index(a, ..) => stack.push(*a)` skips the bracket of *every* nested index); SPEC §7.4 ("outside conditions nested in it" — a nested index is not a condition).
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | k | name |
  | - | - |
  | 1 | a |
  | 2 | b |
  table u
  | x |
  | - |
  | 10 |
  | 20 |
  r1 = t[u[k].x == 20].name
  ```
  `check` → `error[unknown-name]: unknown name `k`` (hint "did you mean `n`, `t`, `u`?").
  **Expected:** `k` is a column of `t` (named outside any nested condition: `u[k]` is an index of `u`, which has no `k`), so `t[…]` is a condition and `r1 = "b"`.
- **Fix:** descend into a nested `Index`'s bracket unless that bracket is itself a condition (which needs the nested table's columns, the same decision the resolver/evaluator already make); add this case as a unit test of `is_condition` and a resolver test.

### S5 — should-fix: the condition side of B-S14 has no hint, and it breaks a common pattern
- **Where:** `src/eval.rs` row-condition type error (hint "compare it, e.g. `x > 0`"); design §1.4 "each error says which it was taken as"; SPEC §7.4.
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | name | parent | parent_name = t[parent].name |
  | - | - | - |
  | root | 1 | |
  | kid | 1 | |
  ```
  7b047e1: `root`, `root`. Now: `error[type]: the row condition must be true or false, found a number`, hint "compare it, e.g. `x > 0`". The same for `items[n]` with a top-level `n` when `items` has a column `n` (there a `shadowed-name` warning helps; in the computed-column case above there is none). The index side got a precise hint ("`[flag]` names no column of the table, so it is a row index; …"); the condition side, which is the one that breaks existing files, didn't.
  **Expected:** a hint saying why and how to get the other reading, e.g. "`[parent]` names the column `parent` of `t`, so it is a row condition; for a row number write `[@parent]` (this row's value) or `[$parent]` (the top-level value)". (`t[@parent].name` already gives `root`.)
- **Fix:** add the symmetric hint where a bracket taken as a condition yields a non-bool, with a CLI test; list the `t[col]`-as-index break in the PR's user-visible changes.

### S6 — should-fix: JSON can't tell a removed annotation from a computed cell that became empty
- **Where:** `src/main.rs` `cmd_check` (changes JSON), `schema/v1.json` `Change`; SPEC §14.3 (`new` is `""` for an annotation `calc` removes).
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | a | b = IF(a > 1, a, blank) |
  | - | - |
  | 1 | 5 |
  lit = 5  # => 5
  ```
  `calc --check --json` → `changes: [{"line": 5, "old": "5", "new": ""}, {"line": 6, "old": "5", "new": ""}]`. The text output distinguishes them (`` `5` → `` `` vs `` `5` → removed ``); an agent reading JSON can't, and will think the cell on line 5 is being deleted the same way, or that line 6's annotation becomes an empty value.
  **Expected:** the reason in JSON too, e.g. `"removed": true` (or `"new": null`) on removals, documented in §14.3 and the schema, before the 0.1 contract freezes.
- **Fix:** add the field from `Change.removed`; contract test.

### S7 — should-fix: a wrong `# =>` on a grid literal cell is never flagged (audit C10's class)
- **Where:** `src/report.rs` `analyze` (stray/literal checks only for value declarations); SPEC §11.1.
- **Scenario:**
  ```
  # vinex 0.1
  grid g
    A1: 5  # => 4
  ```
  `check` → `ok`; `calc` leaves `# => 4`; `calc --check` → exit 0. The file shows `4` next to a cell holding `5`, exactly what C10 (a blocker) and A18 were about; the phase fixed it for `lit = 5  # => 4` only. The same holds, less harmfully, for `fn f(x) = x + 1  # => 3`, `unit foo = 3 m  # => 7`, `rate EUR = 1.1 USD  # => 9` and a table row ending `# => 9`: none is annotated, none is flagged.
  **Expected:** a grid literal cell is a literal input: its annotation is stale and `calc` removes it (`` `4` is removed: a literal input isn't annotated ``). For `fn`/`unit`/`rate` lines and table rows, either the same, or the spec says plainly that `# =>` there is an ordinary comment.
- **Fix:** run the literal-input rule over grid literal cells; decide and specify the other declaration kinds; tests for each.

### N1 — nit: the accounting-negative hint is offered where a number isn't valid either
- **Where:** `src/doc.rs` `literal_cell` (hint added on any `type` error without a hint).
- **Scenario:** `| d: date | b: bool |` / `| (500) | (500) |` → both `type` errors carry "hint: for a negative number write -500"; writing `-500` gives another `type` error.
- **Fix:** add the hint only for unit and `number` columns.

### N2 — nit: `check --overrides` skips an override whose column formula doesn't parse
- **Scenario:** `| a | b = a + |` / `| - | - |` / `| 1 | = 5 |` → `failed, 1 error(s), 0 override(s)`. §14.1 says "lists every per-row override".
- **Fix:** list it with `column_value` the column's `parse` error.

### N3 — nit: a whole row from outside its grid gets a bare parse error
- **Scenario:** `u = g.1:1` → `error[parse]: expected a name after `.`` with no hint. SPEC says a whole row is written only inside its grid, but the message doesn't.
- **Fix:** hint "a whole row is written inside its grid; from outside use `g.A1:XFD1`" (or a range of the grid's columns).

### N4 — nit: `A:A` is a `limit` error on a valid grid whose last row is past 1,000,000
- **Scenario:** grid lines accept rows to 1,048,576, so `A1: 1`, `A1000001: 2`, `B1: = SUM(A:A)` → `limit: range too large`. Spec-consistent (the range limit applies), but Excel's own `A:A` is 1,048,576 cells, so an imported sheet with data past row 1,000,000 can't use its whole-column formulas. With S3's fix (iterate declared cells), the limit could count declared cells for whole columns. Otherwise document it in §10.1.

### N5 — nit: comment-only `# =>` lines around a multi-line declaration
- **Scenario:** `x = 1 +` / `    2` / `    # => 3` → `calc` writes `2  # => 3` and keeps the comment line, so the file shows `# => 3` twice; with `# => 99` on that line it shows a false value forever. And a stray marker on a comment-only line inside brackets (`x = SUM([1,` / `  # => 5` / `  2])`) is removed, leaving an empty line in the middle of the expression.
- **Fix:** acceptable as is if specified; otherwise drop the whole line when the removal leaves it empty.

### N6 — nit: typed columns don't type-check formula cells (pre-existing, not introduced here)
- **Scenario:** `| n: number | z: text | d: date | c: USD | k: USD = 1 USD |` / `| = "x" | = 1 + 1 | = 5 | = "y" | = "w" |` → `"x"`, `2`, `5`, `"y"`, `"w"`, no error, on 7b047e1 and now. §9.3: "A typed column … rejects incompatible cells with a `type` error on that cell".
- **Fix:** track for the phase that owns typed computed columns.

### N7 — nit: the phase file's case 42 criterion describes behaviour that doesn't happen
- **Where:** `plans/m3a-language-core/phase-05-tables-grids-annotations.md` Task 3, third box (ticked).
- **Scenario:** as written there, `y = 1  # tip: write # => to see results` → `calc` appends nothing (a literal input), and `z = 2  # main KPI  # => 9` loses its annotation instead of `9` → `2`. The contract test uses `y = 1 + 0` / `z = 1 + 1` (the phase 1 decision). Reword the criterion so the file matches what's tested.

### N8 — nit (judgement on the 1,000,000-cell claim): the 856 MB is the grid, not `SUM(A:A)`
- **Scenario:** a 1,000,000-cell grid (14 MB file) with **no** formula: `check` 0.90 s / 841 MB; with `SUM(A:A)`: 1.27 s / 899 MB; plus `AVERAGE(A:A)`: 1.63 s / 931 MB. One whole-column aggregate costs ~57 MB, which is acceptable. The cost is the grid's storage, ~840 bytes per declared cell (pre-existing): a file near the 50 MB input limit (≈3.6M cells) would exceed the 2 GB default. Not this phase's to fix; worth recording in the timings note so the number isn't read as the cost of `A:A` (S3 is the `A:A` cost that matters).

### N9 — nit: `--overrides` lines go to stderr
- **Scenario:** `vinex check examples/pricing.vx --overrides | grep override` prints nothing; the listing is what the user asked for. Consistent with `check`'s report going to stderr, and `--json` is correct (JSON on stdout, stderr empty), so this is only a note: state the stream in §14.1.

## Verified
- Phase 4 N10–N12: `ambiguous-select` hint gives both readings; `r = f(1)` with `fn F(a a)` rejected → "unknown function `f`"; `unit 5x = 1` / `rate% EUR = …` / `rate == 5` → "expected a name after `unit`/`rate`" at the token, `rate = 5%` still a value.
- Cases 31–45 reproduce from the CLI; A3, A4, A13, A14, A19, A24–A26, A33, A34, A38, A39, A41 (grid lines) scenarios fixed.
- `calc` idempotence: corpus-wide (27,913 inputs) and every hand case above, CRLF preserved per line, Markdown prose untouched.
- Implementer's timings reproduced: 100,000 typed rows × 5 errors → 500,000 errors, 3.0–4.8 s / 1.2 GB (linear); 150,000 stale annotations on multi-line declarations → `calc` 0.53 s; 20,000 overrides with `b = a / SUM(t.a)` → 0.09 s.

## Verdict
**CHANGES REQUESTED** — no blockers; 7 should-fix (S1–S7), 9 nits.

## Resolution

All gates green at 11ecfb5: 412 tests, clippy, fmt, Windows-target clippy,
`calc --check SPEC.md`; `perf.py --enforce aarch64-apple-darwin` every case within its
limit; 60 s fuzz of `calc` (19,000 runs) and `document` (26,780 runs) clean.

- **S1** — fixed in 625dd3a. One helper (`util::past_sheet`) for grid lines, ranges (in
  the parser: both ends of `A1:B2`, `A:C`, `1:3`, `g.A1:B2`), cell-shaped names in grid
  formulas and `grid.REF` (resolver, and the evaluator for what it can't see):
  `parse` "`XFE1` is past column XFD" / "`A2000000` is past row 1,048,576". CLI test with
  every form; SPEC §10.1.
- **S2** — fixed in d7b8e9c. A range too large to build wins at the point of reading, like
  a cycle: `COUNT`, `COUNTA`, `COUNTBLANK`, `ISERROR`, `IFERROR` over it are the `limit`
  error. Unit test; SPEC §10.1, §12.2.
- **S3** — fixed in 5e148ea. A grid range is a memoised key (like a declared column),
  gathered from the declared cells in bounds only (other places blank, never read); a
  built-in applied only to range lists is kept, so `= Ai / SUM(A:A)` sums once. Release,
  before → after: share of total 2,000 rows 1.57 s / 109 MB → 0.40 s (0.02 s user) /
  10 MB; 5,000 rows 7.6 s / 809 MB → 0.03 s / 18 MB; 10,000 rows 17.3 s then out of
  memory → 0.05 s / 32 MB; 100,000 rows → 0.60 s / 270 MB; 100 `SUM(A:A)` over a sparse
  million-row column 5.4 s then out of memory → 0.01 s / 61 MB. CLI test with a step
  limit (fails before); perf.py cases `gridshare.vx` (100,000 rows) and `gridsparse.vx`
  (1,000 sums) with a 2 s limit. A cycle through a range now names it in the path
  (`g.C1 → g.A1:C2 → g.C1`), as a table column does.
- **S4** — fixed in 533d734. A nested `u[…]` of a declared table is decided by the same
  rule; when it's an index its names count for the outer bracket. One iterative walk
  (brackets nest at most 256 deep; the first, recursive version was exponential and
  hung the deepest-file test). Resolver and evaluator tests; SPEC §7.4.
- **S5** — fixed in 819a01f. Hint: "`[parent]` names the column `parent` of `t`, so it is
  a row condition; for a row number write `[@parent]` (this row's value) or `[$parent]`
  (the top-level value)", each way only when it applies, else "compare it, e.g.
  `[parent > 0]`". CLI test; SPEC §7.4. The `t[col]`-as-index break goes in the PR's
  user-visible changes.
- **S6** — fixed in 7c308a7. Removed annotations carry `"removed": true` (additive field
  of `Change` in schema v1, validated by the closed overlay). CLI test; SPEC §11.1, §14.3.
- **S7** — fixed in 83bad2b for grid value cells (a literal input: stale, removed).
  For `fn`, `unit`, `rate` lines and table rows the spec now says plainly that `# =>` is
  an ordinary comment (the review's second option): those declarations have no
  annotation model, and adding one is beyond the phase. Recorded as a deviation.
- **N1** — fixed in 312336e (hint only in unit and `number` columns; SPEC §9.3).
- **N2** — fixed in 11ecfb5 (listed, `column_value` the `parse` error; SPEC §14.3).
- **N3** — fixed in 312336e (hint "a whole row is written only inside its grid; from
  outside, name its cells, e.g. `grid.A1:D1`"; SPEC §10.1).
- **N4** — documented in 11ecfb5 (SPEC §10.1: `A:A` is too large in a grid with a row past
  1,000,000). Counting only declared cells would change the range limit's meaning; left
  for the importer's milestone, where whole-column formulas from real sheets arrive.
- **N5** — fixed in 312336e: a line holding only a comment has no annotation, inside or
  after a declaration (SPEC §11.1), so no empty line is left in an expression. Deleting
  lines would need a new kind of edit in the write engine.
- **N6** — not fixed: pre-existing (7b047e1 behaves the same), belongs to the phase that
  owns typed computed columns.
- **N7** — fixed in 11ecfb5 (phase file reworded to the tested inputs).
- **N8** — fixed in 11ecfb5 (timings note says the memory is the grid's).
- **N9** — fixed in 312336e (SPEC §14.1 names stderr).
