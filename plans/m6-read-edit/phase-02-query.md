# Phase 2: `query` — a table as Markdown or JSON, with its source rows

## Context

Milestone M6, "Read and edit commands" (roadmap `plans/roadmap-0.1.md`), adds five
commands, each with its MCP tool: `explain`, `query`, `add`, `delete` and `fmt`. The
signed-off design is `plans/m6-read-edit.md` (signed off 2026-12-18, draft 3, `3257814`,
recommendation (a) for every decision D1–D15). **This file holds everything phase 2
needs**; you don't need the design or the other phase files. Sections headed "Design §n"
are copied verbatim from the design; a reference inside them such as §1.2 or D3 points
at those copies or at the decisions table below; "SPEC §n" is `SPEC.md`.

**Where phase 1 left things:** `vinex explain` and MCP `vinex_explain` exist;
`tests/fixtures/` holds the M6 fixtures; `tests/read_edit.rs` is the feature's E2E
test, with every case written and the undelivered ones in `PENDING` (the test fails if a
pending case passes or a delivered one fails); `tests/mcp.rs`' `six_tools` checks
`vinex::tools::TOOLS` in order. Phase 1 delivered `1` `2` `3` `4` `4a` `5` `5a` `6` `30-explain` `32-explain`.

Phase 2 delivers `vinex query <file> <table-expr>`:

- the table as a Markdown table (as `get` prints tables today, widths by **display
  width**), or `--json` with `source`: the declared table and the row numbers each result
  row came from (D3), taken from the table view's row indices (`TableVal.rows`), so no new
  evaluation;
- refusals (`usage`: not a table), errors as `get`;
- MCP `vinex_query`, never cut: over `--max-output` it is `resource` with a hint naming
  `select` and `limit`;
- `value::table_markdown` measuring display width (a change to `get`'s table output for
  wide characters only);
- SPEC §14.1–§14.4, §15.3, §15.4, §15.7; `$defs/query`; CHANGELOG; README;
- a new `perf.py` case, and **the draft pull request**: this phase pushes the branch and
  opens it, so the new `perf` case can be seen red on a pushed commit.

Cases delivered: `7` `8` `9` `29-query` `30-query` `32-query` `33-query`.

**Base:** phase 1's last commit. Version stays `0.1.0-alpha.2`.
**Human gates:** none in phase 2.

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
  log=/private/tmp/m6p2-gate.log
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

- `src/commands.rs`: `get(out, surface, arg, names, json) -> u8` already evaluates a table
  expression and prints it with `value::table_markdown` (Design §10 Q3); `explain` (phase
  1) is the newest command in the same shape; `ran_out`, `resource_json`, `print_envelope`,
  `JsonOut`, `stale_warnings`, `shown_errors`, `errors_json`/`errors_text`.
- `src/value.rs`: `table_markdown` (pads by characters today); `TableVal { table, rows, … }`
  (a view of one declared table: `rows` are its row indices, 0-based internally).
- `src/text.rs`: `display_width` (2 for East Asian wide and fullwidth, 0 for combining
  and zero-width characters, 1 otherwise).
- `src/tools.rs`: the `Tool` table (M5's six, then `vinex_explain`), `check_arguments`,
  `INSTRUCTIONS`; MCP's `--max-output` check (`resource`, "the result is larger than …").
- `tests/read_edit.rs`, `tests/fixtures/`, `tests/common/mod.rs` (`vinex(..)`, `Mcp`,
  the schema overlay check), `tests/mcp.rs` (`READ_TOOLS`, drift tests 1–3).
- `scripts/perf.py`: `CASES` entries `(label, file, generator, args, expected stdout
  prefix or None, timeout[, exit code])`, `CEILINGS` (provisional ceilings by file);
  the `perf` job of `.github/workflows/release.yml` runs it on `pull_request` against the
  release archives, and prints `perf (<target>): over the limit or not finished: <files>`
  when a case is over its limit.

### `vinex_query` in the tool table

| Field | Value |
|---|---|
| `name` | `vinex_query` |
| `title` | `Query a table` |
| `description` | `Evaluate a table expression (where, sort by, limit, select) on a .vx or Markdown file under the root, computed exactly. Returns vinex's JSON report (schema 1): the table, and source with the declared rows it came from, to use with vinex_set or vinex_delete.` |
| annotations | `readOnlyHint: true`, `openWorldHint: false` |
| `cli` | `vinex query <file> <query>` |
| `inputSchema` | Design §1.6's `vinex_query` block |

Appended after `vinex_explain`.

### The instructions at the end of phase 2 (SPEC §15.7 and `INSTRUCTIONS`)

```markdown
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), filter and sort a table with `vinex_query`
  (`vinex query`), try scenarios with `vinex_set` and its `get` list
  (`vinex set --get`), list inputs with `vinex_inputs` (`vinex inputs`), find
  mistakes with `vinex_check` (`vinex check`), and run `vinex_calc`
  (`vinex calc`) after editing a file.
```

(Only this bullet changes; the rest of SPEC §15.7 stays.)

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

### Design §1.2 `vinex query <file> <table-expr>`

A table expression, printed as a Markdown table (as `get` prints a table today,
*observed*), or as JSON with the declared rows it came from (D3):

```console
$ vinex query pricing.vx "customers where seats > 20 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| team |   928 USD/month |
| ent  | 3,000 USD/month |
$ vinex query pricing.vx "customers sort by mrr desc limit 2 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| ent  | 3,000 USD/month |
| team |   928 USD/month |
$ vinex query pricing.vx "customers where seats > 1000"
| plan | seats | seat_price | mrr |
| ---- | ----- | ---------- | --- |
$ vinex query pricing.vx ltv
error[usage]: `ltv` is a number, not a table
  hint: read it with `vinex get pricing.vx ltv`
$ echo $?
2
```

`--json` (*wrapped*; `source.rows` are row numbers of the declared table, 1-based, in the
result's order, so an agent can then `set customers[3].seats=…` or `delete customers[3]`):

```json
{"schema":1,"ok":true,"errors":[],"warnings":[],
 "source":{"rows":[2,3],"table":"customers"},
 "value":{"columns":["plan","mrr"],"display":"table (2 rows)","rows":[
   [{"display":"\"team\"","type":"text","value":"team"},
    {"display":"928 USD/month","display_hint":null,"exact":true,"fraction":"928/1","type":"number","unit":"USD/month","value":"928"}],
   [{"display":"\"ent\"","type":"text","value":"ent"},
    {"display":"3,000 USD/month","display_hint":null,"exact":true,"fraction":"3000/1","type":"number","unit":"USD/month","value":"3000"}]],
  "truncated":false,"type":"table"}}
```

A table holding error cells prints them (`!div-zero`) and reports each as `get` does
(exit 1). The text table is laid out as `get` lays out tables today (all-number columns
right-aligned), except that widths count display width (§3.6), not characters (a change
to `get`'s table output for wide characters only).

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

### Design §1.7 Agent instructions

SPEC §15.7 (and `INSTRUCTIONS`, `vinex agent-instructions`) become, the drift tests
requiring every tool to be named:

```markdown
## Calculations
Never do arithmetic in your head. For any calculation, unit or currency
conversion, percentage or date maths, use vinex: the `vinex_*` MCP tools when
you have them, otherwise the `vinex` command.
- One-off: `vinex_eval` with {"expr": "1200 USD * 1.07^3"}
  (`vinex eval "1200 USD * 1.07^3"`).
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), filter and sort a table with `vinex_query`
  (`vinex query`), list inputs with `vinex_inputs` (`vinex inputs`), and find
  mistakes with `vinex_check` (`vinex check`).
- Try scenarios with `vinex_set` and its `get` list (`vinex set --get`).
- Change a file with `vinex_set` and `write`, add and remove table rows with
  `vinex_add` and `vinex_delete` (`vinex add`, `vinex delete`), then run
  `vinex_calc` (`vinex calc`) to update its results; `vinex_fmt`
  (`vinex fmt`) lays it out.
- Write units on every quantity (`29 USD/month`, `4%/month`, `5 km`).
- A month is 1/12 of a year (30.436875 days); for calendar months use
  `EDATE(date, n)`.
- Don't trust `# =>` values you read in a file: they may be stale. Ask vinex.
- Quote results verbatim (the `display` field). When a result has `"ok": false`,
  read each error's `message` and `hint`: the hint holds corrected code.
```

Each phase adds its tool's words; this is the text at the end of phase 4.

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

### Design §10 Q2 and Q3

**Q2. Baselines for §5** (release build of `5b52405`):
- `get` of `t where amount > 999990 USD sort by amount desc limit 5 select id, amount`
  on a 1,000,000-row, 4-column table (24 MB): 6.15 s; `get m1.vx opening` on the same
  file: 5.81 s, so reading the file is 95% of it. On SPEC §3's 2-column `prev()` table
  of 1,000,000 rows (10 MB): `get 'ROWS(t)'` 2.21 s, `get 't[-1].balance'` 2.38 s.
- `set --write` of one cell of a 100,000-row `prev()` + share table: 2.93 s and
  3.15 s (two runs; the read-back evaluates the file twice); `calc` of it: 0.85 s.
- `check` of `decls.vx` (100,000 declarations, 10 MB): 1.13 s.

**Q3. Does `query` need new evaluation?** No: `get` already evaluates a table
expression and prints it with `value::table_markdown` (the §14.2 example's exact table,
*observed*), and every table value is a view of one declared table with its row indices
(`TableVal { table, rows, … }`), so `source` costs a pass over the indices.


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

### Case ids and phases

A case delivered over several phases is split into `<n>-<tool>` sub-cases. Phase 2's:
`7` `8` `9` `29-query` `30-query` `32-query` `33-query`. `29-query` is case 29's first half (`vinex_query` of `big.vx` under
`--max-output 1K`); `30-query` is case 30 with `vinex_query`; `32-query` is case 32 for
case 8; `33-query` is case 33's `vinex_query` row. At the end of phase 2, `PENDING` holds
exactly the phase 3 and 4 ids:

`10` `11` `11a` `12` `13` `14` `15` `16` `17` `18` `18a` `19` `20` `24-add` `24-delete`
`25-add` `25-delete` `26-add` `26-delete` `27` `28-add` `29-delete` `30-add` `30-delete`
`32-add` `32-delete` `33-add` `33-delete` `34` `21` `22` `23` `23a` `23b` `23c` `23d`
`23e` `23f` `24-fmt` `25-fmt` `26-fmt` `28-fmt` `30-fmt` `31` `32-fmt`.

### CHANGELOG entries (this phase writes `query`'s, and the `get` change)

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

## Tasks

### Task 1: `vinex query`

**Files:**
- `src/commands.rs` (modified)
- `src/main.rs` (modified)
- `schema/v1.json` (modified: `$defs/query`)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)
- `tests/contract.rs` (modified, only if its command list needs the new one)

**What to implement:** `pub fn query(out: &mut Output, surface: Surface, arg: FileArg,
expr: &str, json: bool) -> u8` and the clap subcommand `query <file> <table-expr>` with
`--json` and the limit flags `get` has. Exactly Design §1.2 and §3.1's `query`
paragraph: evaluate the expression as `get` does; not a table → `` error[usage]: `ltv`
is a number, not a table ``, hint `` read it with `vinex get pricing.vx ltv` ``, exit 2
(the type named as `get`'s JSON `type`: number, text, date, list, row…); errors and
stale warnings as `get`; text on stdout as `table_markdown` prints it; `--json`: the
envelope, `source` `{"rows": [...], "table": "<declared table>"}` (1-based row numbers,
in the result's order) and `value` (the table, never cut). `source.rows` written in
one pass over `TableVal.rows`.

**Acceptance criteria:**
- [x] Cases `7` `8` `9` pass and leave `PENDING`.
- [x] Ran `vinex query tests/fixtures/pricing.vx "customers where seats > 20 select plan, mrr"`
      and `--json`; pasted in the Handover; equal to §1.2.
- [x] Timing (N × M, Design §5 phase-2 rows, release build): the 1,000,000-row,
      4-column table (24 MB), `query "t where amount > X sort by amount desc limit 10
      select id, amount"` ≤ 10 s; `query t --json` returning 1,000,000 rows ≤ 1.5 ×
      `get t --json` (the `source.rows` pass is linear).

### Task 2: Tables printed by display width

**Files:**
- `src/value.rs` (modified)
- `tests/cli.rs` (modified: one test)

**What to implement:** `table_markdown` pads each cell to its column's width counted by
`text::display_width`, not characters (Design §1.2's last paragraph). A test first:
`vinex get t.vx t` on a table with a cell `東京` (width 4) in a column whose other cells
are `ab`: the separator is `----`, `ab` padded to 4, `東京` unpadded; seen failing at
the base (characters: 2).

**Acceptance criteria:**
- [x] The new `tests/cli.rs` test passes; every other `get` and `query` output is
      unchanged (no other test edited).
- [x] Timing: `get --json t` and `get t` of `perf.py`'s `balance.vx` (1,000,000 rows):
      within 5% of before (display width is computed once per cell).

### Task 3: MCP `vinex_query`, the instructions, the README

**Files:**
- `src/tools.rs` (modified)
- `SPEC.md` (modified: §15.3, §15.4, §15.7)
- `README.md` (modified: the MCP tool list, "Not built yet")
- `tests/mcp.rs` (modified: `READ_TOOLS` gains `vinex_query`)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)

**What to implement:** the tool row above; `run_query` calling `commands::query` with
`Surface::Mcp`; MCP wording (Design §1.6: the not-a-table hint `call vinex_get with
{"file": "pricing.vx", "names": ["ltv"]}`); a `vinex_query` result over `--max-output`
is `resource` whose hint ends `` narrow the query with `select` and `limit` `` (the other
tools keep theirs). SPEC §15.3: the row, the annotations paragraph, the `inputSchema`
block; §15.4: `vinex_query`'s `value` and `source.rows` never cut, and the hint;
§15.7 and `INSTRUCTIONS`: the phase-2 text. README: the tool list; "Not built yet".

**Acceptance criteria:**
- [x] Cases `29-query` `30-query` `32-query` `33-query` pass and leave `PENDING`.
- [x] `tools/list` lists eight tools, `vinex_query` last; M5 drift tests 1–3 pass.

### Task 4: SPEC §14, CHANGELOG, the `perf.py` case

**Files:**
- `SPEC.md` (modified: §14.1, §14.3, §14.4)
- `CHANGELOG.md` (modified)
- `scripts/perf.py` (modified)

**What to implement:** Design §3.1's `query` row and paragraph; §3.3 (`$defs`, the
envelope's `value` for `query` and `source`, "When an error stops", "Which errors");
§3.4 row 1 for `query`. CHANGELOG `[Unreleased]`: under `### Added` the `query` entry;
under `### Changed` "Tables printed by `get` and `query` are padded by display width
(East Asian wide characters count two columns)" (phase 4 adds `calc`'s computed cells to
the same entry). `perf.py`: the starred phase-2 case of Design §5 — a generator for the
1,000,000-row, 4-column table (`id`, `amount: USD`, two text columns; 24 MB), file `query4.vx`, args
`["query", "{file}", "t where amount > 999990 USD sort by amount desc limit 10 select id, amount"]`,
expected stdout prefix `| id |`, ceiling `10.0` in `CEILINGS` with a comment
("M6 phase 2: query reads the file once; 6.2 s with `get` on an M1 Pro").

**Acceptance criteria:**
- [x] `calc --check SPEC.md` exits 0.
- [x] `python3 -I scripts/perf.py target/release/vinex` runs the new case under its
      ceiling locally (time in the Handover).

### Task 5: Push, the draft pull request, and the new `perf` case seen red

**Files:** none.

**What to implement:**
1. Run the gate over the phase (`git rebase --exec`), then `git fetch origin main` and,
   if `main` moved, `git rebase origin/main` and the gate again.
2. `git push -u origin feat/read-edit-commands`, then `gh pr create --draft --base main
   --title "feat: read and edit commands, M6"` with a body: the goal (Design "Goal" in
   four lines), "Phases 1–2 of 4 delivered; draft until phase 4", the link to
   `plans/m6-read-edit.md`, and the attribution line
   `🤖 Generated with [Claude Code](https://claude.com/claude-code)`.
3. Wait for CI (`gh pr checks <n> --watch`); every check green.
4. **Seen red once:** a temporary commit that makes `query` sleep 20 s when the queried
   table has 1,000,000 rows or more (nothing else slows down), pushed; the `perf` job
   fails, naming `query4.vx` (the new case's file) in `over the limit or not finished`;
   then drop the commit (`git reset --hard HEAD~1`, `git push --force-with-lease`) and
   see CI green again. Link the red run in the Handover.

**Acceptance criteria:**
- [x] The draft pull request exists; its checks are green at the phase's last commit.
- [x] The red `perf` run is linked in the Handover, and names the new case only.

## New CI checks

| New check | Seen red by (pushed, then dropped) |
|---|---|
| `perf.py`'s `query` case, in the `perf` job (every target) | Task 5: a planted 20 s sleep in `query` for tables of 1,000,000 rows or more |

`tests/read_edit.rs` already runs in the `gates` job (phase 1); it first runs in CI
here.

## Phase acceptance

- [x] Every task's criteria ticked; `PENDING` holds exactly the phase 3 and 4 ids.
- [x] Every commit green on its own: `git rebase --exec '<gate>' <phase base>`.
- [x] SPEC updated in the same phase; `calc --check SPEC.md` passes.
- [x] Timings recorded (tasks 1, 2, 4).
- [x] The draft pull request is open and green; the red `perf` run is linked.
- [x] Adversarial review in `reviews/m6-read-edit/phase-02-query.md` (a fresh reviewer,
      given the phase diff, this file and SPEC §7.4, §9.6, §14, §15.3–§15.7); all
      blockers and should-fix findings resolved.
- [x] User-visible deviations listed for the human.

## Handover

### Commits

Base `703d51d` (phase 1's last commit); range `c5d7ab0..` the Handover commit on
`feat/read-edit-commands`.

| sha | message | task |
|-----|---------|------|
| `c5d7ab0` | feat(query): vinex query <file> <table-expr> | 1 |
| `4b20e51` | feat(value): tables printed by get and query are padded by display width | 2 |
| `238b1bb` | feat(query): the vinex_query MCP tool | 3 |
| `8aea3c2` | docs(spec): query in SPEC §12.1 and §14, the CHANGELOG and perf.py | 4 |
| `af4d2b9` | test(read-edit): drop the empty phase-2 heading from PENDING | 1 (cleanup) |
| `fcddb96` | test(query): the refusal test names the file as a plain word on every OS | 1 (fix: Windows CI) |
| `7660994` | docs(plans): M6 design §16, phase 2's deviations | — |
| `616cf44` | test(read-edit): Unix-only cases are not run elsewhere | 5 (fix: Windows CI) |
| (this commit) | docs(plans): M6 phase 2 handover | — |

Temporary, pushed and dropped (task 5): `ce040aa` test(perf): TEMPORARY, query sleeps
20 s on a 1,000,000-row table.

### Gate (per commit)

`/tmp/vinex-gate.sh` (phase 1's script; seen to exit non-zero, 127, with `cargo` off
the `PATH` before this phase relied on it):

```bash
#!/bin/bash
set -euo pipefail
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md && python3 -I scripts/oracle.py --check tests/builtins/ && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings && echo PASS
```

Every commit outside `plans/` was made with `<gate> && git commit` (PASS each time;
`fcddb96` needed four attempts: `npm_launcher_exits_at_once_after_sigusr1` at 1.20 s,
load average 19; `m5_acceptance` case 17a, an MCP call past 30 s at load average 63;
then a real `needless_borrows_for_generic_args` clippy error in the new test, fixed; then
PASS). The machine was shared and heavily loaded throughout (load averages 10 to 150).

`git rebase --exec '/tmp/vinex-gate.sh > /tmp/m6p2-rebase.log 2>&1' c5d7ab0^` (before
the first push):

| sha | rebase --exec |
|-----|---------------|
| `c5d7ab0` | failed once on `running_out_of_a_resource_stops_the_work_at_once` (timing: 5.86 s with `--max-steps 1000` vs 10.31 s without, the test wants under half; load average ~20); the test passed 3 of 3 alone; gate re-run at the commit: PASS (963 tests) |
| `4b20e51` | PASS (964) |
| `238b1bb` | failed once on the same timing test (5.40 s vs 9.59 s; load average ~25); gate re-run at the commit: PASS (965) |
| `8aea3c2` | PASS (965); SHAs unchanged |

Then `git rebase --exec '<gate>' af4d2b9^` over the later commits: `af4d2b9` PASS (965),
`fcddb96` PASS (965), `7660994` (plans only, no gate needed) failed on the timing test
`npm_publish_gives_up_without_publishing_vinex` (5.25 s) at load average 55; SHAs
unchanged. `616cf44` and `ce040aa` were each gated before their commit: PASS (965).

The gate runs on macOS (with Windows clippy). On Windows, `c5d7ab0`..`af4d2b9` fail
`tests/cli.rs`' `query_refuses_what_is_not_a_table_naming_its_type` (its temporary path
is quoted there; fixed by `fcddb96`), and every commit before `616cf44`, phase 1's
included, fails `m6_acceptance` (Unix-only pending cases; fixed by `616cf44`). Both were
seen only on CI, the branch's first push.

### Tests

- Before (base `703d51d`): 961 tests. After: `965 tests run: 965 passed, 0 skipped`
  (tests/cli.rs: `query_refuses_what_is_not_a_table_naming_its_type`,
  `query_reports_errors_as_get_does`, `get_pads_table_cells_by_display_width`;
  src/tools.rs: `querying_what_is_not_a_table_hints_the_mcp_call_to_read_it`).
- `PENDING` at the end: exactly the 45 phase 3 and 4 ids of this file's list (checked by
  script). Each phase-2 case left it one at a time and was seen failing first while
  pending (7, 8, 9 before `query` existed or did JSON/refusals; 29-query before the hint,
  with `hint: null`); 30-, 32- and 33-query were pending (so failing) until the tool
  existed and left once it did.
- Tests that passed at once were seen failing with the code briefly broken: the type name
  and the shell quoting (refusal test), the JSON errors and the exit code (errors test),
  the MCP hint (tools test), the file quoting (the space-in-name case).

### Timings

Release builds (`cargo build --release`) of the base `703d51d` and of `8aea3c2`, macOS
arm64 (Apple M1 Pro), interleaved runs, shared machine.

| task | shape | median | target |
|------|-------|--------|--------|
| 1 | `query query4.vx "t where amount > 999990 USD sort by amount desc limit 10 select id, amount"` (1,000,000 rows, 4 columns, 22.7 MB), 5 runs, load 15.0 → 5.4 | 3.40 s (`get` of the same: 3.41 s) | ≤ 10 s |
| 1 | `query --json balance.vx t` (1,000,000 rows) vs `get --json balance.vx t`, 5 runs, same rounds | 4.78 s vs 4.72 s (1.01×) | ≤ 1.5 × `get` |
| 2 | `get balance.vx t` (text), base vs phase, 11 runs, load 16.4 → 9.1 | 2.865 s vs 2.895 s (+1.0%; the 5-run set: +2.2%) | within 5% |
| 2 | `get --json balance.vx t`, base vs phase, 5 runs | 4.76 s vs 4.72 s (`--json` doesn't use `table_markdown`) | within 5% |
| 4 | `python3 -I scripts/perf.py target/release/vinex`: query4.vx, load 5.6 → 21.4 | 5.82 s; all 41 cases `ok` | under its 10 s ceiling |
| 4 | CI `perf` job (release archives): query4.vx at `8aea3c2`; at `616cf44` | Linux 3.98 / 5.63 s, macOS 4.42 / 4.02 s, Windows 7.17 / 6.11 s | 10 s (provisional) |

### New CI checks seen red

| New check | Planted commit | Red run | Dropped |
|---|---|---|---|
| `perf.py`'s `query4.vx` case, `perf` job, every target | `ce040aa`: `query` sleeps 20 s when the queried table's declared table has 1,000,000 rows or more (gated before its commit: PASS, 965) | [Release run 50439127864](https://github.com/vinexhq/vinex/actions/runs/50439127864): `perf` red on all three targets, each `over the limit or not finished:` naming only `1,000,000-row, 4-column table, `query` where, sort by, limit, select` (perf.py names a case by its label, not its file); query4 at 24.09 s (Linux), 24.66 s (macOS), 27.05 s (Windows), best of 3, against 10.00 s; every other job of the run green | `git reset --hard HEAD~1`, `git push --force-with-lease`; the branch back on `616cf44` plus the Handover commit |

### Deviations

User-visible (for the human; also in the design's §16):

1. The not-a-table refusal names the type with `a` for every type (`is a row`, `is a
   bool`, `is a blank`), and its CLI hint quotes the file and the expression for a POSIX
   shell unless they are plain words (`` read it with `vinex get pricing.vx "t[1]"` ``).
2. `vinex_query` over `--max-output`: the message every tool gives, and the hint
   `` the table is never cut; narrow the query with `select` and `limit` `` (the design
   gave only its end).
3. `query --json` of an expression that is an error: `source` `null`, `value` the error
   value (as `get` gives it), exit 1.
4. SPEC §12.1's `usage` row now names `explain`'s refusals too (phase 1 left it).

Internal:

- Task 1 also touched `tests/cli.rs` (two tests) and `tests/common/mod.rs` (`query` in
  the validated commands) and the schema's top and `request-error` descriptions; task 3
  also `tests/cli.rs` (the instructions' copy, now 19 lines); task 4 also SPEC §12.1.
- perf.py's expected stdout: the plan's `| id |` can't match (`id` is all numbers, so
  right-aligned, and 7 wide): the case expects the header, separator and first row
  (`| 1,000,000 | 1,000,000 USD |`, which also checks the descending sort). The
  generator writes rows without padding: 22.7 MB, not 24.
- Two fixes found by the first Windows CI run of the branch: the refusal test assumed a
  temporary path is a plain word (`fcddb96`); phase 1's harness made the Unix-only
  cases 24 and 27 pass vacuously off Unix, so pending ones "passed" on Windows
  (`616cf44`, `UNIX_ONLY`).
- Timing tests outside this phase's code failed under heavy load (see Gate).
- The adversarial review was written by a separate agent after the Handover (see
  Review).

Run by hand (debug build) and seen: `query tests/fixtures/pricing.vx` with §1.2's three
expressions (equal to §1.2), its `--json` (equal to §1.2's JSON), `ltv` (refusal,
exit 2), `big --json`, `--max-steps 3` (resource, exit 2); a `# vinex 9` file (the same
`parse` error as `get`, exit 1); `notes.md`; stdin `-` with a stale annotation (the
warning on stderr, exit 0); an empty query (`parse`, exit 1, as `get`); a padded one;
MCP `vinex_query` with a sorted query, `ltv` (the `vinex_get` hint), `big.vx` `t` under
`--max-output 1K` (`resource` with the hint) and a filtered `select`.

```console
$ vinex query tests/fixtures/pricing.vx "customers where seats > 20 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| team |   928 USD/month |
| ent  | 3,000 USD/month |
$ vinex query tests/fixtures/pricing.vx "customers where seats > 20 select plan, mrr" --json
{"schema":1,"ok":true,"errors":[],"warnings":[],"source":{"rows":[2,3],"table":"customers"},"value":{"columns":["plan","mrr"],"display":"table (2 rows)","rows":[[{"display":"\"team\"","type":"text","value":"team"},{"display":"928 USD/month","display_hint":null,"exact":true,"fraction":"928/1","type":"number","unit":"USD/month","value":"928"}],[{"display":"\"ent\"","type":"text","value":"ent"},{"display":"3,000 USD/month","display_hint":null,"exact":true,"fraction":"3000/1","type":"number","unit":"USD/month","value":"3000"}]],"truncated":false,"type":"table"}}
```

### Pull request

Draft [#13](https://github.com/vinexhq/vinex/pull/13), "feat: read and edit commands, M6",
`feat/read-edit-commands` → `main` (no rebase needed: `main` at `5b52405` is an ancestor).

CI by pushed commit:

| commit | runs | result |
|---|---|---|
| `8aea3c2` | [CI 50426146124](https://github.com/vinexhq/vinex/actions/runs/50426146124), [Release 50426146215](https://github.com/vinexhq/vinex/actions/runs/50426146215) | `gates (windows-latest)` red (the refusal test's Windows path, fixed in `fcddb96`); everything else green; `perf` green (query4: Linux 3.98 s, macOS 4.42 s, Windows 7.17 s) |
| `fcddb96` | [CI 50427684056](https://github.com/vinexhq/vinex/actions/runs/50427684056), [Release 50427683745](https://github.com/vinexhq/vinex/actions/runs/50427683745) | `gates (windows-latest)` red (`m6_acceptance`: the Unix-only pending cases "passed" on Windows, fixed in `616cf44`); everything else green |
| `616cf44` | [CI 50437499246](https://github.com/vinexhq/vinex/actions/runs/50437499246), [Release 50437499302](https://github.com/vinexhq/vinex/actions/runs/50437499302), [Dependencies 50437499233](https://github.com/vinexhq/vinex/actions/runs/50437499233) | **all green** (`build (x86_64-apple-darwin)` first failed in "Set up job", a DNS failure on the runner fetching an action, and passed on `gh run rerun --failed`); `perf` query4: Linux 5.63 s, macOS 4.02 s, Windows 6.11 s |
| `ce040aa` (planted) | [Release 50439127864](https://github.com/vinexhq/vinex/actions/runs/50439127864) | `perf` red as planned (above) |
| Handover commit | see the PR | plans only, on the code of `616cf44` |

### Review

`reviews/m6-read-edit/phase-02-query.md` (`ca8c81c`): no blockers; should-fix F1, F2;
nits F3–F9; the four user-visible deviations accepted. Resolved in `d129ce5..41a7b84`
(one line per finding in the review's Resolution): F1, F2 tests seen failing with the
review's mutations; F3, F4, F5, F6, F9 fixed; F7 not changed (pushed history kept; the PR
is squash-merged, so the intermediate Windows failures never reach `main`); F8 no
change. No blockers, so no fix re-review.

### Fixes after the review

| sha | message | finding |
|-----|---------|---------|
| `d129ce5` | test(query): source.rows after a sort, and stale annotations as get | F1, F2 |
| `13b498d` | fix(query): the refusal's get hint runs with a leading dash or Markdown stdin | F3, F4 |
| `1758c03` | refactor(query): build `source` only for JSON | F9 |
| `41a7b84` | docs(query): the CHANGELOG's display-width entry and SPEC §12.1's path row | F5, F6 |

Each was committed after `/tmp/vinex-gate.sh` passed. Then `git rebase --exec
'/tmp/vinex-gate.sh > /tmp/m6p2-fixrebase.log 2>&1' d129ce5^` (the fix commits only):
PASS at every commit, no re-runs, SHAs unchanged; tests 967, 968, 968, 968. Test count
at `41a7b84`: **968** (965 before the fixes).

User-visible change the fixes add: the not-a-table hint puts `--` before the file and
the expression when one starts with `-`, and keeps `--markdown` for stdin read as
Markdown (SPEC §14.1). CI for the fixes: see PR #13.
