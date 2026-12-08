# Prototype audit — area A: syntax and file structure

- **Scope:** `src/lexer.rs`, `src/parser.rs`, `src/ast.rs`, `src/doc.rs`, `src/files.rs`,
  `src/util.rs`, plus the write-back paths that use their byte ranges (`src/report.rs`
  `analyze`/`annotate`, `src/main.rs` `set --write`). SPEC §4, §6, §7.1–7.4, §9.1–9.4, §10.1,
  §11.1, §14.5, Appendix A.
- **Method:** read spec and code side by side; every finding below was reproduced with
  `target/debug/vinex` (debug build of `chore/prototype-audit` @ 941c108) on files under
  `/tmp/vx-audit-a/`. Nothing in the repository was modified.
- **Excluded (already known):** deep-nesting aborts, BOM rejection, confusables/bidi,
  `calc`/`check` on non-vinex files, symlinks and non-atomic writes, `import`, `A:A`/`1:1`.

## Summary

| Severity | Count |
|----------|-------|
| blocker | 10 |
| should-fix | 20 |
| nit | 14 |
| **total** | **44** |

Most serious:
- **A1** a 10-byte literal (`x = 1e999999`) hangs the parser on every command.
- **A2** `unit z = 0 m` and `rate EUR = 0 USD` are accepted, and any conversion through them
  panics.
- **A3, A4** typed table columns compute wrong values: `25 bp` in a `%` column is 0.0025%,
  `2 dozen` in a `dozen` column is 288, and `5` in a `‰` column is 5%.
- **A5–A7, A9, A10** `calc` and `set --write` corrupt files: short table rows get cells
  without pipes, in the wrong order and inside the row comment; raw newlines break tables;
  computed text that starts with `=` is read back as an override; `|` from `set` breaks
  tables; `--rate` edits a line inside a `skip` block.
- **A8** Markdown fence matching isn't CommonMark. Code inside a ```` ```` ```` fence is
  evaluated and annotated, and one inline ```` ```vinex``` ```` in prose silently turns off
  every later block (`check` reports ok).

---

## Blockers

### A1 — Large exponent literal hangs the parser
- **Severity:** blocker (hang on any input)
- **Where:** `src/num.rs:32-51` (`parse_decimal`, called from `src/parser.rs:603`); SPEC §4.4, §8.1
- **Scenario:** `big.vx`:
  ```
  # vinex 0.1
  x = 1e999999
  y = 1
  ```
  `vinex get big.vx y` → no output after 30 s (killed). `1e99999` takes 3.1 s and `1e9999`
  0.04 s, so the cost grows with the exponent's value, not the file size. The same applies to
  data cells and `eval`. `1e999999999999` also hangs.
  **Expected:** a bounded-time result, either an inexact decimal (§8.1: past 1,000 digits the
  value becomes a 34-digit decimal) or a `limit` error. Never a hang.
- **Suggested milestone:** M1 (parser limits, lexer and parser fuzz targets); the inexact
  representation itself is M8.

### A2 — Zero-factor `unit`/`rate` declarations crash on conversion
- **Severity:** blocker (panic)
- **Where:** `src/doc.rs:494-554` (`unit_or_rate`), `src/units.rs:351` (`define`), `src/units.rs:385` (`add_rate`); SPEC §6.3, §8.5
- **Scenario:**
  ```
  # vinex 0.1
  unit z = 0 m
  a = 5 m to z
  ```
  `vinex check` → `thread '<unnamed>' panicked at num-rational…/lib.rs:137:13: denominator == 0`, exit 2.
  `rate EUR = 0 USD` with `b = 5 USD to EUR` panics the same way.
  **Expected:** the declaration is rejected (`parse`, or a dedicated code such as `domain`):
  a unit's or rate's factor must be positive. (`unit z = -2 m` is rejected, but only by
  accident: `-2 m` parses as `Neg`, not `Num`.)
- **Suggested milestone:** M1 (no process abort on any input).

### A3 — Typed columns double-scale dimensionless units (`bp`, custom scales)
- **Severity:** blocker (wrong results)
- **Where:** `src/doc.rs:324-334` (`apply_spec`); SPEC §9.2, §9.3
- **Cause:** literals are normalised when parsed (`25 bp` → `0.0025`, no unit), so
  `apply_spec` treats them as **bare** numbers and applies the column's unit again.
- **Scenario:**
  ```
  # vinex 0.1
  unit dozen = 12
  table t
  | qty: dozen | spread: bp | r: %  |
  | ---------- | ---------- | ----- |
  | 2 dozen    | 25 bp      | 25 bp |
  ```
  `vinex eval 't[1].qty' --file f.vx` → `288` (expected `24`);
  `t[1].spread` → `0.00000025` (expected `0.0025`);
  `t[1].r` → `0%`, exact value `0.000025` (expected `0.25%` = `0.0025`).
  `check` reports nothing.
- **Suggested milestone:** M3.

### A4 — `‰` column header behaves as `%`
- **Severity:** blocker (wrong results)
- **Where:** `src/parser.rs:320-329` (`parse_unit_target` returns only `pct: bool`, so per mille
  is lost), `src/doc.rs:326-328` (always divides by 100); SPEC §9.2, Appendix A `percent_unit`
- **Scenario:**
  ```
  table t
  | pm: ‰ |
  | ----- |
  | 5     |
  ```
  `t[1].pm` → `5%` (0.05). **Expected:** 5‰ = 0.005. Related: `0.005 to ‰` displays `0.5%`.
- **Suggested milestone:** M3.

### A5 — `calc` corrupts short table rows
- **Severity:** blocker (corrupted file)
- **Where:** `src/doc.rs:990-993` (a missing cell gets the empty range `(len, len)`),
  `src/report.rs:146-152` (edits for every missing computed cell), `src/files.rs:151-158`
  (edits at the same position are applied in unspecified order, with no pipes added); SPEC §9.1, §14.6
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | a | b = a * 2 | c = a * 3 |
  | - | --------- | --------- |
  | 1 |
  | 2 |  # note
  | 3 | 6
  ```
  `vinex calc` rewrites the rows as:
  ```
  | 1 | 3  2 
  | 2 |  # note 6  4 
  | 3 | 6 9 
  ```
  Values are written without pipes and in reverse column order (`3  2` = c then b), and the
  row comment is edited. On the next `check`, `| 1 | 3  2` reads as b=`3  2`, and running
  `calc` again changes the rows further.
  **Expected:** either write the missing cells with pipes before any comment (as `fmt` would),
  or leave short rows alone and warn. Never write outside a cell's pipes.
- **Suggested milestone:** M1 (`calc` write-back fuzz target).

### A6 — `calc` writes raw newlines into computed table cells
- **Severity:** blocker (corrupted file)
- **Where:** `src/value.rs:244-250` (`display_cell` escapes `|` but not `\n`, `\r` or other
  control characters), written by `src/report.rs:146-152`; SPEC §9.1, §11.1
- **Scenario:**
  ```
  # vinex 0.1
  table t
  | k | s = k & "\n\|x" |
  | - | - |
  | 1 |   |
  ```
  `vinex calc` → the row becomes two physical lines, `| 1 | 1` and `\|x |`; the next `check`
  gives `unexpected character '\'` and `table row without a 'table name' line`.
  (Value annotations are fine: they use `display`, which quotes and escapes.)
- **Suggested milestone:** M1 (output sanitising and the `calc` fuzz target).

### A7 — Computed text beginning with `=` turns into an override after `calc`
- **Severity:** blocker (silent wrong results after a write)
- **Where:** `src/value.rs:246` (text written unquoted), `src/doc.rs:1077-1084` (a cell starting
  with `=` is a formula); SPEC §9.4
- **Scenario:**
  ```
  table t
  | k | s = "=" & (k * 100) |
  | - | ------------------- |
  | 1 |                     |
  ```
  `vinex calc` writes `=100`. Change `k` to `7`, then `vinex eval 't.s'` → `[100, 200]`:
  numbers, now per-row overrides. **Expected:** `["=700", "=200"]`. `calc --check` exits 0.
- **Suggested milestone:** M3 + spec change (§9.4: how output text that starts with `=` is
  written, e.g. quoted).

### A8 — Markdown fence matching isn't CommonMark: wrong blocks evaluated, real blocks skipped
- **Severity:** blocker (writes inside non-vinex content; `check` passes files with errors)
- **Where:** `src/files.rs:92-129` (any line starting with ```` ``` ```` opens or closes a fence;
  fence length, the backticks-in-info rule and the no-info closing rule are ignored); SPEC §14.5
- **Scenario 1** (documentation showing a vinex block):
  `````
  ````markdown
  ```
  ```vinex
  example = 1 / 0
  ```
  ````
  `````
  `vinex calc fence4.md` → `example = 1 / 0  # => !div-zero` is written **inside the
  four-backtick block**, which §14.5 says must stay byte-for-byte untouched.
- **Scenario 2** (an inline code span at the start of a prose line):
  ````
  ```vinex``` blocks are evaluated by the tool.

  ```vinex
  bad = 1 / 0
  ```

  ```vinex
  also_bad = 1 / 0
  ```
  ````
  `vinex check inline.md` → `inline.md: ok`, exit 0. Both real blocks are skipped: the first
  line opens a fence, and every later fence pairs up wrong.
  **Expected:** CommonMark fences. The closing fence uses the same character, is at least as
  long, has no info string, and is indented at most 3 spaces; a backtick info string may not
  contain backticks.
- **Suggested milestone:** M1 (Markdown block extraction fuzz target).

### A9 — `set --write` writes `|` and newlines into table cells unescaped
- **Severity:** blocker (corrupted file)
- **Where:** `src/main.rs:458-472` (overlaps the CLI area; reported because it uses the table
  cell byte ranges from `doc.rs`); SPEC §9.1
- **Scenario:**
  ```
  table t
  | nome | n |
  | ---- | - |
  | x    | 1 |
  ```
  `vinex set f.vx 't[1].nome=a|b' --write` → prints `t[1].nome = "a|b"` and saves
  `| a|b  | 1 |`. The next `check` fails with `row has more cells than the header`.
  **Expected:** write `a\|b` (and refuse or escape newlines).
- **Suggested milestone:** M1.

### A10 — `set --rate … --write` edits the first `rate` line anywhere, including `skip` blocks
- **Severity:** blocker (wrong line written; the evaluated rate is unchanged)
- **Where:** `src/main.rs:489-506` (searches every line of the file, not the declarations of the
  evaluated namespace); SPEC §14.5
- **Scenario:** `rate.md` contains a ```` ```vinex skip ```` block with
  `rate EUR = 9.99 USD   # deliberately wrong example`, then a ```` ```vinex ```` block with
  `rate EUR = 1.08 USD` and `p = 10 EUR to USD`.
  `vinex set rate.md --rate 'EUR=1.10 USD' --get p --write` → prints `p = 11 USD`, saves,
  and the diff shows only the **skip** block changed (`9.99` → `1.10`). The real rate is still
  1.08. The same happens with an indented continuation line or a prose line starting with
  `rate `.
  **Expected:** edit the `rate` declaration that the parser recorded (store its line, as
  `ValueDecl.rhs` does).
- **Suggested milestone:** M1.

---

## Should-fix

### A11 — Invalid dates silently become subtraction; signed fields become dates
- **Severity:** should-fix
- **Where:** `src/lexer.rs:51-68`, `src/dates.rs:45-57`; SPEC §4.4 ("`YYYY-MM-DD` with no
  spaces is always a date token")
- **Scenario:** `vinex eval '2026-02-30'` → `1,994`; `2026-13-01` → `2,012`.
  In the other direction, `vinex eval '2026-+1-+7'` → `2026-01-07`, because `parse::<i64>`
  accepts `+1`. In a `date` column, `2026-02-30` gives "found text" rather than "invalid date".
  **Expected:** a date-shaped token that isn't a valid date is a `parse` error ("2026-02-30
  is not a valid date"); `2026-+1-+7` is 2018.
- **Suggested milestone:** M3.

### A12 — `sort by` / `select` lists swallow later function arguments
- **Severity:** should-fix (silent wrong result in one case)
- **Where:** `src/parser.rs:175-204`; SPEC §9.6, Appendix A `table_expr` (the grammar itself is
  ambiguous inside `args`)
- **Scenario:**
  ```
  table t
  | a | b |
  | - | - |
  | 3 | 1 |
  n = 2
  y = ROWS(t sort by a desc, n)
  z = IF(true, t select a, b)
  ```
  `y` → `error[ref]: no column 'n'` (`n` was taken as a sort key).
  `z` → a table with columns `a` **and** `b`, with no error (`b` was taken as a select column,
  and `IF` got two arguments). **Expected:** `z` is `t select a`.
- **Suggested milestone:** spec change (e.g. table operators inside arguments need
  parentheses, or `,` after `sort by`/`select` isn't allowed in argument lists), then M3.

### A13 — `: text` columns don't make cells text
- **Severity:** should-fix (data loss: leading zeros)
- **Where:** `src/doc.rs:366-368` (the comment says "anything typed into a text column is text",
  but the parsed number or boolean is returned unchanged); SPEC §9.2, §9.3
- **Scenario:**
  ```
  table t
  | zip: text |
  | --------- |
  | 02134     |
  | true      |
  ```
  `t[1].zip` → `2,134` (number); `ISTEXT(t[1].zip)` → `false`; `t[2].zip` → `true` (bool).
  **Expected:** `"02134"` and `"true"` (the raw cell text), or a `type` error as §9.3 says
  for typed columns.
- **Suggested milestone:** M3.

### A14 — Data cells accept parenthesised literals: accounting negatives read as positive
- **Severity:** should-fix (wrong sign)
- **Where:** `src/doc.rs:274-281` (`parse_data_literal` runs the full expression parser and
  accepts any `is_literal()` result, so parentheses disappear); SPEC §9.3
- **Scenario:** a `amt: USD` column with the cell `(500)` → `500 USD`. In accounting notation
  `(500)` is −500. `(1,000)` becomes text, so the behaviour isn't even consistent.
  **Expected:** a data cell is a literal, not an expression; `(500)` is a `type` error in a
  USD column (or text in an untyped one).
- **Suggested milestone:** M3.

### A15 — Unknown pragma versions accepted; a pragma on line 2 gets duplicated
- **Severity:** should-fix
- **Where:** `src/doc.rs:190-197` (`is_pragma` accepts any digits and dots), `src/doc.rs:621`;
  SPEC §4.1, roadmap §2 ("tools evaluate each file by its pragma or refuse it")
- **Scenario:** `# vinex 9.9` / `x = 1 + 1` → `check`: `ok`, exit 0, no warning.
  `# My model` / `# vinex 0.1` / `x = 1 + 1` → `calc` warns "missing version line" and
  inserts a second `# vinex 0.1` above the existing one.
  `# vinex 0..1.` is also accepted.
  **Expected:** an unsupported version is a clear error; a pragma that isn't on line 1 gets a
  warning ("move it to the first line"), not a duplicate.
- **Suggested milestone:** M3 (the contract is frozen at M12, but refusing unknown versions
  must exist before then).

### A16 — Unknown fence attributes are silently skipped
- **Severity:** should-fix
- **Where:** `src/files.rs:123`; SPEC §14.5
- **Scenario:** ```` ```vinex isolate ```` (typo) containing `x = 1 +` → `check`: `ok`.
  `vinex isolated extra` is skipped the same way.
  **Expected:** warn about an unknown `vinex` fence attribute (or treat it as an error).
- **Suggested milestone:** M1 (with the Markdown work).

### A17 — An unclosed `(` or `[` swallows the rest of the file with a misleading error
- **Severity:** should-fix
- **Where:** `src/doc.rs:675-696` (`continuation`); SPEC §4.5
- **Scenario:**
  ```
  # vinex 0.1
  a = SUM(1, 2

  b = 10
  c = b * 2
  ```
  `check` → `4:1: error[unknown-unit]: unknown unit 'b'`; `get c` →
  `unknown name 'c' … did you mean 'a'?`. `b` and `c` no longer exist, and nothing mentions
  the unclosed `(` on line 2. Headings (`## X`) inside an open bracket are swallowed too.
  **Expected:** stop at a blank line followed by a column-0 declaration (`name =`, `table`, …)
  or a heading, and report "unclosed `(` opened at 2:8".
- **Suggested milestone:** M3.

### A18 — Some stale annotations are never detected or fixed
- **Severity:** should-fix
- **Where:** `src/report.rs:126` (literals skipped entirely), `src/doc.rs:717` (only the last
  line of a declaration is examined); SPEC §11.1 ("any annotation differs from the current value")
- **Scenario:**
  ```
  # vinex 0.1
  x = 1 +  # => 99
      2
  lit = 5  # => 4
  ```
  `check` → `ok`; `calc` adds `# => 3` on line 3 and leaves both `# => 99` and `# => 4`;
  `calc --check` → exit 0.
  **Expected:** a stale-annotation warning for both, and `calc` removes or updates them.
- **Suggested milestone:** M3.

### A19 — `calc` truncates user comments that mention `# =>`
- **Severity:** should-fix (user text deleted)
- **Where:** `src/doc.rs:219` (the first `# =>` anywhere in the comment); SPEC §4.2, §11.1
- **Scenario:** `x = 1 + 1  # TODO: confirm with finance; syntax is "# => value" here` →
  `calc` → `x = 1 + 1  # TODO: confirm with finance; syntax is "# => 2`.
  **Expected:** only a trailing annotation is replaced (the **last** `# =>`, or one preceded by
  whitespace that ends the line).
- **Suggested milestone:** spec change (define exactly which `# =>` is the annotation), then M3.

### A20 — One CRLF line makes every write convert the whole file to CRLF
- **Severity:** should-fix
- **Where:** `src/files.rs:43` (`crlf = text.contains("\r\n")`), `src/files.rs:164`; SPEC §14.6
  ("change only the lines they target"), §14.5 (Markdown outside blocks untouched)
- **Scenario:** a file with LF on lines 1–2 and CRLF on line 3 → `calc` → `od -c` shows `\r\n`
  on **every** line, including the untouched lines 1–2.
  **Expected:** keep each line's own ending (store it per line).
- **Suggested milestone:** M1.

### A21 — Table and grid names aren't checked against identifier rules
- **Severity:** should-fix
- **Where:** `src/doc.rs:876`, `src/doc.rs:1109` (the name is `split_whitespace()[1]`, while
  detection only checked that the second **token** is an identifier); SPEC §4.3, §6
- **Scenario:**
  ```
  table sales-2026
  | a |
  | 1 |
  grid g(1)
    A1: 5
  n = ROWS(sales)
  ```
  `check` reports only `unknown name 'sales'`. Tables named `sales-2026` and a grid named
  `g(1)` exist but can never be referenced, and no diagnostic says so.
  **Expected:** `parse` error "`sales-2026` is not a valid name".
- **Suggested milestone:** M3.

### A22 — Function declarations: missing commas, duplicate parameters, built-in shadowing
- **Severity:** should-fix
- **Where:** `src/doc.rs:828-846` (parameter loop), `src/doc.rs:556-584` (`claim_name` ignores
  built-ins); SPEC §6.2, §4.3, Appendix A `fn_decl`
- **Scenario:**
  ```
  fn f(a a) = a * 10
  fn g(x y) = x - y
  fn SUM(x) = 42
  r1 = f(1, 2)
  r3 = SUM(1, 2)
  r4 = sum(1)
  ```
  `check` reports only `r3: 'SUM' takes 1 argument(s), got 2`. `r1` → `20` (a duplicate
  parameter: the second binding wins), `g(5, 3)` → `2` (no comma needed), `r4` → `1` (the
  built-in, because built-in names are case-insensitive and user functions aren't).
  `fn h(true) = 1` is also accepted.
  **Expected:** parse errors for a missing comma, a duplicate parameter and a reserved-word
  parameter; `duplicate-name` (or a clear rule in the spec) when a user function collides with
  a built-in, compared case-insensitively.
- **Suggested milestone:** M3 + spec change (built-in shadowing).

### A23 — No warning for names that differ only by case
- **Severity:** should-fix (spec feature missing)
- **Where:** no implementation (`src/doc.rs` `claim_name`); SPEC §4.3
- **Scenario:** `price = 1` / `Price = 2` → `check`: `ok`, no warning.
- **Suggested milestone:** M2 (alongside the confusable-name warnings).

### A24 — Errors in table cells point at column 1 and hide other errors on the same row
- **Severity:** should-fix (errors hidden)
- **Where:** `apply_spec` errors have no origin (`src/doc.rs:338-373`), so `src/report.rs:36-71`
  falls back to `(cell.line, 0)` and merges by `(line, col, code)`; SPEC §12.3, §9.3
- **Scenario:**
  ```
  table t
  | price: USD | since: date |
  | ---------- | ----------- |
  | 5 EUR      | soon        |
  ```
  `check` → one error, `5:1: error[type]: column 'price' holds USD, not EUR`, with
  `affects: t[1].price, t[1].since`. The `since` error ("holds date values, found text") is
  never shown, and the caret is under the leading `|`. JSON: `"col":1`, one entry.
  **Expected:** one error per cell, located at the cell (the `Cell.start` range already exists).
- **Suggested milestone:** M3.

### A25 — Broken message for percent-unit columns; `4%` rejected in a `%/month` column
- **Severity:** should-fix
- **Where:** `src/doc.rs:335-346`; SPEC §9.2
- **Scenario:** a `churn: %/month` column with the cell `4%` →
  `error[type]: column 'churn' holds /month, not ` (the `%` is missing and the message
  stops after "not"). Writing `4%` in a percent-per-month column is natural (§9.2 example).
  **Expected:** a readable message (`holds %/month, found %`), and probably accept `4%` as
  4%/month, as a bare `4` is.
- **Suggested milestone:** M3.

### A26 — Header row without a trailing pipe loses its last column
- **Severity:** should-fix
- **Where:** `src/doc.rs:916-923` (columns come only from pairs of pipes; data rows have a
  fallback, the header doesn't); SPEC §9.1 (GitHub-flavoured tables allow omitting the
  outer pipes)
- **Scenario:**
  ```
  table u
  | a | b
  | 1 | 2
  ```
  → table `u` has one column `a`; the data row errors with `row has more cells than the header`,
  which is misleading because the header visibly has two.
  **Expected:** treat the header like data rows (or give a specific error: "header row must
  end with `|`").
- **Suggested milestone:** M3.

### A27 — One expression can continue across two separate Markdown blocks
- **Severity:** should-fix
- **Where:** `src/files.rs:109-117` (blocks are joined with a blank line),
  `src/doc.rs:682-686` (blank lines are skipped while brackets are open); SPEC §14.5
- **Scenario:**
  ````
  ```vinex
  a = SUM(1,
  ```

  Some prose in between.

  ```vinex
  2)
  b = a * 2
  ```
  ````
  `check` → `ok`; `get b` → `6`. Each block is a broken fragment on GitHub.
  **Expected:** each fenced block is a syntactic unit; an open bracket at the end of a block
  is an error.
- **Suggested milestone:** M1 (Markdown extraction) or M3.

### A28 — Identifier characters don't match XID_Start/XID_Continue
- **Severity:** should-fix
- **Where:** `src/lexer.rs:116-134`, `src/util.rs:63-70` (use `is_alphabetic`/`is_alphanumeric`);
  SPEC §4.3
- **Scenario:** `preço = 5` written in NFD form (`c` + U+0327) →
  `error[parse]: unexpected character '̧'`, although combining marks are XID_Continue.
  `x² = 4`, `y = x² + 1` → `5`, although `²` isn't XID_Continue.
  (NFC and NFD spellings of the same name are also distinct identifiers; decide whether to
  normalise.)
- **Suggested milestone:** M2.

### A29 — Lex errors inside multi-line `fn` bodies are reported at the wrong line and column
- **Severity:** should-fix
- **Where:** `src/doc.rs:802` (`e.pos` is an offset into the joined text, but it's used as a
  column of the first line)
- **Scenario:**
  ```
  fn f(a) =
      a + 1 €
  ```
  → `fnlex.vx:2:10: error[parse]: unexpected '€'`, with the caret after `=` on line 2.
  **Expected:** `3:11`. (`value()` gets this right through `diag_from`.)
- **Suggested milestone:** M3.

### A30 — `$5` gets "expected a name after `$`" instead of the currency-symbol message
- **Severity:** should-fix (the most common currency mistake gets the least helpful error)
- **Where:** `src/lexer.rs:116-128` (the `$name` branch runs before the currency message at
  `:207`, which `$` can never reach); SPEC §4.4
- **Scenario:** `vinex eval '$5'`, `'5 $'`, `'R$ 5'` → `error[parse]: expected a name after '$'`.
  `£5` gets the helpful message; `¥5` gets "unexpected character".
  **Expected:** "currency symbols are not supported, use ISO codes such as USD" for `$`
  followed by a digit, space or end, and for `¥`, `₹` and similar.
- **Suggested milestone:** M3.

---

## Nits

### A31 — String escapes are not restricted to the spec's list
- **Where:** `src/lexer.rs:164-176`; SPEC §4.4 (escapes: `\" \\ \n \t \|`)
- **Scenario:** `vinex eval '"a\rb"'` → `"arb"`; `'"a\qb"'` → `"aqb"`. A raw newline inside a
  string across continuation lines is accepted: `x = "a` / `  b" & ""` → `"a\n  b"`. Also,
  `split_comment` restarts string state on each physical line, so a `#` after the closing
  quote on line 2 is not seen as a comment.
- **Expected:** an unknown escape is a `parse` error; a newline in a string is an error.
- **Suggested milestone:** M3.

### A32 — Loose number lexing
- **Where:** `src/lexer.rs:75-104`, `src/num.rs:33`
- **Scenario:** `1_` → `1`; `1__2` → `12`; `1_.5` → `1.5`; `1._5` →
  `error[type]: cannot read '._5' from number` (lexed as a member access).
- **Expected:** `_` only between digits (`1_000`); otherwise a `parse` error "invalid number".
- **Suggested milestone:** M3.

### A33 — Data-cell grouping accepted in the fractional part
- **Where:** `src/doc.rs:244-270` (`strip_grouping` checks only the integer part, then removes
  every comma); SPEC §9.3 ("strict groups of three")
- **Scenario:** cell `1,000.123,456` → `1000.123456`. (`0,001` → `1` is valid by the rule, but
  is a European-decimal hazard worth a note in the spec.)
- **Suggested milestone:** M3.

### A34 — Undocumented `: percent` header alias
- **Where:** `src/doc.rs:1049`; SPEC §9.2
- **Scenario:** `| p: percent |` with `4` → `4%`. The spec only lists `%`. Remove it or
  document it.
- **Suggested milestone:** spec change or M3.

### A35 — Reserved and contextual words accepted where the spec forbids them
- **Where:** `src/doc.rs:1033` (column names use `is_ident` only), `src/units.rs:53-56`
  (`KEYWORDS` lacks `table grid fn import unit rate`); SPEC §4.3
- **Scenario:** `| a | and |` → column `and` (`z.and` → `[2]`); `unit table` → accepted;
  `fn h(true) = 1` → accepted (see A22).
- **Expected:** "reserved words are never usable as names"; "unit names may not be contextual
  keywords".
- **Suggested milestone:** M3.

### A36 — Duplicate-declaration diagnostics
- **Where:** `src/doc.rs:474,490` (code `parse`), `src/doc.rs:556-571`; SPEC §6.5, §12
- **Scenario:** `unit dozen = 12` + `unit dozen = 13` → `error[parse]` (spec: `duplicate-name`);
  `rate EUR` twice → `error[parse]: rate EUR is already declared as 27/25 USD` (a fraction,
  not `1.08 USD`). `table total` after `total = 1` → caret under `table`, not `total`, and no
  pointer to the first definition.
- **Suggested milestone:** M3.

### A37 — More Markdown fence details
- **Where:** `src/files.rs:53-56, 93-99`; SPEC §14.5, roadmap §7 (case-insensitive extensions)
- **Scenario:**
  (a) a fence indented 4 spaces (an indented code block in CommonMark) is treated as a fence:
  `ind.md` → `unexpected indentation` on its body.
  (b) `~~~vinex` fences are ignored (`t = 1 / 0` inside → `ok`).
  (c) a ```` ```python ```` line closes an open vinex block (CommonMark: a closing fence has no
  info string).
  (d) `upper.MD` is parsed as a `.vx` file: errors on every fence line, plus a pragma warning
  (and `calc` would insert one).
  (e) ```` ```Vinex ```` is skipped (probably fine; document it).
- **Suggested milestone:** M1.

### A38 — Table-structure edge cases
- **Where:** `src/doc.rs:894` (`trim_start`), `src/doc.rs:938-951`; SPEC §9.1
- **Scenario:**
  (a) indented rows `  | a |` are accepted, although the table "ends at the first line that
  does not start with `|`".
  (b) `table t` / `|` → a zero-column table, no diagnostic (`ROWS(t)` → `1`).
  (c) with no separator, a first data row of dashes (`| - | - |`, a common "n/a") is consumed
  as the separator: `ROWS(t)` → `1` instead of `2`. Since the separator is optional, the spec
  should say how this is resolved.
  (d) a header row followed by `# cols | note` gets the bogus column `# cols` and the whole
  table is dropped, while data rows allow such comments.
- **Suggested milestone:** spec change + M3.

### A39 — List literals are annotated
- **Where:** `src/ast.rs:100-108` (`is_literal` excludes `List`); SPEC §11.1
- **Scenario:** `lst = [1, 2]` → `calc` writes `lst = [1, 2]  # => [1, 2]`.
- **Expected:** a list of literals is a literal input, so it isn't annotated.
- **Suggested milestone:** M3.

### A40 — Blank lines end indented continuation but not bracketed continuation
- **Where:** `src/doc.rs:681-688`; SPEC §4.5 (silent)
- **Scenario:** `x = 1 +` / (blank) / `    2` → `expected a value` plus `unexpected indentation`;
  the same with `(` … `)` across a blank line is accepted. Specify one rule.
- **Suggested milestone:** spec change.

### A41 — Grid line parsing
- **Where:** `src/doc.rs:1140-1152`, `src/util.rs:29-36`; SPEC §10.1 (grids are unstable in 0.1)
- **Scenario:** `  A1:B1: 7` → cell `A1` with text `"B1: 7"`; `XFE1: 5` (past Excel's last
  column, XFD) is accepted.
- **Suggested milestone:** M3 (unstable area).

### A42 — `calc` on an empty file
- **Where:** `src/files.rs:46-52, 164-168`
- **Scenario:** empty `empty.vx` → `calc` prints `updated 0 result(s)` but writes
  `# vinex 0.1` with no trailing newline.
- **Suggested milestone:** M1.

### A43 — `5 m ^2` vs `5 m^2`
- **Where:** `src/parser.rs:361`; SPEC §8.3
- **Scenario:** `vinex eval '5 m ^2'` → `25 m^2` (`(5 m)^2`), while `5 m^2` → `5 m^2`. This is
  correct by the "no spaces in units" rule but is a trap; consider a hint or a `fmt` rewrite.
- **Suggested milestone:** nit; M6 (`fmt`) or no change.

### A44 — Pragma after leading blank lines
- **Where:** `src/doc.rs:596-600` (`first` isn't cleared on blank lines); SPEC §4.1 ("on the
  first line")
- **Scenario:** `\n\n# vinex 0.1\nx = 1 + 1` → `check`: `ok`, no warning. Harmless, but it
  differs from the spec text; relax the spec or warn.
- **Suggested milestone:** spec change.

---

## Checked and found correct

Precedence follows §7.1: `-2^2` = −4, `2^3^2` = 512, `a ?? 0 + b ?? 0`, `x ?? -1`; `to` binds
tighter than `&`; `a to km + b to km` gives the hint; chained comparisons are rejected; `=` in
an expression gives the `==` hint. Also correct:
- contextual keywords in operand position (`t where seats > limit limit 5`)
- `#` inside strings in `split_comment`; `\|` in bare and quoted cells
- row comments containing `|`; computed-cell override and output handling
- multi-byte cell padding in `calc` (`São Paulo`, `Zürich`)
- CRLF-only files round-trip; error line/column mapping for multi-line values, headers,
  formula cells and Markdown
- duplicate names across values, tables, grids and functions are detected
- `SPEC.md` and `README.md` pass `check`
