# Phase 6: Units, rates and the `convention` warning

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phases 1–5 delivered the output contract, parsing, tables and annotations.
This phase fixes units and currencies — audit findings C4, C9, C12, C13, C14, C16, C24,
C26, C27, C30, C33, C36 (`plans/prototype-audit/area-c.md`) — and adds the **`convention`
warning** (roadmap §6 and roadmap D5: `month` stays 1/12 of a 365.2425-day year, and
conversions between `month`/`year` and fixed-length units warn).

Read in the design: **§1.3** (the warning, its triggers, which commands report it, the
request-first order), **§1.4** rows "Plurals of custom units", "Date arithmetic", and the
second table's rows "Rates (D2)", "Units in a quantity literal", "Built-in unit names",
"Currencies"; §2 rows for these findings; §3 rows §6.3, §8.3–§8.5, §12.1, §17.2 and the
"Language and files" breaking changes; §5 rows ISO 4217, rate consistency, `convention`
attribution; §6 noise rows; §7 cases 46–57.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD; gates green before every commit:
`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`,
`cargo run -q -- calc --check SPEC.md`, `cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings`). Commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. No network during evaluation
(§14.6); the ISO script may fetch at development time only. SPEC in the same phase. List
user-visible deviations at the end.

### Rules this phase implements (design, signed off)

- **Rates (D2; C4, C12, C13):** declared rates must agree — every loop multiplies to 1
  within one part in 10⁹. A component (currencies connected by rates) holding a loop that
  doesn't is in conflict: **every** conversion between two of its currencies is
  `rate-conflict` (whatever path), other components work; results don't depend on
  declaration order. One static `rate-conflict` per conflicting component, at the last
  rate in file order that lies on a loop (rates on loops = non-bridge edges, independent of
  order), listing the rates on loops, hint to delete one ("vinex converts through a tree of
  rates; keep one path between two currencies"). "A direct rate always wins" is removed. A
  pair declared both ways is `duplicate-name`; a self-rate is `parse`; identical duplicates
  stay allowed. Algorithm: spanning tree per component, exact rational check per non-tree
  rate; bridges in linear time.
- **Unit literals (C9, C16):** after the space the unit expression continues across `*`/
  `/` without spaces and every name must be a unit: `100 USD/users` → `unknown-unit`
  (`users`), hint "to divide by the value `users`, write `100 USD / users`" (when such a
  value exists). Repeated dimensions combine left to right, first unit wins: `1 km*m` →
  `0.001 km^2`.
- **Built-in names and aliases (C14, C27):** declaring a unit named like a built-in unit or
  alias (case-sensitive) is `duplicate-name` ("`hour` is a built-in unit (`h`)"). Aliases
  added: each word unit's singular, plural and British spelling (`centimetre(s)`,
  `litre(s)`…), `hr(s)`, `min(s)`, `sec(s)`, `yr(s)`, `kilobyte(s)`…`petabyte(s)`,
  `kilowatt(s)`, `megawatt(s)`, `kilojoule(s)`; SPEC §8.3 lists the full set.
- **Plurals (D11; C26):** `+es` after `s`, `x`, `z`, `ch`, `sh`; consonant + `y` → `ies`;
  else `+s`; `unit person (people)` declares an irregular plural, `unit dozen (dozen) = 12`
  an invariant one; a unit named like another's name or plural is `duplicate-name`.
- **Currencies (C24):** ISO 4217 List One from SIX at a pinned publication date (record it
  in SPEC §8.3), generated into `src/iso4217.rs` by `scripts/iso4217.py`; minor units from
  the list (`CLF`, `UYW`: 4); codes without a minor unit (`XAU`, `XDR`) display like plain
  numbers; `XTS`, `XXX` excluded; withdrawn codes are `unknown-unit` with the successor as
  hint (`ZWL` → `ZWG`, `ANG` → `XCG`).
- **Hints and messages (C30, C33):** unknown-unit suggestions rank case-aware; currency
  codes only for upper-case input; at most 3. Duplicate-rate messages show the rate as
  displayed; the missing-rate hint is "declare how many JPY one EUR is worth: `rate EUR = n
  JPY`".
- **Dates (C36):** `date ± n` accepts any fixed-length time that is a whole number of days;
  a fraction of a day is `type` "dates move by whole days"; `month`/`year` keep the EDATE
  hint.
- **`convention` (design §1.3):** a conversion between a calendar unit (`month`, `year`,
  units declared from them) and a fixed one (`ms`, `s`, `min`, `h`, `day`, `week`, units
  declared from them) warns; calendar↔calendar and fixed↔fixed never. Triggers: `to`;
  aligning units for `+`, `-`, comparisons (also inside `where`, `sort by`, `t[pred]`,
  `XLOOKUP`, `MATCH`, conditional aggregates); first-unit-wins in `*`/`/`; finance period
  arguments; `SUM`/`MIN`/`MAX` of mixed units; a data cell converted into its column's unit
  (once per column, at the first such cell); a computed result converted into its header's
  unit (once per column). Once per formula or column and unit pair, at the converting
  expression. `check`/`calc` report all; `get`/`eval`/`set`/`inputs` evaluate the request
  **before** the whole-file stale check and report the warnings raised meanwhile (no
  per-value warning sets). Never changes the exit code. Message: "months to days uses 1
  month = 30.436875 days (1/12 of a 365.2425-day year)", hint "for calendar months, use
  EDATE(date, n)". `UnitDef` needs a "calendar" flag propagated to declared units.

## Tasks

### Task 1: rate consistency
**Files:** `src/units.rs` (rate graph, components, bridges, conflict), `src/doc.rs` (static
error per component, reverse pairs, self-rates), `src/report.rs`, `tests/cli.rs`, `SPEC.md`
(§6.3, §8.5, §12.1)
**Acceptance criteria:**
- [x] `r4.vx` (audit C4: EUR=1.08 USD, USD=5 BRL, EUR=0.85 GBP, GBP=150 JPY, JPY=0.1 BRL,
      `a = 1 EUR to BRL`) plus `b = 1 EUR to USD` and a separate `rate CHF = 11 SEK` with
      `c = 1 CHF to SEK` → `check` exit 1, one static `rate-conflict` at line 6 listing the
      loop; `a`, `b` `!rate-conflict`; `c` = `11 SEK`; same results with the rate lines in
      reverse order — case 46
- [x] `rate EUR = 1.08 USD` / `rate USD = 0.5 EUR` → `duplicate-name` at 3:6;
      `rate EUR = 1.08 EUR` → `parse` — case 47

### Task 2: unit literals, built-in names, aliases, plurals
**Files:** `src/parser.rs` (unit expressions), `src/units.rs` (aliases, plurals, clashes,
literal combination), `src/doc.rs` (`unit name (plural)`), `tests/cli.rs`, `SPEC.md`
(§6.3, §8.3, Appendix A `unit_decl`)
**Acceptance criteria:**
- [x] `users = 50` / `per_user = 100 USD/users` → `unknown-unit` at 3:20, hint
      "write `100 USD / users`" — case 48
- [x] `unit hour` → `duplicate-name`; `unit Hour` → ok; `unit box` / `unit boxes` →
      `duplicate-name` — case 49
- [x] `1 km*m` → `0.001 km^2`; `SQRT(4 km*m)` → `0.0632456 km` — case 50
- [x] `unit box`: `3 box * 1` → `3 boxes`; `unit key`: `3 keys`; `unit person (people)`:
      `2 people` — case 52
- [x] `2 centimetres to m` → `0.02 m`; `2 hrs to min` → `120 min`; `1 kilobyte to B` →
      `1,000 B` — case 53

### Task 3: ISO 4217 table, hints, messages, dates
**Files:** `scripts/iso4217.py` (new), `src/iso4217.rs` (new, generated), `src/units.rs`
(use the table; hint ranking; messages), `src/ops.rs` (date ± whole days; missing-rate
hint), `SPEC.md` (§8.3, §8.4)
**Acceptance criteria:**
- [x] `1 VED` → `1 VED`; `1 ZWL` → `unknown-unit` hint `ZWG`; `1.23456 CLF` → `1.2346 CLF`;
      `2 XAU` → `2 XAU` — case 51
- [x] `3 foo` → hint "did you mean `foot`?"; `3 usd` → hint `USD` only — case 54
- [x] `1 EUR to JPY` with no rate → hint "declare how many JPY one EUR is worth:
      `rate EUR = n JPY`" — case 55
- [x] `2026-01-01 + 24 h` → `2026-01-02`; `+ 36 h` → `type` "dates move by whole days" —
      case 56

### Task 4: POC — request-first evaluation order
**Files:** `src/main.rs` (`get`, `eval -f`, `set`, `inputs`: evaluate the request, then the
stale check), `src/eval.rs` (runtime warnings collected while evaluating),
`plans/m3a-language-core/phase-06-units-rates-convention.md` (notes)
**Acceptance criteria:**
- [x] request results and stale warnings unchanged on the whole suite; timing of `get` on
      the last of 50,000 values each reading one converting value recorded (release),
      within 1.1× of the pre-phase build

### Task 5: the `convention` warning
**Files:** `src/units.rs` (calendar flag, detection in `ratio`/`mul` callers),
`src/eval.rs` / `src/ops.rs` (once per formula or column and unit pair, location),
`src/report.rs`, `tests/cli.rs`, `SPEC.md` (§8.3, §12.1 warnings, §17.2 resolved)
**Acceptance criteria:**
- [x] `vinex eval "3 months to days" --json` → value `91.3106 days`, one warning `convention`
      at 1:10; `vinex eval "1 year to months"` → none; SPEC §13.2's
      `PMT(6%/year to %/month, 30 years, 300_000 USD)` → none; a 1,000-row computed column
      `d = m to days` → exactly one; a `days` column with a cell `1 month` → one, at the
      cell; `t where d > 1 month` over a `days` column → one, at the comparison — case 57

## Adversarial inputs to time (release; Notes, not assertions)
- 300 currencies with 10,000 rates: consistent; and with one conflicting rate at the end.
- A 100,000-row computed column converting months to days in every row (one warning).
- `get` of the last of 50,000 values each reading one converting value.
- A 100,000-row `SUM` over mixed `month`/`day` quantities.

## Noise check
On the implementation, over SPEC.md, README.md, `examples/` and the fuzz corpora:
`convention`, value names inside units (C9), rate loops and reverse pairs, built-in unit
redeclarations, user units named like new aliases or ISO codes. SPEC, README and examples
must have 0 hits; report the hit lists against design §6 (convention 4 corpus files, C9
101, rate loops 0, built-in redeclared 3, new alias/ISO clash 0).

## Differential check
Pre-phase vs phase build over the same inputs. Expected classes: C9 errors, combined unit
literals, rate conflicts and duplicates, unit-name clashes, plural display, alias additions,
ISO table changes (minor units, new and withdrawn codes), `convention` warnings, date
messages. Everything else unchanged.

## Phase acceptance
- [x] cases 46–57 delivered
- [x] gates green; SPEC §6.3, §8.3, §8.4, §8.5, §12.1, §17.2, Appendix A updated
- [x] timings, noise check and differential run reported; user-visible deviations listed

## Notes (implementation)

### Task 4 (POC): request-first order
- Result recorded in the design doc §6 ("Request-first order"). The evaluator collects
  runtime warnings in order (`Evaluator::warnings`, deduplicated per formula or column and
  unit pair, text made when reported); `get`, `eval` and `set` report the prefix raised
  before their stale check. `set` now evaluates its request before the `--write`
  read-back. `inputs` only evaluates literal inputs, which never convert, so it reports
  none (no change).
- The first producer (`to`) landed with the mechanism so it could be tested end to end
  (`eval "3 months to days"`); the other triggers are Task 5.
- Timing (release, `get v50000`, 50,000 values each reading its own converting value):
  pre-phase 0.65 s, phase 0.70 s (1.08×).

### Task 5: the `convention` triggers
- `to`, `+`/`-`/comparisons (and so `where`, `sort by`, `t[pred]`), `SUM`/`MIN`/`MAX` and
  finance period arguments note through `ops::value_in`; the first unit winning in `*`/`/`
  notes in `Registry::mul`. A literal whose unit combines calendar and fixed time
  (`20 days/month`) warns where it is read: the parser records the pair with the literal
  (review B1).
- A literal cell that converts (a data cell into its column's unit, `20 days/month` in a
  data or grid cell) is recorded by the builder and warned when the evaluator reads it
  (review S4): once per column (or grid cell) and unit pair, at the first such cell read;
  `check`/`calc` read every cell. `set` writing such a cell reports it at the cell.
- A computed result converted into its header's unit (`d: days = m`) is raised in
  `post_process`, at the formula as written, once per formula and unit pair.
- `XLOOKUP`, `MATCH` and the conditional aggregates don't exist yet (M3b): they will
  compare through `ops`, which notes.
- Case 57 delivered.

### Phase review N6 (phase 5): typed columns type-check formula results
- Done here (same path as a computed result converted into its header's unit): a formula
  cell or computed column whose result is of another type than the column's is a `type`
  error at the formula (SPEC §9.3). Errors the column gives a formula are now located at
  the formula as written, not at the blank before it (one column later).

### Timings (release, aarch64-apple-darwin; pre-phase = db4b4cf)
| Input | Pre-phase | Phase |
|-------|----------:|------:|
| 10,000 rates between the 176 ISO 4217 currencies (300 don't exist), consistent, `check` | errors¹ | 0.08 s |
| the same with one conflicting rate at the end | errors¹ | 0.07 s (one `rate-conflict`) |
| 100,000-row column `d = m to days` + `SUM`, `check` | 0.42 s | 0.46 s (one warning) |
| `get v50000` of 50,000 values each reading one converting value | 0.67 s | 0.72 s |
| the same with no conversion warning (`to years`) | 0.65 s | 0.64 s |
| 100,000-row `SUM` over mixed `month`/`day` cells | 0.29 s | 0.31 s (one warning) |
| 100,000 plain declarations / 100,000 unit literals | 0.47 / 0.77 s | 0.47 / 0.78 s |

¹ pre-phase rejects 2,577 of these rates (codes missing from its table, and pairs it took
as reverse duplicates). The 50,000-warning case costs ~1 µs a warning; the text is made
once per unit pair. `perf.py --enforce aarch64-apple-darwin`: every case within its limit,
with two new enforced cases (ceiling 2 s): `rates.vx` 0.09 s, `convention.vx` 0.46 s.
Fuzz 60 s: `calc` 15,037 runs, `document` 20,685 runs, no crash.

### Noise check (phase binary, `calc --json`/`eval --json`; 55,947 inputs)
SPEC.md, README.md, `examples/`: 0 hits for every rule. Corpus (design §6 in brackets):
`convention` 4 files [4] (mutated `month → h`, `month → s`); value name inside a unit
(C9) ~114 files [101] (unknown-unit where the old parse divided by an unknown value or
failed to parse); rate loops 0 [0], reverse pairs 0; built-in unit redeclared 3 new [3]
(22 more already errored as "declared differently" and now say "is a built-in unit");
user unit named like a new alias or ISO code 0 [0].

### Differential (db4b4cf vs phase, `calc --json` on copies; `eval --json` for the
expression corpora)
55,947 inputs, 54,194 identical, 1,753 differ, every one in an expected class:
- 1,477 message/hint text: unknown-unit suggestions ranked case-aware and nearest only
  (C30; 1,343), the missing-rate hint (39), built-in redeclaration wording (22), "declare
  it with `unit …`" where no unit is near (89).
- ~170 C9 / combined literals: `parse`, `unknown-name` → `unknown-unit` (unit expressions
  continue across `*` and `/`).
- 99 column shifts by one: column-unit errors located at the formula (N6 fix).
- 25 + 34 new `type` errors: formula results in typed columns (N6).
- 5 malformed plural declarations (parse message), 2 self-rates (`parse`), 4 `convention`
  warnings, 1 new ISO code (`USN`) no longer unknown.
- SPEC.md: the old binary fails on the new spec examples (plurals, combined literals);
  README and `examples/` identical.

### Review fixes (reviews/m3a-language-core/phase-06-units-rates-convention.md)
- **Deviation (S1, user-visible):** rates must agree **exactly** around every loop (the
  signed-off rule said within one part in 10⁹). The tolerance was checked against a tree
  picked by currency code, so renaming a currency could change the verdict; exact agreement
  composes, so it can't. A loop whose product passes the number limits counts as
  disagreeing (SPEC §8.5).
- **Decision (S8):** `2 USD*A1` in a grid stays an `unknown-unit` error (C9), with the hint
  "to multiply by the cell `A1`, write `2 USD * A1`".
- B1: unit literals mixing calendar and fixed time warn `convention` (no exemption).

