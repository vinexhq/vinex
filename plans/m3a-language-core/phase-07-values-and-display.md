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
- [ ] `1e30` → `1e30`; `2^200` → `1.60694e60`; `1e-30` → `1e-30`; `3.3e15 IDR` →
      `3,300,000,000,000,000 IDR`; `1e21 USD` → `1e21 USD`; `1e-7` → `1e-7`; `1e-6` →
      `0.000001` — case 59
- [ ] a data cell written as any of these displays reads back as the same value

### Task 3: errors in arguments
**Files:** `src/eval.rs` (generic argument check before built-ins; `sort by`),
`src/functions.rs` (functions that handled errors themselves), `src/value.rs` (`&` with
held errors), `tests/cli.rs`, `SPEC.md` (§12.2)
**Acceptance criteria:**
- [ ] `XLOOKUP(1/0, [1,2], [3,4])`, `SWITCH(1, 1/0, "x", "y")`, `TEXT(1/0, "0.00")`,
      `"a" & [1, 1/0]` → `div-zero`; `"a" & t` → `type`; `XLOOKUP(5, [1 USD, 5 USD], [3, 4])`
      → `unit-mismatch`; `t sort by b` with `b` = `1/0` in row 2 → `div-zero` located at that
      cell — case 60

### Task 4: blanks and lists holding errors
**Files:** `src/ops.rs` (comparisons, `to`), `src/functions.rs` (blank arguments, lookups),
`src/eval.rs` (condition error hint), `src/report.rs` (lists in exit codes and
diagnostics), `SPEC.md` (§8.2 hint rule, §9.6, §9.7, §14.4)
**Acceptance criteria:**
- [ ] with a blank `x`: `CONCAT("a", x)`, `LEN(x)`, `x to km`, `SWITCH(x, 1, "a", "b")`,
      `XLOOKUP(x, t.a, t.b)`, `YEAR(x)`, `x == blank` → `blank` each, the last with hint
      `ISBLANK(x)` — case 61
- [ ] `t` with `r` = `EU`, blank, `US`; `eu = t where r == "EU"` → `blank` naming row 2 and
      `r`, hint with `not ISBLANK(r) and …` and `(r ?? "") == …` — case 62
- [ ] `x = [1, 1/0]`, `l = [1, [2, 1/0]]` → `check --json` exit 1, `div-zero` with `names`
      `["x[2]"]` and `["l[2][2]"]`; `IFERROR(x, 0)` is the list — case 63

### Task 5: milestone close
**Files:** `tests/contract.rs` (`PENDING` empty), `README.md` (JSON and status),
`plans/m3a-language-core.md` (deviations, if any), `SPEC.md` (any example annotations that
changed)
**Acceptance criteria:**
- [ ] `PENDING` is empty; every case 1–64 passes
- [ ] `vinex calc --check SPEC.md README.md examples/*.vx` exit 0; no diagnostic other than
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
- [ ] cases 58–64 delivered; `PENDING` empty
- [ ] gates green; SPEC §8.2, §9.6, §9.7, §11.2, §12.2, §14.4 updated
- [ ] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)
