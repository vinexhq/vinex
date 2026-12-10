# Phase 3: Text on raw values, Excel's text rules, and `TEXT`

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phase 1 delivered the E2E test `tests/builtins.rs` (undelivered cases in `PENDING`), the
characterisation harness over `tests/builtins/*.vx` (reference comments
`# ref closed-form = <value>`, `# ref excel-doc <FUNCTION>: <value>`,
`# vinex-rule §N: <text>`, checked against `vinex get --json`) and `scripts/oracle.py`.
Phase 2 finished finance and split `Evaluator::builtin_inner` into per-group methods
(`finance`, `text`, `maths`, `lookups`, `dates`, `logic`), with `.cargo/mutants.toml`.

This phase makes the text built-ins mean one thing:
- **character functions read a plain number's canonical text**, not its display (audit
  B13): today `LEN(1234567)` is `9` (it counts `1,234,567`), `FIND(5, 12345)` is `6`,
  `LEFT(1234.5, 2)` is `"1,"`;
- quantities, dates and booleans are `type` errors there (SPEC §5: no implicit
  conversion); today `LEN(5 USD)` is `5`, `LEN(true)` `4`;
- Excel's `PROPER`, `TRIM`, bounds, `SUBSTITUTE` instance, `FIND` start (B-S8);
- the `TEXT` format grammar (B-S9); `VALUE` of a number is that number (today
  `VALUE(1/3)` is `333333/1000000`); `CONCAT()` is `arg` (today `""`); code points
  (B-N7); B-S12 regression (`VALUE("(5)")` stays `type`).

`&`, `CONCAT` and `TEXTJOIN` keep building labels from **display** text (SPEC §11.2), so
`"a" & 1234567` stays `"a1,234,567"` and `LEN("" & 1234567)` is 9 while `LEN(1234567)` is
7. (The audit's B13 bullet asking `CONCAT` to use raw text is rejected for that reason.)

**Depends on:** phases 1–2 (harness, oracle, dispatch split, mutants config).

## Rules

- `CLAUDE.md` and `.claude/rules/` apply: strict TDD, one test at a time.
- **Each TDD cycle**: `cargo nextest run <filter>`.
- **Before every commit**, the full gate:

  ```bash
  cargo nextest run && cargo clippy --all-targets -- -D warnings \
    && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings \
    && python3 scripts/oracle.py --check tests/builtins/
  ```

  Before review: `git rebase --exec '<the gate>' <phase base>`.
- Commits `<type>(<scope>): …`, configured identity, trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push. No bare
  `git stash`.
- SPEC in the same phase; remove each delivered case from `PENDING` in its commit.
- No panics on user input; text built by these functions respects the 10,000,000-character
  limit (SPEC §14.6), checked **before** the text is built.
- **N × M timing rule** (`policies.md`): code that walks a collection (text characters
  included) is timed on many readers of one large value (10,000 cells reading one
  1,000,000-character text), not only one large value read once; per-item work counts
  towards `--max-steps`. Timings are Notes (release), never assertions.
- **"Seen failing"** for characterisation of code not changed:
  `cargo mutants -f src/functions.rs --re 'text' --test-tool nextest`; survivors are
  review findings.
- List user-visible deviations at the end of the phase.

## The rules this phase implements (SPEC text)

### SPEC §5 — add after "Text comparison is case-sensitive…"

> - The one exception: the character functions (`LEN`, `LEFT`, `RIGHT`, `MID`, `FIND`,
>   `SUBSTITUTE`, `UPPER`, `LOWER`, `PROPER`, `TRIM`) read a plain number (also a percent
>   or per mille) as its canonical text, the JSON `value` of [§14.3](#143-json-output):
>   `LEN(1234567)` is `7`. A quantity with a unit, a date or a bool there is a `type`
>   error.

### SPEC §13.1 notes — replace the `TEXT` and `VALUE` notes

> - `TEXT(x, format)` formats a number or a date with a subset of Excel's format codes
>   ([§13.3](#133-text-functions)). It builds text; it doesn't change how annotations
>   display ([§17](#17-open-questions)).
> - `VALUE(x)` parses text as a data cell does ([§9.3](#93-data-cells)): numbers with
>   optional `,` grouping, percents, quantities with units and dates; anything else is a
>   `type` error (`VALUE("(5)")`). A number or a date is returned unchanged, exactly
>   (`VALUE(1/3) * 3` is `1`); a bool is a `type` error.

Also add the optional arguments to §13.1 (or §13.3): `FIND(needle, text, [start])`,
`SUBSTITUTE(text, old, new, [instance])`.

### SPEC §13.3 Text functions (new section)

> ### 13.3 Text functions
>
> - **What they read.** Character functions read text, and a plain number as its
>   canonical text (§5): at most 34 significant digits, no grouping, scientific when the
>   decimal exponent is outside −6…33 (`LEN(1/3)` is `36`: `0.3333…` with 34 threes;
>   `LEN(10%)` is `3`: `0.1`). The text of an inexact number may change when the 34-digit
>   precision contract lands (M8). A quantity, a date or a bool is a `type` error with a
>   hint (`LEN(5 USD)`: "for its digits use `TEXT(x, "0.00")`; for the number,
>   `NUMBER(x, "USD")`"; a date: `TEXT(d, "yyyy-mm-dd")`; a bool: `IF(x, "yes", "no")`).
> - `&`, `CONCAT` and `TEXTJOIN` build labels from display text
>   ([§11.2](#112-display-rules)): `"a" & 1234567` is `"a1,234,567"`, so
>   `LEN("" & 1234567)` is `9` while `LEN(1234567)` is `7`. `CONCAT` takes at least one
>   argument.
> - **Characters** are Unicode code points, in every mode: `LEN("👍🏽")` is `2` (Excel
>   counts UTF-16 units: 4; [§13.6](#136-differences-from-excel)).
> - `PROPER` capitalises a letter that follows a non-letter and lowercases the others:
>   `PROPER("hello-world o'neil 2-way")` is `"Hello-World O'Neil 2-Way"`.
> - `TRIM` removes leading and trailing spaces (U+0020) and collapses inner runs of spaces
>   to one; tabs and other whitespace stay: `TRIM("  a \t b  ")` is `"a \t b"`.
> - `LEFT(t, [n])`, `RIGHT(t, [n])`: `n` ≥ 0 (default 1); `MID(t, start, n)`: `start` ≥ 1,
>   `n` ≥ 0; otherwise `arg` ("the start must be 1 or more, found 0").
> - `SUBSTITUTE(t, old, new, [instance])`: an empty `old` returns `t`; `instance` ≥ 1
>   replaces only that occurrence (`SUBSTITUTE("a-b-c", "-", "+", 2)` is `"a-b+c"`);
>   `instance` < 1 is `arg`.
> - `FIND(needle, text, [start])`: case-sensitive; `start` from 1 to `LEN(text) + 1`, else
>   `arg`; an empty needle gives `start`; no match is `not-found` (so `IFNA` catches it;
>   Excel gives `#VALUE!`).
> - **`TEXT(x, format)`** for numbers: the format is `int [ "." frac ] [ "%" ]`.
>   - `int` is `#`s then `0`s; a `,` between two placeholders turns on thousands
>     grouping (`#,##0`, `0,000`); a `,` at either end of `int` (Excel's scaling comma)
>     is `arg`. `frac` is `0`s then `#`s. At least one placeholder in all.
>   - `0`s set the minimum digits, `#`s the optional decimals; the value is rounded half
>     away from zero to the maximum decimals. With a `.` in the format the point is always
>     printed (`TEXT(5, "0.##")` and `TEXT(5, "0.")` are `"5."`, as Excel). With no `0` in
>     `int`, an integer part of 0 prints nothing (`TEXT(0, "#")` is `""`,
>     `TEXT(0.5, "#.00")` is `".50"`).
>   - A negative value whose printed digits are all zero prints no sign
>     (`TEXT(-0.4, "0")` is `"0"`). `%` multiplies by 100 (`TEXT(0.125, "0.0%")` is
>     `"12.5%"`). A quantity is formatted in its own unit, the unit not written
>     (`TEXT(5 USD, "0.00")` is `"5.00"`).
> - **`TEXT` for dates**: the tokens `yyyy yy mmmm mmm mm m dddd ddd dd d`, matched
>   case-insensitively (`"YYYY-MM-DD"` works), separated by `-`, `/`, `.`, `,` or spaces;
>   English names; `m` and `mm` are months (vinex has no times).
>   `TEXT(2026-03-05, "dddd d mmmm yyyy")` is `"Thursday 5 March 2026"`.
> - **`TEXT` mismatches** outside Excel mode are `type` with a hint: a date format for a
>   number, a number format for a date, text or a bool as `x`. Any other format is `arg`,
>   listing the supported forms ("supported: 0, #, #,##0, 0.00, 0.0#, 0%, and dates such
>   as yyyy-mm-dd or d mmm yyyy").
>
> ```vinex isolated
> # vinex 0.1
> digits = LEN(1234567)               # => 7
> label  = LEN("" & 1234567)          # => 9
> name   = PROPER("o'neil 2-way")     # => "O'Neil 2-Way"
> money  = TEXT(1234.567, "#,##0.00") # => "1,234.57"
> day    = TEXT(2026-03-05, "d mmm yyyy")  # => "5 Mar 2026"
> ```

(§13.6 "Differences from Excel" is written in phase 6; until then, `vinex-rule` cases
cite §13.3.)

### SPEC §14.6 — the "Characters in a text" limit row

Add `TEXT` and "the canonical text of a number read by a character function" to the list
of ways text is made (`TEXT(1e9999, "0")` is 10,000 digits, within the limit).

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 13 | `LEN(1234567)`, `LEFT(1234.5, 2)`, `FIND(5, 12345)`, `SUBSTITUTE(1234, 2, 9)`, `UPPER(5)` | `7`; `"12"`; `5`; `"1934"`; `"5"` |
| 14 | `LEN(1/3)`, `LEN(10%)`; `VALUE(1/3) --json`; `VALUE(1/3) * 3` | `36`, `3`; `fraction` `"1/3"`, `exact` true; `1` |
| 15 | `LEN(5 USD)`; `LEN(true)`; `LEN(2026-01-05)`; `"a" & 1234567`; `LEN("" & 1234567)` | `type`, hint contains `NUMBER(x, "USD")`; `type`; `type`, hint contains `yyyy-mm-dd`; `"a1,234,567"`; `9` |
| 16 | `PROPER("hello-world o'neil 2-way")`; `TRIM("  a \t b  ")` (a real tab); `SUBSTITUTE("abc", "", "x")`; `FIND("", "abc")` | `"Hello-World O'Neil 2-Way"`; `"a \t b"`; `"abc"`; `1` |
| 17 | `LEFT("abc", -1)`; `MID("abcdef", 0, 2)`; `MID("abcdef", 2, -1)`; `FIND("b", "abc", 5)`; `SUBSTITUTE("a-b", "-", "+", 0)` | `arg` ×5 |
| 18 | `FIND("b", "abcb", 3)`; `SUBSTITUTE("a-b-c", "-", "+", 2)`; `FIND("a", "b")` | `4`; `"a-b+c"`; `not-found` |
| 19 | `TEXT(5, "00")`, `TEXT(5, "000.0")`, `TEXT(5, "0.0#")`, `TEXT(0, "#")`, `TEXT(5, "0.")`, `TEXT(5, "0.##")`, `TEXT(1234.567, "#,##0.00")`, `TEXT(1234567, "0,000")`, `TEXT(-2.5, "0")`, `TEXT(-0.4, "0")`, `TEXT(0.125, "0.0%")`, `TEXT(5 USD, "0.00")` | `"05"`, `"005.0"`, `"5.0"`, `""`, `"5."`, `"5."`, `"1,234.57"`, `"1,234,567"`, `"-3"`, `"0"`, `"12.5%"`, `"5.00"` |
| 20 | `TEXT(2026-03-05, "dddd d mmmm yyyy")`; `TEXT(2026-03-05, "dd/mm/yy")`; `TEXT(2026-03-05, "YYYY-MM-DD")`; `TEXT(2026-03-05, "mmm yyyy")` | `"Thursday 5 March 2026"`; `"05/03/26"`; `"2026-03-05"`; `"Mar 2026"` |
| 21 | `TEXT(5, "0.0 USD")`; `TEXT(1234, "#,##0,")`; `TEXT("abc", "0")`; `TEXT(true, "0")`; `TEXT(5, "yyyy-mm-dd")`; `TEXT(2026-03-05, "0")` | `arg` ×2; `type` ×4 |
| 22 | `VALUE("(5)")`; `VALUE("1,234.5")`; `VALUE(true)` | `type`; `1,234.5`; `type` (may already pass: then not pending) |
| 23 | `LEN("👍🏽")`; `CONCAT()` | `2`; `arg` "CONCAT takes at least 1 argument(s), got 0" |

## Characterisation (`tests/builtins/text.vx`) and oracle

Every text built-in (`CONCAT TEXTJOIN LEN LEFT RIGHT MID UPPER LOWER PROPER TRIM
SUBSTITUTE FIND TEXT VALUE`) gets value and error cases. References:
- `excel-doc` from each function's page on `support.microsoft.com` (cite the URL in a
  `# docs` header line), e.g. `PROPER("this is a TITLE")` → `"This Is A Title"`,
  `TRIM(" First Quarter Earnings ")` → `"First Quarter Earnings"`,
  `SUBSTITUTE("Quarter 1, 2008", "1", "2", 1)` → `"Quarter 2, 2008"`,
  `FIND("M", "Miriam McGovern")` → `1`, `FIND("M", "Miriam McGovern", 3)` → `8`,
  `MID("Fluid Flow", 7, 20)` → `"Flow"`, `TEXT(1234.567, "#,##0.00")` → `"1,234.57"`
  (verify each against the page when writing the file).
- `closed-form`: extend `scripts/oracle.py` with these functions on literals, written from
  the rules above (Python `str` indexing is by code point; canonical number text per
  §14.3), so the character cases on numbers (`LEN(1234567)`, `LEFT(1234.5, 2)`,
  `FIND(5, 12345)`, `LEN(1/3)`) and the `TEXT` grammar cases are recomputed.
- `vinex-rule §13.3` (or §5) for `type` on quantities, dates and booleans, code points,
  `FIND` no match, `TEXT(-0.4, "0")`.
- **Not characterised until M8:** character functions of inexact values (`LEN(SQRT(2))`).

## Tasks

### Task 1: Canonical text for plain numbers; `type` for the rest; `VALUE`
**Files:**
- `src/functions.rs` (modified: `text_arg` and the character functions; `VALUE`)
- `SPEC.md` (modified: §5, §13.1 notes, §13.3 "What they read" and `&` bullets)
- `tests/builtins/text.vx` (new)
- `tests/builtins.rs` (modified: `PENDING`)

**What to implement:** a `raw_text_arg` used only by the character functions: text as is;
a plain number (`unit` none; percent/per-mille hints allowed) as the canonical JSON
`value` string (reuse the function that writes it in `src/value.rs`); quantity/date/bool
→ `type` with the hints above. `&`/`CONCAT`/`TEXTJOIN` keep `text_arg` (display).
`VALUE`: number or date returned unchanged; bool → `type`.

**Acceptance criteria:**
- [x] cases 13, 14, 15 (and 22 if pending) pass and leave `PENDING`
- [x] `vinex eval '"a" & 1234567'` still prints `"a1,234,567"`

### Task 2: Excel's text rules, optional arguments, `CONCAT()`, code points
**Files:**
- `src/functions.rs` (modified: `PROPER`, `TRIM`, `LEFT`/`RIGHT`/`MID` bounds,
  `SUBSTITUTE`, `FIND`, `arity_of` entries for `FIND` 2–3, `SUBSTITUTE` 3–4, `CONCAT` 1+)
- `SPEC.md` (modified: §13.3 bullets; §13.1 optional arguments)
- `tests/builtins/text.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)

**Acceptance criteria:**
- [x] cases 16, 17, 18, 23 pass and leave `PENDING`
- [x] `vinex eval 'CONCAT()'` → exit 1, `arg` "CONCAT takes at least 1 argument(s),
      got 0"

### Task 3: The `TEXT` grammar
**Files:**
- `src/functions.rs` (modified: `text_format` becomes a parser of the grammar above plus
  the date tokens; mismatches `type`, unsupported `arg`)
- `SPEC.md` (modified: §13.3 `TEXT` bullets and the isolated example)
- `tests/builtins/text.vx` (modified)
- `tests/builtins.rs` (modified: `PENDING`)
- `scripts/oracle.py` (modified: `TEXT` closed form)

**Acceptance criteria:**
- [x] cases 19, 20, 21 pass and leave `PENDING`
- [x] `vinex eval 'TEXT(5, "0.0 USD")'` → `arg` whose hint lists the supported forms

### Task 4: Text limits and the large-input shapes
**Files:**
- `src/functions.rs` (modified: length checks before building `TEXT` and canonical text)
- `SPEC.md` (modified: §14.6 limit row)
- `scripts/perf.py` (modified: one enforced case for the N × M `FIND` shape, if it fits
  the existing perf harness; otherwise Notes only)

**Acceptance criteria:**
- [x] `vinex eval 'LEN(TEXT(1e9999, "0"))'` prints `10,000`, linear time
- [x] a `TEXT` result over 10,000,000 characters is a `limit` error, found before it is
      built (a unit test with a format that would exceed it)

## Timings (release; Notes, not assertions)

- `LEN`, `FIND`, `SUBSTITUTE`, `PROPER` of a 10,000,000-character text.
- **N × M:** 10,000 cells each `FIND(k, big)` with `big` a 1,000,000-character text;
  10,000 cells each `LEN(big)`; per-character work counted towards `--max-steps`.
- `LEN` of 50,000 numbers near 10^±10000 (canonical text is scientific, never 10,000
  digits).
- `TEXT(1e9999, "0")` (10,000 digits, linear).

## Differential check

Pre-phase vs phase build over SPEC.md, README.md, `examples/`, `tests/builtins/` and the
fuzz corpora. Expected classes: character functions on numbers (values); `type` for
quantities, dates and booleans in character functions; `PROPER`/`TRIM`/`SUBSTITUTE`
values; new `arg` (negative lengths, `MID` start, `FIND` start, `SUBSTITUTE` instance,
unsupported `TEXT`, `CONCAT()`); `TEXT` values, and `arg` → `type` for kind mismatches
(`TEXT("abc", "0")`); `VALUE` of numbers exact. Everything else identical.

## Phase acceptance
- [ ] cases 13–23 delivered
- [ ] full gate green on every commit (`git rebase --exec`)
- [ ] SPEC §5, §13.1, §13.3, §14.6 updated; `calc --check SPEC.md` passes
- [ ] per-group mutants (`--re 'text'`) run; survivors listed in the review
- [ ] review in `reviews/m3b-builtins/phase-03-text.md`, blockers and should-fix resolved;
      timings, differential and deviations reported

## Notes (implementation)

### Task 1

- `raw_text_arg` (`src/functions.rs`) is read by every character function; `&`,
  `CONCAT`, `TEXTJOIN` keep `text_arg` (display). A plain number is `unit` none (a
  percent or per mille too) and reads as `num::to_decimal_string`, the JSON `value`.
- Messages: "LEN takes text, found a quantity in USD" (hint "for its digits use
  `TEXT(x, "0.00")`; for the number, `NUMBER(x, "USD")`"); "… found bool" (hint "write
  the text you mean: `IF(x, "yes", "no")`"); "… found date" (hint "write the date as
  text: `TEXT(x, "yyyy-mm-dd")`"; the plan wrote `TEXT(d, …)`, `x` is used in every
  hint for the argument); `VALUE(true)`: "VALUE takes text, a number or a date, found
  bool" (hint "write the number you mean: `IF(x, 1, 0)`"). `a_text_hint_pasted_gives_a_value`
  pastes each hint, `x` replaced by the argument, and checks the call gives a value. A
  percent per time is named by its unit as stored (`month^-1`) until phase 4's B-N2.
- **Excel mode** reads a bool or a date as it is shown (`LEN(A1)` with `A1: true` is 4),
  as before, until phase 6 writes General format, `TRUE`/`FALSE` and serials; a quantity
  is `type` in both modes. SPEC §13.3 says so.
- The harness (`tests/builtins.rs`) reads text stated values, `# ref closed-form =
  "12"` and `# ref excel-doc UPPER: "…"`, written as vinex shows text, compared with
  the JSON `value` exactly. `scripts/oracle.py` reads text, date and bool literals and
  computes `LEN LEFT RIGHT MID FIND SUBSTITUTE UPPER LOWER` with §14.3's canonical text
  (34 digits, half to even); it was planned for task 3 only, so task 1 changes five
  files. `the_oracle_refuses_an_expression_outside_its_subset` now uses `SQRT(4)`.

### Task 2

- Lengths, starts and the instance are read with `whole` (saturating beyond `i64`, so
  `LEFT("abc", 1e30)` is `"abc"`) and checked by `at_least`: "the length must be 0 or
  more, found -1", "the start must be 1 or more, found 0", "the instance must be 1 or
  more, found 0"; `FIND`: "the start must be from 1 to 4, found 5". A fraction is still
  "… must be a whole number" without a hint until phase 4's D3 check.
- `PROPER`'s letters are Unicode alphabetic (`char::is_alphabetic`): `PROPER("éCOLE")`
  is `"École"`. `SUBSTITUTE`'s instance counts occurrences from the left without
  overlaps (`SUBSTITUTE("aaaa", "aa", "b", 2)` is `"aab"`); the replace-all path
  counts before building, as before, and builds no index list.
- `src/eval.rs`'s text-limit test listed `SUBSTITUTE(t19, "", "a")`, which now returns
  its text; it is now `SUBSTITUTE(t19, "a", t19, 1)` (the instance path's limit check,
  seen failing by dropping it). So task 2 changes six files (also `scripts/oracle.py`,
  which gained `PROPER`, `TRIM`, `CONCAT` of text, the bounds, `FIND`'s start and the
  instance).
- **Microsoft's pages** (fetched 2026-12-10; every GUID URL now redirects to
  `support.microsoft.com/en-us/excel/functions/<name>-function`). Verified and used as
  `excel-doc`: `LEN`, `LEFT`, `RIGHT`, `MID`, `UPPER`, `LOWER`, `PROPER`, `TRIM`,
  `SUBSTITUTE`, `CONCAT`, `TEXTJOIN`. The plan's `TRIM(" First Quarter Earnings ")`,
  `SUBSTITUTE("Quarter 1, 2008", "1", "2", 1)`, `MID("Fluid Flow", 7, 20)` and
  `PROPER("this is a TITLE")` are on their pages as written. **`FIND`'s page is
  retired** (every locale redirects to "This article has been retired"), so
  `FIND("M", "Miriam McGovern")` → 1 and `…, 3)` → 8 are closed-form only. Microsoft's
  "#VALUE! in FIND" page confirms case sensitivity, start 0 and a start past the end
  (`#VALUE!`). `LEN`'s page has a malformed third example (the spaces of `"  One   "`
  are missing), so only `"Phoenix, AZ"` and `""` are used. `VALUE("$1,000")` is 1000
  in Excel and `type` in vinex (a data cell doesn't read `$`): a §13.6 entry for
  phase 6.

### Task 3

- `NumberFormat::parse` / `format` and `date_format` / `format_date`
  (`src/functions.rs`); `text_format` returns the error. Order: an `x` that is neither a
  number nor a date is `type` whatever the format; then a number format is tried, then
  a date format; one of the other kind is `type`, neither is `arg`.
- Messages: "TEXT formats a number or a date, found text" (hint "for text that holds a
  number, `VALUE(x)`"), "… found bool" (hint "write the number you mean: `IF(x, 1,
  0)`"), "TEXT cannot format a number with the date format "yyyy-mm-dd"" (hint "use a
  number format such as `"0.00"`"), "TEXT cannot format a date with the number format
  "0"" (hint "use a date format such as `"yyyy-mm-dd"`"), "unsupported TEXT format
  "0.0 USD"" with the design's hint. The hints paste into the call
  (`a_text_hint_pasted_gives_a_value`). A list, row or table as `x` is `type`
  without a hint (it was `arg`). A blank `x` outside Excel mode is `blank` ("TEXT was
  given a blank value"), as for every built-in; in Excel mode (an empty cell) it is
  `type` "TEXT formats a number or a date, found blank" until phase 6.
- **Excel mode** gives the same results until phase 6 (serials, numeric text): the
  SPEC's mismatch bullet doesn't say "outside Excel mode" yet.
- Date runs: `yy`/`yyyy` only (`y`, `yyy` are `arg`), `m`…`mmmm`, `d`…`dddd`; Excel's
  `mmmmm` (first letter) is `arg`.
- **Microsoft's TEXT page**: the plan's `TEXT(1234.567, "#,##0.00")` → `"1,234.57"` is
  not on it (the page has `"$#,##0.00"` → `$1,234.57`, and `$` is outside the grammar),
  so that case is closed-form. The page's tables (number, percent, thousands, leading
  zeros, the 2016-10-12 date codes) are `excel-doc` rows. `TEXT(12200000, "#,")`
  (Excel 12200) is a `vinex-rule` `arg`.
- The oracle's `TEXT` is written from the grammar (regular expressions, its own
  grouping and English names); `the_oracle_formats_numbers_and_dates`.

### Task 4

- **A panic task 3 introduced, fixed here:** `TEXT(1/3, f)` with a format of more than
  65,535 placeholders panicked ("Formatting argument out of range": `format!` widths
  are 16-bit). Test `text_with_a_long_format_gives_every_digit` (seen panicking).
  `NumberFormat::format` now makes its digits by long division, 19 at a time
  (`fixed_digits`): linear in the decimals, never `10^places` nor its `to_string`.
- `NumberFormat::format` and `format_date` compute the result's exact length before
  building it and return `limit` above 10,000,000 (test
  `a_text_result_over_the_text_limit_is_a_limit_error`: 8,388,609 digits with
  2,796,202 commas; 2^20 × `"dddd "`, 10 characters out for 5 in). The decimals are
  made first (at most the format's own length) so that `#` decimals trimmed away don't
  count.
- The canonical text of a number is at most 42 characters (34 digits, sign, point,
  `e-10000`), so it needs no check; §14.6 lists it as the plan asks.
- **Steps (`--max-steps`), a SPEC §14.6 change:** a built-in takes one more step per
  100 bytes of text it is given (`work`) or makes (counted once made), `TEXT_STEP` in
  `src/eval.rs`. A step is about 90 ns of work (10^10 ≈ 15 minutes) and a byte scanned
  under 1 ns, so one step per character would stop a 5-second computation; one per
  100 bytes keeps the default near 15 minutes of text work. Tests
  `text_given_to_a_built_in_counts_a_step_per_100_bytes`,
  `text_a_built_in_makes_counts_a_step_per_100_bytes`. `&` (an operator) is
  unchanged.
- `scripts/perf.py` has one enforced case, `findmany.vx`: 10,000 cells each
  `IFNA(FIND(k, big, k), 0)` over a 1,000,000-character text (ceiling 15 s).

### Timings (release, aarch64-apple-darwin, 10-core laptop)

- A 10,000,000-character text (a literal): `LEN`, `FIND` (no match), `SUBSTITUTE`
  (all and the 4,000,000th instance), `PROPER`, `UPPER`, `TRIM`, `FIND` from
  9,999,999: 0.76 s for the file, all of them.
- **N × M**, 10,000 cells over one 1,000,000-character text: `IFNA(FIND(k, big), 0)`
  5.2 s (0.52 ms a call: the text is copied, counted and scanned once each);
  `FIND("y", big, k)` 2.0 s; 10^8 steps of the 10^10 allowed. `LEN(big)` and
  `FIND("y", big)` in every row take 0.04 s: the evaluator computes a row-invariant
  call once.
- `LEN` of 50,000 numbers near 10^±9999 (scientific canonical text): 1.2 s.
- `TEXT(1e9999, "0")`: 10,000 digits, instant. A 9,000,000-decimal format: 0.36 s for
  `1/3`, 0.47 s for `1/3^2000 + 1` (a 955-digit denominator).
- `TEXT` over 100,000 rows, a `#,##0.00` number and a `dddd d mmmm yyyy` date each:
  0.87 s.
- `scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin`: every case
  within its limit (53 s); `findmany.vx` 5.27 s.

### Differential (`c1dfdab` vs `8f11d3c`, release)

`calc - --json` (with `--markdown` for Markdown) on SPEC.md, README.md,
`examples/pricing.vx`, `tests/builtins/*.vx` and every fuzz-corpus file calling a text
built-in in any letter case (211 of 66,365: 9 `calc`, 202 `markdown`; the `document`,
`eval`, `expr` and `lexer` corpora call none): 216 runs, **2 differ**, both expected:

- SPEC.md: the new §13.3 example lines (the old build: `digits` 9, `third` 0.999999,
  `name` "O'neil 2-way", `second` and `day` `arg`).
- `tests/builtins/text.vx`, new in this phase: the old build gives the old values on
  its 60 annotated lines (`LEN(1234567)` 9, `LEFT(1234.5, 2)` "1,", `LEN(5 USD)` 5,
  `PROPER` and `TRIM` as before, the bounds as `""`, `SUBSTITUTE`/`FIND` with an extra
  argument `arg`, `TEXT` zeros and dates as before or `arg`).
- README.md, `examples/` and the corpora are identical: they reach none of the changed
  classes.

So the classes were checked by hand on both builds (`eval`, 43 expressions): character
functions on numbers (`LEN(1234567)` 9 → 7, `LEFT(1234.5, 2)` "1," → "12", `FIND(5,
12345)` 6 → 5, `LEN(1/3)` 8 → 36); `type` for `LEN(5 USD)` (5), `LEN(true)` (4),
`LEN(2026-01-05)` (10); `VALUE(1/3) * 3` 0.999999 → 1, `VALUE(true)`'s message;
`PROPER`, `TRIM`, `SUBSTITUTE(…, "", …)` values; new `arg` (`LEFT("abc", -1)` and
`MID("abcdef", 0, 2)` were `""`/`"ab"`, `CONCAT()` was `""`); the optional arguments
(were `arg` for their count); `TEXT(5, "00")` "5" → "05", `TEXT(0, "#")` "0" → "",
`TEXT(5, "0.##")` "5.00" → "5.", `TEXT(…, "d mmm yyyy")` `arg` → "5 Mar 2026";
`arg` → `type` for `TEXT("abc", "0")`, `TEXT(5, "yyyy-mm-dd")`, `TEXT([1], "0")`.
Unchanged: `&`, `CONCAT` and `TEXTJOIN` of numbers (display text), `UPPER(5)`,
`LEN(10%)`, `FIND("", "abc")`, `VALUE` of text, `TEXT` with the formats the old build
knew (`#,##0.00`, `0.0%`, the four date formats), `TEXT(1/0, "0.00")`.

### Mutants (last step, after the four tasks)

`cargo mutants -f src/functions.rs --re 'text|NumberFormat|date_format|format_date|fixed_digits|proper|at_least' --exclude-re 'finance|convention_text' --test-tool nextest -j 3`
(the text group: the regex is broader than `text` so it reaches the helpers TEXT and the
character functions call): **21 min**, 180 mutants, 159 caught, 6 unviable, 15 missed.

- `SUBSTITUTE`'s limit guard (6 missed). One was a real bug: the guard compared byte
  lengths, so `SUBSTITUTE(t, "é", "ab")` on 8,388,608 `é` built 16,777,216 characters
  with no `limit` error. Fixed in `fix(builtins): SUBSTITUTE counts characters against
  the text limit`: the check now counts the characters each occurrence adds
  (`grow != 0`, so no equivalent `>`/`>=` mutant is left), with a test on each side of
  exactly 10,000,000 characters. The bug predates the phase (task 4 only moved it).
- `TEXT` of a list, row or table: the no-hint `type` arm (1 missed). Test added.
- `TEXT`'s exact length for one-digit months and days, and the date and number
  `len > MAX_TEXT` boundaries (8 missed): a result of exactly 10,000,000 characters is
  allowed, one character more is `limit`. Tests added (March/October, day 5/day 10,
  `"0"` × 10,000,000).
- The 6 unviable mutants return `Default::default()` for types without one.

Each new test was seen failing against the mutant it targets (applied by hand), then
put back. A confirming run on the changed lines (lines 900–919, 1680–1689, 1790–1819 and 1920–1929,
finance excluded): **5.5 min**, 39 mutants, 39 caught.

### Deviations

For the human: every user-visible change this phase makes beyond the signed-off design
text, and where the phase stops short of it.

User-visible:
- **Steps** (SPEC §14.6): a built-in now takes a step per 100 bytes of text it is given
  (alone or in a list) or makes. A file that ran under `--max-steps N` may now stop
  with `resource`.
- **Excel mode, until phase 6**: a grid cell `A1: 5 USD` with `= LEN(A1)` was `5` and is
  now `type` ("LEN takes text, found a quantity in USD"); a bool or a date in a character
  function is read as shown (`LEN(A2)` with `A2: true` is `4`); `TEXT` mismatches are
  `type` as outside it (`TEXT(A2, "0")` with `A2: true`: hint `IF(x, 1, 0)`; an empty
  `A9`: `type` "found blank"), not Excel's serials and coercions.
- **`TEXT`**: a list, row or table as `x` is `type` (it was `arg`); a format that isn't
  text is `type` "TEXT's format is text, found number" with the hint to quote it, in
  every mode (review F4; `TEXT(1234.5, 0.00)` was `"1235"`); the date runs `y`, `yyy`
  and `mmmmm` are `arg`.
- **A list or a row in a character function** is `type` (review F3): `LEFT([1234567], 3)`
  was `"[1,"`, `LEN(t[1])` the length of the row's display. `VALUE` of a list or a row is
  `type` too (it was `"[5]" is not a number`).
- **Messages** quoting a text (`FIND`'s `not-found`, `VALUE`'s "is not a number", Excel
  mode's "cannot use text … as a number") cut it after about 1,000 bytes (review F2).
- **`PROPER`** reads a combining mark as part of its letter (review F8):
  `PROPER("e\u{301}cole")` was `"E\u{301}Cole"`.
- **Limits**: `SUBSTITUTE` counts characters, not bytes (`SUBSTITUTE(t, "é", "ab")` past
  10,000,000 characters is `limit`; it was built); `CONCAT` is linear on multibyte text
  (review F1; 48 s → 1.7 s on 600,000 rows), with the same results.
- Hints name the argument `x` (the design wrote `d` for a date).
- A percent per time is named `month^-1` in messages until phase 4; `LEFT`/`RIGHT`/
  `MID`/`FIND` with a fraction say "must be a whole number" without D3's `ROUND` hint
  until phase 4.
- Not verified against Microsoft's pages, so closed-form or `vinex-rule §13.3` only (to
  move to §13.6 when phase 6 writes it): `FIND` (its page is retired), `SUBSTITUTE`'s
  overlapping instances (`"aab"`), `UPPER("Straße")` (`"STRASSE"`), `TEXT(-0.4, "0")`
  (`"0"`). `VALUE("$1,000")` is `type` (Excel: 1000), left for phase 6.

Internal:
- Task 1 touched 5 files and task 2 six (`eval.rs`'s limit test, `oracle.py`): over the
  per-task file cap; recorded here.
- Task 3's `TEXT` panicked on format widths over 65,535; fixed in task 4 with a test.
- A plain number's canonical text needs no limit check (at most 42 characters).
- The mutation run's regex is broader than `text`, to reach the helpers the text group
  calls.
- `vinex-rule` tags cite §13.3 until phase 6 writes §13.6, as phase 2 cited §13.2.
- `&` chains still recount characters past 10 MB per operator, as before; each `&`
  copies its text anyway, so the count adds no more than the copy (review F1's note).
