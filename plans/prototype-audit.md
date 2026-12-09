# Prototype audit (M0)

- **Date:** 2026-12-08
- **Commit audited:** `941c108` (main after PR #1), debug build
- **Method:** three fresh adversarial reviewer agents, one per area, each checking its code
  against SPEC and reproducing every finding by running the binary. Items already listed in
  `plans/roadmap-0.1.md` §4 were excluded.
- **Full reports** (scenarios, file:line, expected behaviour, and what was checked and found
  correct): [area A — syntax and files](prototype-audit/area-a.md),
  [area B — evaluation and built-ins](prototype-audit/area-b.md),
  [area C — numbers, units, display, CLI](prototype-audit/area-c.md).
- **IDs:** `A…` and `C…` as in their reports. Area B uses `B1`–`B13` for blockers and
  `S…`/`N…` for should-fix/nits; here those are written `B-S…` and `B-N…`.

## Summary

| Area | Blockers | Should-fix | Nits | Total |
|------|---------:|-----------:|-----:|------:|
| A — syntax, file structure, Markdown, writes | 10 | 20 | 14 | 44 |
| B — evaluation, built-ins | 13 | 20 | 9 | 42 |
| C — numbers, units, display, CLI | 10 | 15 | 11 | 36 |
| **Total reported** | **33** | **55** | **34** | **122** |

After merging duplicates (below): **112 distinct findings**. None rejected.

**What it means.** Nothing contradicts the roadmap's direction, but the scope moved:

1. **Crashes, hangs and file corruption are more widespread than §4 said.** One-line inputs
   crash (`PMT(0, 0, 100)`, `rate EUR = 0 USD`, `1.5e-9223372036854775808`) or hang
   (`1e999999`, `ROUND(1.5, 100000000)`); `calc` and `set --write` corrupt files in seven
   distinct ways.
2. **The evaluator needs a static resolution pass, not only an iterative rewrite.** Cycle
   detection is dynamic, so results depend on evaluation order (B6–B9), unknown names hide
   behind untaken branches and `IFERROR` (B11), and predicates lose their enclosing scope
   (B10).
3. **Silent wrong values** beyond §4: invalid dates become subtraction (`2026-02-29` →
   `1,995`), typed columns double-scale units (`25 bp` in a `%` column → 0.0025%), a `‰`
   column reads as `%`, `FV` is off by 12× with a monthly payment, value names inside unit
   expressions divide (`100 USD/users`), text functions see display-formatted numbers.
4. **About 20 spec questions** need answers in the milestone design docs (listed below).

Roadmap change: M1 and M3 are each split into two milestones (see "Roadmap impact").
Re-signed off 2026-12-08 and applied to `plans/roadmap-0.1.md`.

## Duplicates merged

| Canonical | Also reported as | Finding |
|-----------|------------------|---------|
| A11 | B-S18, C1 | invalid date literals become subtraction |
| A1 | C2 (part) | huge exponent literal hangs; exponents truncated to `u32` |
| B4 | C2 (part) | `ROUND` digit count wraps, panics, hangs |
| A2 | C3 | zero `unit`/`rate` factor crashes on conversion |
| A5 | C7 | writes to rows with missing cells corrupt the table |
| A6, A9 | C8 | computed text and `set` values written unescaped (`\|`, newlines) |
| A10 | C5 | `set --rate --write` rewrites the wrong `rate` line |
| A8 | C19 | Markdown fences not matched per CommonMark |
| A20 | C20 | one CRLF line converts the whole file to CRLF |
| A15 | C23 | unknown pragma versions accepted |

## Mapping to milestones

### M1a — Safe files and no crashes *(new split of M1)*

*Updated by the M1a design (2026-12-08): A11, C29 and the date-range part of B-S19 move here from M3a/M3b (the `DATE` year rule stays in M3b), and the parser nesting limit moves here from M1b.*

No process abort or hang on any input; every write correct and idempotent.

- Crashes and hangs: A1, A2, B1, B2 (crash; exact value in M8), B3 (crash part), B4, B5,
  C2, A42
- File writes: A5, A6, A7 (write side), A9, A10, A20, C6, C18
- Markdown extraction: A8, A16, A27, A37
- Plus the roadmap's M1 items: CI skeleton, input rules, atomic writes, symlink rules,
  output sanitising, fuzz targets (the `calc` target asserts idempotence)

### M1b — Evaluator rewrite *(new split of M1)*

Static name resolution and dependency graph, iterative evaluation, limits.

- Order-dependent results and false cycles: B6, B7, B8, B9, B-S13, B-N6
- Static errors: B11 (unknown names found without evaluating)
- Scope: B10 (predicates see function parameters and the current row; spec change for
  referring to the outer row)
- Limits: B-S15 (step budget per value, not per command)
- Memory: max-range literals amplify memory about 720× (found in the M1a phase 1 review,
  S4). A 329 KB file of 20,000 `vN = 1e10000` lines peaks at 237 MB RSS for `check` and
  `get` (release, macOS arm64, after the phase 1 fix that made building them fast: 1.0 s).
  At the 50 MB file limit that is tens of GB, so the process is killed instead of reporting
  `limit`. Owner: M1b's memory limit (SPEC §14.6's 256 MB); `scripts/perf.py` measures the
  time of this case
- Plus the roadmap's M1 items: iterative evaluation, nesting limit, work accounting,
  row-invariant caching, structural and resource limits, performance cases

### M2 — Text safety

- A23 (names differing only by case), A28 (identifier characters per XID)

### M3a — Correct language core *(new split of M3)*

Parsing, tables, units, rates, display, JSON, CLI behaviour.

- Lexing and parsing: A11, A12, A17, A29, A30, A31, A32, A35, A44
- Declarations and names: A15, A21, A22, A36
- Tables and grids: A3, A4, A7 (read side), A13, A14, A24, A25, A26, A33, A34, A38, A39,
  A40, A41, B-S14, B-N4, C35
- Annotations: A18, A19, C10, C32, C34
- Units and rates: C4, C9, C12, C13, C14, C15, C16, C24, C26, C27, C30, C33, C36
- Display: C11, C28, C29
- Values, blanks and errors: B-S4, B-S5, B-N5, C22
- CLI: C17, C21, C31
- Plus the roadmap's M3 contract items: JSON schema v1, error text, `convention` warning
- From the M1b phase 4 review (N4): column names after `.`, `sort by` and `select` aren't
  checked statically, so `IF(false, SUM(items.qtty), 1)`, `IF(false, ROWS(items sort by
  qtty), 1)` and `IF(false, ROWS(items select qtty), 1)` pass `check` (they are `ref` errors
  only when evaluated). The static pass (`src/resolve.rs`) knows the columns of declared
  tables and their `where`/`sort by`/`limit`/`select` (`Shape::Known`): report a static
  `ref` for those three forms on known shapes.

### M3b — Built-in semantics *(new split of M3)*

Every existing built-in against Excel, with characterisation tests.

- Finance: B12, B-S1, B-S2, B-S3
- Text: B13, B-S8, B-S9, B-S12, B-N7
- Lookups, counts, maths: B-S6 (length check), B-S7, B-S10, B-S11, B-S20
- Dates: B3 (range and `DATE` year rule), B-S19
- Ordering: B-S17
- Excel mode: B-S16, B-N9
- Percent hint and messages: B-N1, B-N2, B-N3

### M6 — Read and edit commands

- A43 (`5 m ^2` spacing — `fmt` normalises it)

### M8 — Precision and remaining built-ins

- C25 (1,000-digit bound off by one), B-N8 (exponent guard), B-S6 (`XLOOKUP` match and
  search modes), B2 (exact large square roots), B5 (final exponentiation bounds)

## Spec changes to settle in milestone design docs

Each goes through the milestone's design review and human sign-off.

| Question | Findings | Milestone |
|----------|----------|-----------|
| How to refer to the outer row inside a predicate when names clash | B10 | M1b |
| Are cycles through untaken branches errors (static) or not | B-S13 | M1b |
| Table operators inside function arguments (`sort by`/`select` lists vs `,`) | A12 | M3a |
| Computed-column output that starts with `=` | A7 | M3a |
| Which `# =>` on a line is the annotation | A19 | M3a |
| Table edge cases: optional separator row, header without trailing pipe | A26, A38 | M3a |
| Blank lines inside bracketed continuation | A40 | M3a |
| Pragma position (after leading blank lines, line 2) | A15, A44 | M3a |
| User functions shadowing built-ins | A22 | M3a |
| `: percent` header alias | A34 | M3a |
| Display of small currency amounts per unit (`0.0004 USD/kWh`) | C11 | M3a |
| Display of units with only negative exponents (`5/s`) | C15 | M3a |
| Percent display of tiny values; percent hint rules | C28, B-N1 | M3a |
| Plurals of custom units | C26 | M3a |
| A list that contains an error: is the value an error | C22 | M3a |
| `blank == blank` | B-N5 | M3a |
| Date arithmetic with hours, minutes, seconds | C36 | M3a |
| Date range and the `DATE` year rule | B3, B-S19 | M3b |
| Truncating fractional integer arguments (Excel) vs rejecting | B-S7 | M3b |
| Text ordering (code points vs a collation) | B-S17 | M3b |
| `0^0` | B-S20 | M3b |
| What `LEN` counts | B-N7 | M3b |

## Roadmap impact

Changes to `plans/roadmap-0.1.md` (re-signed off and applied 2026-12-08):

| Milestone | Was | Now |
|-----------|-----|----------|
| M1 Safe core (L) | one milestone | **M1a Safe files and no crashes (M)** then **M1b Evaluator rewrite (L)** |
| M3 Correct core and JSON contract (L) | one milestone | **M3a Correct language core (L)** then **M3b Built-in semantics (M)** |
| Others | — | unchanged; M6 and M8 gain the items listed above |

Why split: M1 now mixes two different kinds of work. File safety and crash fixes are
independent, testable fixes that make the tool safe to run early; the evaluator rewrite is
one architectural change that B6–B11 show must include a static resolution pass. M3 grew by
about 60 findings; separating language-core correctness from per-function Excel semantics
keeps each PR reviewable.
