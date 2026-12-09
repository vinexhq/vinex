# Phase 3: Lazy tables, scope and `@`

## Context

vinex (Rust CLI; `SPEC.md` source of truth). Milestone M1b (design `plans/m1b-evaluator.md`,
signed off). Phases 1–2 made evaluation iterative and cycles order-independent. This phase
makes tables lazy views (no false cycles through table operators), implements the scope rules
for predicates and `@name`, and replaces the 1 GB stack thread.

Rules as before; gates incl. Windows clippy and `calc --check SPEC.md`; commit trailer; don't
push; move cases out of `PENDING`.

## Rules (design §1, §2.1, §3.3)

- **Lazy tables:** a table value (declared or the result of `where`, `sort by`, `select`,
  `limit`, `t[i]`, function arguments) reads only the rows and columns actually used.
  `ROWS(s where v > 1)` reads column `v` only; `(t sort by a desc)[1].a` reads `a` only.
  Remove the computed-column warm-up.
- **Resolution order:** in a predicate: (1) columns of the tested row, (2) columns of each
  enclosing tested row, innermost first, (3) columns of the current row (computed column or
  cell formula), (4) function parameters, (5) top-level. `$name` → (5). `@name` skips (1): the
  nearest enclosing row that has a column `name`; no enclosing row → `parse` error; enclosing
  rows without `name` → `unknown-name`. `sort by` keys stay column names.
- **Stack:** the CLI worker thread gets a fixed stack sized by a test of the deepest allowed
  nesting (256) on a debug build on every CI OS, with a 2× margin. Fuzz targets measure their
  own (sanitizer frames are larger).

## Tasks (≤ 5 files each)

1. [x] Lazy table views and per-column reads. Files: `src/eval.rs`, `src/value.rs`,
   `src/functions.rs`. Acceptance: case 9.
2. [x] Resolution order and correlated predicates. Files: `src/eval.rs`, `SPEC.md` (§9.5, §9.6).
   Acceptance: cases 12, 14.
3. [x] `@name`. Files: `src/lexer.rs`, `src/parser.rs`, `src/eval.rs`, `SPEC.md` (§9.5,
   Appendix A). Acceptance: cases 13, 15.
4. [x] Fixed stack sized by test. Files: `src/main.rs`, `tests/evaluator.rs`, fuzz harness.
   Acceptance: case 21 on all three OSes (CI).

## Phase acceptance

- [x] cases 9, 12–15, 21 pass; case 15 also asserts the `@` error's message and hint (today it
      passes only because the lexer doesn't know `@`; phase 1 review N3)
- [x] a failing predicate inside a nested `where` names its row once: case 14's file with a
      typo gives `row 1: unknown name …`, not `row 1: row 1: …` (pre-existing; phase 1 review)
- [x] a function parameter is visible inside a `where` in the function's body:
      `fn rowfn(x) = customers where seats > x` reads the parameter `x` (pre-existing; case 12
      covers it; phase 1 review)
- [x] case 9 also asserts readers of the whole table: with `t`'s `top` column, `y = ROWS(t)`
      gives `2` and `z = ROWS(t where a > 1)` gives `1`, in every order, never `!cycle`
      (phase 2 review N6: until lazy tables, a whole-table read takes any cell's cycle)
- [x] the fixed stack also covers values nested across dependencies: `v0 = 1`,
      `v{i} = [v{i-1}]` for 50,000 values, `get` of the last one displays on the CLI stack
      (or display is made iterative), and `check` on 300,000 such values finishes in
      seconds, not minutes (phase 2 review N4: display recursion, quadratic annotations)
- [x] gates green; SPEC §9.5, §9.6, Appendix A updated
- [x] user-visible deviations listed for the human at the end of the phase

## Status

| Task | Commits |
|------|---------|
| 1. Lazy views | `2c454c8` |
| 2. Resolution order | `f5d6731` |
| 3. `@name` | `9c8a7c7` (evaluation), `ca9afd3` (static check, SPEC) |
| 4. Stack | `e892a21` (display depth, N4), `336ad01` (32 MB, test), `8d051d8` (flat drop), `c7eceb8` (fuzz) |
| Fix | `c38fdc1` (row column suggestion) |
| Review fixes | `9029348` (B1), `a0b9a0f` (S1), `92b1128` (S2), `168381a` (S3, N1), `18421f4` (N2, N3), S4 (see the review file) |

`tests/evaluator.rs` after phase 3: delivered 1–10 (incl. 7b), 12–15, 17, 21, 22; pending
11, 16, 18, 19, 20.

## Implementation notes and deviations

**Design (internal)**
- A table value is a view: declared table, rows (`First(n)` or picked indexes), columns
  (names and declared indexes), and a `OnceCell` of cells filled once read. A row value is
  the same for one row. `Key::Table` and the whole-table gather are gone; `Key::Col` stays
  (memoised column).
- Cells are read (a `Load` task on the work stack, which notes cycles and unknown names
  as any read does) before a built-in that uses them, `&`, `XLOOKUP`, and output. Built-ins
  that only look at shape (`ROWS`, `FIRST`, `LAST`, `IS…`) don't read them. Output reads are
  no dependency of anything: `get t` shows a table whose cell is a cycle with that cell's
  error, not the whole table as the error (phase 2's deviation 4 is undone).
- A tested row's columns are cells read when named; scopes keep a chain of tested rows,
  the current row, the grid and the parameters, so resolution follows design §2.1.
- `@name` is checked when parsing: valid inside two nested conditions, or in a computed
  column or cell formula (`parse_in_row`); evaluation keeps a defensive `parse` error.
- Stack: parsing costs about 30 KB of debug stack per nesting level (each level goes
  through ~14 precedence functions), so 256 levels need about 7.8 MB (fails at 7.5 MB, fits
  in 8 MB; macOS arm64, measured with `VINEX_TEST_STACK_KB` on the test's child). The CLI
  stack is 32 MB; the test requires the deepest files to fit in 16 MB on every CI OS. Fuzz
  targets: at most 2.5 MB in the ASan build, 8 MB used.

**Internal deviations**
- Tasks 1 and 2 overlapped: cases 12 and 14 passed with task 1, because reading tested
  rows lazily meant rewriting scopes (a chain of tested rows, parameters kept). Task 2 added
  the unit test (seen failing on the pre-phase evaluator, `765f507`), the double row prefix
  fix and the SPEC.
- Task 3 split in two commits (7 files): evaluation of `@name`, then the static check and
  SPEC.
- Task 4 split in four commits, and touched `src/value.rs`, `src/lib.rs`, `src/parser.rs`
  (its big-stack test helper), `scripts/perf.py` and `SPEC.md` (§11.2, §14.3) beyond the
  plan: N4 needed display and JSON to stop at 256 levels, and measuring the stack found
  that dropping the memo could recurse through values holding each other (fixed with an
  explicit stack, `drop_flat`).
- `ast.rs` gained `inner_predicates` (for the single row prefix).

**User-visible (for sign-off)**
1. In a row condition the current row of a computed column is visible (level 3), so
   `row()` and `prev()` inside a `where` in a computed column now give the computed
   column's row (never the tested row) instead of an `arg` error; function parameters are
   visible in conditions in the body (was: top-level or unknown). **Results can change**:
   a condition in a computed column naming a top-level value that is also a column of its
   own table now means that row's column (`limit_ = 2` and a column `limit_`: `ROWS(s where
   v > limit_)` used 2, now the row's value); `$limit_` gets the top-level one. Phase 4's
   `shadowed-name` warning will flag these.
2. `@name` (new syntax): a column of the nearest enclosing row. With no enclosing row:
   `error[parse]: `@y` has no enclosing row`, hint "`@y` is a column of the current row of a
   computed column, or of the outer row in a nested `where`; here, write `y`".
3. Reading a table reads only what is used: `ROWS(t)`, `t where …`, `t sort by …`,
   `ISERROR(t)`, `FIRST(t)` no longer take a cycle or unknown name from a cell they don't
   read (`ISERROR(t)` is `false`: a table is not an error). `get t` shows such a cell's
   error in its place instead of the whole table being that error, and still exits 1: `get`,
   `eval` and `set` list a requested table's or row's error cells (`t[1].b: error[cycle]…`,
   at most 20 on stderr; all in JSON `errors` with `name`, `ok: false`); `eval --json`
   gains an `errors` key.
4. A nested condition's error names its row once (`row 1: …`, not `row 1: row 1: …`).
5. Lists, rows and tables nested more than 256 levels deep (only through declarations that
   hold each other) display as `…` and are `{"type": "list", "display": "…", "truncated":
   true}` in JSON; text made from them (`&`, `CONCAT`) has the `…` too.
8. A row or table of a table already being shown around it shows short: `row (…)` (a
   table displays as `table (N rows)` anyway); in JSON `{"type", "columns", "display",
   "truncated": true}`. Only values that hold their own table are affected: a column
   holding its own table (`| a | c = t |`) or its own rows (`r = t[1]` in `t`), which were
   cycles before and are now values. Rows and tables of other tables in cells
   (`r = FIRST(s)`) show in full, as before (review S4).
9. `$v` where `v` is only a column or parameter: "no top-level name `v`", hint "`v` is a
   column here: write `v`, without `$`"; `@zz` with enclosing rows suggests `@`-names.
6. A missing column of any row value suggests the closest name (`did you mean `seats`?`),
   as `t[1].x` did; `FIRST(t).x` listed the columns before.
7. The CLI runs on a 32 MB stack instead of 1 GB.

## Verification

- Performance (release, `scripts/perf.py`, macOS arm64), `765f507` → phase 3: 1,000,000-row
  `prev()` balance 3.94 s → 4.14 s; 100,000-cell grid chain 0.35 s → 0.39 s; 100,000
  declarations 0.92 s → 0.94 s; 20,000 `1e10000` 0.13 s → 0.13 s; 300,000 values nested in
  each other (new case) timeout → 4.46 s. Share of total at 100,000 rows times out before
  and after: its cost is `SUM(t.value)` per row (quadratic), which lazy tables don't change
  (phase 5's row-invariant caching does); at 10,000 rows 24.6 s → 22.5 s.
- Fuzz: `document` 40,354 runs and `calc` 28,636 runs (75 s each), no findings; after the
  review fixes `document` 46,899 and `calc` 31,883 runs (75 s each), no findings.
- Review B1 (debug): `| a | c = t |` with `x = ROWS(t)`: `check`/`get` hung (killed after
  20 s) → 0.00 s; `COUNT(v40)` with `v{i} = [v{i-1}, v{i-1}]`: v20 0.16 s, v40 killed at 5 s
  (doubling per level) → 0.00 s. 300,000 nested values `check` (release): 4.46 s → 2.4 s
  (shared lists remembered as holding no tables).

## Sign-off

2026-12-09: the human approved all of phase 3's user-visible deviations (current row and
parameters visible in conditions, `@name`, `get t` showing cell errors in place with exit 1,
`table (N rows)` for a value holding its own table, `…` past 256 levels, closest-column
suggestions, and `row()`/`prev()` in a condition meaning the computed column's row).
