# Phase 3: Lazy tables, scope and `@`

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 2c454c8..5bb2230 (diff `4d67fc6..5bb2230`, ignoring the plan-only dbda67b)
- **Date:** 2026-12-08

## Changes
- src/eval.rs (lazy table/row views, `Load`/`LoadTop` tasks, scope chain of tested rows, `@name`, Key::Table removed, flat memo drop)
- src/value.rs (`TableVal`/`RowVal` as views with `OnceCell` cells, `Rows`, `SHOWN_DEPTH`, depth-capped display/JSON, `drop_flat`)
- src/functions.rs (`SHAPE_ONLY` built-ins), src/lexer.rs, src/parser.rs, src/ast.rs (`@name`, `misplaced_at`, `inner_predicates`)
- src/main.rs, src/lib.rs (32 MB worker stack), src/doc.rs (`parse_in_row`)
- fuzz/fuzz_targets/*.rs (8 MB stack), scripts/perf.py
- tests/evaluator.rs (cases 9, 12–15, 21; stack-sizing test)
- SPEC.md §6.6, §9.5, §9.6, §11.2, §14.3, Appendix A; plans

## Gates
- [x] test + clippy + fmt re-run by the reviewer at 5bb2230 (see "What was tried")
- [x] `calc --check SPEC.md` ok; `README.md`, `examples/pricing.vx` unchanged vs 4d67fc6

## Checklist
- [~] Delivers what the phase file asks for: cases 9, 12–15, 21 pass; but lazy views introduce an exponential walk (B1)
- [x] TDD compliance: each listed behaviour has a test (order, case 9 readers, case 15 message/hint, stack test)
- [~] Matches SPEC.md: §9.5 doesn't say which row `row()`/`prev()` mean inside a condition (S3); §9.6 lists only `select`, `limit`, `ROWS` as reading no cells, the code also exempts `FIRST`, `LAST`, `IS…` (S3)
- [~] Edge cases: self-referencing table-valued columns and shared nested lists hang (B1)
- [~] Errors: `get` of a table with broken cells exits 0 / `"ok": true` (S1); `set` refuses `@` in a cell formula (S2)
- [~] No panics found; no stack overflow found at 32 MB on any path tried; but an exponential path (B1)

## What was tried

- **Builds:** HEAD and 4d67fc6 (worktree `/tmp/vx-m1b-p3/base`), both debug.
- **Scope:** level 1–5 resolution in a computed column (`limit_` column vs top-level, `$limit_`,
  `@k`, nested `@v`/`@k`, `row()` and `prev()` in a condition, function parameter vs column,
  function called from a predicate and from a computed column: lexical, no leakage of the
  caller's row or tested row into the body), `@` in a value / function body / grid / single
  `where` / `t[@k]` (parse errors at the right column with the hint), `@zz` with enclosing rows
  (`unknown-name`), `@k` over a `select`ed outer view that drops `k` (correctly skipped). All
  as designed except the findings below.
- **Order independence:** `tests/order.rs` passes. I extended its generator (copy in
  `/tmp/vx-m1b-p3/head/tests/order2.rs`, not committed) with lazy-view atoms: `ROWS/SUM/COUNT`
  over `where`, `sort by … [1].col`, `select … limit`, `FIRST(t sort by …)`, nested `where`
  with `@`, `@` in computed columns, and a value `w = t where … sort by …` read by `ROWS(w)`,
  `COUNT(w)`, `w[1].col`, plus `w` as a target. 3,000 seeds × 11 orders: no difference.
- **Differential vs 4d67fc6:** `calc --check` on all 25,816 files of the `document`,
  `markdown` and `calc` fuzz corpora with both binaries: no difference at all. SPEC.md
  differs only on the new examples (expected).
- **Stack (debug, macOS arm64):** a 256-deep battery (parens, unary `-`, `not`, `^`, calls,
  list literals, `IF`, `XLOOKUP`+list, nested `where`, nested `where` with `@`, `t[…]` index,
  `??`, `&`, `sort by … limit`, user function, computed columns with 256-deep `IF(@a…)`) in
  a `.vx` and a Markdown file: `check`, `calc` (write-back), `calc --check`, `get --json`,
  `eval`, `set` all fine on the CLI; the same battery through `analyze`/`display`/`to_json`
  in-process fits in 8 MB, overflows at 4 MB. 50,000-value chain `v{i} = [v{i-1}]`:
  `check`, `calc` write-back + re-check (idempotent), `get`, `get --json`, `eval` of
  `==`, `SUM`, `COUNT`, `COUNTA`, `CONCAT`, `TEXTJOIN`, `XLOOKUP`, `&`: no overflow.
  100,000-operator chains of `+ * & and or ?? - /`, `[1][1]…`: fine (as before).
  300,000-value chain `check`: 21.7 s debug (base: >300 s timeout).
- **Depth cap:** `v256` shows fully, `v257` shows `…`; JSON at depth 257 is
  `{"type":"list","display":"…"}`.
- **Panics on unloaded views:** 45 operator/built-in combinations on tables/rows/lists holding
  rows and tables (`==`, `<`, `-t`, `t + 1`, `??`, `IF/IFS/AND/not` on tables, `SWITCH`,
  `XLOOKUP`, `sort by` row/list keys, `t[r == r]`, `TEXT`, `VALUE`, `LEN`, `MEDIAN`, `&`…):
  no `loaded()` debug assertion fired.
- **Performance:** `SUM(t.a)` share per row 1,000/2,000 rows: 1.40/5.56 s → 1.43/5.57 s.
  20,000-row table with `prev`, `t[1].a`, `FIRST(t).a`, plus `where`/`sort`/`select limit`
  values: 0.91 s (base: cycle error, 0.69 s).
- **`set`** with a cell override, then lazy views over it (`ROWS(w)`, `SUM(w.b)`): correct.
- **Fuzz:** `cargo fuzz run document`, 121 s, 159,144 runs (started from a near-empty corpus,
  so weak evidence): no crash, no timeout. It doesn't generate the B1 shapes.
- **Gates** re-run at 5bb2230: `cargo test` (all suites ok), clippy `-D warnings` clean, fmt clean.

## Findings

### B1 — blocker: reading a view's cells walks shared values without a visited set (exponential; a 6-line file hangs)

- **Where:** `src/eval.rs:606` `load` (and `load_top` :587, used by `then_all_loaded` :1872,
  `&`, and `output` :520); `src/value.rs:466` `json_at` has the same shape.
- **Scenario 1 (table-valued column, now legal because lazy tables make it acyclic):**
  ```
  # vinex 0.1
  table t
  | a | c = t |
  | - | - |
  | 1 | |
  | 2 | |
  x = ROWS(t)
  ```
  `vinex check self.vx` and `vinex get self.vx x` → no result after 20 s (killed), CPU at
  100%. 4d67fc6: instant `error[cycle]`. Each cell `c` is a view of `t`; `load` re-walks every
  view it meets (to depth 256) even when its `OnceCell` is already filled, so the work is
  `rows^256`.
- **Scenario 2 (no tables at all):** `v0 = 1`, `v{i} = [v{i-1}, v{i-1}]` for i = 1..40.
  `vinex eval -f dag.vx "COUNT(v40)"` (also `SUM(v40)`, `MAX(v40)`,
  `XLOOKUP(1, [1], [1, v40])`): 4d67fc6 answers instantly (`0` / type error); HEAD
  doubles per level (v20 0.17 s, v22 0.66 s, v40 ≈ days). `then_all_loaded` walks every
  list argument to depth 256 looking for tables and rows, though a list of scalars and
  lists needs no reading. No step counting applies (`MAX_STEPS` doesn't bound it).
- **Also:** once the walk is fixed, `to_json` still encodes every cell of a nested table in
  full, so `get --json self.vx t` stays `rows^256`.
- **Fix:** walk each container once per `Load` (visited set by `Rc::as_ptr`), and don't
  descend into a table/row whose cells are already loaded *and* walked (keep a "walked"
  flag beside the `OnceCell`, or note taint once when filling); skip lists that can't hold
  views (a flag computed when the list is built). For JSON, encode a table nested inside a
  table/row cell as its display or with a lower depth/size cap, and state it in §14.3.
  Add both scenarios to `tests/evaluator.rs` with the no-hang limit.

### S1 — should-fix: `get t` exits 0 with `"ok": true, "errors": []` while the table shows `!cycle` / `!unknown-name` cells

- **Where:** `src/main.rs:378` (`cmd_get` checks `v.is_error()` only); deviation 3.
- **Scenario:** `table t | a | b = c + 1 | c = b + 1 |` with 2 rows (or a cell `c = zz`).
  `vinex get a.vx t` prints the table with `!cycle` cells and exits **0**; `get --json`
  gives `"ok": true, "errors": []`. 4d67fc6: exit 1, `ok: false`. `vinex check` on the
  same file exits 1. SPEC §14.4: exit 1 when "any … table cell … whose value is an error".
  An agent reading `ok` misses the broken table; deviation 3 doesn't mention the exit
  code or `ok` change.
- **Fix:** in `get` (and `eval`, `set --get`), when the requested value is a declared
  table, a view or a row, set exit 1 / `ok: false` and list the error cells (at least
  `cycle`/`unknown-name`, ideally any error cell, consistent with §14.4), or document the
  rule explicitly in §14.4 and list it as a user-visible deviation.

### S2 — should-fix: `set` refuses `@name` in a cell formula, or silently stores it as text

- **Where:** `src/main.rs:580` and `:606` parse with `parse_expression`, not `parse_in_row`.
- **Scenario:** `table t | a | b |` with rows `| 1 | = a + 1 |`, `| 2 | 5 |`.
  In the file, `= @a + 1` is valid (it gives 2). But
  `vinex set st.vx "t[2].b= =@a * 10"` → `error: cannot parse `@a * 10`: `@a` has no
  enclosing row`, exit 2; and `vinex set st.vx "t[2].b=@a * 10"` → `t[2].b = "@a * 10"`
  (stored as text, exit 0), whereas `t[2].b=a * 10` gives `20`.
- **Fix:** use `parse_in_row` for cell and computed-cell formulas in `set` (both the
  detection at :580 and the parse at :606); add a CLI test.

### S3 — should-fix: SPEC doesn't say which built-ins read cells, nor what `row()`/`prev()` mean inside a condition

- **Where:** SPEC §9.5 (Row functions), §9.6 ("`select`, `limit` and `ROWS` read none");
  `src/functions.rs:16` `SHAPE_ONLY`.
- **Scenario A:** with `t`'s cells `!cycle`, `ISERROR(t)` → `false`, `FIRST(t)` → a row,
  `IFERROR(t, 0)` → the table (4d67fc6: all `!cycle`). The spec lists only `select`,
  `limit`, `ROWS` as not reading cells; `FIRST`, `LAST`, `ISERROR`, `ISBLANK`, `ISNUMBER`,
  `ISTEXT` (and the lazy `IF`/`IFERROR`/`SWITCH` pass-through) are unspecified.
- **Scenario B:** in `table u | a | r = ROWS(s2 where row() == k) |`, `row()` is `u`'s row,
  not the tested row of `s2`; `ROWS(s where prev(v) ?? 0 > 0)` in a computed column of `u`
  gives `error[ref]: row 1: no column `v` in `u``. Both follow from level 3, but SPEC
  §9.5 says only "`row()`: the current 1-based row number" — inside a condition an agent
  will reasonably read "current" as the tested row.
- **Fix:** list the shape-only built-ins in §9.6 (or make them read cells); add a sentence
  and an `isolated` example to §9.5: inside a condition, `row()` and `prev()` refer to the
  computed column's row, never the tested row.

### N1 — nit: deviation 1 understates the shadowing change

- **Scenario:** `limit_ = 2` at top level; in `table t | k | limit_ | n1 = ROWS(s where v > limit_) |`
  `n1` used the top-level `2` before (gave 2, 2) and now the row's column (3, 1). Any
  existing file whose computed column has a condition naming a top-level value that is also
  a column of its own table silently changes result. Correct per design §2.1, but the
  deviation text talks only about `row()`, `prev()` and parameters. Say it, and the static
  `shadowed-name` warning (design §2.2) is what will catch it — confirm which phase delivers it.

### N2 — nit: `$v` where `v` is only a column suggests `v`

- **Scenario:** `c = ROWS(s where $v > 0)` → `error[unknown-name]: row 1: unknown name `v``,
  hint "did you mean `v`, `a`, `b`?". Suggesting the exact name written is confusing.
- **Fix:** for `$name`, when `name` is a column/parameter in scope, hint
  "`v` is a column here; write `v` without `$`".

### N3 — nit: `no enclosing row has a column `zz`` has no hint

- **Scenario:** `ROWS(s where ROWS(s where v > @zz) > 0)` → `error[unknown-name]: row 1: no
  enclosing row has a column `zz`` with no hint, while every other unknown name suggests
  the closest one. Suggest the closest column of the enclosing rows.

### N4 — nit: the depth cap leaks into values, and JSON has no marker

- **Scenario:** `LEN(v50000 & "")` → `513` (the text is 256 `[`, `…`, 256 `]`): `&` and
  `CONCAT` convert via `display`, so `…` becomes part of a computed text, not only of
  output. In JSON, a capped node is `{"type": "list", "display": "…"}` with no `items`
  key; a consumer iterating `items` breaks, and `"ok": true` gives no sign of truncation.
- **Fix:** document in §11.2 that text conversion of such values also shows `…` (or make it
  an error), and add `"truncated": true` to the capped JSON object.

### N5 — nit: the step limit makes the new correlated-`where` example fail at ~1,700 rows, with one diagnostic per row

- **Scenario:** SPEC §9.5's own pattern
  `customer_total = SUM((orders where customer == @customer).amount)` over 2,000 rows →
  `check` reports 335 `error[limit]: evaluation step limit exceeded`, one per data row
  line. The 10M step limit is pre-existing and design §3.2 raises it to 10 billion in a later
  phase (cases 18/19), so this is a heads-up: make sure that phase also reports a limit
  once ("affects N cells"), not per row.

### N6 — nit: stack test coverage

- `the_deepest_files_need_at_most_half_the_cli_stack` exercises `analyze` + `to_json` only:
  not Markdown, `files::apply` (calc write-back), `print_value`, `set`. All of those passed
  my CLI runs at 32 MB, and my battery (incl. nested `where` with `@`, `XLOOKUP`, `sort by`,
  `??`, `&`, `not`) fits in 8 MB in-process; consider adding those shapes and a Markdown
  file to `deepest_files()` so the measurement covers them.

## Verdict

**CHANGES REQUESTED** — 1 blocker (B1), 3 should-fix (S1–S3), 6 nits.

## Resolution

- **B1** fixed in `9029348`: a read walks each list once (visited set by address), reads the tables and rows reached through lists and never what their cells hold; rows and tables inside cells show short (`row (…)`, `table (N rows)`; JSON `"truncated": true`); shared lists known to hold no table or row are remembered. Cases 9b (self-referencing table: values, no cycle; `COUNT(u)` in `u` is a cycle) and 9c (`v{i} = [v{i-1}, v{i-1}]`, 40 levels) were seen hanging; now 0.00 s each. Unit test counts list walks (481,104 → under 6,000 for 2,000 values).
- **S1** fixed in `a0b9a0f`: `get`, `eval`, `set` exit 1 with a table or row holding error cells, listing them (stderr, at most 20; JSON `errors` with `name`, `ok: false`); SPEC §14.4; deviation 3 reworded.
- **S2** fixed in `92b1128`: `set` parses cell formulas with `parse_in_row` (both the classification and the formula); CLI test for `= @a * 10` and `@a * 10`.
- **S3** fixed in `168381a`: §9.6 lists every operation that reads no cells and says `ISERROR(t)` is false; §9.5 says `row()`/`prev()` in a condition mean the computed column's row, with a checked example. Kept that meaning (not the tested row): level 3 of the resolution order, and a tested row of a filtered or sorted table has no previous row.
- **N1** fixed in `168381a` (SPEC §9.5) and deviation 1; phase 4 delivers `shadowed-name`.
- **N2, N3** fixed in `18421f4`: `$v` says it is a column/parameter here; `@zz` suggests the closest enclosing column.
- **N4** fixed in `9029348`: `"truncated": true` on capped JSON; §11.2 says text made from such values shows `…`.
- **N5, N6** moved to phase 5's acceptance (with the quadratic `to_json` display found while measuring).

## Fix re-review (2026-12-09)

Scoped to `git diff 5bb2230..c921f17` (debug build at c921f17; base 4d67fc6 rebuilt for
comparison). `cargo test` re-run: all suites pass. Clippy, fmt and fuzz were not re-run.

| Finding | Status | Evidence |
|---------|--------|----------|
| B1 | **Fixed** | `| a | c = t |` + `x = ROWS(t)`: `check`, `get x`, `get t`, `get --json t` all 0.00–0.33 s (were hung). `v{i} = [v{i-1}, v{i-1}]`: `COUNT/SUM/MAX/ROWS(v40)`, `XLOOKUP(1, [1], [1, v40])` 0.00 s (were exponential). Remaining: `get v40`, `get --json v40` and `check` on that file still time out. That is **pre-existing** (4d67fc6 on v22: `check` 17.6 s, `get` 25.8 s, `get --json` >60 s; HEAD 13.1 s / 19.7 s / >60 s). Display and JSON of shared lists are exponential, not a regression. Track it with N5/N6 in phase 5. |
| S1 | **Fixed** | `get a.vx t` → table printed, 4 `t[r].c: error[cycle]` lines, exit 1; `--json` `ok: false`, `errors` named `t[1].b`…; `eval -f a.vx "t[1]"` exit 1, `eval --json` has `errors`; div-zero / unknown-name cells also exit 1. A list `[1, 1/0]` still exits 0 (unchanged, consistent with the new §14.4 text). |
| S2 | **Fixed** | `set st.vx "t[2].b= =@a * 10"` and `"t[2].b=@a * 10"` → `t[2].b = 20`. |
| S3 | **Fixed** | §9.6 lists the operations that read no cells, and `ISERROR(t)` is `false`; §9.5 states `row()`/`prev()` in a condition, with an `isolated` example. |
| N1 | **Fixed** | §9.5 sentence + deviation 1 rewritten; `shadowed-name` assigned to phase 4. |
| N2 | **Fixed** | `$v` → "no top-level name `v`", hint "`v` is a column here: write `v`, without `$`". |
| N3 | **Fixed** | `@kk` → hint "did you mean `@k`?" (no hint when nothing is close, as for other names). |
| N4 | **Fixed** | Capped JSON has `"truncated": true`; §11.2 says text made from such values shows `…`. |
| N5, N6 | Deferred to phase 5 | Accepted. |

**`row()`/`prev()` in a condition = the computed column's row:** a fair call. It follows level 3 of
the resolution order. A tested row of a filtered or sorted view has no well-defined
"previous row". The meaning is now specified and guarded by a checked example. The one rough
edge: `prev(v)` with `v` only in the tested table gives `error[ref]: no column v in u`.
That error is correct, but it could hint that `prev` reads the computed column's table.

### New finding from the fix

**S4 — should-fix: a row inside a row or table cell now shows as `row (…)` in display, text and JSON, so values are lost in ordinary files that had no cycle**

- **Where:** `9029348` (`src/value.rs` display/JSON of nested rows, `src/eval.rs` load
  not reading cells of rows held in cells); SPEC §11.2/§14.3; deviation 8.
- **Scenario:** `table s | k |` with one row `5`, `table t | a | r = FIRST(s) | l = [s] |` with rows 1, 2.
  - 4d67fc6: `eval "t[1]"` → `row (a: 1, r: row (k: 5), l: [table (1 row)])`.
  - c921f17: `row (a: 1, r: row (…), l: [table (1 row)])`.
  - **Computed values change:** `TEXTJOIN(",", true, t)` goes from `"1,row (k: 5),…"` to `"1,row (…),…"`, and `LEN(t[1] & "")` from 45 to 42.
  - `get --json t` gives `{"type":"row","columns":["k"],"display":"row (…)","truncated":true}` instead of the row's values.
  - It is also inconsistent: `t.r` (a list of the same rows) still shows `[row (k: 5), row (k: 5)]`.
  - Deviation 8 says "Before, such files were cycles". That is true only for a table that holds itself. A row-valued column such as `FIRST(s)`, `s[1]` or `XLOOKUP(…)` returning a row was never a cycle.
- **Fix (preferred):** show nested rows and tables in full except where the value is already on the path being shown (identity check), or past a size or depth budget. Only the self-referencing case needs shortening.
- **Fix (at minimum):** correct deviation 8 so it says that every row inside a cell loses its values in display, text and JSON, and get human sign-off.

**Verdict:** B1, S1–S3, N1–N4 resolved; **CHANGES REQUESTED** for S4 (should-fix, no blocker).
A scoped re-review of the S4 fix suffices.

### Resolution (fix re-review)

- **S4** fixed: a row or table shows short only inside a row or table of its own declared table (true self-reference, `c = t`, `r = t[1]` in `t`); rows of other tables show in full in display, text and JSON (`t[1]` → `row (a: 1, r: row (k: 5), l: [table (1 row)])`, `LEN(t[1] & "")` 45, JSON has the row's values), test `rows_of_other_tables_inside_cells_show_in_full` seen failing first. Reads follow the same rule; showing a value reads tables' cells only for JSON and Markdown (`Evaluator::load_cells`/`json`), so `check` on a 20,000-row `c = t` table takes 0.5 s (it was quadratic once the rule changed; test `showing_each_cell_of_a_table_holding_itself_reads_it_once`, 180,000 → under 3,000 cells). SPEC §11.2, §14.3 and deviation 8 reworded; the shared-nested-values display (`v{i} = [v{i-1}, v{i-1}]`) is in phase 5's acceptance. Fuzz `document`, `calc`, `expr` 60 s each: no findings.
