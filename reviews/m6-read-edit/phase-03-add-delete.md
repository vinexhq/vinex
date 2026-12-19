# Phase 3: `add` and `delete`

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 196c74a..9b57150 (base 11bee63; 3305781 is plans only)
- **Date:** 2026-12-19

## Changes
- src/files.rs (modified: `Kind { Replace, Insert, Remove }`, one-pass `apply`, Markdown inserts, `unwritable`)
- src/edit.rs (new: `errors_before`, `new_errors`, `RowMap`, `LineMap`, `row_text`)
- src/commands.rs (modified: `add`, `delete`, `finish_row_edit`, `read_cell` shared with `set`)
- src/main.rs, src/tools.rs, src/doc.rs (`TableDecl::sep`), src/eval.rs (`select_rows`), src/report.rs, src/lib.rs
- schema/v1.json (`$defs/add`, `$defs/delete`), SPEC.md, CHANGELOG.md, README.md, CLAUDE.md, scripts/perf.py
- tests/read_edit.rs (cases out of `PENDING`), tests/mcp.rs, tests/cli.rs, tests/common/mod.rs, fuzz/fuzz_targets/calc.rs

## Gates
- Author's Handover: `git rebase --exec` gate PASS on every commit 196c74a..2f9df16, 9b57150 gated after the CI fuzz-build failure; 984 tests (965 before); `PENDING` holds exactly phase 4's ids; perf cases seen red in run 50454523070. Not re-run by the reviewer.
- Reviewer ran: `cargo build` (debug), a release build in a scratch target dir for the timing suspicions below, and the binary on scratch copies only.

## Checklist
- [x] Delivers what the phase file asks for (with the findings below)
- [x] TDD compliance: the E2E cases were written in phase 1 and left `PENDING` as code landed; edit.rs/files.rs behaviours have unit tests
- [ ] Matches SPEC.md: B1 (a list holding an error isn't a new error for D4), S2 (a file over 50 MB written), S3 (`delete - --json` without `content`)
- [x] Edge cases tried and correct: CRLF, BOM, last line without an ending (insert and remove), tables with and without a separator, compact `|---|`, `--:`, escaped pipes, `#` and `|` in text cells, trailing spaces and tabs, empty tables, a table at end of file, a table followed directly by a declaration, comment lines after a table, wide characters (`日本` in a 4-wide column), ESC and U+202E written as escapes, Markdown blocks (tilde fences, 4-backtick fences, fences indented 2 and 3 spaces, several blocks, `isolated`/`skip` blocks not touched, blocks in a list or blockquote refused as not evaluated), `-` with `--markdown`
- [x] Wrong rows: `[0]`, `[-3]`, `[-4]`, `[1.5]`, `[1+1]`, `[ROWS(t)]`, `[[1,2]]`, `[true]`, `["pro"]`, `(customers)[1]`, conditions matching 0/1/many, `--all`, conditions erroring (`1/0`, blank, `ROW()`), duplicates: all right rows or the right refusal, file unchanged on every refusal
- [x] Write safety: symlinked file and symlinked directory under `--root` refused, outside paths refused, the D7 pause hook refuses a rewrite during the pause, `--timeout`/`--max-steps` swept across their boundaries (every run either refused with the file byte-identical or wrote exactly the unlimited result), MCP `--max-output` refuses before writing
- [ ] Errors: B1, S1
- [x] No panics found; `RowMap::before` checked for a quadratic path (deleting the first half of 100,000 rows with error cells): it is O(D log N) (harmonic), 0.29 s release

## Findings

### B1 — blocker: D4 misses a list holding an error; `add`/`delete` exit 0, then `check` exits 1

`edit::is_error` only matches a top-level `Value::Error`. SPEC §14.4 row 1 counts "a list holding an error at any depth … as a value or in a cell" as an error of the file, and `--force`'s exit 1 is defined by the same words ("the edit made a value or cell an error"), so the D4 promise is broken for list values, list cells and list grid cells.

```
# vinex 0.1
table t
| a |
| - |
| 1 |
| 2 |

l = [10 / (SUM(t.a) - 8)]
```
`vinex check lh.vx` → `ok`, exit 0. `vinex add lh.vx t a=5` → `added row 3 to t`, saved, **exit 0**. `vinex check lh.vx` → `9:6: error[div-zero]`, exit 1. The same with `delete`: `l = [10 / (SUM(t.a) - 3)]` over rows `1`, `3`; `delete lh2.vx 't[1]'` exits 0 and the file then has a `div-zero`. Expected: refused (`usage`, exit 2) with the error named by its path (`l[1]`), as `check` names it. `errors_before`/`new_errors` should use the same "holds an error" walk as `check` (`ListErrors`), keyed by path.

### S1 — should-fix: a pre-existing `rate-conflict` makes every edit above it "add 1 error to the file"

Static errors are matched by `(code, message)`, and `rate-conflict`'s message cites lines (`EUR → USD (line 7), …`, doc.rs:1323). Any `add`/`delete` before the rates moves those lines, so the unchanged error looks new.

```
# vinex 0.1
table t
| a |
| - |
| 1 |

rate EUR = 1.1 USD
rate GBP = 1.2 EUR
rate USD = 0.5 GBP
x = 1
```
`vinex add rl3.vx t a=2` → exit 2, `error[usage]: adding this row to t would add 1 error to the file; nothing was written`. With `--force` it writes and exits 1, reporting a pre-existing error as made. The refusal also prints the after-edit message (`line 8`, `line 9`, `line 10`) under the as-read position `9:6`, so the two disagree; the `delete rl4.vx 't[1]' --json` refusal shows `line: 9` with `(line 6) … (line 8)`. Fix: compare static errors by code and position mapped through `LineMap` (or by code and a line-free key), not by message text. `set --write` doesn't have this problem (it compares counts).

### S2 — should-fix: `add` writes a file larger than 50 MB, which vinex then refuses to read

SPEC §14.6 **Size**: a file over 50 MB "is never written", and D4 says the command refuses when "the file would gain a static error"; the 50 MB `limit` is a static error at line 1. `apply`'s output isn't checked against `files::MAX_INPUT`, and `from_text` doesn't apply it.

Scenario: a table of 1,003-byte rows padded to 52,427,851 bytes (949 under 50 MiB); `vinex add huge2.vx t a=<1,000 z>` → `added row 52273 to t`, saved, exit 0, file 52,428,856 bytes; `vinex check huge2.vx` → `1:1: error[limit]: the input is larger than 50 MB, the most vinex reads`. Expected: `limit` (or the D4 refusal), nothing written. `set --write` has the same gap (a 1,000-character value into `huge3.vx` writes 52,428,856 bytes, exit 1); it predates this phase, but `add` is the command most likely to grow a file, so the size check belongs in the shared write path.

### S3 — should-fix: `delete - … --all --json` with no match omits `content` and `stdout`

Text mode prints the document on stdout in this case (commands.rs, the `found.is_empty()` branch), but the JSON branch prints only `deleted`, `table`, `written`. SPEC §14.1 (`delete -` writes the updated document to stdout; with `--json` it is `content`, with `"stdout": true`) and §14.3's `content`, `stdout` row make no exception.

`vinex delete - 'customers[plan == "zz"]' --all --json < pricing.vx` → `{"schema":1,"ok":true,"errors":[],"warnings":[],"deleted":[],"table":"customers","written":false}`. A pipeline `… | jq -r .content > out.vx` writes `null`. Expected: `content` (the document unchanged) and `"stdout": true`, as the one-row case gives.

### S4 — should-fix: the 1,000,000-row `delete` misses its target in one of two runs, with thin memory margin

Design §5: `delete 't[id == 999999]'` over 1,000,000 rows ≤ 2 × `get`. Handover: 1.97× and **2.04×**, peak RSS 1.63 GB against the 2G default `--max-memory` (a 24 MB file). The Handover calls it "within noise", but the criterion is ticked on a run that fails it. Either reduce the cost (U5's fallback: evaluate only the values and cells that read the edited table, which also lowers memory) or list a revised target as a deviation for the human to accept. Not re-timed by the reviewer.

### N1 — nit: stale warnings after `delete` name the row as read, at the line after the edit

`ps2.vx` = `pricing.vx` with row 2's `mrr` cell `999 USD/month`; `delete ps2.vx 'customers[1]' --json` → warning `"line":23`, `"names":["customers[2].mrr"]`. After the write, line 23 is `customers[1]`. An agent that follows `names` (`explain 'customers[2].mrr'`) looks at `ent`. Rename through `RowMap`, or say in SPEC §11.1 that names are as read.

### N2 — nit: refusal wording at the edges

- Empty table: `delete em.vx e` → `` `e` is not a row; name one: `e[1]` ``, then `delete em.vx 'e[1]'` → `e[1]: row 1 is out of range (1 to 0)`. Suggest saying the table has no rows.
- Empty target: `delete pricing.vx ''` → ``error[usage]: `` is not a table row, …``.
- A column: `delete pricing.vx customers.mrr` → "is not a table row, like `t[2]`…"; a "`customers.mrr` is a column; name a row: `customers[2]`" message would match the cell case.
- `add tb.vx t k=c 'since==d'` → `` `since==d` is not an assignment; write `column=value` `` with no hint; `set` hints ``to write an override, write `x= =x` `` for the same mistake.

### N3 — nit: process

- Commits 0715989 and 31d4056 touch 7 files each, 5 allowed. phases.md's exception is "a type change that can't compile in fewer files". The recorded reasons (the validated-commands list, the `doc.rs`/`eval.rs` helpers) aren't that kind of change; they could have been their own commits.
- The gate doesn't build `fuzz/`, so the `Edit::insert` → `kind` change broke `fuzz_targets/calc.rs` and only CI caught it (9b57150). When a phase changes a public type, add `cargo +nightly fuzz build` (or a `cargo check` of the fuzz crate) to its gate.
- README's "Implemented from the spec" list names neither `add`/`delete` nor phase 1–2's `explain`/`query`; the feature's definition of done needs it before the PR.

### Tried and found correct (no finding)
- Line endings: CRLF kept (`| 3   |     6 |\r\n`), BOM kept, the last line without an ending gets the first line's ending when a row follows, and the new row ends without one; a removed last line leaves the previous line's ending.
- D6 padding: `|---|` width 3, `--------:` right-aligned, wide characters by display width, values wider than the column unpadded.
- Computed cells filled as `calc` writes them: `!div-zero` with `--force`, `"= 5 # x"` quoted, `a\|b` escaped; read back by `get`.
- D4: pre-existing errors, warnings and stale annotations don't block; rows after a deleted row are matched by their new numbers; positions in a refused edit are in the file as read, in `.vx` and Markdown (`n2.md:6:7`); the new row's errors have no position and are named `t[3].since`.
- MCP: argument checks (`cells` empty, non-text, list), duplicate JSON keys refused, `"plan=x"` as a column name refused, wording rows (`set "force": true`, `set "all": true`, `give "mrr": "= 600"`), `--max-output` refuses before writing, `../` and absolute paths outside the root refused.
- A refusal that names 50,000 new errors prints one diagnostic with `affects: … and 49,980 more` (493 bytes). The 541 s it took on 50,000 × 50,000 rows is the file's own `t[id == k]` lookups: `check` costs the same (4.6 s at 5,000 rows, as `delete --all` does).

## Deviations (the author's user-visible list)

1. **Delete-a-cell and not-a-row messages:** accept. The cell message names the row to give, which is what an agent needs. The generic `t[2]` in the not-a-row message is fine; see N2 for the edge cases.
2. **"would add 1 error to the file" / "would make 2 values an error and add 1 error to the file":** accept. It reads well and keeps §1.3's form when only values are involved. S1 is a bug in what gets counted, not in the wording.
3. **`delete --all` with no match: `deleted: []`, `written: false`:** accept for a file. Change it for `-`: the JSON must also carry `content` and `"stdout": true` (S3).
4. **CHANGELOG says ten tools:** accept. It is true at this phase's commit, and phase 4's plan already changes it to eleven (phase-04-fmt.md, its CHANGELOG entry and case 31).

## Resolution

Fix range `eceaa57..684a515` (8 commits on `a94ff88`), each from a reproducing test seen
failing first; the gate on every fix commit by `git rebase --exec` (see the phase file's
Handover).

- **B1** (`eceaa57`): the comparison finds errors with `check`'s walk (`ListErrors`): a
  value, cell or grid cell holding an error in a list counts, named by its path (`l[1]`,
  `t[2].b[1]`), rows followed through the edit. Tests: `edit::tests::
  a_list_that_comes_to_hold_an_error_is_new` (value and cell), `cli::
  add_refuses_a_row_that_makes_a_list_hold_an_error` (the review's `lh.vx`: exit 2,
  `affects: l[1]`, file unchanged).
- **S1** (`3fbaf30`): a static error is matched by code, name and line followed back
  through the edit (`LineMap::back`), never by message; so `--force` no longer reports a
  pre-existing one. SPEC §14.1 says so. Tests: `edit::tests::
  a_static_error_whose_lines_moved_is_not_new` (add and delete), `cli::
  an_error_the_file_had_does_not_refuse_an_edit_that_moves_its_lines` (the review's
  `rl3.vx`).
- **S2** (`19a76ce`): the shared `save` refuses text over 50 MB before writing:
  `` error[limit]: `m.vx` would be larger than 50 MB, the most vinex reads; nothing was
  written ``, exit 2, no position; covers `calc`, `set --write`, `add`, `delete`. SPEC
  §12.1 (request-level `limit` row), §14.6 (Size); CHANGELOG `### Fixed` for `set
  --write` and `calc`. Test: `cli::an_edit_that_would_make_the_file_too_large_is_refused`
  (`add`, `add --json`, `set --write`; a file 100 bytes under the limit, a 200-byte value).
- **S3** (`febaba1`): `delete - … --all --json` with no match gives `content` and
  `"stdout": true`, fields in the one-row case's order. Test: `cli::
  delete_from_stdin_matching_nothing_still_gives_the_document`.
- **S4** (`62820f5`): `delete` no longer parses the edited text: it evaluates the document
  as read with the rows removed (`Doc::remove_rows`: their cells, shapes, literal
  conventions and diagnostics go, the rows after move up, line numbers stay as read;
  positions kept for a refusal, moved forward for a written edit). Test: `edit::tests::
  removing_rows_from_a_parsed_file_is_parsing_it_without_them` (every value, cell and
  `check` diagnostic alike against parsing the edited text; seen failing with the
  conventions' re-keying or the diagnostics' removal broken). `delete 't[id == 999999]'`
  over 1,000,000 rows: 3.75–4.27 s against `get` 3.32–3.43 s, **1.13×–1.25×** (target
  ≤ 2×); peak RSS **1.46 GB** (was 1.63 GB; `get` 1.42 GB; default limit 2G). Release
  build, M1 Pro, load 8–12.
- **N1** (`f9996c5`): `delete`'s stale warnings name a cell of the edited table by its
  row after the deletion (SPEC §11.1). Test: `cli::
  a_stale_cell_after_a_deleted_row_is_named_by_its_row_after_the_edit` (the review's
  `ps2.vx`: line 23, `customers[1].mrr`).
- **N2** (`4a2ec99`): empty table "`e` has no rows" (`e[1]: `e` has no rows`; with `--all`
  nothing deleted, exit 0); empty target "the row is empty; name one, like `t[2]` or
  `t[name == "x"]`"; a column "`customers.mrr` is a column; name a row:
  `customers[2]`"; `add … since==d` hint "to write a formula, write `since= =d`". Tests:
  `cli::delete_says_a_table_has_no_rows`, `cli::
  delete_names_what_it_was_given_when_it_is_not_a_row`, `cli::
  add_hints_the_formula_for_a_doubled_equals`.
- **N3**: the 7-file commits (0715989, 31d4056) are recorded as a deviation in the
  Handover (not the type-change exception; the helpers could have been their own
  commits). README's "Implemented from the spec" names `explain`, `query`, `add`,
  `delete` (`684a515`; phase 4's plan touches only the tool list and "Not built yet").
  Fuzz crate check, found and not added to the gate (the coordinator's call): `cargo
  check --manifest-path fuzz/Cargo.toml --bins` works on the pinned stable toolchain (no
  nightly or cargo-fuzz needed): 5.8 s cold in its own target directory, 0.1–0.4 s warm
  plus re-checking `vinex` after a change; with the old `e.insert` restored it fails with
  the E0609 that broke CI's fuzz job.

## Fix re-review

- **Reviewer:** the same reviewer agent (Claude Opus 5.5), scoped re-review
- **Fix range:** eceaa57..684a515 (`git diff a94ff88..684a515`); Resolution and Handover in 7709db3
- **Date:** 2026-12-19
- **Method:** `cargo build`, then the original scenarios through the binary on scratch copies, plus regression scenarios for the three areas named. Heavy timings not repeated (S4's numbers are the author's).

### Original findings
- **B1: closed.** `lh.vx` `add t a=5` gives exit 2 with `affects: l[1]` and the file unchanged. `lh2.vx` `delete 't[1]'` is refused the same way. A cell list (`b = [10 / (SUM(t.a) - a - 3)]`, delete `t[1]`) is refused as `t[2].b[1]`, which is right: old row 3 becomes the error, and old row 2's existing error is not reported. The fix opens R1 below.
- **S1: closed.** `rl3.vx` `add t a=2` exits 0 and writes. `rl4.vx` `delete 't[1]' --json` gives `ok: true`, `errors: []`, `written: true`.
- **S2: closed.** Each was refused with exit 2, `` error[limit]: `x.vx` would be larger than 50 MB, the most vinex reads; nothing was written ``, and the file byte-identical:
  - `add` 949 bytes under the limit with a 1,000-character value (text and `--json`, `line`/`col` null);
  - `set --write` with the same value;
  - `calc` adding 30 annotations to a file 269 bytes under the limit.

  The `-` paths aren't covered (R2).
- **S3: closed.** `delete - 'customers[plan == "zz"]' --all --json` now has `content` and `"stdout": true`.
- **S4: closed on the author's numbers.** 1.13–1.25× `get`, 1.46 GB, from evaluating the read document minus the rows. Not re-timed. I looked for a case where `Doc::remove_rows` and a re-parse disagree in what `delete` reports and found none:
  - forced deletes on `team.vx` (`not-found` at 7:12 in the written file) and a Markdown block (`n.md:9:5`, right line);
  - a table with no separator, where the inserted separator keeps the remaining rows as read (`ns.vx:6:5`);
  - prev()/`ROW()`, units inferred across rows, decimal-comma cells, a pre-existing `rate-conflict`.

  The convention and invisible-character warnings are given once per column at the first cell. After deleting that cell's row, a re-parse would move the warning to the next such cell and the patched document drops it. `delete` never prints the edited file's warnings, so nobody sees the difference. The `too-many-rows` cut-off (10,000,000 rows) would also differ, but a file that size is near the 50 MB limit; I didn't test it.
- **N1: closed.** `ps2.vx` `delete 'customers[1]' --json` now gives `"line":23`, `"names":["customers[1].mrr"]`. `rename` matches the table name followed by `[`, so other tables and value names are left alone (`c` vs `customers` checked by reading the code).
- **N2: closed.** Wording verdicts:
  - `` `e` has no rows `` and `` e[1]: `e` has no rows ``: accept. `--all` on an empty table gives `deleted no rows of e`, exit 0, which is consistent.
  - `` the row is empty; name one, like `t[2]` or `t[name == "x"]` ``: accept.
  - `` `customers.mrr` is a column; name a row: `customers[2]` ``: accept.
  - `` hint: to write a formula, write `since= =d` ``: accept. It also matches `set`'s form.
- **N3: closed.** The 7-file commits are recorded as a deviation, the README names the four commands, and the fuzz-crate check was measured and left to the coordinator.

### New findings

**R1, should-fix (a regression from the B1 fix): an existing error that moves inside a list is reported as new, so harmless edits are refused.** List errors are keyed by value name and path (`l[3]`), and the path isn't followed through the edit. Every error a column list carries changes index when a row before it is deleted, or when an add changes a sorted order.

```
# vinex 0.1
table t
| a | b = 10 / (a - 3) |
| - | ---------------- |
| 1 | |
| 2 | |
| 3 | |
| 4 | |

l = t.b
```
`check` before: `affects: l[3], t[3].b`. `delete lp.vx 't[1]'` gives exit 2: `affects: l[2] (through t[2].b)`, `deleting this row from t would make 1 value an error`. The only error is the same `div-zero` in the same cell, now row 2, and the cell itself is correctly matched as not new. With `--force` it writes and exits 1. `add` too: with `top = (t sort by a desc).b` over rows `1` and `3`, `add t a=9` is refused (`affects: top[2] (through t[2].b)`), though `top[1]` held that error before.

Fix suggestion: an item error that comes through a cell (the `through t[k].c` chain `check` already finds) should be matched by that cell under `RowMap`, not by its index in the list. Or compare each value's list errors as a count per code and origin, not per path. Keep a test for both scenarios.

**R2, nit: the 50 MB check is only in `save`, so `-` still prints a document vinex can't read back.** `add - t a=<1,000 z> < h0.vx` (h0.vx 949 bytes under the limit) gives exit 0 and 52,428,856 bytes on stdout, which `vinex check -` then refuses as `limit`. `calc -` and `set - --write` take the same path. Either refuse there too, or say in SPEC §14.6 "Size" that `-` output is not bounded.

### Verdict
B1, S1–S4 and N1–N3 are closed. R1 (should-fix) needs a fix and a scoped re-check. R2 is a nit.

### Resolution (fix re-review)

- **R1:** fixed in `a9a7549`. An error a list holds is matched by the value or cell holding
  the list and by where the error comes from: the value or cell it passed through last,
  followed through the edit (`RowMap`), else its code and its line and column as read.
  Its position in the list no longer counts. The unit test
  `an_error_a_list_held_is_not_new_at_another_position` covers both scenarios: `l = t.b`
  then delete `t[1]`, and `top = (t sort by a desc).b` then add `a=9`. Each was seen
  failing with the old keying by path. Through the binary, both now exit 0 and write, and
  `add tp.vx t a=3` is still refused (`top[4] (through t[5].b)`). SPEC §14.1 "No new
  errors" says so.
- **R2:** fixed in `063a263` (cheap: one length check). The printed document is refused
  like the file write for `add -`, `delete -` (through the row-edit path), `set - --write`
  and `calc -`: `error[limit]`, exit 2, nothing on stdout. Test:
  `an_edit_that_would_print_a_document_too_large_is_refused`, made red by each command in
  turn. `delete -` only shrinks or repeats its input, so it cannot exceed the limit. SPEC
  §14.6 "Size" and the CHANGELOG entry say so.
