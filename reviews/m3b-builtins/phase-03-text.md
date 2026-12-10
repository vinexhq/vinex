# Phase 3: Text on raw values, Excel's text rules, and `TEXT`

- **Reviewer:** adversarial review agent (Claude Opus 5.5), fresh context
- **Commits:** c1dfdab..ec77a1b
- **Date:** 2026-12-10

## Changes
- SPEC.md (modified: §5, §12 `not-found`, §13.1 notes, §13.3 new, §14.6 limit row and steps)
- src/functions.rs (modified: `raw_text_arg`, `at_least`, character functions, `VALUE`,
  `TEXT` grammar: `NumberFormat`, `fixed_digits`, `date_format`, `format_date`)
- src/eval.rs (modified: a step per 100 bytes of text given to or made by a built-in)
- tests/builtins.rs (modified: cases 13–23 out of `PENDING`), tests/builtins/text.vx (new)
- scripts/oracle.py (modified: text functions and `TEXT`), scripts/perf.py (modified: `findmany.vx`)
- plans/m3b-builtins/phase-03-text.md (modified)

## Gates
- [x] `cargo nextest run` (586 passed) + clippy + fmt + `calc --check SPEC.md` +
      `python3 -I scripts/oracle.py --check tests/builtins/` all passed at ec77a1b

## Checklist
- [x] Delivers what the phase file asks for (cases 13–23 pass and are out of `PENDING`)
- [ ] TDD compliance — the behaviours in F1–F4 have no test; the rest has tests that fail
      when the code is broken (spot-checked the step tests and the limit tests)
- [ ] Matches SPEC.md — F2 (message not cut), F3 (lists bypass §13.3), F7 (limit checked
      after building) disagree with SPEC
- [x] Edge cases: blank, empty, zero, negative, huge, malformed, unicode — tried; see
      F3, F8
- [x] Errors: right code, location and hint (hints paste and give a value)
- [ ] No panics on user input; no unbounded recursion or quadratic paths on large files —
      no panic found (6,000 fuzzed `TEXT` formats and character-function calls, huge widths
      and starts); one quadratic path (F1)

## What was tried

- Built release and ran ~150 hand-written probes of `LEN LEFT RIGHT MID FIND SUBSTITUTE
  UPPER LOWER PROPER TRIM CONCAT TEXTJOIN VALUE TEXT`: canonical text (`LEN(1e33)` 34,
  `LEN(1e34)` 4, `LEN(0.000001)` 8, `LEN(1e-7)` 4, `LEN(-1/3)` 37, `LEFT(1e9999, 5)`
  `"1e999"`), negative zero, percent/per mille, quantities with compound units (each
  hint pasted gives a value: `NUMBER(x, "month^-1")`, `NUMBER(x, "m^2")`), bools,
  dates, lists, rows; bounds (0, −1, `1e30`, `1e400`, `±2^63`, fractions); ZWJ
  sequences, skin-tone modifiers, combining marks, NFD text, `\u{D800}` (parse error)
  and a CESU surrogate in a file (UTF-8 error).
- `TEXT`: rounding (`0.5`→`"1"`, `-0.4`→`"0"`, `-0.5`→`"-1"`, `2.5`→`"3"`,
  `9.995`→`"10.00"`, `999999.5` with `#,##0`→`"1,000,000"`), every malformed shape I
  could think of (`%`, `0%%`, `%0`, `,0`, `#,`, `0,,0`, `0#`, `0.#0`, `0.0.0`, `""`,
  spaces, `$`, quoted literals, `E+`, sections, `General`, `@`, `?`, full-width `０`),
  date tokens of every run length and case, separators only, numbers with date formats
  and dates with number formats, years 0001 and 9999, `1e9999`, `1e-9999`, large
  denominators with a 1,000,000-decimal format (0.04 s).
- Differential: 2,400 random `TEXT` grammar and character-function cases, vinex against
  `scripts/oracle.py`: **no mismatch** where the oracle supports the input.
- Panics: 3,000 random formats over 15 values and 3,000 random character-function calls
  with extreme arguments: none.
- Pre-phase build (temporary worktree at c1dfdab) for the old behaviour of F1 and the
  Excel-mode changes.
- N × M (release, 10,000 rows over one 1,000,000-character text): `MID(big, k, 1)` 6.6 s,
  `LEFT`/`RIGHT` 6.6 s, `SUBSTITUTE(big, "x", "y", k)` 1.8 s, `SUBSTITUTE(big, k, "y")`
  5.7 s, `UPPER(LEFT(big, k))` 6.7 s; 2,000 rows `PROPER(SUBSTITUTE(big, "x", k, 1))` 8.0 s
  (~200 ns a step, 2× the stated rate: acceptable); `findmany.vx` 5.25 s (the phase says
  5.2 s). `--max-steps 10000000` stops each of them in 0.7 s. So the per-byte step rule
  holds for these.

## Findings

### F1 — blocker: `CONCAT` is quadratic in multibyte text, and `--max-steps` doesn't see it
- **Where:** `src/functions.rs:804-813` (`CONCAT` calls `too_long(&[&s, &part])` once per
  part); `src/value.rs:297` (`too_long` counts every character of `s` once its bytes pass
  10,000,000).
- **Scenario:** a table of 600,000 rows each `éééééééééé` (10 characters, 20 bytes),
  `n = LEN(CONCAT(t.s))`: **46.5 s** in release, and `--max-steps 10000000` does not stop
  it (it takes well under a million steps). `TEXTJOIN("", false, t.s)` on the same file:
  1.7 s. 500,000 rows: 1.4 s; 510,000: 5.5 s; 530,000: 14.0 s — every part after the
  first 10 MB recounts all of `s`. 1,000,000 rows (10,000,000 characters, within the
  limit) extrapolates to ~5 minutes; 1-character items to ~50 minutes, all inside a
  10^10-step budget the SPEC says is "roughly 15 minutes". Expected: linear, like
  `TEXTJOIN`. Pre-existing (the c1dfdab build takes the same 13.9 s on the 530,000-row
  file), but it is a text built-in in this phase's "limits and steps" task and
  `policies.md` forbids quadratic paths.
- **Fix:** keep a running character count in `CONCAT` (count each `part` once and compare
  the sum with `MAX_TEXT`), or collect the parts and call `too_long` once as `TEXTJOIN`
  does. `&` chains go through the same `too_long` and could use the same change. Add a
  perf case (or a step test) with multibyte parts past 10 MB.

### F2 — should-fix: `FIND`'s `not-found` message holds the whole needle
- **Where:** `src/functions.rs:945-948`; SPEC §14.6 ("A message that shows a value …
  cuts its display after about 1,000 characters with `…`"); §12 now names `FIND`.
- **Scenario:** `big` a 1,000,000-character text, `r = FIND(big, "a")`: the message is
  1,000,104 bytes (`XLOOKUP(big, ["a"], [1])`: 1,131). A table of 10,000 rows
  `at = FIND(big, k)` runs **16.8 s and ends in `resource`: "needs more than 2G of
  memory"** (2.28 GB peak RSS); `check --json` of one such error is 2 MB. Expected: a
  message cut to about 1,000 characters, a fast run in a few MB. (`VALUE(big)`'s
  "… is not a number" has the same problem, pre-existing.)
- **Fix:** quote `crate::text::brief(&needle)` (as `TEXT`'s messages do) in `FIND` and
  `VALUE`; a test with a long needle asserting the message length.

### F3 — should-fix: a list or a row bypasses the character functions' reading rule
- **Where:** `src/functions.rs:237-264` (`raw_text_arg` falls through to `text_arg`, the
  display); SPEC §5 / §13.3 "What they read".
- **Scenario:** `LEFT([1234567], 3)` → `"[1,"` (B13's grouped-display bug, back through
  a list); `FIND(",", [1234567])` → `3`; `LEN([5 USD])` → `7` and
  `UPPER([2026-01-05, true])` → `"[2026-01-05, TRUE]"` — a quantity, a date and a bool
  that §13.3 says are `type` are read silently when wrapped in a list; `LEN(t[1])` (a
  row) → `26`. Meanwhile `TEXT([1], "0")` is now `type` ("TEXT formats a number or a
  date, found list"). Expected: `type` for a list or a row in a character function
  (the table already is: "cannot make text of a table"), or SPEC §13.3 stating that a
  list is read as its display — but then its numbers should be canonical, not grouped.
- **Fix:** in `raw_text_arg`, a `List`/`Row` is `type` ("LEN takes text, found list",
  hint `TEXTJOIN(", ", true, x)`); a test per kind; SPEC §13.3 sentence.

### F4 — should-fix: a number given as `TEXT`'s format is silently read as its display
- **Where:** `src/functions.rs:978-981` (`text_arg(&ev(1), …)`); SPEC §5 (no implicit
  conversion).
- **Scenario:** `TEXT(1234.5, 0.00)` (format unquoted) → `"1235"`, silently; expected
  `"1234.50"` or an error. `TEXT(5, 1000)` → `arg` "unsupported TEXT format "1,000"",
  a format the user never wrote. `TEXT(5, true)` → `arg` "unsupported TEXT format
  "true"".
- **Fix:** outside Excel mode, a format that isn't text is `type` ("TEXT's format is
  text, found number", hint `TEXT(x, "0.00")` — quote it); Excel mode may keep Excel's
  coercion. Test and SPEC §13.3 mismatch bullet.

### F5 — should-fix: the phase file has no "Deviations" list, and a note is wrong
- **Where:** `plans/m3b-builtins/phase-03-text.md` (rules: "List user-visible deviations
  at the end of the phase"; phases 1 and 2 have a `### Deviations` section; this one
  doesn't), Task 3 notes.
- **Scenario:** the user-visible changes outside the signed-off text are scattered or
  missing: (a) SPEC §14.6's new step rule (a file that ran under `--max-steps N` may now
  stop with `resource`); (b) Excel mode: a grid `A3: 5 USD`, `= LEN(A3)` was `5`, now
  `type`; `TEXT(A2, "0")` with `A2: true` is `type` with the hint `IF(x, 1, 0)` and
  `TEXT(A9, "0")` (empty) is `type` "found blank" until phase 6 (design: serials and
  Excel coercions); (c) `TEXT` of a list or row `arg` → `type`. The note says "A list,
  row, table or blank as `x` is `type` without a hint", but `TEXT(blank, "0")` outside
  Excel mode is `blank` ("TEXT was given a blank value"), not `type`.
- **Fix:** add a `### Deviations` section listing (a)–(c) and anything else changed for
  the human; correct the blank note.

### F6 — nit: `TEXT(-0.4, "0")` is characterised as closed-form, not as a vinex rule
- **Where:** `tests/builtins/text.vx:429-430`.
- **Scenario:** the plan asks for `vinex-rule §13.3` on `TEXT(-0.4, "0")`, and the design
  says Excel's result is undocumented and belongs in §13.6. The case is tagged only
  `# ref closed-form = "0"` (the oracle shares vinex's rule), so phase 6's §13.6 sweep of
  `vinex-rule` lines won't find it.
- **Fix:** add `# vinex-rule §13.3: a negative value whose printed digits are all zero
  prints no sign (Excel shows "-0")`.

### F7 — nit: `UPPER`/`LOWER`/`PROPER` check the limit after building
- **Where:** `src/functions.rs:838-854`; SPEC §14.6 ("found before the text is built"
  names `UPPER`, `LOWER`, `PROPER`).
- **Scenario:** `UPPER(s)` with `s` 8,388,608 `ß`: builds 16,777,216 characters (235 MB
  peak RSS) and then reports `limit`. Not unbounded (at most 3×), but not what SPEC
  says.
- **Fix:** count `c.to_uppercase().count()` per character first (same pass cost), or
  make SPEC say these three are checked once built.

### F8 — nit: `PROPER` capitalises the letter after a combining mark
- **Where:** `src/functions.rs:1642-1658`.
- **Scenario:** `PROPER("e\u{301}cole")` (NFD "école") → `"E\u{301}Cole"` (renders
  "ÉCole"); the NFC spelling gives `"École"`. Expected `"E\u{301}cole"`: a combining
  mark continues its letter. SPEC §13.3 doesn't define "letter".
- **Fix:** leave `after_letter` unchanged for marks (General Category M), or state in
  §13.3 that a letter is `Alphabetic` and marks count as non-letters.

### F9 — nit: Excel differences not checked against a reference
- **Where:** `tests/builtins/text.vx:254-255, 71-72`; SPEC §13.3.
- **Scenario:** (a) `SUBSTITUTE("aaaa", "aa", "b", 2)` → `"aab"` (non-overlapping count).
  LibreOffice's `SUBSTITUTE` moves one character past an occurrence it doesn't replace,
  so it gives `"aba"`; Excel's result is unverified. (b) `UPPER("Straße")` → `"STRASSE"`.
  Excel very likely keeps `ß` (`"STRAßE"`). Both cases are closed-form only.
- **Fix:** check both against Excel (or LibreOffice). Where they differ, add a
  `vinex-rule` tag and a §13.6 entry in phase 6.

### F10 — nit: `findmany.vx`'s 15 s ceiling is tight for the Windows runner
- **Where:** `scripts/perf.py:55-57`.
- **Scenario:** 5.25 s on the aarch64 laptop (reproduced). The recorded baselines put
  the Windows runner at about 2.3× the laptop (`balance.vx` 5.88 vs 2.52), so about
  12 s. No baseline is recorded yet, so the 15 s ceiling is the only limit, which is
  about 1.25× headroom.
- **Fix:** record CI baselines for `findmany.vx`, or make it cheaper. Each call copies
  the 1 MB text twice (`ev(i)` and `text_arg` clone a `String`), counts it, then scans
  it. Reading `&str` from `args` would avoid the copies.

## Resolution


Every fix started from a reproducing test seen failing, except where noted. Each fix is
its own commit. After the round: `git rebase --exec` ran the full gate (nextest,
clippy, fmt, `calc --check SPEC.md`, Windows clippy, oracle `--check`) on all 18 commits
`c1dfdab..04e3161`: green, 598 tests at the end. `scripts/perf.py --enforce
aarch64-apple-darwin`: every case within its limit (55 s). As the coordinator asked, no
mutation run this round.

- **F1 (blocker), fixed in 3370c72.** `CONCAT` counts each part's characters once and
  compares the running sum with the limit. Texts in a list given to a built-in now
  count a step per 100 bytes, like a text given alone (SPEC §14.6). Test
  `text_in_a_list_given_to_a_built_in_counts_a_step_per_100_bytes`, red first.
  `concat_counts_characters_against_the_text_limit` covers both sides of the limit and
  fails when the check is `>=`. The 600,000-row case (`LEN(CONCAT(t.s))`, 10 `é` a
  row), in release: **48.1 s before, 1.7 s after**. It is now enforced in perf.py as
  `concatmany.vx` (1.65 s, ceiling 10 s). A unit test can't show the quadratic path,
  so perf.py is its reproducer (48 s against the ceiling). `&` chains are unchanged:
  each `&` copies its text anyway, so the count costs no more than the copy (recorded
  as an internal deviation).
- **F2, fixed in 05dcbb0.** `quote_brief` cuts a quoted text the way `display_brief`
  cuts a value's display, after about 1,000 bytes with `…`. It is used in `FIND`'s
  `not-found`, `VALUE`'s "is not a number" and Excel mode's "cannot use text … as a
  number" (`excel_num`, found by the sweep). One red test for each. The sweep ran every
  built-in with a 5,000-character text, ASCII and `é`, in each of up to 3 argument
  positions, plus every operator, in normal and Excel mode. Afterwards no message
  quoting user text was longer than 500 bytes.
- **F3, fixed in fb408ec.** In a character function, a list is `type` "LEFT takes
  text, found list" (hint `TEXTJOIN(", ", true, x)`). A row is `type` with a hint to
  read one of its cells, `x.<first column>`. `VALUE` of a list or a row is `type`. This
  matches `TEXT`, and a table was already `type` everywhere. Three red tests, and the
  hints are in `a_text_hint_pasted_gives_a_value`. SPEC §13.3 "What they read" and the
  `VALUE` note in §13.1 are updated.
- **F4, fixed in fdaa2d9.** A format that isn't text is `type` "TEXT's format is text,
  found number" (or bool, date, list), with the hint "write the format in quotes, such
  as `"0.00"`", in every mode. Excel mode follows the rest of `TEXT`'s mismatches
  until phase 6. Red test, a hint-paste case, and the SPEC §13.3 mismatch bullet.
- **F5, fixed in 04e3161.** The phase file has a `### Deviations` section covering
  (a)–(c) and every other user-visible change. The `TEXT(blank)` note now says
  `blank` outside Excel mode and `type` "found blank" for an empty cell in Excel mode.
- **F6 and F9, fixed in 68b5bc0** (tags and SPEC text, no behaviour change, so no red
  test). Microsoft's SUBSTITUTE and UPPER pages (and LOWER's) were fetched on
  2026-12-10. Neither documents overlapping instances or `ß`. `TEXT(-0.4, "0")`,
  `SUBSTITUTE("aaaa", "aa", "b", 2)` and `UPPER("Straße")` carry `# vinex-rule §13.3`
  tags, and §13.3 states each rule and that Excel doesn't document it. They cite §13.3
  until phase 6 writes §13.6, as phase 2 cited §13.2.
- **F7, fixed in 36c7bfe.** If a text is over a third of the limit, `UPPER`, `LOWER`
  and `PROPER` count the mapped length (`case_mapped_len`, a test that was red first)
  and give `limit` before building. `PROPER` is now one iterator, used both to count
  and to build. The memory limit can't see the transient allocation, so the red test
  is on the counting helper. `case_mapping_past_the_text_limit_is_a_limit_error` pins
  the boundary for all three functions and fails when the check is `>=`.
- **F8, fixed in 910ed4c.** In `PROPER`, a combining mark (General Category M) is kept
  and doesn't end the word: `PROPER("e\u{301}cole")` is `"E\u{301}cole"`. Red test.
  SPEC §13.3 defines a letter, and `oracle.py` follows.
- **F10, fixed in 5ae4cd2.** The `findmany.vx` ceiling is 30 s, against about 12 s
  expected on Windows; `concatmany.vx` is 10 s. Both still catch a quadratic path by
  orders of magnitude. The comment in perf.py records that the CI baselines for both
  are pending. The cheaper `&str` reading the reviewer suggested isn't done: 5.27 s on
  the laptop fits the ceiling.
