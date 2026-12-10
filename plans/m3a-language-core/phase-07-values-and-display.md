# Phase 7: Values, blanks, errors and display

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phases 1–6 delivered the output contract, parsing, tables, annotations, units,
rates and the `convention` warning. This last phase settles how errors and blanks flow
through built-ins and how numbers display: audit findings B-S4, B-S5, B-N5
(`plans/prototype-audit/area-b.md`), C11, C22, C28 (`area-c.md`), and the roadmap §6 row
for §11.2 (compact display of huge and tiny magnitudes). It ends the milestone: `PENDING`
in `tests/contract.rs` must be empty.

Read in the design: **§1.5** (display rules, rounding), **§1.4** rows "Small per-unit
currency amounts", "Percent display of tiny values; percent hint rules", "A list that
contains an error", "`blank == blank`", and the second table's row "Errors and blanks in
arguments"; §2 rows for these findings; §3 rows §8.2, §9.6, §9.7, §11.2, §12.2, §14.4; §7
cases 58–64.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD; gates green before every commit:
`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`,
`cargo run -q -- calc --check SPEC.md`, `cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings`). Commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. SPEC in the same phase. List
user-visible deviations at the end.

### Rules this phase implements (design, signed off)

- **Small values (D5; C11, C28):** for currencies (their minor unit, `d` decimals), percent
  and per mille (`d` = 2): when a non-zero value's magnitude is below `10^(1-d)` and
  rounding to `d` decimals changes it, show 3 significant digits instead. Other numbers
  keep "4 decimals, or 6 significant digits when that shows more". Display rounds half away
  from zero (as today; arithmetic's half-even is unaffected).
- **Huge and tiny (D4):** a shown number (after `%`/`‰` scaling) with magnitude ≥ 10²¹, or
  non-zero and below 10⁻⁶, is scientific: 6 significant digits, trailing zeros trimmed,
  `e`, exponent, no grouping (`1.5e25 USD`, `2e-8 USD`, `1e-10%`). The small-value rule
  applies first. Reads back as a literal and a data cell. JSON `value` keeps 34 digits
  (phase 1's notation).
- **Percent hint (rule text only; per-function work is M3b's B-N1):** kept by `+`/`-`
  between percents, `to %`, and functions returning one of their arguments or a mean of
  them when every numeric argument is a percent. Write it in SPEC §8.2.
- **Errors in arguments (B-S4):** a built-in given an error in a scalar argument returns
  the first such error, except `IFERROR`, `IFNA`, `ISERROR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`
  and the lazy forms (which see only what they evaluate). `sort by` a column with an error
  cell is that cell's error (with its origin). Text made from a value holding an error
  (`&`, `CONCAT`) is that error; `"a" & t` (a table) is `type`.
- **Blanks (B-S5, B-N5, D6):** outside Excel mode a blank scalar argument is a `blank`
  error, except `ISBLANK`, `??`, `IF`/`IFS`/`SWITCH` branches and `IFERROR`/`IFNA` values
  (passed through), and aggregates, which skip blanks inside lists and columns. A blank
  lookup key is a `blank` error; blank cells in a lookup list never match. `x to km` on a
  blank is `blank`. Every comparison with a blank is a `blank` error, `blank == blank`
  included (hint `ISBLANK(x)`). Conditions keep §9.6 (a blank error in any row is the
  expression's error); the error names the row and column and hints `where not ISBLANK(r)
  and r == "EU"` or `where (r ?? "") == "EU"`.
- **Lists holding errors (C22):** a list is a value, not an error (`IFERROR(x, 0)` returns
  it), but a top-level list holding an error at any depth (up to 256) counts like a table
  holding an error cell: exit 1, diagnostic `names` `["x[2]"]`, `["l[2][2]"]`.

## Tasks

### Task 1: small values and rounding
**Files:** `src/value.rs` (`fmt_num`), `src/num.rs`, `tests/cli.rs`, `SPEC.md` (§11.2)
**Acceptance criteria:**
- [x] `0.0004 USD/kWh` → `0.0004 USD/kWh`; `0.015 USD` → `0.015 USD`; `0.001%` → `0.001%`;
      `0.000137 to %` → `0.0137%`; `12.345 USD` → `12.35 USD`; `5.001 USD` → `5 USD`;
      `0.125 USD` → `0.13 USD`; `1/3 to %` → `33.33%` — case 58

### Task 2: scientific display
**Files:** `src/value.rs`, `src/num.rs`, `tests/cli.rs`, `SPEC.md` (§11.2)
**Acceptance criteria:**
- [x] `1e30` → `1e30`; `2^200` → `1.60694e60`; `1e-30` → `1e-30`; `3.3e15 IDR` →
      `3,300,000,000,000,000 IDR`; `1e21 USD` → `1e21 USD`; `1e-7` → `1e-7`; `1e-6` →
      `0.000001` — case 59
- [x] a data cell written as any of these displays reads back as the same value

### Task 3: errors in arguments
**Files:** `src/eval.rs` (generic argument check before built-ins; `sort by`),
`src/functions.rs` (functions that handled errors themselves), `src/value.rs` (`&` with
held errors), `tests/cli.rs`, `SPEC.md` (§12.2)
**Acceptance criteria:**
- [x] `XLOOKUP(1/0, [1,2], [3,4])`, `SWITCH(1, 1/0, "x", "y")`, `TEXT(1/0, "0.00")`,
      `"a" & [1, 1/0]` → `div-zero`; `"a" & t` → `type`; `XLOOKUP(5, [1 USD, 5 USD], [3, 4])`
      → `unit-mismatch`; `t sort by b` with `b` = `1/0` in row 2 → `div-zero` located at that
      cell — case 60

### Task 4: blanks and lists holding errors
**Files:** `src/ops.rs` (comparisons, `to`), `src/functions.rs` (blank arguments, lookups),
`src/eval.rs` (condition error hint), `src/report.rs` (lists in exit codes and
diagnostics), `SPEC.md` (§8.2 hint rule, §9.6, §9.7, §14.4)
**Acceptance criteria:**
- [x] with a blank `x`: `CONCAT("a", x)`, `LEN(x)`, `x to km`, `SWITCH(x, 1, "a", "b")`,
      `XLOOKUP(x, t.a, t.b)`, `YEAR(x)`, `x == blank` → `blank` each, the last with hint
      `ISBLANK(x)` — case 61
- [x] `t` with `r` = `EU`, blank, `US`; `eu = t where r == "EU"` → `blank` naming row 2 and
      `r`, hint with `not ISBLANK(r) and …` and `(r ?? "") == …` — case 62
- [x] `x = [1, 1/0]`, `l = [1, [2, 1/0]]` → `check --json` exit 1, `div-zero` with `names`
      `["x[2]"]` and `["l[2][2]"]`; `IFERROR(x, 0)` is the list — case 63

### Task 5: milestone close
**Files:** `tests/contract.rs` (`PENDING` empty), `README.md` (JSON and status),
`plans/m3a-language-core.md` (deviations, if any), `SPEC.md` (any example annotations that
changed)
**Acceptance criteria:**
- [x] `PENDING` is empty; every case 1–64 passes
- [x] `vinex calc --check SPEC.md README.md examples/*.vx` exit 0; no diagnostic other than
      the phases' listed ones — case 64

## Adversarial inputs to time (release; Notes, not assertions)
- Displaying 50,000 values near 10^±10000 (text and JSON `value`): no 10,000-digit
  formatting.
- `"a" & list` over a 10,000,000-item list with an error at the end.
- `SUM` over a 1,000,000-row column with a blank in every row.

## Noise check
On the implementation, over SPEC.md, README.md, `examples/` and the fuzz corpora:
`blank == blank` (design §6: 1 corpus file), and every annotation whose display text
changes (small values, scientific form); 0 hits expected in SPEC, README and examples, or
the annotation updated in this phase.

## Differential check
Pre-phase vs phase build over the same inputs. Expected classes: display of small, huge and
tiny values (and the annotations showing them), errors now propagated through built-ins,
blank errors, list error exit codes. Everything else unchanged. After the phase, the
milestone-wide differential (pre-M3a `c4db55c` vs the final commit) goes in the PR
description.

## Phase acceptance
- [x] cases 58–64 delivered; `PENDING` empty
- [x] gates green; SPEC §8.2, §9.6, §9.7, §11.2, §12.2, §14.4 updated
- [x] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)

### Deviations
1. **ISERROR, ISNUMBER and ISTEXT take a blank too** (user-visible; the design lists only
   `ISBLANK` among the blank exceptions). They look at their argument's kind, so
   `ISNUMBER(x)` of a blank is `false`, not a `blank` error, as in Excel.
2. **Aggregates take a blank given directly** (reading of the design's "and aggregates,
   which skip blanks inside lists and columns"): `SUM(x, 1)` with a blank `x` is `1`, and
   `COUNTBLANK(x)` counts it. The aggregates are `SUM`, `PRODUCT`, `MIN`, `MAX`,
   `AVERAGE`, `MEDIAN`, `COUNT`, `COUNTA`, `COUNTBLANK`.
3. **How lookups match** (user-visible; the design gives only the `unit-mismatch` case):
   `XLOOKUP` and `SWITCH` match as `==` does, except that values of different kinds
   (`XLOOKUP("b", [1, "b"], …)`) and error cells never match, as before; a quantity of
   another dimension is `unit-mismatch` (case 60), for `SWITCH` cases too.
4. **Case 60's last check corrected to D1** (test-only): `t sort by b` is the cell's
   `div-zero`, located where it started (`b`'s formula, line 3), with `t[2].b` at line 6
   as its cause, as every read of a computed cell's error is. The case asserted
   `line == 6`, which no read of a computed cell gives.
5. *(Withdrawn after review F8.)* Lists holding errors were named only from the first
   value holding them. Each value holding a list another value holds is now named once,
   by the path to it (`y[1]`, `w`), under the shallowest error the list holds, which
   keeps `check` linear (300 values each holding a 100,000-error list: 0.71 s, as before).
6. **`&` with a table no longer reads its cells**: it is a `type` error (SPEC §9.6 says
   so), and so is a table given to a text function where it takes text (`UPPER(t)` was
   `"TABLE (2 ROWS)"`; review F10). Text made from a list or row holding an error looks through every item, not only
   the 10 shown.
7. **The small-value rule's three digits carry into scientific form**: `1.23e-7 USD` (the
   design: "the small-value rule applies first"). A value that rounds up to `10^(1-d)` at
   three digits isn't small: `0.09996 USD` is `0.10 USD`.
8. **The aggregates follow §8.2's percent rule** (per-function work assigned to M3b's
   B-N1, done here because §8.2 now states the rule): `AVERAGE` and `MEDIAN` (either
   count) keep the percent, and `MIN`, `MAX` and `MEDIAN` keep it only when every number
   they read is a percent, so `MIN(5%, 1)` is `0.05` (it was `5%`) and
   `MEDIAN(1, 5%, 10%)` is `0.1`. Functions that pick one value (`FIRST`, `IF`, …) keep
   that value's hint, as §8.2 now says.
9. *(Withdrawn after review F9.)* An error argument won over a wrong argument count for
   built-ins whose count was checked inside the function. Every built-in's count is now
   checked before its arguments are evaluated: `LEN("a", 1/0)` is `arg`.

### Timings (release, aarch64-apple-darwin)
- 50,000 values near 10^±9900 (61 digits), `get t`: 22.5 s before, 1.1 s after (text);
  23.1 s → 2.0 s (JSON). Enforced in `scripts/perf.py` (`magnitudes.vx`, ceiling 5 s;
  `magnitudes_json.vx`, 6 s).
- 5,000 values of 1,000 digits near 10^±9000: 0.65 s → 0.22 s (text), 0.33 s (JSON).
- `"a" & x` with `x` a 10,000,000-item list ending in `1/0`: 7.1 s (6.96 s before, when it
  gave text); parsing the 20 MB literal dominates.
- `SUM` and `COUNTBLANK` over a 1,000,000-row column of blanks: 0.90 s (0.88 s before).
- `check --json` of a 100,000-item list of `1/0` and a 1,000,000-item list of one error:
  1.6 s, 29 MB of JSON (each item named, as table cells are).
- Review F1: 10,000 rows of `TEXT(a, "0") & L`, `L` a 1,000,000-item list, `COUNTA` of the
  column: 1.03 s before the phase (2060b1a), 35.3 s at 562c09d, 1.03 s after c66c6fc.
  Enforced in `scripts/perf.py` (`textlist.vx`, ceiling 3 s; 0.63 s).
- Review F8: `check --json` of 300 values each holding one 100,000-error list: 0.71 s
  (0.71 s before, when the holders weren't named); 300,000 values each holding a shared
  list twice: 2.4 s (2.1 s before; 28 MB of JSON instead of 20, the holders now named).

### Commits
- Task 4 was split into four commits (blanks; condition hint; lists; the percent hint) to
  keep each within the file limit. The first split staged one line of `src/functions.rs`
  (`ops::lookup_key` in `xlookup`) in the wrong place, leaving three red commits; the
  branch was then rebased onto e4de31d and those commits replaced by 8747934, 13eb652 and
  aec1209, which are green, followed by b5382bf.
- Review fixes, one commit per finding, each green on its own: c66c6fc (F1), 06ba574
  (F1b), 0035f9d (F2), b52c39d (F3), 10a2e74 (F4), 5104199 (F5, F11), aa3d6af (F6),
  a235e83 (F8), 1e0c7ab (F7), 7e0b7c7 (F9), bc41e52 (F10), 17addff (F12).

### Differential (2060b1a vs this phase, `calc --json` on copies)
35,506 inputs (SPEC.md, README.md, `examples/`, the `calc`, `document` and `markdown` fuzz
corpora); 473 differ, every one in a listed class:
- scientific display of huge and tiny values: 190 files;
- `sort by` a key column with an error cell (B-S4): about 270 files: the old `type`
  "cannot compare error with error" / "number with error" goes away and the sorted value is
  the cell's own error (`type`, `blank`, `unknown-unit`, `parse`); a one-row sort that used
  to give a table now gives that error;
- a condition's blank error naming its column (D6): 6 files;
- small amounts with 3 significant digits (`0.09 USD` → `0.0876 USD`): 2 files;
- SPEC.md: only the examples this phase added (the old build computes them the old way).
README.md and `examples/` don't differ. No exit code changed in the corpora: no corpus file
has a top-level list holding an error.

### Noise check
`blank == blank`: no file in the corpora or README (SPEC uses it once, in the new §9.7
example, as `ISERROR(x == blank)`). Annotations whose display changes: none in SPEC,
README or `examples/` besides this phase's new examples.

### Fuzz
`cargo +nightly fuzz run calc` and `document`, 60 s each at 11deb06: 15,714 and 21,368 runs,
no crash, no timeout.
