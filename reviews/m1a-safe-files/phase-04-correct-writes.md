# Phase 4: Correct writes

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), separate from the author
- **Commits:** ea62cdb..3ad770c (`git diff e253934..3ad770c`)
- **Date:** 2026-12-08

## Changes
- src/files.rs (modified): per-line endings, `apply` returns `Result` and refuses overlapping or out-of-range edits
- src/doc.rs (modified): row comments (`row_pipes`), `RowShape`, `RateDecl`/`Doc::rates`
- src/value.rs (modified): `text_cell` encoding, `is_control` public
- src/report.rs (modified): `cell_edit`, `complete_row`, short-row completion in `analyze`, warnings no longer hide cell errors
- src/main.rs (modified): `set` classification, duplicate targets, read-back, rate targeting, `error[internal]`
- src/eval.rs (modified): a plain-number formula cell takes its unit column's unit
- src/lexer.rs (modified): a string can't span lines
- src/ast.rs (modified): `Expr::names`
- fuzz/fuzz_targets/calc.rs, fuzz/Cargo.toml (new target)
- SPEC.md §4.4, §9.1–§9.4, §11.1, §14.1, §14.6; tests/cli.rs, tests/safety.rs

## Gates
- [x] test + clippy + fmt passed at 3ad770c (re-run by the reviewer)

## Checklist
- [x] Delivers what the phase file asks for (cases 26–34 reproduced by hand; S5 control-character case OK)
- [ ] TDD compliance: spot-checked only; the tests that exist assert exact text. Not verified commit by commit
- [ ] Matches SPEC.md: function names are case-insensitive (§4.3) but not to `set`'s classifier (S2); `internal` code is missing from §12.1 (S4)
- [ ] Edge cases: an invalid date or text in a typed column is shown differently in memory than in the file (S3); a `--rate` aimed at another currency is saved with a different value (B2)
- [x] Errors: right code, location and hint (except the misleading read-back message, S3)
- [ ] No panics on user input: the phase's own `calc` fuzz target hit a panic in 4 minutes (B1)

## What was tried (and held)

- `calc` round trip and idempotence on: short rows; rows with no closing pipe; row comments
  (`# note | see appendix`, `#todo`, `\t#\tx | y`, `# extra` after too many cells); escaped
  pipes; texts `a\|b`, `a\`, `-`, `1e3`, `$5`, `50%`, `1/3`, `-5`, `Jan 2026`, `TRUE`,
  `5 km`, `5 foo`, `#`, `x # y`, NBSP- or ZWSP-padded text, `[1, 2]`, `---`, `:-`; ESC and
  newline in computed text (`calc -` too); a Markdown file with CRLF endings. All read back
  the same, and a second `calc` changed nothing.
- Line endings: LF/CRLF mix, last line with no ending, last line ending in a lone `\r`,
  empty file (`# vinex 0.1\n`), file holding only `\r\n` (version line takes `\r\n`).
- `set --write`: literals (`12`, `"12"`, `-5`, `1,000`, `5 EUR`, `true`, `blank`, empty),
  `=` formulas with `|` and `# ` in strings, `#`/`|` injection (refused or encoded), names
  colliding with declared values and columns, duplicates by index, negative index and
  predicate, two writes in one short row (present cell and missing cell), Markdown CRLF,
  `--rate` in prose, skip and live blocks, duplicate `--rate`, reverse pair only.
- 30,000 short rows: `calc` 1.5 s (debug); `set --write` on the last row of 30,000: 0.6 s.
- Overlap check in `files::apply`: sorted by start, checking adjacent pairs is sufficient.

## Findings

### B1 (blocker): the `calc` fuzz target finds a panic in under 4 minutes; `sort by` and `MEDIAN` panic on mixed values

- **Where:** src/eval.rs:598 (`rows.sort_by`), src/functions.rs:445 (`MEDIAN`'s `nums.sort_by`).
  Both comparators return `Ordering::Equal` when `ops::compare` fails, so they don't define a
  total order, and Rust's sort panics ("user-provided comparison function does not correctly
  implement a total order"). The code is older than this phase, but the phase's fuzz target
  found it (`cargo +nightly fuzz run calc` from the existing corpus, crash after about 30k
  execs), and the phase plan says fuzz findings are fixed with regression tests. The phase
  file's "120 s and 180 s runs clean" doesn't hold up.
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | k |
  | - |
  ```
  then 40 rows alternating `x` and random numbers (`| x |`, `| 17 |`, `| 72 |`, `| x |`, …),
  then `s = t sort by k`. Running `vinex check` or `vinex calc` gives the panic message above
  and exit 2. Expected: a `type` error on `s` (text and number can't be compared), no panic.
  The same happens with `vinex eval 'MEDIAN(<40 values mixing km and USD>)'`.
- **Fix:** stop sorting as soon as a comparison fails. Either check that all keys are
  comparable before sorting (pairwise against the first non-blank, by type and dimension)
  and return the error, or give the comparator a total fallback order (by type, then by
  dimension) and return the first recorded error afterwards. Add both inputs as regression
  tests, and rerun the fuzz target for at least as long as the phase claims.

### B2 (blocker): `set --rate --write` saves a file whose values differ from what `set` reported; rates are never read back

- **Where:** src/main.rs, rate branch of `cmd_set` (match on `d.from == code` only), and
  the read-back loop, which checks only `targets` (rates aren't targets). This comes from
  deviation 7, matching `rate EUR` by its currency alone.
- **Scenario:**
  ```
  # vinex 0.1
  rate EUR = 1.10 USD
  y = 10 EUR to USD # => 11 USD
  ```
  `vinex set r.vx --rate 'EUR=0.9 GBP' --get y --write` prints `y = 11 USD`, exits 0 and
  saves `rate EUR = 0.9 GBP`. `vinex check r.vx` then gives
  `error[unit-mismatch]: no rate converts EUR to USD`. In memory the new rate was added next
  to EUR→USD, but in the file it replaced EUR→USD. The same happens with
  `--rate 'EUR=1.2 EUR'`: it is accepted, saved as `rate EUR = 1.2 EUR`, and `y` breaks.
  Expected: exit 2 and nothing written. Either refuse the change of target currency (the
  design's own example edits the `EUR`→`USD` pair), or make the in-memory change match the
  file. In both cases, refuse `FROM == TO`.
- **Fix:** match on the `(from, to)` pair. When `rate EUR` is declared with a different
  target, refuse: "`rate EUR` converts to USD (line 2); edit it by hand". Refuse a rate from
  a currency to itself. Make the read-back compare every value and cell of the document
  (in-memory overrides against the re-read file), not only the targets. That catches this
  class of bug, and any edit that changes bytes outside the target, by construction. Today
  the read-back can't see collateral damage at all.

### S1 (should-fix): the `calc` fuzz property compares display strings, and leaves `set` and Markdown untested

- **Where:** fuzz/fuzz_targets/calc.rs `observe` (uses `display`).
- **Scenario:** a regression that rewrote a `= 1/3` override cell (exact 1/3) as `0.33`
  would keep `display` at `0.33` before and after (both look the same), so the round-trip
  assertion would pass while the exact value changed. The target also only builds `.vx`
  units (`markdown = false`), and never runs `set`, which is the larger new write path.
- **Fix:** compare `to_json` (it carries the exact `fraction`) instead of `display`. Add a
  Markdown variant, or derive the mode from the first input byte. Consider a `set` round-trip
  target: pick a cell from the input, assign a fuzzed value, `--write`, and check every
  value against the in-memory result (see B2).

### S2 (should-fix): `set` doesn't recognise lowercase built-in function calls, so a formula is written as text

- **Where:** src/main.rs `names_known`, `vinex::functions::BUILTINS.contains(f)`. `BUILTINS`
  is upper case, but SPEC §4.3 says "Function names are case-insensitive (`SUM`, `sum` and
  `Sum` are the same)". §14.1 rule 3 says functions are declared names.
- **Scenario:** `vinex set s.vx 't[1].n=round(x / 3, 2)' --write` writes the text cell
  `round(x / 3, 2)` into the number column `n`, and `total = n * 2` becomes
  `!type`. `t[1].name=sum(t.n)`, `round(1.5)`, `max(x, 1)` and `today()` are also stored as
  text, while `SUM(t.n)` and `ROUND(1.5)` become `= …` formulas. Expected: `= round(x / 3, 2)`.
- **Fix:** compare case-insensitively (`BUILTINS.contains(&f.to_ascii_uppercase().as_str())`),
  and check the same for user functions (`doc.fns`) if those are case-insensitive. Add a
  `set` CLI test with a lowercase built-in.

### S3 (should-fix): text in a typed column isn't checked against the column in memory; `--write` then refuses with a misleading message

- **Where:** src/main.rs, the `(None, None)` text branch of the classifier pushes
  `Value::Text(typed)` without `apply_spec`. The file reader (`doc.rs` `data_cell`) does apply
  the column spec. A literal that fails (an invalid date) falls through to text as well.
- **Scenario:** `vinex set s.vx 't[1].d=2026-02-30'` (column `d: date`) prints
  `t[1].d = "2026-02-30"`, exit 0: a text value in a date column, no error. `check` on a file
  holding that cell gives `error[type]: 2026-02-30 is not a valid date (February 2026 has 28
  days)`. With `--write`, the read-back refuses, but the message is
  "`` `t[1].d` would not read back from the file as the value given; nothing was written ``",
  which doesn't tell the user what's wrong. `t[1].price=abc` (column `price: USD`) and
  `t[1].d=tomorrow` behave the same way.
- **Fix:** build the in-memory cell with the parser's own reader. Run the built cell text
  through the same `data_cell` path (with the column), so memory equals the file by
  construction and the real `type` message is reported. Then the read-back mismatch really
  is an internal bug.

### S4 (should-fix): the `internal` error code is emitted but not specified

- **Where:** src/main.rs `file_error` (`"internal"` code in text and JSON `errors[].code`);
  SPEC §12.1 lists request-level codes (`path` only) and doesn't mention `internal` anywhere.
- **Scenario:** an agent parsing `--json` from `calc`/`set` can receive
  `{"code":"internal", …}`, a code that SPEC §12.1 says doesn't exist. Deviation 2 notes it,
  but the spec wasn't updated, against the rule that behaviour changes update SPEC.md in the
  same phase.
- **Fix:** add `internal` to the request-level table in §12.1 ("a vinex bug caught before
  writing; exit 2; nothing written; please report").

### N1 (nit): a formula string with `\|` is double-escaped, so `set` refuses it

- **Where:** src/main.rs `shown = format!("= {}", f.replace('|', "\\|"))`.
- **Scenario:** `vinex set s.vx 't[1].name= ="a\|b"' --write`. In memory this is the text
  `a|b`, because `\|` is a string escape. The cell would be written `= "a\\|b"`, which reads
  as `a\|b`, so the read-back refuses: "would not read back". Nothing is corrupted, but a
  valid formula is refused.
- **Fix:** escape only a `|` that isn't already preceded by a `\` that the lexer consumes as
  an escape, or re-render the formula from its parsed string literals.

### N2 (nit): with `--write`, a control character in `--rate` gets the line-break message

- **Where:** src/main.rs rate loop, `value.chars().any(is_control)` →
  "the value must be a single line".
- **Scenario:** `--rate $'EUR=1.1\x1b USD' --write` → "the value must be a single line".
  Value assignments say "the value must not contain control characters". Expected: the same
  message for the same condition.

### N3 (nit): duplicate targets are only refused with `--write`

- **Where:** src/main.rs (`if write && targets…`). Documented in SPEC §14.1, but not listed
  among the phase's deviations.
- **Scenario:** `vinex set s.vx 't[1].n=5' 't[1].n=6'` (no `--write`) exits 0 and prints
  `t[1].n = 6 (was 1)` twice: an ambiguous what-if that an agent may misread. Suggest
  refusing it regardless of `--write`: it costs nothing and gives one rule.

### N4 (nit): rule 3 silently turns ordinary text into formulas, including formulas that error

- **Where:** src/main.rs classifier (per signed-off design §1.7/§1.8, SPEC §14.1).
- **Scenario:** `t[1].name=not x` writes `= not x`, which is `!type` (exit 0, "saved").
  `t[1].name=1-2` writes `= 1-2` (−1). `t[1].name=price` in a table that has a `price`
  column writes `= price` (the row's price), not the text. The design allows all of this, but
  an agent typing a product code or a status word gets a formula.
- **Suggestion:** only take rule 3 when the expression evaluates without error, otherwise
  fall through to text. Have the human output say "written as a formula `= …`" so the
  conversion is visible.

### N5 (nit): U+2028/U+2029 in computed text are written raw

- **Where:** src/value.rs `is_control` doesn't include U+2028/U+2029.
- **Scenario:** computed text `"\u{2028}"` is written as a quoted cell holding a raw LINE
  SEPARATOR. vinex reads it back fine, but many editors and Markdown renderers show a line
  break, so the row looks split. Consider escaping them as `\u{2028}` like the bidi controls.

## Views on the user-visible deviations

- **3. A plain-number formula takes the column's unit:** sensible and matches spreadsheet
  intuition. Note that in a `%` column `= 4` is `400%`, while a bare `4` is `4%` (as in
  Excel). This is documented in §9.2 and fine.
- **4. A string can't span lines:** right call. It closes a real `calc` corruption, and the
  hint is good.
- **5. `get` table output uses the cell encoding:** consistent with the file format. Fine.
- **6. An empty value writes a blank cell; missing computed cells are filled; "same cell"
  message:** fine. Filling computed cells with post-assignment values matches what `calc`
  would write.
- **7. `--rate` matched by currency alone:** not acceptable as is. It causes B2. Match the
  pair, or refuse a change of target currency.
- **8. Control-character refusal and the general read-back:** good safety net. The read-back
  should cover all values, not only the targets (B2), and its message hides real type errors
  (S3).
- **9. A short-row warning no longer hides cell errors:** correct fix.
- **10. Fuzz errors compared without the column:** reasonable. Values should still be
  compared exactly (S1).
- **2. `error[internal]`:** reasonable, but it must be in SPEC §12.1 (S4).

**CHANGES REQUESTED**

## Resolution

- **B1** fixed in 2f4cd41: `ops::sort_keys` converts every key to one unit and checks it before sorting; `sort by` and `MEDIAN` (the only fallible sorts) return the first comparison error. Regression test `sorting_values_that_cannot_be_compared_is_an_error_not_a_crash` (both inputs). After the fuzz fixes below, `calc` ran 331 s (103,654 execs) clean; the earlier "120 s / 180 s clean" runs predate the stronger property and were simply lucky.
- **B2** fixed in a8bd16a: `--rate` matches `(from, to)`; `rate EUR` to another currency → "`rate EUR` converts to USD (line 2); edit it by hand"; a rate to itself is refused with or without `--write`; the read-back (`read_back`, unit-tested) compares every value and cell and refuses new static errors. Tests `set_rate_targets_the_declared_pair`, `the_read_back_refuses_any_value_that_changed_besides_the_targets`.
- **S1** fixed in ebafc32: values compared as JSON (exact fraction); the first byte picks `.vx` or Markdown and every unit is checked; `set` fuzzing recorded as not done in `fuzz/KNOWN.md`.
- **S2** fixed in f397202: built-ins matched case-insensitively (user functions stay exact, as in eval). Test `set_recognises_built_in_functions_in_any_case`.
- **S3** fixed in c50bd7b: the in-memory cell is built by `doc::literal_cell` (the reader's own path) from the written text, so `2026-02-30` in a date column or `abc` in a USD column is the real `type` error with and without `--write`. Test `set_reports_a_typed_column_error_with_and_without_write`.
- **S4** fixed in 1ba9a70: `internal` added to §12.1's request-level codes.
- **N1** fixed in bd65e8d: only unescaped `|` in a formula is escaped. Test `set_writes_a_formula_with_an_escaped_pipe_as_typed`.
- **N2** fixed in 698210f: a control character in a `--rate` value gets "the value must not contain control characters".
- **N3** fixed in 698210f: duplicate targets and duplicate `--rate` are refused with or without `--write`; SPEC §14.1 updated. Test `set_refuses_duplicate_targets_even_without_write`.
- **N4** not changed: rule 3 is the signed-off design (§1.7/§1.8, SPEC §14.1); making it depend on evaluation success would be a user-visible deviation. Left for the human at PR review.
- **N5** fixed in 9fba545: U+2028/U+2029 are escaped like the other controls (cells, diagnostics); SPEC §14.6 updated, the old test that asserted U+2029 stays raw was changed.

## Fix re-review (2026-12-08)

Scope: `git diff 3ad770c..5dec0a7`, the fixes only, plus regressions in the changed lines.
Same reviewer; built at 5dec0a7 and ran each original scenario again.

| Finding | Status | Evidence |
|---------|--------|----------|
| B1 sort/MEDIAN panic | Fixed | The 40-row `sort by` file and the original fuzz crash input give `error[type]` (exit 1), no panic. The `MEDIAN` of km and USD gives `error[unit-mismatch]: cannot compare km with USD`. Mixed length units with blanks still sort (`sort by k desc` → `1 km` first). Text order is the same as at 3ad770c (`["A", "B", "a", "b"]`, checked against a 3ad770c build). `calc` fuzz for 121 s (45,121 runs, starting from the old corpus): no crash. |
| B2 `--rate` write diverges | Fixed | `EUR=0.9 GBP --write` → "`rate EUR` converts to USD (line 2); edit it by hand", exit 2, file unchanged. `EUR=1.2 EUR` → "a rate converts one currency to another", exit 2 with or without `--write`. `EUR=1.2 USD` still writes, and Markdown still edits only the live block. With both directions declared, `--rate 'USD=0.9 EUR' --write` is now refused by the full read-back ("writing would also change `y` (11.11 USD → 12.50 USD)"), so it is safe. |
| S1 fuzz property | Fixed | Values are compared as JSON, the first byte picks `.vx` or Markdown, and the missing `set` fuzzing is recorded in `fuzz/KNOWN.md`. |
| S2 lowercase built-ins | Fixed | `t[1].n=round(x / 3, 2)` → `= round(x / 3, 2)` (0.67), and `sum(t.n)` → `= sum(t.n)`. `Today()` stays text, which is correct: `TODAY()` isn't available. |
| S3 typed column in memory | Fixed | `t[1].d=2026-02-30` and `t[1].price=abc` now show the real `type` error with and without `--write`. With `--write` the cell is saved and `set` exits 1. That is consistent with other error values `set` writes (`x=x`, `5 EUR` in a USD column), and the in-memory result now matches the file. |
| S4 `internal` code | Fixed | SPEC §12.1 request-level table has the `internal` row. |
| N1 formula `\|` | Fixed | `="a\|b"` is written as typed and reads back as `a\|b`. `="a\\|b"` → `= "a\\\|b"` reads back as `a\\|b` (the text has a backslash), and `concat("a\|b", "c")` is unchanged. |
| N2 rate control-char message | Fixed | "the value must not contain control characters". |
| N3 duplicates without `--write` | Fixed | A cell, a value or a `--rate` given twice → exit 2 without `--write`. |
| N4 rule 3 | Left for human (fair) | It is the signed-off rule 3 (design §1.7/§1.8, SPEC §14.1). Changing it is a user-visible deviation that needs the human's sign-off, so deferring it to the PR review is the right call. |
| N5 U+2028/U+2029 | Fixed | Computed `"a\u{2028}b"` is written as the escape, reads back the same, and a second `calc` makes no edits. |

New observations (nits, not blocking):
- **Read-back cost.** `read_back` evaluates every value and cell again. `set --write` on a
  30,000-row table with two computed columns takes 4.4 s in debug (60,000 rows: 8.7 s;
  `calc` on the 30,000-row file: 0.8 s), against 0.6 s before on a smaller test file. It is
  linear, not quadratic, so it's acceptable. Worth a release-build check in the performance
  job.
- **Grids aren't read back.** `read_back` compares values and table cells but not grid
  cells. Today no `set` edit touches a grid, so there is no failing scenario. Noted for when
  grids become targets.

**Verdict: APPROVE.** All blockers and should-fix items are resolved, and the changed lines
show no regression.
