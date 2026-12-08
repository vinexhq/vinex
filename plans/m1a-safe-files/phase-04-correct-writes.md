# Phase 4: Correct writes

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Milestone M1a (design `plans/m1a-safe-files.md`, signed off) makes vinex safe on any
input. Phases 1–3 added CI, `tests/safety.rs` (`PENDING` list), crash fixes and safe file
access. This phase makes every edit `calc` and `set --write` perform correct and idempotent
(audit A5, A6, A7 write side, A9, A10, A20, A42, C6, and the design review's set findings).

Rules: `CLAUDE.md`, `.claude/rules/tdd.md`, `.claude/rules/workflow.md`; commit body ends
with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push. Move cases out of
`PENDING` as delivered; update `SPEC.md` (§9.1, §9.4, §11.1, §14.1) with the behaviour.

## The rules (design §1.5, §1.7, §1.8)

**Write engine.** One function applies edits; it rejects overlapping edits (a bug →
exit 2 with an internal-error message, never a corrupted file). Each line keeps its own
line ending (store endings per line; a new line takes the first line's ending). `calc` on an
empty `.vx` writes exactly `# vinex 0.1\n`.

**Row comments.** In a table row, an unquoted `#` that is the first non-space character after
a pipe starts the row comment when followed by a space, tab or end of line, or when no `|`
follows it on the line. The rest of the line is comment (even with `|`).
`| #ff0000 | red |` = two cells; `| 2 |  # note | see appendix` and `| 2 |  #todo` = one cell
plus a comment.

**Two kinds of written cell.**
- Computed-column output (`calc`): display form, but never mistaken for an override or a
  comment — text is encoded as below.
- Data cells (`set --write`): what the user typed, classified in order: (1) a data-cell
  literal (number incl. negative, percent, quantity, date, `true`/`false`, quoted text, `,`
  grouping) → as typed; (2) starts with `=` → formula cell as typed; (3) parses as an
  expression that is constant or references only names declared in the file → `= …`
  formula; (4) anything else → text, encoded. Re-parse the built cell; exit 2 if it doesn't
  give the same value.
- Text encoding: bare when bare text parses back to the same text; otherwise quoted with
  escapes (`\"`, `\\`, `\n`, `\t`, `\u{…}`). Quote when it contains a control character,
  starts with `=`, `"`, or `#` + space, has leading/trailing spaces, or would parse as
  another literal (`12`, `true`, `2026-01-01`, `5 USD`). `|` is always `\|`.

**Row completion.** Writing a cell in a row with fewer cells than the header, or no closing
pipe, rebuilds that row: existing cells verbatim, missing data cells empty, missing computed
cells filled, closing pipe added, row comment unchanged. Never more cells than the header;
separator rows untouched.

**`set --write`.**
- Targets resolved first; two assignments resolving to the same value or cell → usage error
  exit 2 ("`churn` is assigned more than once"), nothing written.
- A value assignment's text: one line, no control characters, and the edited declaration line
  must re-parse to the same expression; else exit 2 ("the value must be a single line" / "…").
- `--rate "EUR=1.10 USD" --write` edits the `rate EUR … USD` declaration the parser recorded
  (store each rate declaration's line and byte range in `Doc`) in the evaluated namespace —
  never prose, a `skip` block or another file. Same pair declared more than once → exit 2
  naming the lines. Only the reverse pair declared → exit 2 ("only the reverse rate is
  declared (line N); edit it by hand").

## Tasks (≤ 5 files each)

### Task 1: write engine and line endings
**Files:** `src/files.rs`, `src/report.rs`, `src/main.rs`
**Acceptance:** cases 33, 34 delivered; overlapping edits rejected (unit test).

### Task 2: row comments and cell encoding
**Files:** `src/doc.rs`, `src/value.rs`, `src/report.rs`, `SPEC.md`
**Acceptance:** cases 27, 28c delivered; and (phase 3 review S5) control characters in
computed text cells: the all-ASCII file

```
# vinex 0.1
table t
| a | b = "x\u{1b}[2Jy" | c = "p\nq" |
| - | - | - |
| 1 | | |
```

after `vinex calc t.vx`, and as the stdout of `vinex calc - < t.vx`, holds no raw control
byte (no ESC, no newline inside the row): cell `b` is written quoted with the escape
(`"x\u{1b}[2Jy"`) and cell `c` as `"p\nq"`, the row stays one line, `check` passes, `get
t.b` gives the text with a real ESC and `get t.c` the text with a real newline, and a
second `calc` changes nothing.

### Task 3: row completion
**Files:** `src/report.rs`, `src/doc.rs`, `SPEC.md`
**Acceptance:** case 26 delivered (exact "after" text in design §1.7; second `calc` no edits).

### Task 4: `set --write` rules
**Files:** `src/main.rs`, `src/doc.rs`, `SPEC.md`
**Acceptance:** cases 28, 28b, 28d, 29, 30, 31, 32, 32b delivered.

### Task 5: `calc` round-trip fuzz target
**Files:** `fuzz/Cargo.toml`, `fuzz/fuzz_targets/calc.rs`
Asserts on arbitrary `.vx` input: no panic; after applying `calc`'s edits, `check` gives the
same values and the same errors as before; a second `calc` makes no edits. 1 GB-stack thread,
panics re-raised. Findings fixed with regression tests (or `fuzz/KNOWN.md` + skip predicate
only if the fix needs M1b's evaluator rewrite).

## Phase acceptance

- [x] cases 26–34 (incl. 28b, 28c, 28d, 32b) delivered; `PENDING` updated (ea62cdb,
      2b651b6, 25215ca, b43529d, 3b590ba, 1399e83)
- [x] `calc` fuzz target (fece888): two findings fixed with regression tests (52efd58,
      8a2202a); then 120 s and 180 s local runs clean, nothing added to `fuzz/KNOWN.md`
- [x] gates green; `calc --check SPEC.md` passes
- [x] SPEC §9.1, §9.4, §11.1, §14.1 updated (also §4.4, §9.2, §9.3, §14.6)

## Deviations

Recorded during implementation. Items 3–9 change what users see beyond the design's
wording and need the human's sign-off at PR review.

1. **Task splits and order.** Task 1 also delivered case 31 (two assignments to one target
   overlapped in the new engine, so the proper refusal came with it: `files.rs`,
   `main.rs`, `SPEC.md`, `tests/cli.rs`, `tests/safety.rs`). Task 2 is 2a, row comments
   (`doc.rs`, `SPEC.md`) and 2b, cell encoding (`value.rs`, `SPEC.md`, `tests/cli.rs`,
   `tests/safety.rs`). Task 4 is 4a, `Expr::names` (`ast.rs`), 4b, cell classification
   and read-back (`main.rs`, `value.rs`, `SPEC.md`, `tests/cli.rs`, `tests/safety.rs`),
   4c, formula cells in unit columns (`eval.rs`, `doc.rs`, `SPEC.md`, `tests/safety.rs`)
   and 4d, rates (`doc.rs`, `main.rs`, `SPEC.md`, `tests/cli.rs`, `tests/safety.rs`).
   Cases 28d and 32b already passed before this phase (they were never in `PENDING`);
   32b now gives the design's message.
2. **Internal errors.** Overlapping or out-of-range edits are reported as
   `error[internal]: internal error: …; nothing was written (please report this)`,
   exit 2. `internal` is not one of §12.1's codes; it only appears for a vinex bug.
3. **A formula cell in a data column with a unit** (`price: USD`) whose result is a plain
   number takes the column's unit, as a bare number does (`= 1/3` is 1/3 USD; in a `%`
   column it converts, so `= 0.04` is `4%`). Before, it was a `unit-mismatch` error.
   Needed for case 28b (`t[1].price=1/3` → `= 1/3`, fraction `1/3`). SPEC §9.2.
4. **A string literal can't span lines** (calc fuzz finding): a raw line break inside
   quotes is a `parse` error, "unterminated string: text can't span lines", hint "write a
   line break as `\n`". Before, a declaration whose string crossed a continuation line
   got its `# =>` annotation inside the string and `calc` broke the file. SPEC §4.4.
5. **Table values in `get` / `query` output** use the cell encoding too: text that would
   read as something else is quoted, and control characters are escaped.
6. **`set` cell values:** an empty value (`t[1].n=`) writes a blank cell (§9.3's
   "empty → blank"). Missing computed cells of a row `set --write` completes are filled
   with the values after the assignments. Two cell assignments to one cell say
   "`` `a` and `b` are the same cell ``"; the design only gave the message for values.
7. **`--rate` with `--write`** (revised after review B2) matches the `(from, to)` pair;
   `rate EUR` converting to another currency is refused ("`` `rate EUR` converts to USD
   (line 2); edit it by hand ``"), as is a rate from a currency to itself (also without
   `--write`). With no such declaration and no reverse pair: "no `rate EUR = … USD`
   declaration to update". `--write` refuses a `--rate` value with a line break or a
   control character.
8. **Value assignments with `--write`** also refuse control characters ("the value must
   not contain control characters"), separately from line breaks; and the read-back check
   refuses any target that doesn't read back as the value set ("`` `x` would not read back
   from the file as the value given; nothing was written ``"); after review B2 it also
   refuses if any other value or cell would change ("writing would also change `y` (2 →
   !div-zero); …") or the file would gain a static error.
11. **After review:** duplicate targets and duplicate `--rate` are refused with or without
    `--write` (N3); U+2028/U+2029 are escaped in output and cells (N5); sorting mixed or
    incomparable keys (`sort by`, `MEDIAN`) is an error instead of a panic (B1).
9. **Short-row warnings no longer hide cell errors** (calc fuzz finding): a cell error at
   column 1 of a short row was dropped as "already reported" because the warning was there.
10. **The calc fuzz target compares errors by code, line and message**, not column: writing
    a computed cell legitimately moves the cells after it on its line.
