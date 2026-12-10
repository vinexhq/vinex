# Phase 5: Tables, grids and annotations

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phases 1–4 delivered the output contract and the lexing/parsing rules. This
phase fixes table cells and structure, grids, and annotations: audit findings A3, A4, A7
(`check --overrides`), A13, A14, A18, A19, A24, A25, A26, A33, A34, A38, A39, A41, B-S14,
C10, and the roadmap items `check --overrides` and `A:A`/`1:1` ranges. Scenarios:
`plans/prototype-audit/area-a.md`, `area-b.md` (B-S14), `area-c.md` (C10).

Read in the design: **§1.4** rows "Computed output that starts with `=`", "Which `# =>` is
the annotation", "Optional separator row; header without trailing pipe", and the second
table's rows "`t[…]`: index or condition", "Data cells", "Per mille", "Annotations",
"Grids"; **§1.6** `check --overrides`; §1.5 row `0.005 to ‰`; §2 rows for these findings;
§3 "Breaking changes" (tables, annotations); §7 cases 31–45.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD; gates green before every commit:
`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`,
`cargo run -q -- calc --check SPEC.md`, `cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings`). Commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. SPEC in the same phase. List
user-visible deviations at the end.

### Rules this phase implements (design §1.4, signed off)

- **Data cells are literals**, never expressions: `(500)` is text untyped, a `type` error
  in a typed column (hint "for a negative number write -500"). A cell written with a unit
  converts into the column's unit and isn't scaled again (`2 dozen` in a `dozen` column is
  24; `25 bp` in a `%` column is `0.25%`). A `%/month` column takes `4%` as `4%/month`;
  messages print the full unit ("column `churn` holds %/month values, found EUR"). `: text`
  cells are text as written (`02134` → `"02134"`); an empty cell is `blank`, `""` empty
  text. `,` grouping only in the integer part, first group 1–3 digits not starting with
  `0` (`1,000.123,456` and `0,001` are text untyped). `: percent` is removed (`unknown-unit`
  hint `%`).
- **Per mille:** `‰` is a display hint like `%`; a `‰` column scales bare numbers by
  1/1000 and shows `5‰`; `to ‰` converts; JSON `display_hint` `"permille"`.
- **Cell errors:** one error per cell, located at the cell (A24).
- **Table structure:** header, separator and data rows may omit the closing pipe; a row of
  only dashes/colons right after the header is the separator; rows start at column 0 (an
  indented `|` line is `parse` "unexpected indentation"); a header needs ≥ 1 column
  (`parse` "a table needs at least one column"); header and separator rows may carry a row
  comment by the data-row rule.
- **Index or condition (B-S14):** `t[…]` is a condition when it names a column of `t`
  (§9.5 step 1), otherwise an index; errors say which it was taken as.
- **Annotation marker (A19):** if the comment (from the first `#` outside strings) starts
  with `# =>`, that's the annotation; otherwise the last `# =>` preceded by two or more
  spaces or a tab. Removing an annotation removes the spaces before it.
- **Stale annotations (A18, C10, A39):** an annotation belongs on a declaration's last
  line; one on another line is stale and `calc` removes it. A literal input (a §4.4
  literal, optionally negated, or a list of them) isn't annotated; an annotation on it is
  stale and `calc` removes it. Constant expressions are annotated.
- **`check --overrides`:** also lists every per-row override, text
  `file:line:col: override: t[3].mrr = 3000 USD/month (the column formula gives 3,600
  USD/month)` and a summary `…: ok, 1 override(s)`; JSON `overrides: [{name, file, line,
  col, formula, value, column_value}]`. Exit code unaffected.
- **Grids (unstable in 0.1):** a grid line (indented, §10.1) is `REF: value` with one cell
  reference; columns ≤ `XFD`, rows ≤ 1,048,576, else `parse`. `A:A` is column A from row 1
  to the grid's last declared row; `1:1` row 1 from column A to its last declared column;
  the range-cell limit applies.

## Tasks

### Task 1: data cells and typed columns
**Files:** `src/doc.rs` (`parse_data_literal`, `apply_spec`, grouping), `src/parser.rs`
(`‰` target), `src/value.rs` (`‰` display hint), `tests/cli.rs`, `SPEC.md` (§8.2, §9.2,
§9.3)
**Acceptance criteria:**
- [x] A3's table (`qty: dozen` `2 dozen`, `spread: bp` `25 bp`, `r: %` `25 bp`) →
      `t[1].qty` `24`, `t[1].spread` `0.0025`, `t[1].r` `0.25%`; `check` ok — case 31
- [x] `pm: ‰` with `5` → `5‰`, `t[1].pm == 0.005` `true`; `eval "0.005 to ‰" --json` →
      `display_hint` `"permille"` — case 32
- [x] `zip: text` with `02134`, `true`, empty, `""` → `"02134"`, `"true"`, `blank`
      (`LEN` → `!blank`), `""` (`LEN` → `0`) — case 33 (all but `LEN` → `!blank`, which
      is phase 7's blank-argument rule, case 61: case 33 stays in PENDING until then)
- [x] `amt: USD` with `(500)` → `type` at the cell, hint "-500"; untyped → `"(500)"` — case 34
- [x] `churn: %/month` with `4%`, `5 EUR` → `4%/month`; "column `churn` holds %/month
      values, found EUR" — case 36
- [x] untyped `1,000.123,456`, `0,001` → text; `| p: percent |` → `unknown-unit` hint `%` —
      cases 38, 39 (first part)

### Task 2: cell errors and table structure
**Files:** `src/doc.rs` (rows, header, separator, indentation), `src/report.rs` (one error
per cell, located), `tests/cli.rs`, `SPEC.md` (§9.1, Appendix A rows)
**Acceptance criteria:**
- [x] A24's table (`| price: USD | since: date |` / `| 5 EUR | soon |`) → two `type`
      errors, at 5:3 and 5:16 — case 35
- [x] `| a | b` / `| 1 | 2` → two columns, `u[1].b` → `2` — case 37
- [x] an indented row → `parse` "unexpected indentation"; a `|`-only header → `parse` "a
      table needs at least one column"; a header with `# note` → ok — case 39

### Task 3: annotations
**Files:** `src/doc.rs` (`annot_for`, marker rule, early annotations), `src/report.rs`
(stale on literals and non-last lines, removal), `tests/cli.rs`, `SPEC.md` (§11.1)
**Acceptance criteria:**
- [x] `lst = [1, 2]` → `calc` leaves the line unchanged — case 40
- [x] `x = 1 +  # => 99` / `    2` / `lit = 5  # => 4` → `check` 2 stale warnings (lines 2,
      4); `calc` → `x = 1 +` / `    2  # => 3` / `lit = 5`; a second `calc` and
      `calc --check` change nothing — case 41
- [x] `x = 1 + 1  # TODO: syntax is "# => value" here`, `y = 1 + 0  # tip: write # =>
      to see results`, `z = 1 + 1  # main KPI  # => 9` → `calc` appends `  # => 2` /
      `  # => 1`, comments intact; `z`'s `9` → `2` — case 42 (computed values: a literal
      input isn't annotated, case 41)

### Task 4: `check --overrides` and index vs condition
**Files:** `src/main.rs` (flag, output), `src/report.rs` (collect overrides),
`src/resolve.rs` / `src/eval.rs` (condition when a column is named), `tests/cli.rs`,
`SPEC.md` (§7.4, §9.4, §14.1)
**Acceptance criteria:**
- [x] `vinex check examples/pricing.vx --overrides` → line
      `examples/pricing.vx:25:50: override: customers[3].mrr = 3000 USD/month (the column
      formula gives 3,600 USD/month)`, exit 0
- [x] `t` with `b = a * 2`, row 1 `= 5` → one override `t[1].b`, `formula` `5`,
      `column_value` `2` (text and `--json`) — case 43
- [x] `t[ISBLANK(since)].plan` → the row with a blank `since`; `t[n].plan` with top-level
      `n = 2` → row 2 — case 44

### Task 5: grids
**Files:** `src/doc.rs` (grid lines), `src/util.rs` (cell refs), `src/eval.rs` (`A:A`,
`1:1`), `tests/cli.rs`, `SPEC.md` (§10.1)
**Acceptance criteria:**
- [x] grid `g` with `  A1: 1`, `  A2: 2`, `  B1: 3`, `  C1: = SUM(A:A)`, `  C2: = SUM(1:1)`
      → `C1` `3`, `C2` `7`; `grid h` / `  A1:B1: 7` → `parse` "a grid line is `REF:
      value`"; `grid k` / `  XFE1: 5` → `parse` "past column XFD" — case 45

## Adversarial inputs to time (release; Notes, not assertions)
- A 100,000-row table with typed columns (`USD`, `%`, `bp`, `text`, `date`) and an error in
  every cell (one diagnostic per cell, linear).
- `check --overrides` with 100,000 overrides.
- 100,000 stale annotations on multi-line declarations (`calc`).
- `SUM(A:A)` over a 1,000,000-cell grid column.

## Noise check
Re-run on the implementation: annotations on literals and non-last lines, indented rows,
headers without trailing pipes, `(…)` cells in typed columns, `: percent`; 0 hits in SPEC,
README and examples; corpus counts against design §6.

## Differential check
Pre-phase vs phase build over SPEC.md, README.md, `examples/` and the fuzz corpora.
Expected classes: typed-column values (A3, A4, A13, A14, A25, A33), table structure (A26,
A38), per-cell errors, annotation removals and stale warnings, grid line errors,
`B-S14` index/condition. Everything else unchanged.

## Phase acceptance
- [x] cases 31–45 delivered (33 stays PENDING for phase 7's blank-argument rule, see Notes)
- [x] gates green; SPEC §7.4, §8.2, §9.1–9.4, §10.1, §11.1, §14.1, Appendix A updated
- [x] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)

- **Type change across files (Task 1).** Per mille needs the display hint to say which:
  `Num.pct: bool` became `Num.hint: Hint` (`None`, `Percent`, `PerMille`), and so did
  `ColSpec::Unit`'s flag, `Node::To`'s and `ops::convert`'s. It can't compile in fewer files:
  `src/value.rs`, `src/ast.rs`, `src/parser.rs`, `src/ops.rs`, `src/eval.rs`,
  `src/functions.rs`, `src/doc.rs`. `+`/`-` keep the hint both sides share, and give a
  percent when the two differ (`5‰ + 1%` is `1.5%`).
- **Case 33** stays in PENDING: its `LEN(t[3].zip)` → `!blank` is the blank-argument rule
  of phase 7 (case 61). Everything else in it passes.
- A header's unknown unit is now located at the unit (`p: percent`: 2:6), not at the start
  of the header cell.
- In Excel mode, text `(500)` no longer reads as the number 500 in arithmetic (a data
  literal never has parentheses): it is a `type` error.
- **Task 2.** One error per cell, at the cell (case 35, A24) was already delivered by
  phase 2; this task adds no code for it. An indented `|` line inside a table is reported
  and skipped, and the table goes on (the rows after it stay rows), rather than ending the
  table there and making each later row "table row without a `table name` line".
- **Task 3.** A removed annotation is a change with `new` `""` (the schema's `Change.new`
  stays a string); its `stale-annotation` message says why: "`4` is removed: a literal
  input isn't annotated", or "…: an annotation goes on the last line of a declaration";
  `calc --check` prints "would change: `4` → removed". Annotations on other lines are
  looked for in value declarations whose expression parses (not in `fn`, `unit`, `rate`
  lines, nor grid literal cells).
- **Task 4.** `check --overrides` lines go to stderr with the rest of `check`'s report,
  after the file's diagnostics and before its summary; the summary always counts them
  with the flag (`ok, 0 override(s)` too). `column_value` evaluates the column's formula in
  that row against the file as it is (other overrides included). JSON `overrides` is in
  the envelope (schema `check.overrides`), present only with the flag. Index or condition:
  decided when the table is known; the parser (`@name` depth) and `inner_predicates` count
  a bracket that names anything as a possible condition, and the resolver decides with the
  known shape's columns, or, for an unknown shape, any declared table's.
- **Task 5.** The reference part of a grid line is read up to the first space: two `:` in
  it (`A1:B1: 7`, `A1:B1:7`, `A1:12:30`) is "a grid line is `REF: value`", hint "one cell
  per line, e.g. `A1: 7`"; a line with no `:` gets the same message (was "expected `CELL:
  value`"). Write `A1: 12:30` for that text. A row past 1,048,576 is "`A1048577` is past row
  1,048,576". `A:C` and `1:3` parse anywhere (as `B1:B3` does) and are a `ref` error outside
  a grid; from outside, `g.A:A` works, a whole row only inside its grid (`g.1:1` would read
  `.1` as a number). An empty grid's `A:A` is the empty list.
- **Fuzz finding (fixed).** The `calc` target found that removing a stale annotation was
  not idempotent: `x = 1 +  # a  # => 2  # => 9` lost only `# => 9`, so `# => 2` became
  the annotation and a second `calc` removed it too. Removal now cuts at the first `# =>`
  the marker rule could pick (SPEC §11.1). A 60 s run of `document` and `calc` is clean
  after the fix.
- **Timings** (release, aarch64 laptop). `check` on 100,000 typed rows with an error in
  every cell (500,000 diagnostics): 3.5 s / 1.2 GB, 200,000 rows 7.0 s / 2.3 GB (linear;
  pre-phase 3.7 s). `check --overrides` with 100,000 overrides: 0.38 s text, 0.88 s JSON.
  `calc` removing 100,000 stale annotations on multi-line declarations: 0.67 s.
  `SUM(A:A)` over a 1,000,000-cell column: 1.3 s / 0.86 GB (pre-phase: unsupported);
  the memory is the grid's (≈840 bytes a declared cell, pre-existing: the same grid with
  no formula takes 0.9 s / 0.84 GB), one whole-column aggregate adds ≈57 MB.
  `perf.py --enforce`: every case within its limit; `gridcol` and `overrides` added
  report-only.
- **Noise check.** 0 hits in SPEC.md, README.md and `examples/` (`calc --check` clean).
  Corpus (65,385 inputs): annotated literals or non-last lines removed in 29, a header with
  no column in 56, refused grid lines in 786, `(N)` cells in typed columns and `: percent`
  in none.
- **Differential** (`calc - --json`, pre-phase 7b047e1 vs this phase, 65,385 inputs): 2,998
  differ, none crash or time out on either side, and none is error-free on both sides.
  Classes: trailing text after the last `|` is now a cell (column-name and formula errors
  in headers, separators with trailing text becoming data rows, cell counts, cascades when
  the table no longer declares), grid lines refused (786), unknown functions named as
  written (424), header errors located at the unit (≈330, which also removes a duplicate
  control-character report), typed-column message wording, the marker rule (62 changes
  with a different `old`), annotation removals (29), indented rows, headers without
  columns, `expected a name after `rate``, and index vs condition. SPEC.md fails on the
  pre-phase build (new examples) and passes on this one.
