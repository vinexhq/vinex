# Phase 3: `add` and `delete` — table rows through the write engine

## Context

Milestone M6, "Read and edit commands" (roadmap `plans/roadmap-0.1.md`), adds five
commands, each with its MCP tool: `explain`, `query`, `add`, `delete` and `fmt`. The
signed-off design is `plans/m6-read-edit.md` (signed off 2026-12-18, draft 3, `3257814`,
recommendation (a) for every decision D1–D15). **This file holds everything phase 3
needs**; you don't need the design or the other phase files. Sections headed "Design §n"
are copied verbatim from the design; a reference inside them such as §1.3 or D4 points
at those copies or at the decisions table below; "SPEC §n" is `SPEC.md`.

**Where phases 1–2 left things:** `vinex explain`, `vinex query` and their MCP tools
exist (eight tools); target rows are resolved by one function `set` and `explain` share
(SPEC §14.1 "Target rows"); `tests/read_edit.rs` is the feature's E2E test with every
case written and the undelivered ones in `PENDING`; `tests/fixtures/` holds the
fixtures; the branch is pushed and the **draft pull request** is open (CI runs on every
push).

Phase 3 delivers `vinex add` and `vinex delete`, and their MCP tools:

- `files::apply` learns to **insert and remove lines**, in `.vx` files and inside Markdown
  blocks, in one pass (inserting or removing 50,000 lines with `Vec::insert`/`remove`
  would be quadratic);
- **no new errors** (D4): both evaluate the file before and after the edit and refuse
  (`usage`, exit 2) an edit that makes a value or cell an error; `--force` writes (exit 1);
- `add`: `set`'s cell rules and read-back, the `=` override for a computed column (D5),
  the row padded to the separator's widths (D6), a missing separator written first,
  computed cells filled, streams and stale reporting as `set --write`;
- `delete`: target rows by the shared rule, `--all`, the missing separator written first;
- MCP `vinex_add` (`cells`, `minProperties: 1`) and `vinex_delete`; capped `deleted`;
- SPEC §14.1, §14.3, §14.4, §14.6, §2, §11.1, §12.1, §15.3–§15.7; `$defs/add`,
  `$defs/delete`; CHANGELOG; README; two `perf.py` cases, seen red once.

Cases delivered: `10` `11` `11a` `12` `13` `14` `15` `16` `17` `18` `18a` `19` `20` `24-add` `24-delete` `25-add` `25-delete` `26-add` `26-delete` `27` `28-add` `29-delete` `30-add` `30-delete` `32-add` `32-delete` `33-add` `33-delete` `34`.

**Base:** phase 2's last commit. Version stays `0.1.0-alpha.2`. **Human gates:** none.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. **Strict TDD**, one test at a time: each
  behaviour is a failing test seen failing for the right reason before the code.
- **Every commit is signed off:** `git commit -s`. Message `<type>(<scope>): <description>`,
  the configured identity (Vinicius Dacal), body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (the `-s` line follows it).
  Never bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Save it as a script outside the repository and see it exit
  non-zero once with a step made to fail before relying on it:

  ```bash
  #!/usr/bin/env bash
  set -euo pipefail
  log=/private/tmp/m6p3-gate.log
  cargo nextest run >"$log" 2>&1 \
    && cargo clippy --all-targets -- -D warnings >>"$log" 2>&1 \
    && cargo fmt --all -- --check >>"$log" 2>&1 \
    && cargo run -q -- calc --check SPEC.md >>"$log" 2>&1 \
    && python3 -I scripts/oracle.py --check tests/builtins/ >>"$log" 2>&1 \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings >>"$log" 2>&1 \
    && echo PASS >>"$log"
  ```

  Commit with `<gate> && git commit -s …`. Never pipe the gate through `tail`/`head`.
  Before review, check every commit of the phase with
  `git rebase --exec '<gate>' <phase base>`.
- **Same phase, same commit where a test ties them:** SPEC.md, `CHANGELOG.md`
  `## [Unreleased]`, the README (its MCP tool list and "Not built yet"), the MCP tool
  table (`src/tools.rs`), `INSTRUCTIONS` and SPEC §15.7 change with the code they
  describe. The drift tests in `tests/mcp.rs` fail otherwise: (1) the instructions name
  every tool and equal SPEC §15.7; (2) each tool's `inputSchema` equals its SPEC §15.3
  block and `tools/list`; (3) the README names every tool; (5) the README's client
  configurations pin `CARGO_PKG_VERSION`.
- **Tests never touch the developer's machine:** every test runs vinex in a scratch
  directory with copies of the fixtures it needs; a test that starts `vinex mcp` gives it
  a scratch `HOME` (Windows: `USERPROFILE`).
- **Dependencies:** no new crate.
- No panics on user input; no unbounded recursion; no quadratic paths (policies.md).
  Each task that walks a collection names its N × M shape and target time; time it on
  the release build before review and record the numbers in the Handover.
- Verify real behaviour: run the command on a real file and look at the output and the
  file afterwards; say what was run and seen in the Handover.
- List user-visible deviations from this plan for the human at the end of the phase,
  and record them in the design doc's "Deviations" section.

## Reference material (inline)

### Decisions (signed off 2026-12-18: (a) for every one)

| # | Outcome |
|---|---|
| D1 | `explain` goes one level, with `reads` naming what to explain next |
| D2 | `explain`'s text: section and description lines, `name = formula`, the values line, the result, `note:` for an override; lines omitted when equal |
| D3 | `query` takes table expressions only; its JSON adds `source` (declared table, row numbers) |
| D4 | `add`/`delete` refuse an edit that makes a value or cell an error (`usage`, exit 2, the would-be errors listed; in JSON after the refusal); `--force` writes (exit 1) |
| D5 | a computed column in `add` only as an `=` override (`mrr= =600`) |
| D6 | the added row padded to the separator row's widths (its dashes and colons per column) and alignment where values fit; nothing else realigned |
| D7 | `fmt` refuses a file with a static `parse`, `limit` or `fence-attribute` error (exit 1, nothing written) |
| D8 | `fmt` lays out only; expressions keep their spacing |
| D9 | `PREV` and `ROW` are uppercased like every built-in; SPEC writes them so everywhere |
| D10 | minimum table column width 3 |
| D11 | `=`/`# =>` alignment blocks end at blank lines, section headings and any line that isn't a value declaration or a comment |
| D12 | `examples/`, SPEC §3, Appendix B and the README's first look canonical and checked; the rest of SPEC only idempotent and meaning-preserving |
| D13 | version `0.1.0-alpha.3`, released after merge |
| D14 | `explain` substitutes only the references evaluating **this formula** read |
| D15 | `fmt` width limits: names over 40 and annotation leads over 80 out of alignment, data cells over 40 out of their column's width, a header over 80 sets only its own cell and the separator; formatted text over 50 MB is `limit` |

### Code you build on

- `src/files.rs`: `pub struct File { lines, endings, markdown, units, … }`;
  `pub struct Edit { line, start, end, text, insert: bool }`;
  `pub fn apply(file: &File, edits: &[Edit]) -> Result<String, String>` — refuses
  overlapping edits, maps unit columns to file columns (`Place::At(c)` in a Markdown
  block), refuses an `Unmapped` line, and today refuses any insert in Markdown ("a new
  line in a Markdown file at line N"); `pub fn save(dest, original, text)` (atomic replace,
  in-place for hard links, mode kept).
- `src/commands.rs`: `pub fn save(arg: FileArg, dest: &Dest, file: &File, text: &str)`
  (M5 D7's changed-since-read check, the MCP re-walk, symlink and read-only refusals);
  `pub fn set(out, surface, arg, a: &SetArgs, json) -> u8` — its cell-value reading
  (`Assign`, SPEC §14.1's cell rules: blank, data-cell literal, `=` formula, constant
  expression → `= …`, else text; one line; control characters escaped in quoted text),
  its read-back (`` `<name>` would not read back from the file as the value given;
  nothing was written ``), its streams (`<target> = <v>    (was <w>)` on stdout, on
  stderr with `-`; `saved <file>; run `vinex calc <file>` to update annotations` on
  stderr, none with `-`), its stale reporting (the file **as read**), its MCP "build the
  report, then write" order; the shared target-row function (phase 1).
- `src/tools.rs`: the `Tool` table (eight tools), `check_arguments` (`minItems` for lists
  today; its hints `its arguments are file (text), rows (text), all (true or false) and
  force (true or false)`), the MCP wording rules, M5 D15's caps (`<list>_omitted`, 1,000
  items, asked-for values never cut), `INSTRUCTIONS`.
- `tests/read_edit.rs`, `tests/fixtures/`, `tests/common/mod.rs`, `tests/mcp.rs`
  (drift tests; `VINEX_TEST_PAUSE_BEFORE_SAVE_MS`, M5's hook for case 26).
- `scripts/perf.py` (`CASES`, `CEILINGS`); the `perf` job runs on the pull request.

### `vinex_add` and `vinex_delete` in the tool table

| Field | `vinex_add` | `vinex_delete` |
|---|---|---|
| `title` | `Add a table row` | `Delete table rows` |
| `description` | `Append one row to a table of a .vx or Markdown file under the root and save the file. Refused if it would make a value or cell an error, unless force. Then run vinex_calc to update its # => results. Returns vinex's JSON report (schema 1).` | `Delete a row, named by number or condition, from a table of a .vx or Markdown file under the root and save the file; all deletes every row the condition matches. Refused if it would make a value or cell an error, unless force. Returns vinex's JSON report (schema 1).` |
| annotations | `readOnlyHint: false`, `destructiveHint: false`, `idempotentHint: false` | `readOnlyHint: false`, `destructiveHint: true`, `idempotentHint: false` |
| `cli` | `vinex add <file> <table> <column>=<value>… [--force]` | `vinex delete <file> <rows> [--all] [--force]` |
| `inputSchema` | Design §1.6's block | Design §1.6's block |

Both `openWorldHint: false`; appended after `vinex_query`, `vinex_add` first.
`vinex_add`'s `cells` keys are given to `add` in the object's order (as `vinex_set`'s
`assignments`).

### The instructions at the end of phase 3 (SPEC §15.7 and `INSTRUCTIONS`)

```markdown
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), filter and sort a table with `vinex_query`
  (`vinex query`), list inputs with `vinex_inputs` (`vinex inputs`), and find
  mistakes with `vinex_check` (`vinex check`).
- Try scenarios with `vinex_set` and its `get` list (`vinex set --get`).
- Change a file with `vinex_set` and `write`, add and remove table rows with
  `vinex_add` and `vinex_delete` (`vinex add`, `vinex delete`), then run
  `vinex_calc` (`vinex calc`) to update its results.
```

These three bullets replace the "Models and data" bullet; the rest of SPEC §15.7 stays.

### Design §1. Surface (the fixture `pricing.vx` and conventions)

Every example is runnable once built. The fixtures are in `tests/fixtures/` (§8.1);
`pricing.vx` there is a byte copy of `examples/pricing.vx` at `5b52405`:

```vinex skip
# vinex 0.1                                                     ← line 1
# Pricing model for the Pro plan

## Assumptions

price   = 29 USD/month                                          ← line 6
# Share of customers lost each month
churn   = 4%/month                                              ← line 8
cac     = 180 USD

## Unit economics

# Lifetime value of one customer
ltv     = price / churn  # => 725 USD                           ← line 14
payback = cac / price  # => 6.2069 months
ltv_cac = ltv / cac  # => 4.0278

## Customers

table customers                                                 ← line 20
| plan | seats | seat_price: USD/month | mrr = seats * seat_price |
| ---- | ----: | --------------------: | -----------------------: |
| pro  |    12 |                    29 |            348 USD/month |
| team |    40 |                  23.2 |            928 USD/month |
| ent  |   200 |                    18 |         = 3000 USD/month |  # negotiated flat fee

total_mrr = SUM(customers.mrr)  # => 4,276 USD/month            ← line 27
big       = customers where seats > 20  # => table (2 rows)
```

(The `←` marks are not in the file.) JSON is one line on the wire; it is wrapped here
only where marked *(wrapped)*. Object keys are written as the other commands write them:
the envelope (`schema`, `ok`, `errors`, `warnings`) first, then the command's fields in
alphabetical order, and every object inside in alphabetical order.

### Design §1.3 `vinex add <file> <table> <column>=<value>… [--force]`

Appends one row, after the table's last row. Values are read as `set` reads a table cell
(SPEC §14.1: blank, data-cell literal, `=` formula, constant expression → `= …`, else
text); columns not given are blank. The new row's computed cells are filled with their
values (as `calc` writes cells); other annotations are left stale, as after `set --write`.
The row is padded to the widths of the table's separator row, with its alignment, where
a value fits (D6): a column's width is the number of dashes and colons in its separator
cell (`| ----: |` is 5, the compact `|---:|` is 4). Nothing else is realigned.

Streams, as `set --write` (*observed*): `added row …` on stdout (on stderr with `add -`,
whose stdout is the document), `saved …` on stderr (none with `-`), `--json`'s report
on stdout. Stale annotations are reported as `set --write` reports them (*observed*):
those of the file **as read**, before the edit; the ones the edit itself makes stale
are covered by the `saved …; run vinex calc` line, not listed. `pricing.vx` is up to
date, so there are none below.

```console
$ vinex add pricing.vx customers plan=startup seats=5 seat_price=29
added row 4 to customers (mrr = 145 USD/month)
saved pricing.vx; run `vinex calc pricing.vx` to update annotations
$ sed -n 23,28p pricing.vx
| pro  |    12 |                    29 |            348 USD/month |
| team |    40 |                  23.2 |            928 USD/month |
| ent  |   200 |                    18 |         = 3000 USD/month |  # negotiated flat fee
| startup |     5 |                    29 |            145 USD/month |

total_mrr = SUM(customers.mrr)  # => 4,276 USD/month
```

`--json` (*wrapped*; no warnings, as `set --write --json` on an up-to-date file):

```json
{"schema":1,"ok":true,"errors":[],"warnings":[],
 "added":4,"table":"customers",
 "value":{"columns":["plan","seats","seat_price","mrr"],
  "display":"row (plan: \"startup\", seats: 5, seat_price: 29 USD/month, mrr: 145 USD/month)",
  "truncated":false,"type":"row","values":[…four Values…]},
 "written":true}
```

**No new errors (D4).** `add` and `delete` evaluate the file before and after the
edit. If the edit would make a value or cell an error that wasn't one (the new row's
cells included), they refuse, report those errors, and write nothing; `--force` writes
anyway (exit 1). In text, the would-be errors come first and the refusal last; in JSON
the refusal is `errors[0]` and the would-be errors follow it (SPEC §12.1 amended,
§3.5). With `tests/fixtures/team.vx`:

```vinex skip
# vinex 0.1
table staff
| name | rate: USD/h | hours: h | cost = rate * hours |
| ---- | ----------: | -------: | ------------------: |
| ana  |          50 |       10 |             500 USD |
| bo   |          40 |       20 |             800 USD |

ana_cost = staff[name == "ana"].cost  # => 500 USD
total    = SUM(staff.cost)            # => 1,300 USD
```

```console
$ vinex add team.vx staff name=ana rate=60 hours=1
team.vx:8:12: error[ambiguous]: 2 rows match `name == "ana"`
 8 | ana_cost = staff[name == "ana"].cost  # => 500 USD
   |            ^^^^^^^^^^^^^^^^^^^^
  hint: use `where` to get all of them as a table
  affects: ana_cost
error[usage]: adding this row to staff would make 1 value an error; nothing was written
  hint: to write it anyway, give --force
$ echo $?
2
$ vinex add team.vx staff name=ana rate=60 hours=1 --force
added row 3 to staff (cost = 60 USD)
team.vx:9:12: error[ambiguous]: 2 rows match `name == "ana"`
 9 | ana_cost = staff[name == "ana"].cost  # => 500 USD
   |            ^^^^^^^^^^^^^^^^^^^^
  hint: use `where` to get all of them as a table
  affects: ana_cost
saved team.vx; run `vinex calc team.vx` to update annotations
$ echo $?
1
```

Positions are in the file as it is on disk when the command ends (line 8 before the
write, 9 after), for every diagnostic: the would-be errors and the stale annotations of
the file as read alike (a stale `total_mrr` at line 27 is reported at line 26 after
`delete` removed line 24, at 28 after `add`). A stale computed cell in a deleted row
is not reported. An error in the refused new row has no position and is named by its
cell (`staff[3].rate`). D4 compares errors only: a value that reads the table by
position (`staff[1].cost`, `staff[-1]`) and now reads another row is not detected
(non-goal, §11.1). Other refusals (`usage`, exit 2, nothing written):

```console
$ vinex add pricing.vx customers plan=x seat=5
error[usage]: no column `seat` in `customers`
  hint: did you mean `seats`?
$ vinex add pricing.vx customers plan=x mrr=600
error[usage]: `customers.mrr` is a computed column; to override it in this row, write `mrr= =600`
$ vinex add pricing.vx customers plan=x seats=1 'mrr= =600 USD/month'
added row 4 to customers (mrr = 600 USD/month)
saved pricing.vx; run `vinex calc pricing.vx` to update annotations
$ vinex add pricing.vx custmers plan=x
error[usage]: no table `custmers`
  hint: did you mean `customers`?
$ vinex add pricing.vx customers
error[usage]: nothing to add: give column=value
$ vinex add pricing.vx customers plan=a plan=b
error[usage]: `plan` is given more than once
```

`add` on a table with no separator row writes one first, `| --- |` in each column (no
alignment, nothing else padded), so the new row can't be read as one (SPEC §9.1); `delete`
does the same (§1.4). In a Markdown file, the row is inserted inside the block, with the
block's indentation.

Values are read as `set` reads a cell, with its restrictions and nothing more
(*observed*): a value with a line break is refused (`` error[usage]: the value must be a
single line ``); text with a control or invisible character is written as a quoted text
with escapes (`plan=a<ESC>b` writes the cell `"a\u{1b}b"`), as `set --write` writes
it. As `set`, `add` reads the written cells back: a given cell that wouldn't read back
from the file as the value given is refused with `set`'s message
(`` `customers[4].plan` would not read back from the file as the value given; nothing
was written ``).

### Design §1.4 `vinex delete <file> <table>[<row>] [--all] [--force]`

`<row>` is an index or a condition, as `t[…]` reads it (SPEC §7.4): `customers[2]`,
`customers[-1]`, `customers[plan == "team"]`. The row is found by `set`'s rule (§3.1,
"Target rows"); a condition must match exactly one row, unless `--all`. The rows' lines
are removed, each with its line ending. Streams and stale reporting as `add`.

```console
$ vinex delete pricing.vx 'customers[plan == "team"]'
deleted row 2 of customers
saved pricing.vx; run `vinex calc pricing.vx` to update annotations
$ vinex delete pricing.vx 'customers[seats > 20]'
error[usage]: customers[seats > 20]: 2 rows match (rows 2, 3)
  hint: to delete them all, give --all; to delete one, name it: customers[2]
$ vinex delete pricing.vx 'customers[seats > 20]' --all
deleted rows 2, 3 of customers
saved pricing.vx; run `vinex calc pricing.vx` to update annotations
$ vinex delete pricing.vx 'customers[plan == "x"]'
error[usage]: customers[plan == "x"]: no row matches
$ vinex delete pricing.vx 'customers[plan == "x"]' --all
deleted no rows of customers
$ vinex delete pricing.vx 'customers[9]'
error[usage]: customers[9]: row 9 is out of range (1 to 3)
$ vinex delete pricing.vx customers
error[usage]: `customers` is not a row; name one: `customers[2]` or `customers[plan == "pro"]`
$ vinex delete team.vx 'staff[1]'
team.vx:8:12: error[not-found]: no row matches `name == "ana"`
 8 | ana_cost = staff[name == "ana"].cost  # => 500 USD
   |            ^^^^^^^^^^^^^^^^^^^^
  affects: ana_cost
error[usage]: deleting this row from staff would make 1 value an error; nothing was written
  hint: to write it anyway, give --force
```

More than 20 rows are listed as the first 20 and `and N more` (as `affects:`). With
`--all` and no match, nothing is written (exit 0). `--json`: `deleted` (row numbers before
the deletion, ascending), `table`, `written`; for the first example
`"warnings":[],…,"deleted":[2],"table":"customers","written":true`. (The written file
then has two stale annotations, line 26 `4,276 USD/month` → `3,348 USD/month` and line
27 `table (2 rows)` → `table (1 row)`, *observed*: `calc --check` lists them, `delete`
doesn't.)

A condition that is an error for some row is `usage`, exit 2, nothing written, with or
without `--all`, as `set` reports it (*observed* with `set`):

```console
$ vinex delete tb.vx 't[since > d]' --all
error[usage]: t[since > d]: comparison with a blank value
```

A table with no separator row gets one first, as with `add`: otherwise deleting row 1
could make the next row, if it is only dashes (`| - |`), the separator (SPEC §9.1).
`tests/fixtures/u.vx` is `table u`, `| a |`, `| x |`, `| - |`, `n = ROWS(u)` (`n = 2`,
*observed*):

```console
$ vinex delete u.vx 'u[1]'
deleted row 1 of u
saved u.vx; run `vinex calc u.vx` to update annotations
$ cat u.vx
table u
| a |
| --- |
| - |
n = ROWS(u)
```

(`get u.vx n 'u[1].a'` on that text: `n = 1`, `u[1].a = "-"`, *observed*.)

### Design §1.6 MCP tools

Five tools join M5's six, in this order (SPEC §15.3):

| Tool | Runs | Writes | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|---|---|
| `vinex_explain` | `vinex explain <file> <name>` | never | `true` | — | — |
| `vinex_query` | `vinex query <file> <query>` | never | `true` | — | — |
| `vinex_add` | `vinex add <file> <table> <column>=<value>… [--force]` | always | `false` | `false` | `false` |
| `vinex_delete` | `vinex delete <file> <rows> [--all] [--force]` | when a row matches | `false` | `true` | `false` |
| `vinex_fmt` | `vinex fmt <file> [--check]` | unless `check` | `false` | `true` | `true` |

`vinex_add` is not destructive (MCP: "performs only additive updates"), but not
idempotent (a retry adds a second row). `vinex_fmt` replaces text, so it is
destructive like `vinex_calc`, and idempotent. Every tool has `openWorldHint: false`, the
M5 `outputSchema` envelope, and these `inputSchema`s (verbatim into SPEC §15.3;
descriptions are wording):

```json
{"name": "vinex_explain", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "name": {"type": "string", "description": "A value or table cell: \"ltv\", \"customers[2].mrr\""}
  },
  "required": ["file", "name"],
  "additionalProperties": false}}
{"name": "vinex_query", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "query": {"type": "string", "description": "A table expression: \"customers where seats > 20 sort by mrr desc select plan, mrr\""}
  },
  "required": ["file", "query"],
  "additionalProperties": false}}
{"name": "vinex_add", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "table": {"type": "string", "description": "A table of the file: \"customers\""},
    "cells": {"type": "object", "additionalProperties": {"type": "string"}, "minProperties": 1,
              "description": "Column → value, both text: {\"plan\": \"startup\", \"seats\": \"5\"}; a computed column only as an override, \"= 600 USD/month\""},
    "force": {"type": "boolean", "default": false, "description": "Write even if the new row makes a value or cell an error"}
  },
  "required": ["file", "table", "cells"],
  "additionalProperties": false}}
{"name": "vinex_delete", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "rows": {"type": "string", "description": "A row by number or condition: \"customers[2]\", \"customers[plan == \\\"team\\\"]\""},
    "all": {"type": "boolean", "default": false, "description": "Delete every row the condition matches (otherwise it must match one)"},
    "force": {"type": "boolean", "default": false, "description": "Write even if deleting makes a value or cell an error"}
  },
  "required": ["file", "rows"],
  "additionalProperties": false}}
{"name": "vinex_fmt", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list the lines that would change"}
  },
  "required": ["file"],
  "additionalProperties": false}}
```

Results follow SPEC §15.4 unchanged: `structuredContent` is the `--json` report, byte-equal
to the CLI's apart from MCP wording and capped report lists; `isError` exactly when `ok`
is false. Capped by-product lists (M5 D15) gain `deleted` (`deleted_omitted`) and
`vinex_fmt`'s `changes`; what is asked for is never cut: `vinex_explain`'s `value`,
`vinex_query`'s `value` and `source.rows`, `vinex_add`'s `value`. A query too large for
`--max-output` is `resource`, its hint naming the way out (below).

Argument errors (`usage`, `file` `null`, before anything is read), as M5 §3.4:

| Arguments | `message` | `hint` |
|---|---|---|
| `vinex_add` `{"file":"pricing.vx","table":"customers","cells":{"seats":5}}` | `` `cells.seats` must be text, not a number `` | `write it as text: "5"` |
| `vinex_add` `{"file":"pricing.vx","table":"customers","cells":{}}` | `` `cells` is empty `` | `give at least one column` |
| `vinex_delete` `{"file":"pricing.vx"}` | ``vinex_delete needs `rows` `` | `its arguments are file (text), rows (text), all (true or false) and force (true or false)` |
| `vinex_query` `{"file":"pricing.vx","expr":"customers"}` | ``vinex_query has no argument `expr` `` | `its arguments are file (text) and query (text)` |

The hints of rows 1, 3 and 4 are `check_arguments`' (`src/tools.rs`) as it words them
today. Row 2 is new code: `check_arguments` checks `minItems` for lists only; it gains
`minProperties` for objects, with its own hint (a list keeps "give at least one name or
expression").

Wording that names CLI syntax (M5 §3.5), new rows:

| Where | CLI | MCP |
|---|---|---|
| `add`/`delete` refusal hint | `to write it anyway, give --force` | `to write it anyway, set "force": true` |
| `delete` several rows | `to delete them all, give --all; …` | `to delete them all, set "all": true; …` |
| `add` computed column | `` …write `mrr= =600` `` | `` …give "mrr": "= 600" `` |
| `query` not a table | `` read it with `vinex get pricing.vx ltv` `` | `call vinex_get with {"file": "pricing.vx", "names": ["ltv"]}` |
| `explain` expression | `` use `vinex eval -f pricing.vx "ltv * 2"` `` | `call vinex_eval with {"expr": "ltv * 2", "file": "pricing.vx"}` |
| `query` over `--max-output` | — | `` …; narrow the query with `select` and `limit` `` |
| saved status | `` saved p.vx; run `vinex calc p.vx` … `` | none (`written: true`) |

### Design §2. Code structure

- `src/commands.rs` gains `explain`, `query`, `add`, `delete`, `fmt` (same signature
  shape as `get`/`set`: `Output`, `Surface`, `FileArg`, args, `json`). `add` and
  `delete` share `set`'s cell-value reading (`Assign`, the §14.1 cell rules), its
  write path (`commands::save`: D7's changed-since-read check, the MCP re-walk) and its
  MCP "build the report, then write" order.
- `src/explain.rs` (new): the references of a formula and the substituted text. A
  reference is a `Name`, `$name`, `@name` node, a member/index chain rooted in one
  (`customers.mrr`, `subs[n].plan`), a `prev(…)` or `row()` call. A fresh `Evaluator`
  evaluates the explained value **once**, with a **read recorder** keyed to it: a
  reference node of its formula records its value only when it is evaluated in the
  explained value's own frame (a column formula's nodes are shared by every row, so
  `prev` evaluating `cash[1].balance` while explaining `cash[2].balance` records
  nothing), and only when it resolves outside every row being tested (D14). A node the
  evaluation never reaches (an `IF` branch not taken, the right side of a `??` whose
  left had a value) records nothing; a node reached with more than one value is
  dropped from the record. So `explain` costs `get`'s steps, not twice them (a
  `where` over 1,000,000 rows is tested once, §5). The recorder is an `Option` checked
  at reference nodes only, `None` for every other command (U1). The stale check then
  continues in the same `Evaluator`, so the file is evaluated once in all. The formula
  text is rebuilt from the source with comments removed and each line break, with the
  indentation around it, made one space (none after `(` or `[` and before `)` or
  `]`).
- `src/fmt.rs` (new): line classification of each unit (the kinds of SPEC §14.7), the
  layout rules, the size bound (the formatted size is summed from the widths before any
  text is built, so a refused file costs one pass), the line map (old line → new line,
  from the inserted lines) and the meaning check. `doc.rs` records what it needs and doesn't keep
  today: each value declaration's line range, each table's header, separator and row
  lines with the separator's alignment kinds (it keeps only `right: bool`), each grid's
  cell lines.
- `src/files.rs`: `Edit` gains line **removal**, and **insertion in Markdown** blocks
  (refused today: "a new line in a Markdown file"), the new line prefixed with the
  block's content column (`Place::At(c)` → `c` spaces), refused in an `Unmapped` line as
  `set --write` is. `apply` rebuilds the line list in one pass (inserting or removing
  50,000 lines with `Vec::insert`/`remove` would be quadratic).
- `src/tools.rs`: five `Tool` entries, their `run_*` functions, the argument checks
  (`minProperties` for `cells`), `INSTRUCTIONS`.
- `src/value.rs`: `table_markdown` measures display width (`text::display_width`).
  `report::cell_text` (how `calc` pads a computed cell) too, so `calc` after `fmt` keeps
  a table aligned when a new value fits (U6).
- `schema/v1.json`: `$defs` `explain`, `query`, `add`, `delete`, `fmt`.
- `fuzz/fuzz_targets/fmt.rs` (§6), `fuzz/seeds/fmt/`.
- `scripts/perf.py`: the cases of §5.

### Design §3.1 §14.1 Commands

Table rows replaced:

| Command | Purpose |
|---------|---------|
| `vinex explain <file> <name>` | Show how a value or table cell is computed: its formula, the formula with the values it read, and its value. |
| `vinex query <file> <table-expr>` | Evaluate a table expression; print it as a Markdown table, or with `--json` with the declared rows it came from. |
| `vinex add <file> <table> col=value… [--force]` | Append a row. Refused if it would make a value or cell an error, unless `--force`. |
| `vinex delete <file> <table>[<index\|condition>] [--all] [--force]` | Delete a row. A condition must match exactly one row unless `--all` is given. Refused if it would make a value or cell an error, unless `--force`. |
| `vinex fmt <file>… [--check]` | Lay files out canonically ([§14.7](#147-formatting)). `--check`: don't write, exit 3 if any line would change. |

New paragraphs after `set`'s, one per command:

- **Target rows** (new, shared by `set`, `explain` and `delete`; `set`'s behaviour
  today, *observed*): "A row named by index or condition (`t[2]`, `t[-1]`,
  `t[plan == "pro"]`) must exist and be one row. An index out of range, a condition that
  matches no row, one that matches several (for `delete`, unless `--all`), and one that
  is an error for some row are `error[usage]`, exit 2, nothing written:
  `` t[plan == "x"].b: no row matches ``, `` t[b > 1].b: 2 rows match; select one row ``,
  `` t[9].b: row 9 is out of range (1 to 3) ``, `` t[since > d].k: comparison with a
  blank value ``."
- **explain.** `<name>` is a value or a table cell as `set` names targets (`ltv`,
  `t[2].b`, `t[plan == "pro"].b`; a cell is shown by its row number). Not a table, a
  row, a column, a function, a grid cell or an expression (`error[usage]`, each with its
  hint). Layout as §1.1. "A reference — a name, `$name`, `@name`, a member or index of
  one, `prev(…)`, `row()` — is replaced by its value's display when evaluating **this
  formula** read it (not when only a value it read did); a reference this evaluation
  didn't read (in a branch `IF` didn't take, right of a `??` whose left had a value)
  stays as written, and so do: a reference that resolves to a row being tested (a
  column of the row a `where`, `[…]` or `sort by` tests, the innermost or an enclosing
  one, [§9.5](#95-name-resolution-inside-a-row) steps 1–2, and `@name` reaching such a
  row); any other reference evaluated with more than one value; a table, a function's
  name and a unit. `@name` reaching the explained cell's own row has one value and is
  replaced. A display starting with `-` is put in parentheses; one longer than
  200 characters is cut with `…`." Errors and exit code as `get` of that one name; a
  declaration with a static error as §1.1.
- **query.** The expression must give a table (`error[usage]` otherwise, naming its
  type, hint `get`). Errors and exit code as `get`. The Markdown layout: one space each
  side of a cell, each column as wide as its widest cell or header (display width, at
  least 3), all-number columns right-aligned (`---:`), the others left; error cells as
  `!code`.
- **add.** As §1.3: the cell rules, columns named once each, unknown column or table
  refused (with the closest name), a computed column only as an override (a value
  starting with `=`), blank for the rest, computed cells filled, padding to the
  separator row (`| --- |` in each column, no alignment) written first when the table
  has none, the row inserted after the table's last line. Values as `set --write`
  writes a cell: one line (`the value must be a single line`), control and invisible
  characters written as escapes in a quoted text, and the given cells read back as
  given, or `set`'s refusal.
- **delete.** As §1.4: target rows as above; a separator written first when the table
  has none.
- **add and delete, no new errors.** "Before writing, `add` and `delete` compare the
  file's values and cells with what they would be after the edit (a deleted row's cells
  aside, the rows after it matched to their new numbers). If any value or cell, or a cell
  of the new row, would be an error it isn't now, or the file would gain a static error,
  they report those errors and write nothing (`error[usage]`, exit 2); `--force` writes
  anyway, and the exit code is then 1. Positions are in the file as it is when the
  command ends; an error in a new row that wasn't written has no position. Only errors
  are compared: a value that reads the table by position and now reads another row is
  not reported."
- **`--force`**: "`--force` means, on `set`, that a formula may be
  replaced by a value; on `add` and `delete`, that the edit is written though it makes
  an error."
- **Streams** of the writing commands: "`set --write`, `add` and `delete` print what
  they changed on stdout (on stderr with `-`), then `saved …` on stderr; `calc` and
  `fmt` print their report and summary on stderr."

`-` paragraph: "`calc -`, `set - --write`, `add -`, `delete -` and `fmt -` write the
updated document to stdout".

### Design §3.3 §14.3 JSON output

- `$defs` list gains `explain`, `query`, `add`, `delete`, `fmt`.
- Envelope table: `value` gains `query` (the table) and `add` (the new row); new rows
  `explain` (§1.1's object), `source` (`query`: `{"table", "rows"}`), `table` (`add`,
  `delete`), `added` (`add`: the new row's number), `deleted` (`delete`: row numbers
  before the deletion); `written` gains `add`, `delete`; `files` gains `fmt`, whose
  `changes` are whole lines `{"line", "old", "new"}`, `old` `null` for an inserted line.
- "When an error stops …": the list becomes `eval`, `get`, `set`, `inputs`, `explain`,
  `query`, `add`, `delete`; `fmt` like `check` and `calc` (always one entry per file).
- "Which errors": `explain` as `get` of the one name; `query` as `get` of the
  expression; `add`/`delete` the errors their edit would make (refused: after the
  `usage` refusal, §3.5; with `--force`, made);
  `fmt` the file's static `parse`, `limit` and `fence-attribute` errors and the
  Markdown structure warnings, nothing that needs evaluating.
- `*_omitted`: `deleted_omitted` (in the envelope) joins the list.

### Design §3.4 §14.4 Exit codes

Row 1 gains: "`explain` and `query`: the value or table asked for is an error or holds
one, as `get`. `add` and `delete` with `--force`: the edit made a value or cell an error.
`fmt`: a static `parse`, `limit` or `fence-attribute` error, or formatted text over
50 MB (`limit`); nothing written." Row 3
already reads "`--check` found stale annotations or unformatted files".

### Design §3.5 §14.6 Limits and safety; §2; §11.1; §12.1

- §14.6 **Writing**: "(`calc`, `set --write`)" becomes "(`calc`, `set --write`, `add`,
  `delete`, `fmt`)". "A new line takes the ending of the line before it (the version
  line: the first line's), or LF; a row added after a last line with no ending gives that
  line the first line's ending (or LF) and ends without one. A deleted row's line is
  removed with its ending." Every refusal (symlink, read-only, changed since read) holds
  for the three, "even when nothing would change".
- §14.6 steps: "A step is … or a line `fmt` lays out", so `--max-steps`, `--timeout`
  and MCP cancellation reach `fmt`, which evaluates nothing.
- §14.6's last two bullets are replaced: "Writing commands (`calc`, `set --write`,
  `add`, `delete`) change only the lines they target, and never realign: a table may be
  left with uneven padding, and renders as Markdown all the same. `vinex fmt` is the only
  command that lays out other lines ([§14.7](#147-formatting))."
- §2 principle 4: "Commands that change a value (`set`, `add`, `delete`, `calc`) touch
  only the lines involved."
- §11.1 already lists `query` and `explain`; it gains `add` and `delete`, and "`set
  --write`, `add` and `delete` report the annotations that were stale in the file as
  read; the ones their edit makes stale are not listed (the `saved …` line says to run
  `calc`)" (today's `set --write`, *observed*); "`fmt`, which evaluates nothing,
  doesn't".
- §12.1, after "they are the JSON report's only error": "—except a refused `add` or
  `delete` ([§14.1](#141-commands)): its `usage` error comes first, followed by the errors
  the edit would have made. In text these are printed first and the refusal last."
- §12.1 `usage` row gains the refusals of `explain`, `query`, `add` and `delete`
  ("…, a `query` that isn't a table, an `add` or `delete` that would make an error
  without `--force`"); `limit` gains "`fmt`'s formatted text larger than 50 MB
  ([§14.7](#147-formatting))"; `internal` gains "`fmt`'s formatted text that wouldn't
  mean the same (§14.7)". No new code.

### Design §3.7 §15 MCP

- §15.3: the table and annotations paragraph gain §1.6's five rows; five `inputSchema`
  blocks follow `vinex_inputs`'; the closing paragraph gains "`vinex_add`'s `cells`
  (column → value) is an object of text like `assignments`; empty, it is refused before
  the file is read: `` `cells` is empty ``."
- §15.4: the "never cut" list gains `vinex_explain`'s and `vinex_query`'s and
  `vinex_add`'s `value` and `source.rows`; the capped list gains `deleted`.
- §15.5: "A write (`vinex_set` with `write`, `vinex_calc`, `vinex_add`, `vinex_delete`,
  `vinex_fmt` without `check`)".
- §15.7: §1.7's snippet.
- §14's intro: `vinex mcp` line unchanged.

### Design §4. Threat model

What roadmap §7 and SPEC §14.6/§15.5 say holds for the new commands; the new surface:

| Point | Mechanism | Test |
|---|---|---|
| Writes go through one engine | `add`, `delete`, `fmt` call `commands::save`: symlink, read-only, changed-since-read (M5 D7) and, for MCP, the re-walk refusals; atomic replace or in-place for hard links | E2E 24–27 |
| Paths under `vinex mcp --root` | the five tools take `file` through `RequestPath` like the six | E2E 30 |
| An edit can't make an error silently | D4's before/after comparison; `fmt`'s meaning check (`internal`, nothing written) | E2E 13, 19, 22; fuzz |
| Text from the file in output | `explain` echoes formulas, descriptions and displays; `query` cells: escaped as every output (§14.6); prompt injection stays the client's concern (§15.5) | E2E 6 (a raw U+200B in a description) |
| Values an agent writes | `add` reads values as `set --write` does: one line; control and invisible characters written as escapes in quoted text, never raw; the cells read back as given | E2E 15 |
| Resource limits | `explain`, `query`, `add`, `delete` evaluate under `--max-steps`/memory/`--timeout`; `fmt` charges a step per line; out of a limit: `resource`, nothing written | E2E 28 |
| A valid file formatted into one vinex can't read | Rules 6–8's width limits (40 for names and cells, 80 for annotation leads and headers) bound what one wide line costs the others; formatted text over 50 MB is `limit`, found before the text is built, and the file is left valid and unchanged (the residual case is stated in §14.7 "Size") | E2E 23f; unit test of the size bound; §5's N × W shapes |
| Huge answers | `query`'s table is never cut: over `--max-output` it is `resource`, hinting `select`/`limit`; `deleted` and `fmt`'s `changes` capped at 1,000 in MCP | E2E 29 |
| Mass deletion by an agent | `delete` refuses several rows without `all`; `vinex_delete` is `destructiveHint: true`, so clients may ask first | E2E 17, 31 |

No new input kinds, no network, nothing executed.

### Design §5. Performance (N × M shapes)

Targets on the release build on the author's machine (times measured for `5b52405` in
§10 Q2); `scripts/perf.py` gains the four starred cases with provisional ceilings
(not roadmap ceilings), recorded per CI target as M4 does.

| Phase | Shape | Target |
|---|---|---|
| 1 | `explain x` where `x = SUM(t.v)` over a 1,000,000-row column, 10,000 other values reading it annotated in the file (the stale check reads them all) | ≤ 1.2 × `get x` on the same file (one `Evaluator`: the recorder's second evaluation of `x` reads the memo, and the stale check continues in it, §2); JSON under 2 KB (the list display stops at 10 items) |
| 1 | `explain x` where `x = ROWS(t where amount > 5)` over a 1,000,000-row table | ≤ 1.2 × `get x`; and `--max-steps` set to just what `get x` needs is enough for `explain x` (the filter runs once, §2) |
| 1 | `explain 't[-1].balance'` at the end of a 1,000,000-row `prev()` chain | ≤ 1.2 × `get` of the same cell (2.4 s, §10 Q2) |
| 2 * | `query "t where amount > X sort by amount desc limit 10 select id, amount"` over a 1,000,000-row, 4-column table (24 MB) | ≤ 10 s (§10 Q2: 6.2 s with `get`, 5.8 s of it reading the file) |
| 2 | `query t` returning 1,000,000 rows, `--json` | `source.rows` written in one pass; ≤ 1.5 × `get t --json` |
| 3 * | `add` to the 100,000-row `prev()` + share-of-total table | ≤ 6 s (§10 Q2: `set --write` of one cell, with its read-back, 2.9 s) |
| 3 * | `delete --all` of 50,000 of those 100,000 rows | ≤ 6 s; quadratic line removal would take minutes |
| 3 | `delete 't[id == 999999]'` over 1,000,000 rows | ≤ 2 × `get` of the same condition |
| 4 * | `fmt` of `decls.vx` (100,000 value declarations in **one** block, 10 MB) | ≤ 3 s (widths found in one pass over the block) |
| 4 | `fmt` of a 1,000,000-row table whose widest cell is in its last row | ≤ 6 s (`get 'ROWS(t)'` reads it in 2.2 s; `fmt` reads it twice, the meaning check) |
| 4 * | **N × W**: `fmt` of a 1,000,000-row `\| id \| v \|` table (`\| 1234567 \| x \|`, 15 MB) with one `v` cell 45 characters wide | ≤ 6 s; output at most 2 bytes a row larger than the input (`x` padded to 3; the wide cell left out of the column's width, rule 7) |
| 4 | **N × W**: `decls.vx` plus one annotated declaration whose lead is a 500-character list | ≤ 3 s; every other annotation keeps its column (the lead is over 80, rule 6) |
| 4 | **N × W**: a 1,000,000-row table whose computed column's header is 1,000 characters wide | ≤ 6 s; only the header and separator rows grow (rule 7, header over 80) |
| 4 | **N × W**, the residual (§14.7 "Size"): 800,000 rows of `\| c123 \| 42 \| 3 \|` under SPEC §9.5's 63-wide header (about 20 MB; formatted, about 70 MB) | `limit`, nothing written, ≤ the time of `check` on it + 10% (the size is summed before any text is built) |

Each phase's implementer times its shapes before review and records them in the
Handover.

### Design §7. Write engine

| Command | Edits |
|---|---|
| `add` | one inserted line (two when it writes the missing separator row) |
| `delete` | one removed line per row (and one inserted, the missing separator row) |
| `fmt` | replaced lines, the version line inserted, separator rows inserted |

`files::apply` gets `Edit::Remove { line }` and `Edit::Insert { before, text }` that work
in `.vx` and Markdown (in a block: after the block's content column's spaces), applied
in one pass that never moves a line twice. Every write then goes through `save` as
today. Read-back after writing is unchanged (`set` keeps its own; `add`/`delete` use
D4's comparison; `fmt` its meaning check).

### Design §10 Q2 (the baselines §5 cites)

**Q2. Baselines for §5** (release build of `5b52405`):
- `get` of `t where amount > 999990 USD sort by amount desc limit 5 select id, amount`
  on a 1,000,000-row, 4-column table (24 MB): 6.15 s; `get m1.vx opening` on the same
  file: 5.81 s, so reading the file is 95% of it. On SPEC §3's 2-column `prev()` table
  of 1,000,000 rows (10 MB): `get 'ROWS(t)'` 2.21 s, `get 't[-1].balance'` 2.38 s.
- `set --write` of one cell of a 100,000-row `prev()` + share table: 2.93 s and
  3.15 s (two runs; the read-back evaluates the file twice); `calc` of it: 0.85 s.
- `check` of `decls.vx` (100,000 declarations, 10 MB): 1.13 s.


### Design §8.1 Fixtures and harness

`tests/fixtures/` (new; the roadmap's acceptance names it):

- `pricing.vx`: `examples/pricing.vx` as of `5b52405` (not re-formatted when the example
  is, so the expected outputs below stay).
- `team.vx`: §1.3.
- `messy.vx`: §1.5 (with its three trailing spaces).
- `broken.vx`: §1.5.
- `cash.vx`: SPEC §9.5's `cash` example with `# vinex 0.1`.
- `c.vx`: §1.1.
- `if.vx`: §1.1 (`# vinex 0.1`, `b = 5`, `a = b - 10`, `x = IF(a > 0, b, 0)`).
- `tb.vx`: `# vinex 0.1`, `d = 2026-01-01`, `table t`, `| k | since: date |`,
  `| - | ---------- |`, `| a | 2025-01-01 |`, `| b |            |`.
- `u.vx`: §1.4 (no version line, no separator).
- `active.vx`: the last `vinex isolated` block of SPEC §9.6 as of `5b52405` (`get
  active.vx active` gives `[1, 3]`, *observed*).
- `ml.vx`: `# vinex 0.1`, `a = 2 * 1  # => 2`, `b = (2 +`, `  3)  # => 5`,
  `longer_name = a + b  # => 7` (`calc --check` exits 0, *observed*).
- `conf.vx`: `price = 1`, `prіce = 2` (Cyrillic `і`, no version line).
- `big.vx` is generated by the tests that use it, never committed: `# vinex 0.1`,
  `table t`, `| id | amount: USD |`, `| -- | ----------: |`, rows `| 1 | 1 |` to
  `| 1500 | 1500 |`.
- `notes.md`:

  ````markdown
  # Team budget

  Hours are billed at one rate.

  ```vinex
  hourly = 50 USD/h
  overtime = 1.5
  ```

  | not | vinex |
  |-----|-------|

  ```vinex
  table timesheet
  | who | hours: h | cost = hours * hourly |
  | --- | -------: | --------------------: |
  | ana |       10 |               500 USD |
  | bo  |        4 |               200 USD |

  total = SUM(timesheet.cost)  # => 700 USD
  ```

  ```vinex skip
  x =   1
  ```
  ````

`tests/read_edit.rs` (new), through the binary: each case copies the fixtures it needs
into a scratch directory, runs the CLI (`common::vinex`) or the MCP server
(`common::Mcp`, M5), and compares stdout, stderr, exit code and file bytes exactly.
Every JSON output is validated against the closed `schema/v1.json` overlay
(`tests/contract.rs`' rule). `PENDING` lists the cases not delivered yet; the test
asserts each still fails, and fails when one passes. **P** is the phase that takes a
case out of `PENDING`; it is empty at the end of phase 4. A case listing several phases
is split into per-tool sub-cases (`24-add`, `24-fmt`, …), each leaving `PENDING` in the
phase that delivers its tool.

### Design §8.2 Cases

| # | P | Input | Expected |
|---|---|---|---|
| 1 | 1 | `explain pricing.vx ltv`; `total_mrr`; `'customers[2].mrr'`; `'customers[plan == "ent"].mrr'`; `'customers[2].seat_price'`; `churn` | stdout exactly §1.1's blocks; stderr empty; exit 0 |
| 2 | 1 | `explain pricing.vx ltv --json` | stdout exactly §1.1's JSON (one line) |
| 3 | 1 | `explain c.vx total` | stdout the three lines of §1.1, stderr the `div-zero` diagnostic, exit 1 |
| 4 | 1 | `explain cash.vx 'cash[2].balance'`; `'cash[1].balance'`; `explain if.vx x`, and its `--json` | §1.1's three blocks (`opening` and `b` as written); `reads` of `x` is `a` alone; of `cash[1].balance`, `prev(balance)` with `name` `null` and `display` `blank` |
| 4a | 1 | `explain active.vx active`, and `--json` | stdout `active = (customers where ROWS(orders where customer == id) > 0).id` then `       = [1, 3]`, no line with values (`customer` and `id` resolve to tested rows, the rest are tables); `reads` `[]` |
| 5 | 1 | `explain pricing.vx prise`; `customers`; `'customers[2]'`; `customers.mrr`; `'ltv * 2'`; `'customers[seats > 20].mrr'`; `'customers[plan == "x"].mrr'`; `'customers[9].mrr'`; `explain tb.vx 't[since > d].k'` | each exit 2, stderr §1.1's refusal for it, stdout empty |
| 5a | 1 | a scratch `s.vx`: `# vinex 0.1`, `b = 1 +* 2`, `c = 2`; `explain s.vx b` | stdout `b = 1 +* 2` and `  = !parse`; stderr the `parse` error as `get s.vx b` prints it (`s.vx:2:8: error[parse]: expected a value, found` `` `*` ``, `affects: b`); exit 1 |
| 6 | 1 | a scratch `d.vx` whose description line is `# note` U+200B ` here` (raw, three bytes `e2 80 8b`; `check` accepts it), above `label = 1`; `explain d.vx label` | stdout's description line `# note\u{200b} here`, escaped as `inputs` prints it today; no `e2 80 8b` anywhere in stdout; exit 0 |
| 7 | 2 | `query pricing.vx` with §1.2's three expressions | stdout exactly §1.2's tables; exit 0 |
| 8 | 2 | `query … --json` (the first) | stdout exactly §1.2's JSON |
| 9 | 2 | `query pricing.vx ltv`; `query pricing.vx 'nosuch where x > 1'` | exit 2, §1.2's refusal; exit 1, `unknown-name` as `get` reports it |
| 10 | 3 | `add pricing.vx customers plan=startup seats=5 seat_price=29` | stdout `added row 4 to customers (mrr = 145 USD/month)`, stderr the saved line, exit 0; the file equals the fixture with §1.3's line inserted as line 26, every other byte identical; `calc --check` then lists only line 28 |
| 11 | 3 | the same with `--json` | §1.3's JSON, `warnings` `[]` (the four row Values as `get 'customers[4]' --json` prints them afterwards) |
| 11a | 3 | `add` on a copy of `pricing.vx` whose line 14 reads `# => 700 USD`; `delete 'customers[plan == "team"]'` on a copy whose line 27 reads `# => 1 USD/month`; then `add -` of `pricing.vx` | the stale warning for line 14 alone (the file as read), not line 28's; the delete's `1 stale annotation (line 26)` (the line after the write; `--json`: `line` 26, message `` `1 USD/month` → `4,276 USD/month` ``, the value as read); with `-`: stdout the document, `added row 4 …` on stderr, no `saved` line |
| 12 | 3 | `add` of §1.3's refusals (unknown column, computed column, unknown table, nothing, twice); the override form | exit 2 and the messages, file byte-identical; the override (`plan=x seats=1 'mrr= =600 USD/month'`): exit 0, the line `\| x    \|     1 \|                       \|           =600 USD/month \|` inserted as line 26 (D6). Without `seats=1` it is refused: the blank `seats` would make `big` a `blank` error (D4) |
| 13 | 3 | `add team.vx staff name=ana rate=60 hours=1`; then with `--force` | §1.3: exit 2, file identical; then exit 1, the row written, the error at 9:12 |
| 14 | 3 | `add notes.md timesheet who=cy hours=3` | `added row 3 to timesheet (cost = 150 USD)`; the line `\| cy  \|        3 \|               150 USD \|` inserted after `bo`'s, inside the block; prose and the skip block byte-identical |
| 15 | 3 | `add pricing.vx customers 'plan=a<ESC>b' seats=1 seat_price=29` (a raw ESC in the argument; `seat_price` given so `mrr` isn't a `blank` error, D4); then `'plan=a` + LF + `b'` | exit 0, the new row's `plan` cell written `"a\u{1b}b"` (as `set --write` writes it, *observed*), no raw ESC in the file; then exit 2, `` error[usage]: the value must be a single line ``, file identical |
| 16 | 3 | `delete pricing.vx 'customers[plan == "team"]'` | stdout `deleted row 2 of customers`; line 24 removed, nothing else changed |
| 17 | 3 | `delete pricing.vx 'customers[seats > 20]'`; then `--all`; `'customers[plan == "x"]'` with and without `--all`; `'customers[9]'`; `customers` | §1.4's outputs and exit codes; files identical after each refusal and after the no-match `--all` |
| 18 | 3 | `delete … --json` (the first) | `"warnings":[]`, `"deleted":[2],"table":"customers","written":true` as §1.4; `calc --check` afterwards lists lines 26 and 27 |
| 18a | 3 | `delete tb.vx 't[since > d]' --all`; `delete u.vx 'u[1]'`; `add u.vx u a=y` on a fresh copy | exit 2 and §1.4's message, file identical; §1.4's output and file text; the `add` writes `\| --- \|` after the header, then `\| y   \|` after `\| - \|` |
| 19 | 3 | `delete team.vx 'staff[1]'`; then `--force` | §1.4's refusal, exit 2; then exit 1, written, `not-found` at 7:12 |
| 20 | 3 | `delete notes.md 'timesheet[who == "ana"]'` | the `ana` line removed from the block, the rest byte-identical; no warning (the file as read is up to date); `calc --check notes.md` afterwards: `total` stale at line 19 |
| 21 | 4 | `fmt --check messy.vx`; `fmt messy.vx`; `fmt messy.vx` again; `cat` | §1.5's outputs, all on stderr, stdout empty; exit codes 3, 0, 0; the file exactly as shown |
| 22 | 4 | `fmt broken.vx` | §1.5's output, exit 1, file identical |
| 23 | 4 | `fmt pricing.vx` | `pricing.vx: ok, reformatted 6 line(s)`, the six lines of §1.5; `calc --check pricing.vx` exit 0 before and after |
| 23a | 4 | `fmt notes.md` | `notes.md: ok, reformatted 1 line(s)` (`hourly   = 50 USD/h`); prose table `\|-----\|` and `x =   1` byte-identical |
| 23b | 4 | **SPEC and examples** (roadmap): `fmt` on a copy of `SPEC.md`, of every file in `examples/`, of every `tests/builtins/*.vx`, then `fmt` again; `fmt --check examples/*.vx` on the repository; `fmt --check -` with the README's first `vinex skip` block on stdin | the second run changes nothing; `check --json` gives the same `(code, severity, mapped line)` for every diagnostic before and after (§3.6 "Meaning"), the formatted file's `pragma` and `short-row` warnings excepted; `calc --check` on the formatted SPEC copy exits 0; `examples/` and the README's first look already canonical (exit 0) |
| 23c | 4 | `fmt -` with `messy.vx` on stdin; `fmt --check -` | stdout the formatted text, stderr `-: ok, reformatted 10 line(s)`; then stdout empty, the report on stderr, exit 3 |
| 23d | 4 | `fmt conf.vx` | exit 0, `conf.vx: ok, reformatted 1 line(s)` (the version line); `check` afterwards: `confusable-name` at line 3, its message now `(line 2)` |
| 23e | 4 | `fmt ml.vx`; `calc --check ml.vx` | the annotations at column 22: `a           = 2 * 1  # => 2`, `  3)                 # => 5`, `longer_name = a + b  # => 7` (`b` padded to `longer_name`); `calc --check` exit 0 |
| 23f | 4 | `fmt` of a scratch table: header `\| id \| v \|`, separator, rows `\| 1 \| x \|` … `\| 9 \| x \|` and one row whose `v` is 45 `y`s | every `v` cell padded to 3 (`\| x   \|`); the wide row `\| 7   \| yyy…y \|`-shaped, unpadded; a second `fmt` changes nothing |
| 24 | 3, 4 | `add`, `delete`, `fmt` on `link.vx` → `pricing.vx` (Unix) | exit 2, `refusing to write through the symlink `link.vx`; run vinex on its target`; `fmt --check link.vx` reads it (exit 3) |
| 25 | 3, 4 | the same on a `chmod 444` copy (Unix) and a read-only one (Windows) | exit 2, `` `pricing.vx` is read-only ``, unchanged |
| 26 | 3, 4 | `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=500` (M5's hook), the file rewritten during the pause — `add`, `delete`, `fmt` | exit 2, `` `pricing.vx` changed since vinex read it; nothing was written ``; the other content kept |
| 27 | 3 | `add` on a `chmod 600` file; on a hard-linked file | mode `600` kept; both links see the row |
| 28 | 3, 4 | `--max-steps 1000`: `add` to the generated 100,000-row table; `--max-steps 10` `fmt` of `pricing.vx` | exit 2, `error[resource]`, file identical |
| 29 | 2, 3 | `big.vx` (§8.1). MCP `--max-output 1K`: `vinex_query` `{"file":"big.vx","query":"t"}`. Default `--max-output` (4M): `vinex_delete` `{"file":"big.vx","rows":"t[amount > 0 USD]","all":true}`. `--max-output 1K`: the same `vinex_delete` on a fresh copy | `resource`, hint ending `` narrow the query with `select` and `limit` ``; `isError: false`, `deleted` 1,000 items, `deleted_omitted` `500`, the table left with no rows; `resource`, file byte-identical (§15.6: a writing call builds its result before writing) |
| 30 | 1–4 | MCP: each new tool with `file` `../outside.vx` | `isError: true`, `path`, `` `../outside.vx` is outside the root `<root>` `` |
| 31 | 4 | MCP `tools/list` (both eras) | exactly **eleven** tools in §1.6's order after M5's six, with §1.6's annotations; each `inputSchema` equal to SPEC §15.3's block (M5 drift test 2) |
| 32 | 1–4 | MCP, for cases 2, 8, 11, 18, 21's `--check`: the tool call | `structuredContent` byte-equal to the CLI's `--json` stdout, the stale hint excepted (`call vinex_calc with {"file": "pricing.vx"}`) |
| 33 | 2, 3 | MCP §1.6's four argument errors | `isError: true`, `usage`, those messages, nothing read |
| 34 | 3 | MCP `vinex_add` `{"file":"pricing.vx","table":"customers","cells":{"plan":"x","mrr":"600"}}` | `usage`, hint `` give "mrr": "= 600" `` |

Roadmap acceptance: "exact output on `tests/fixtures/` files" is cases 1–23a; "`fmt` is
idempotent on every example and on SPEC" is case 23b; the fuzz target is §6.

### Design §11.1 Non-goals

- `explain` deeper than one level, of expressions, grid cells or functions (an agent
  follows `reads`); `--depth` (D1).
- `query` output other than Markdown and JSON (CSV is M9); rows, lists or scalars from
  `query` (that's `get`).
- `add` of several rows in one call, inserting at a position, editing a row (that's
  `set`), adding or removing columns; `delete` of grid cells, columns or tables; `add`
  and `delete` in `isolated` Markdown blocks (as `set`).
- `fmt` respacing inside expressions (`a+b` → `a + b`), reflowing comments, collapsing
  blank lines, a final newline, sorting anything (D8); a configurable style; formatting
  `skip` blocks.
- `--get` on `add`/`delete` (call `get` before and after); `set` adopting D4's refusal
  (it writes an error cell and exits 1, as today).
- Detecting that `add` or `delete` changed which row a positional read names
  (`customers[1]`, `customers[-1]`): D4 compares errors only. Goal 2 promises no new
  errors without `--force`, not "no value changes"; values change by design when rows
  do.

### Design §11.2 Unknowns

| # | Unknown | Resolution |
|---|---|---|
| U1 | Whether the read recorder (§2) reaches every reference form (`customers.mrr` as a column, `t[pred].col` after the condition, `prev(col, k)`, `@name` inside `where`), tells the explained frame from another row's frame of the same column formula, tells a tested row's column from an outer name, and costs nothing measurable for the other commands | Phase 1's first tests, one per form; `get`'s timings on the §5 shapes before and after (no more than 2% slower). Fallback for a form the recorder can't reach: leave it as written and out of `reads` (never a value it didn't read) |
| U2 | What `doc.rs` must start recording for `fmt` (separator alignment kinds, declaration line ranges, grid cell lines) without slowing parsing | Phase 4's first task, with the parse timings of `decls.vx` and the 1,000,000-row table before and after (no more than 5% slower) |
| U3 | Idempotence and meaning beyond the POC's corpus (CRLF, BOM, tabs, indented fences, wide characters) | The fuzz target (§6) and unit tests per rule; any rule the fuzzer breaks is fixed in the rule text and SPEC in the same phase |
| U4 | Insertion into Markdown blocks: every way a block can be indented maps back | Phase 3's engine tests: fences indented 0–3 spaces, a tab under one (refused as `set --write` is) |
| U5 | D4's before/after comparison on 100,000 rows within 6 s | Phase 3 timing; fallback: compare only the values and cells that read the edited table (the static dependency graph knows them) |
| U6 | `calc` pads computed cells by characters, `fmt` by display width: after `fmt`, `calc` on wide characters would misalign | Phase 4 switches `report::cell_text` to display width (a `calc` change for wide characters only; CHANGELOG "Changed") |

### Design §12. CHANGELOG entries (under `[Unreleased]`)

Added:
- `vinex explain <file> <name>`: how a value or table cell is computed, step by step
  (`--json`: `explain`); MCP tool `vinex_explain`.
- `vinex query <file> <table-expr>`: a table expression as a Markdown table, or JSON
  with the declared rows it came from; MCP tool `vinex_query`.
- `vinex add <file> <table> col=value…` and `vinex delete <file> <table>[<row>]
  [--all]`: append and delete table rows, refusing an edit that would make a value or
  cell an error unless `--force`; MCP tools `vinex_add`, `vinex_delete`.
- `vinex fmt <file>… [--check]`: the canonical layout of SPEC §14.7; MCP tool
  `vinex_fmt`. A fuzz target checks it is idempotent and keeps meaning.

Changed:
- `vinex mcp` serves eleven tools; the agent instructions name them.
- Tables printed by `get` and `query`, and computed cells written by `calc`, are padded
  by display width (East Asian wide characters count two columns).
- `examples/pricing.vx` is formatted with `vinex fmt`.

### Case ids and phases

A case delivered over several phases is split into `<n>-<tool>` sub-cases. Phase 3
delivers: `10` `11` `11a` `12` `13` `14` `15` `16` `17` `18` `18a` `19` `20` `24-add` `24-delete` `25-add` `25-delete` `26-add` `26-delete` `27` `28-add` `29-delete` `30-add` `30-delete` `32-add` `32-delete` `33-add` `33-delete` `34`. At the end of phase 3, `PENDING` holds exactly phase 4's:
`21` `22` `23` `23a` `23b` `23c` `23d` `23e` `23f` `24-fmt` `25-fmt` `26-fmt` `28-fmt`
`30-fmt` `31` `32-fmt`.

## Tasks

### Task 1: `files::apply` inserts and removes lines, in one pass

**Files:**
- `src/files.rs` (modified)

**What to implement** (Design §7, §3.5's line endings): `Edit` gains removal (an
`Edit::Remove { line }`-like variant or a field; keep the API small) and insertion works
in Markdown blocks: the new line prefixed with the block's content column (`Place::At(c)`
→ `c` spaces), refused in an `Unmapped` line or a line under a tab as `set --write`
refuses one. `apply` rebuilds the line list in **one pass** (no line moved twice). Line
endings: a new line takes the ending of the line before it (the version line: the
first line's), or LF; a row added after a last line with no ending gives that line the
first line's ending (or LF) and ends without one; a removed line goes with its ending.
Unit tests, one at a time.

**Acceptance criteria:**
- [x] Unit tests: insert in a `.vx` file with CRLF endings (the new line ends CRLF); after a
      last line without an ending; remove the last line; remove a line in a block of a
      Markdown file whose fence is indented 2 spaces (the block's other lines and the
      prose byte-identical); insert in that block (the new line indented 2); insert under a
      tab-indented line refused with `set --write`'s message.
- [x] Timing (N × M: removals × lines): remove 50,000 of 100,000 lines and insert 1 in a
      100,000-line file, release build: under 0.2 s (quadratic would take minutes).

### Task 2: The before/after comparison (D4)

**Files:**
- `src/edit.rs` (new: what `add` and `delete` share)
- `src/lib.rs` (modified)
- `src/commands.rs` (modified: what `edit.rs` needs exposed)

**What to implement** (Design §3.1 "add and delete, no new errors", §1.3 "No new
errors"): `edit::new_errors(before: &File, after: &File, rows: RowMap) -> Vec<NewError>`
evaluates both texts (each in its own `Evaluator`, under the same limits) and returns
every value or cell (the new row's included) that is an error after but not before,
and every static error the after text gains. `RowMap` says how rows move (a deleted
row's cells are skipped; the rows after it are compared under their new numbers; an
added row has no "before"). Each `NewError` carries the error, its name (`ana_cost`,
`staff[3].rate`), and its position in the file as it will be on disk when the command
ends (for a refusal, the file as read; an error in an unwritten new row has none).
Out of a limit while comparing: `resource`, nothing written.

**Acceptance criteria:**
- [x] Unit tests: `team.vx` plus a second `ana` row → one `ambiguous` at `ana_cost`;
      `team.vx` without row 1 → one `not-found`; an unchanged error is not new; a value
      whose display changes but isn't an error is not reported.
- [x] Timing (U5; N × M: 100,000 rows × the values reading them): the comparison on
      `perf.py`'s `share.vx` (100,000-row `prev()` + share-of-total table) with one row
      added, release build: within the `add` ceiling of task 6 (≤ 6 s for the whole
      command). If it isn't, the fallback of U5 (compare only the values and cells that
      read the edited table, from the static dependency graph), and say so.

### Task 3: `vinex add`

**Files:**
- `src/commands.rs` (modified)
- `src/main.rs` (modified)
- `schema/v1.json` (modified: `$defs/add`)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)
- `tests/contract.rs` (modified, only if its command list needs the new one)

**What to implement:** `pub fn add(out: &mut Output, surface: Surface, arg: FileArg,
table: &str, cells: &[Assign], force: bool, json: bool) -> u8`; the clap subcommand
`add <file> <table> <column>=<value>… [--force]` with `--json`, `-` and the limit flags.
Exactly Design §1.3 and §3.1's `add` paragraph:
- refusals before anything is written (`usage`, exit 2): no such table (closest name),
  no such column (closest name), a column given twice, nothing given
  (`nothing to add: give column=value`), a computed column without `=`
  (`` `customers.mrr` is a computed column; to override it in this row, write `mrr= =600` ``);
- the cells read as `set` reads a cell (shared code), the row built in header order,
  blank where not given, computed cells filled with their values (as `calc` writes
  cells), padded per D6 to the separator's widths (dashes and colons per column) and
  alignment where a value fits;
- a table without a separator row gets `| --- |` per column first (two inserted lines);
- the row inserted after the table's last row line (task 1), in a Markdown block too;
- D4 (task 2): refused → the would-be errors in text first, then
  `error[usage]: adding this row to <table> would make N value(s) an error; nothing was
  written` with hint `to write it anyway, give --force`; in JSON the `usage` error is
  `errors[0]`, the would-be errors follow; `--force` writes, exit 1, the errors reported
  at their lines in the written file;
- read-back of the given cells as `set` does;
- streams and stale annotations as `set --write` (the file as read; positions in the
  file as it is when the command ends; a stale computed cell in a deleted row isn't
  reported);
- `--json`: `added` (the new row's number), `table`, `value` (the row as `get
  't[n]' --json` prints it afterwards), `written`.

**Acceptance criteria:**
- [x] Cases `10` `11` `11a` `12` `13` `14` `15` `24-add` `25-add` `26-add` `27`
      `28-add` pass and leave `PENDING`.
- [x] Ran `vinex add` on a copy of `tests/fixtures/pricing.vx` as §1.3; the file
      afterwards pasted in the Handover (`sed -n 23,28p`), equal to §1.3.
- [x] Timing (Design §5, release build): `add` to the 100,000-row `prev()` +
      share-of-total table ≤ 6 s (`set --write` of one cell: 2.9 s).

### Task 4: `vinex delete`

**Files:**
- `src/commands.rs` (modified)
- `src/main.rs` (modified)
- `schema/v1.json` (modified: `$defs/delete`)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)
- `tests/contract.rs` (modified, only if needed)

**What to implement:** `pub fn delete(out: &mut Output, surface: Surface, arg: FileArg,
rows: &str, all: bool, force: bool, json: bool) -> u8`; the clap subcommand
`delete <file> <table>[<row>] [--all] [--force]` with `--json`, `-` and the limit flags.
Exactly Design §1.4: target rows by the shared function (several matches without `--all`:
`` customers[seats > 20]: 2 rows match (rows 2, 3) `` with hint `to delete them all,
give --all; to delete one, name it: customers[2]`); `customers` alone refused; `--all`
with no match writes nothing, exit 0, `deleted no rows of customers`; listing `deleted
row 2 of customers` / `deleted rows 2, 3 of customers` (more than 20: the first 20 and
`and N more`); the missing separator written first; D4 as `add`, with `deleting this
row from <table> would make …` (`these rows` for several); `--json`: `deleted` (row
numbers before the deletion, ascending), `table`, `written`.

**Acceptance criteria:**
- [x] Cases `16` `17` `18` `18a` `19` `20` `24-delete` `25-delete` `26-delete` pass and
      leave `PENDING`.
- [x] Ran `vinex delete` on copies of `pricing.vx`, `u.vx` and `notes.md`; outputs and
      files pasted in the Handover.
- [x] Timing (Design §5, release build): `delete --all` of 50,000 of the 100,000 rows
      ≤ 6 s; `delete 't[id == 999999]'` over 1,000,000 rows ≤ 2 × `get` of the same
      condition.

### Task 5: MCP `vinex_add` and `vinex_delete`, the instructions, the README

**Files:**
- `src/tools.rs` (modified)
- `SPEC.md` (modified: §15.3, §15.4, §15.5, §15.7)
- `README.md` (modified: the MCP tool list, "Not built yet")
- `tests/mcp.rs` (modified)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)

**What to implement:** the two rows above; `run_add` and `run_delete`; `check_arguments`
checks `minProperties` for objects: `` `cells` is empty ``, hint `give at least one
column` (a list keeps "give at least one name or expression"); the MCP wording rows of
Design §1.6 (`set "force": true`, `set "all": true`, `give "mrr": "= 600"`, no saved
line); the `deleted` list capped at 1,000 with `deleted_omitted` (M5 D15), and a
writing call builds its result before writing (over `--max-output`: `resource`, nothing
written). SPEC §15.3 (rows, annotations, two `inputSchema` blocks, `cells` described as
`assignments` is), §15.4 (`vinex_add`'s `value` never cut; `deleted` capped), §15.5
(the writes list), §15.7 and `INSTRUCTIONS` (the phase-3 text). README: tool list, "Not
built yet".

**Acceptance criteria:**
- [x] Cases `29-delete` `30-add` `30-delete` `32-add` `32-delete` `33-add` `33-delete`
      `34` pass and leave `PENDING`.
- [x] `tools/list` lists ten tools, `vinex_add` then `vinex_delete` last, with the
      annotations above; drift tests 1–3 pass.

### Task 6: SPEC §14 and the rest, CHANGELOG, the `perf.py` cases

**Files:**
- `SPEC.md` (modified: §2, §11.1, §12.1, §14.1, §14.3, §14.4, §14.6)
- `CHANGELOG.md` (modified)
- `scripts/perf.py` (modified)
- `CLAUDE.md` (modified: the layout row for `src/edit.rs`, "what `add` and `delete`
  share: the before/after comparison (D4) and row edits")

**What to implement:** Design §3.1 for `add` and `delete` (rows, paragraphs, "no new
errors", `--force`, streams, the `-` paragraph), §3.3, §3.4 row 1, §3.5 (§14.6 Writing
and the last two bullets as they apply to `add`/`delete` — the `fmt` parts are phase
4's; §2 principle 4; §11.1; §12.1's `usage` row and the refused-edit order). CHANGELOG
`### Added`: Design §12's `add`/`delete` entry. `perf.py`: the two starred phase-3 cases
of Design §5, each run on a **fresh copy** of its generated file (a writing command
changes it between runs: add a per-run copy for cases that write):
`add` to `share.vx`'s 100,000-row table (`add.vx`, ceiling 6.0) and `delete --all` of
50,000 of its rows (`delete.vx`, ceiling 6.0), with comments naming M6 phase 3.

**Acceptance criteria:**
- [x] `calc --check SPEC.md` exits 0.
- [x] `python3 -I scripts/perf.py target/release/vinex` runs both cases under their
      ceilings (times in the Handover), and the generated file is unchanged between runs.

### Task 7: The two `perf` cases seen red

**Files:** none.

**What to implement:** push the phase; CI green. Then one temporary commit makes `add`
and `delete` sleep 20 s when the table has 100,000 rows or more; push; the `perf` job
fails naming both `add.vx` and `delete.vx` (`perf.py` names every case over its limit);
drop the commit (`git reset --hard HEAD~1`, `git push --force-with-lease`); CI green
again. Link the red run in the Handover.

**Acceptance criteria:**
- [x] The red run is linked and names both new cases and no other.
- [x] The pull request's checks are green at the phase's last commit.

## New CI checks

| New check | Seen red by (pushed, then dropped) |
|---|---|
| `perf.py`'s `add` case (`perf` job) | Task 7: a planted 20 s sleep in `add` for tables of 100,000 rows or more |
| `perf.py`'s `delete --all` case (`perf` job) | the same commit, a sleep in `delete`; `perf.py` reports every case over its limit, so one run shows both |

## Phase acceptance

- [x] Every task's criteria ticked; `PENDING` holds exactly phase 4's ids.
- [x] Every commit green on its own: `git rebase --exec '<gate>' <phase base>`.
- [x] SPEC updated in the same phase; `calc --check SPEC.md` passes.
- [x] Timings recorded (tasks 1–4, 6).
- [x] The red `perf` run linked; CI green on the pull request.
- [x] Adversarial review in `reviews/m6-read-edit/phase-03-add-delete.md` (a fresh
      reviewer, given the phase diff, this file and SPEC §9.1, §11.1, §12.1, §14.1,
      §14.6, §15.3–§15.7); all blockers and should-fix findings resolved.
- [x] User-visible deviations listed for the human.

## Handover

### Commits

On `feat/read-edit-commands`, base `11bee63` (phase 2's handover):

| sha | message | task |
|---|---|---|
| `196c74a` | feat(files): apply inserts and removes lines in one pass | 1 |
| `284ec1a` | feat(edit): the before/after comparison of add and delete (D4) | 2 |
| `0715989` | feat(add): vinex add <file> <table> <column>=<value>… | 3 |
| `31d4056` | feat(delete): vinex delete <file> <table>[<row>] [--all] [--force] | 4 |
| `ca010ca` | feat(mcp): vinex_add and vinex_delete | 5 |
| `2f9df16` | docs(add,delete): SPEC §2, §11.1, §12.1, §14; CHANGELOG; perf cases | 6 |
| `9b57150` | fix(fuzz): the calc target reads an inserted line from Edit::kind | 1 (CI) |

(plus the handover commit `3305781`, `plans/` only.)

Review fixes, on the review commit `a94ff88`:

| sha | message | finding |
|---|---|---|
| `eceaa57` | fix(edit): D4 counts a list that holds an error, as check does | B1 |
| `3fbaf30` | fix(edit): match a static error by code, name and line, not its message | S1 |
| `62820f5` | perf(delete): evaluate the read document without the rows, not a re-parse | S4 |
| `19a76ce` | fix(files): refuse a write that would make a file larger than 50 MB | S2 |
| `febaba1` | fix(delete): `delete - --all` matching nothing still gives the document | S3 |
| `f9996c5` | fix(delete): a stale cell after a deleted row is named by its row now | N1 |
| `4a2ec99` | fix(add,delete): refusal wording at the edges | N2 |
| `684a515` | docs(readme): explain, query, add and delete are implemented | N3 |

Fix re-review fixes, on the fix re-review commit `b39b6ef`:

| sha | message | finding |
|---|---|---|
| `a9a7549` | fix(add,delete): match an error a list held by where it comes from | R1 |
| `063a263` | fix(calc,set,add): refuse printing a document over 50 MB | R2 |

Gate: `git rebase --exec '/tmp/vinex-gate.sh > /tmp/m6p3-rebase-$(git rev-parse --short
HEAD).log 2>&1' b39b6ef`, rebase exit 0: `a9a7549` PASS (996 tests), `063a263` PASS (997
tests).

### Gate (per commit)

`git rebase --exec '/tmp/vinex-gate.sh > /tmp/m6p3-rebase.log 2>&1 && echo "$(git rev-parse
--short HEAD) PASS" >> /tmp/m6p3-rebase-results.txt' 196c74a^`: every commit PASS
(`196c74a` `284ec1a` `0715989` `31d4056` `ca010ca` `2f9df16`), rebase exit 0.
`9b57150` came after, from CI: the `fuzz` job of the first push (run
[50450873927](https://github.com/vinexhq/vinex/actions/runs/50450873927)) failed to
compile `fuzz_targets/calc.rs`, which still read `Edit::insert` (task 1 replaced it with
`kind`; the gate doesn't build the fuzz crate). Fixed; `cargo +nightly fuzz build`
builds every target and `cargo +nightly fuzz run calc` ran 75 s (15,034 runs) clean
locally; the gate PASS on it (one earlier run failed
`evaluator::running_out_of_a_resource_stops_the_work_at_once` at load 24; re-run at
load 9: PASS). The gate
script:

```bash
#!/bin/bash
set -euo pipefail
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md && python3 -I scripts/oracle.py --check tests/builtins/ && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings && echo PASS
```

Each commit was also made as `<gate> && git commit`. Two gate runs before `2f9df16`'s
commit failed on timing tests in code this phase doesn't touch, with the machine's load
at 43–86 (other processes): `scripts::npm_publish_gives_up_without_publishing_vinex`
(6.24 s) and then `evaluator::running_out_of_a_resource_stops_the_work_at_once` and
`mcp::m5_acceptance`. Re-run once the load was under 12: PASS, and every commit PASS in
the rebase above.

Review fixes: `git rebase --exec '<gate> && echo "$(git rev-parse --short HEAD) PASS" >>
/tmp/m6p3-fix-results.txt' eceaa57^`: every fix commit PASS. On `f9996c5` the first run
failed `evaluator::running_out_of_a_resource_stops_the_work_at_once` (3.5 s with
`--max-steps 1000` against 7.0 s without; a timing test in code these commits don't
touch) at load 14.6; re-run at load 9.2: PASS, and the rebase continued (`4a2ec99`,
`684a515` PASS).

### Tests

- Before (base `11bee63`): 965 tests. After: `984 tests run: 984 passed, 0 skipped`
  (src/files.rs: 6 for inserts, removals, endings and Markdown blocks; src/edit.rs: the
  comparison's and the line map's and the row padding's; src/tools.rs:
  `empty_cells_are_refused_before_the_file_is_read`; the drift tests' annotations,
  order and grouped-command checks in tests/mcp.rs).
- After the review fixes: `995 tests run: 995 passed, 0 skipped` (11 new: 3 in
  src/edit.rs, 8 in tests/cli.rs; see the review's Resolution).
- `PENDING` at the end: exactly phase 4's ids: `21` `22` `23` `23a` `23b` `23c` `23d`
  `23e` `23f` `24-fmt` `25-fmt` `26-fmt` `28-fmt` `30-fmt` `31` `32-fmt`. The phase-3
  cases left it as their code landed (tasks 3–5), each seen failing while pending
  (verdict "now passes — remove it from PENDING" when it began to pass).
- Tests seen failing by breaking the code (a test that passed at once): drift test 4
  with `vinex_delete`'s command removed from the instructions; the annotation check
  with `vinex_delete` made non-destructive; the order check with `vinex_add` and
  `vinex_delete` swapped.

### Timings

Machine: MacBook Pro M1 Pro (macOS), release build (`--release`, timing only); load
averages as given.

| Task | Shape | Time | Target |
|---|---|---|---|
| 1 | `files::apply`: remove 50,000 of 100,000 lines and insert 1 (unit timing) | 0.66–1.08 ms (load 5.8) | < 0.2 s |
| 2, 3 | `add share.vx t value=7`, the 100,000-row `prev()` + share table (the comparison evaluates the file before and after) | 0.77, 0.79 s fresh; 0.91, 0.93 s after `calc` (load 3.7) | ≤ 6 s (`set --write` of one cell here: 1.95–2.0 s) |
| 4 | `delete share.vx 't[balance > 2448830]' --all`: 50,000 of the 100,000 rows | 0.48, 0.50 s fresh; 0.61 s after `calc` (load 4.0) | ≤ 6 s |
| 4 | `delete query4.vx 't[id == 999999]'`, 1,000,000 rows × 4 columns (24 MB), default limits | 6.55, 6.80 s; peak RSS 1.63 GB | ≤ 2 × `get query4.vx 't[id == 999999]'`: 3.33, 3.34 s (load 5.4–6.4) → 1.97×, 2.04× |
| 6 | `perf.py` (the two new cases alone, release binary) | `add.vx` 0.80 s, `delete.vx` 0.51 s | ceilings 6.0 s |

On the 1,000,000-row delete as first handed over: the comparison parsed the file twice
(as read, and edited), and reading this file is 3.2 s (`check` 3.20 s, `get 'ROWS(t)'`
3.27 s), so 2 × `get` was its floor; the review (S4) held the 2.04× run a miss. Before
task 4 held one document at a time, this delete peaked at 2.83 GB and failed the
default 2G memory limit (`set --write` of one cell of the same file also fails it:
2.41 GB; not this phase's to change).

After the review fixes (`684a515`, release build, M1 Pro, load 8–12): `delete` evaluates
the document as read without the rows (S4) instead of parsing the edited text.

| Shape | Time | Target |
|---|---|---|
| `delete query4.vx 't[id == 999999]'`, 1,000,000 rows | 4.27, 3.88, 3.75 s; peak RSS 1.46 GB | ≤ 2 × `get` (3.43, 3.36, 3.32 s; 1.42 GB): **1.13×–1.25×** |
| `add share.vx t value=7` | 0.80, 0.80 s | ≤ 6 s |
| `delete share.vx 't[balance > 2448830]' --all` | 0.46, 0.46 s | ≤ 6 s |

### New CI checks seen red

| Check | Planted | Red run | Dropped |
|---|---|---|---|
| `perf.py`'s `add.vx` and `delete.vx` (`perf` job, all three targets) | `d2591a2`: `add` and `delete` sleep 20 s on a table of 100,000 rows or more | [50454523070](https://github.com/vinexhq/vinex/actions/runs/50454523070): each of `perf (x86_64-unknown-linux-musl)`, `perf (aarch64-apple-darwin)` and `perf (x86_64-pc-windows-msvc)` fails with "over the limit or not finished: `add` to share.vx's 100,000-row table, `delete --all` of 50,000 of share.vx's 100,000 rows" (21.0–21.3 s and 20.7–20.8 s, best of 3, limit 6.00 s), and no other case | `git reset --hard HEAD~1`, `git push --force-with-lease=feat/read-edit-commands:d2591a2`; the branch back at `9b57150` |

Unplanted, the cases took (first push's run
[50450873953](https://github.com/vinexhq/vinex/actions/runs/50450873953), `perf` green on
all three targets): `add.vx` 1.20 s, `delete.vx` 0.78 s (Linux musl); 0.95 s, 0.60 s
(macOS arm64); 1.74 s, 1.08 s (Windows): under their 6 s ceilings.

### Run by hand

- `add` on a copy of `tests/fixtures/pricing.vx` as §1.3: `added row 4 to customers (mrr
  = 145 USD/month)`, `saved …`; `sed -n 23,28p`:

  ```
  | pro  |    12 |                    29 |            348 USD/month |
  | team |    40 |                  23.2 |            928 USD/month |
  | ent  |   200 |                    18 |         = 3000 USD/month |  # negotiated flat fee
  | startup |     5 |                    29 |            145 USD/month |

  total_mrr = SUM(customers.mrr)  # => 4,276 USD/month
  ```

  equal to §1.3.
- `delete` on copies of `pricing.vx` (§1.4's examples: one row, several without and with
  `--all`, none, out of range, the table alone), `u.vx` (`deleted row 1 of u`; the file
  then `table u`, `| a |`, `| --- |`, `| - |`, `n = ROWS(u)`, as §1.4) and `notes.md`:
  `add n.md timesheet who=cy hours=2` → `added row 3 to timesheet (cost = 100 USD)`, then
  `delete n.md 'timesheet[who == "ana"]'` → `deleted row 1 of timesheet` with the stale
  `total` reported at line 20 (line 21 as read: the forward mapping); the block afterwards
  holds `bo` and `cy`, the prose and the other blocks byte-identical; `check n.md`: one
  stale annotation (`700 USD` → `300 USD`).
- `delete … --all` matching nothing, `--json`:
  `{"schema":1,"ok":true,"errors":[],"warnings":[],"deleted":[],"table":"customers","written":false}`;
  `add - customers …` prints the document on stdout and `added row 4 …` on stderr.
- MCP (`vinex mcp --root` over a scratch directory): `vinex_delete` of
  `customers[seats > 20]` → `usage`, hint `to delete them all, set "all": true; to delete
  one, name it: customers[2]`; `vinex_add` of a second `ana` to `team.vx` → `usage`
  refusal first (hint `to write it anyway, set "force": true`), then `ambiguous` at 8:12,
  `ana_cost`, file unchanged; `vinex_add` with `cells` in the order seats, plan,
  seat_price → the row written in header order, `added: 4`, `value` the new row.

### Deviations

User-visible (wording the plan left open, written in its style; none changes syntax,
a field or an exit code the plan gives):
- `delete` naming a cell: `` `customers[2].mrr` is a cell; name its row: `customers[2]` ``;
  naming something that isn't a table row (`delete p.vx ltv`, `delete p.vx '1 + 1'`):
  `` `ltv` is not a table row, like `t[2]` or `t[name == "x"]` ``.
- The D4 refusal when the file would gain a static error: `… would add 1 error to the
  file; …`, and with both `… would make 2 values an error and add 1 error to the file;
  …` (§1.3 gave only the values' form).
- `delete --all` matching nothing, `--json`: `"deleted": []`, `"written": false` (§1.4
  gave the text and the exit code).
- CHANGELOG `### Changed`: "`vinex mcp` serves ten tools; the agent instructions name
  them" (the design's entry says eleven, once `vinex_fmt` lands in phase 4).

Process (review N3): tasks 3 and 4's commits (`0715989`, `31d4056`) touch 7 files each,
over phases.md's 5; its exception is a type change that can't compile in fewer files,
which these weren't: the `doc.rs`/`eval.rs` helpers and the validated-commands list could
have been their own commits.

From the review fixes (user-visible):
- A write that would make a file larger than 50 MB is refused, `error[limit]`, exit 2,
  nothing written (S2), for `calc` and `set --write` too (CHANGELOG `### Fixed`).
- Refusal wording (N2): `` `e` has no rows ``; `the row is empty; name one, like `t[2]` or
  `t[name == "x"]``; `` `customers.mrr` is a column; name a row: `customers[2]` ``; `add`'s
  hint `` to write a formula, write `since= =d` ``.

Internal:
- `delete` evaluates the document it read with the rows removed (`Doc::remove_rows`)
  rather than parsing the edited text (S4); `add` still parses its edited text.
- `edit::new_errors(&File, &File, RowMap)` became `edit::errors_before(&Evaluator) ->
  Before` and `edit::new_errors(&Before, &Evaluator, &RowMap)`: `add` and `delete`
  reduce the file as read to its errors and stale warnings and drop it before parsing
  the edited text (the 1,000,000-row delete: 2.83 GB → 1.63 GB, inside the default
  limit).
- `files::Edit`'s `insert: bool` became `kind: Kind { Replace, Insert, Remove }`, with
  `files::unwritable` and `files::unwritable_message` shared by `set`, `add`, `delete`.
- Files beyond the task lists: `src/doc.rs` (`TableDecl::sep`, the separator row's line),
  `src/eval.rs` (`select_rows`, which `select_row` now wraps), `tests/common/mod.rs`
  (`add`, `delete` in the validated commands), `src/report.rs` (task 1: the `Edit`
  type change). Tasks 3 and 4's commits touch 7 files each (`src/doc.rs` or `src/eval.rs`,
  `src/edit.rs` and `tests/common/mod.rs` beyond the list) and task 5's 6
  (`tests/cli.rs`' copy of the instructions): the validated-commands list and the
  instructions' copy can't lag their command, and each commit stays green on its own.
- Case 11's harness took the row from `get`'s first `{"type":"row"…`; after `add`, `get`
  also reports a stale annotation, so it now takes the row from
  `"values":{"customers[4]":` (a test bug).
- Drift test 4 accepts tools named together sharing one parenthesis (`` `vinex_add` and
  `vinex_delete` (`vinex add`, `vinex delete`) ``), as the phase's instruction text
  writes them.
- `commands::add`'s MCP wording for no cells ("nothing to add: give cells") isn't
  reached through `vinex mcp`: `minProperties` refuses an empty `cells` first.

### Review

`reviews/m6-read-edit/phase-03-add-delete.md` (`a94ff88`): 1 blocker (B1), 4 should-fix
(S1–S4), 3 nits (N1–N3); all fixed in `eceaa57..684a515`, one line each in its
Resolution. The fix re-review (`b39b6ef`) closed them and raised R1 (should-fix) and R2
(nit), fixed in `a9a7549` and `063a263`.
