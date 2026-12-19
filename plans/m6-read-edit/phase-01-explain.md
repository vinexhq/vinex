# Phase 1: `explain` — the thinnest end-to-end path, and the whole E2E test

## Context

Milestone M6, "Read and edit commands" (roadmap `plans/roadmap-0.1.md`), adds five
commands, each with its MCP tool: `explain` (how a value is computed), `query` (a slice
of a table), `add` and `delete` (table rows, through the write engine) and `fmt` (one
canonical layout, written into SPEC as a contract). The signed-off design is
`plans/m6-read-edit.md` (signed off 2026-12-18, draft 3, `3257814`, recommendation (a)
for every decision D1–D15). **This file holds everything phase 1 needs**; you don't need
the design or the other phase files. Sections headed "Design §n" are copied verbatim from
the design: a reference inside them such as §1.3, §3.6, §8.2 or D4 points at those
copies or at the decisions table below; "SPEC §n" is `SPEC.md`.

Phase 1 is the thinnest end-to-end path, and lays the feature's foundation:

- `tests/fixtures/` (new, the roadmap's name) and `tests/read_edit.rs`: the feature's
  **whole** E2E acceptance test, every case of Design §8.2 written now, the cases later
  phases deliver in a `PENDING` list the test asserts **still fail**.
- `src/explain.rs`: the references of a formula and the **read recorder** (D14).
- `vinex explain <file> <name>`: text and `--json`, its refusals, target rows by `set`'s
  rule (shared code).
- MCP `vinex_explain`; the agent instructions name it.
- SPEC §14.1 (explain, "Target rows"), §14.2 (the corrected example), §14.3, §14.4,
  §15.3, §15.4, §15.7; `schema/v1.json` `$defs/explain`; CHANGELOG; README; CLAUDE.md.

Goal of the feature (Design "Goal"):

1. **An agent can read a model the way a person does**: how a value is computed
   (`explain`), and any slice of a table (`query`), as text and as schema-1 JSON.
2. **An agent can edit tables without hand-editing Markdown tables**: `add` appends a
   row, `delete` removes rows, both through the write engine `set --write` and `calc`
   use (atomic replace, symlink and changed-since-read refusals, Markdown blocks), and
   neither makes a value or cell an error without `--force` (D4). (A value that reads
   the table by position, `customers[1]`, then reads another row without an error: a
   non-goal, §11.1.)
3. **One canonical layout**, `fmt`, written down in SPEC as a contract, that never changes
   what a file means (checked before every write and by a fuzz target), and is
   idempotent on every example and on SPEC.
4. **Each command is an MCP tool** in the style of M5's six: same envelope, same caps,
   same path rules; the drift tests keep `tools/list`, SPEC §15.3, the instructions and
   the README in step.

**Depends on:** design sign-off (H1, done 2026-12-18). **Base:** the commit that adds the
phase plans on `feat/read-edit-commands` (pushed). The crate version stays
`0.1.0-alpha.2` in this phase (the bump to `0.1.0-alpha.3` is phase 4's).

**Human gates:** none in phase 1. For orientation: after phase 4 the human makes the
required checks and merges (H-merge), then releases `0.1.0-alpha.3` (H2). Agents only
prepare for them.

**Pull request:** none yet. Phase 2 pushes and opens the **draft** pull request, because
its new `perf` case must be seen red on a pushed commit (the `perf` job runs on
`pull_request`). Phase 1 commits stay local until then.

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
  log=/private/tmp/m6p1-gate.log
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

### Settled points (from the design; done as described)

- Command names, arguments and flags as SPEC §14.1 lists them, plus `--force` on
  `add`/`delete` (D4) and `--check` on `fmt`.
- MCP names, argument names (`name`, `query`, `table` + `cells`, `rows` + `all` +
  `force`, `check`) and §1.6's annotations; `vinex_add` not destructive, not idempotent.
- `explain` refuses tables, rows, columns, functions, grid cells and expressions with hints; cells are
  shown by row number (`customers[3].mrr` for `customers[plan == "ent"].mrr`).
- `add` writes a missing separator row before its row; computed cells of the new row
  filled; other annotations left stale with `set`'s "saved …; run `vinex calc`" line.
- `delete --all` with no match: exit 0, nothing written; more than 20 rows listed as 20
  and "and N more".
- `fmt` charges one step per line, so limits and cancellation reach it; `fmt`'s
  `changes` are whole lines with `old` `null` for an insertion.
- New tools appended after M5's six; `tests/fixtures/` created (the roadmap's name).
- Target rows (`set`, `explain`, `delete`): one rule, `set`'s today; every way a target
  can fail to name one row is `usage`, exit 2 (§3.1).
- `add` and `delete` follow `set --write` for streams (result on stdout, `saved` on
  stderr; on stderr with `-`), for stale annotations (those of the file as read), for
  values (one line; control characters as escapes in quoted text, not refused) and for
  the read-back; both write a missing separator row (`| --- |`) before editing a table
  that has none.
- `fmt` reports on stderr, as `calc`.

### Code you build on (as it is at the base)

- `src/commands.rs`: `pub enum Surface { Cli, Mcp }`; `pub enum Output { Streams,
  Buffer { json, limit, overflowed } }`; `pub enum FileArg<'a> { Path(&Path),
  Request(&RequestPath) }`; `pub fn load(out, arg, json) -> Result<File, u8>`;
  `pub fn main_doc(out, file, json) -> Result<Doc, u8>`;
  `pub fn get(out: &mut Output, surface: Surface, arg: FileArg, names: &[String], json: bool) -> u8`
  (the model for `explain`: loading, the stale check through `stale_warnings`/
  `stale_json`, `shown_errors`, `errors_json`/`errors_text`, `ran_out` for limits,
  `print_envelope`/`JsonOut` for the report); `pub fn set(out, surface, arg, a: &SetArgs, json) -> u8`
  whose target resolution (index, condition, its `usage` messages) `explain` and, in
  phase 3, `delete` must share, not copy.
- `src/eval.rs`: the lazy memoised `Evaluator` (memo keys for values, cells, columns),
  `eval_at` (an expression in a row's context), the resolver.
- `src/tools.rs`: `pub struct Tool { name, title, description, input_schema: &str,
  read_only, destructive, idempotent, cli, run }`, the table `TOOLS` (M5's six, in
  order), `check_arguments` (unknown, missing, wrong type, empty list; its hints read
  `its arguments are file (text) and name (text)`), `INSTRUCTIONS`.
- `tests/common/mod.rs`: `vinex(args).dir(..).stdin(..).env(..).run() -> Out` (stdout,
  stderr, code), `Mcp::start(dir, args, env)`, the schema overlay check
  (`check_output(cmd, stdout)` validates `--json` stdout against `schema/v1.json`).
- `tests/mcp.rs`: M5's acceptance test, with `PENDING` (empty), the drift tests, case 23
  (an unknown tool, today named `vinex_explain`), `six_tools`, `READ_TOOLS`.

### `vinex_explain` in the tool table

| Field | Value |
|---|---|
| `name` | `vinex_explain` |
| `title` | `Explain a value` |
| `description` | `Show how one value or table cell of a .vx or Markdown file under the root is computed: its formula, the formula with the values it read, and its value, computed exactly. Returns vinex's JSON report (schema 1); explain a name in reads to go further.` |
| annotations | `readOnlyHint: true`, `openWorldHint: false` |
| `cli` | `vinex explain <file> <name>` |
| `inputSchema` | Design §1.6's `vinex_explain` block |

Appended after M5's six (`TOOLS` order = `tools/list` order = SPEC §15.3 order).

### The instructions at the end of phase 1 (SPEC §15.7 and `INSTRUCTIONS`)

Only the "Models and data" bullet changes:

```markdown
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), see how one is computed with `vinex_explain`
  (`vinex explain`), try scenarios with `vinex_set` and its `get` list
  (`vinex set --get`), list inputs with `vinex_inputs` (`vinex inputs`), find
  mistakes with `vinex_check` (`vinex check`), and run `vinex_calc`
  (`vinex calc`) after editing a file.
```

(Phases 2–4 extend it; Design §1.7 is the text at the end of phase 4.)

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

### Design §1.1 `vinex explain <file> <name>`

How one value or table cell is computed: its formula, the formula with each reference
its evaluation read replaced by that value's display (D14), and the result. One level: to
go deeper, explain a name it read (D1).

```console
$ vinex explain pricing.vx ltv
## Unit economics
# Lifetime value of one customer
ltv = price / churn
    = 29 USD/month / 4%/month
    = 725 USD
$ vinex explain pricing.vx total_mrr
## Customers
total_mrr = SUM(customers.mrr)
          = SUM([348 USD/month, 928 USD/month, 3,000 USD/month])
          = 4,276 USD/month
$ vinex explain pricing.vx 'customers[2].mrr'
## Customers
customers[2].mrr = seats * seat_price
                 = 40 * 23.20 USD/month
                 = 928 USD/month
$ vinex explain pricing.vx 'customers[plan == "ent"].mrr'
## Customers
customers[3].mrr = 3000 USD/month
                 = 3,000 USD/month
  note: a per-row override; the column's formula, seats * seat_price, gives 3,600 USD/month
$ vinex explain pricing.vx 'customers[2].seat_price'
## Customers
customers[2].seat_price = 23.2
                        = 23.20 USD/month
$ vinex explain pricing.vx churn
## Assumptions
# Share of customers lost each month
churn = 4%/month
```

The layout (D2): the section as `## …` and the description as `# …` lines, when the value
has them (a cell: its table's); then `<name> = <formula>`; then `= <formula with values>`
only when it differs from the formula; then `= <value>` only when it differs from the line
above; an override adds a `note:` line. Continuation lines are indented by the name's
display width. The explanation is on stdout. A value that is an error is explained, and
its error is reported as `get` reports one (stderr, exit 1). A value whose declaration
has a static error (`b = 1 +* 2`) is shown as `b = 1 +* 2` (its text after `=` as
written) and `  = !parse`, with no substituted line and empty `reads`, and the error is
reported as `get` reports it (exit 1; `get` and `inputs` *observed*). A value that is an error:

```console
$ cat c.vx
# vinex 0.1
price = 29 USD/month
churn = 0%/month
ltv = price / churn
total = ltv * 2
$ vinex explain c.vx total
total = ltv * 2
      = !div-zero * 2
      = !div-zero
c.vx:4:7: error[div-zero]: division by zero
 4 | ltv = price / churn
   |       ^^^^^^^^^^^^^
  affects: total (through ltv)
$ echo $?
1
```

A row function and a short-circuit (SPEC §9.5's `cash` example, where `??` binds
tighter than `+`):

```console
$ vinex explain cash.vx 'cash[2].balance'
cash[2].balance = prev(balance) ?? opening + flow
                = 5,000 USD ?? opening + 1,200 USD
                = 6,200 USD
$ vinex explain cash.vx 'cash[1].balance'
cash[1].balance = prev(balance) ?? opening + flow
                = blank ?? 10,000 USD + (-5,000 USD)
                = 5,000 USD
```

A reference is substituted only when evaluating **this formula** read it (D14): in
`cash[2]`, `??` had a value on its left and never read `opening`, so it stays as
written, though `cash[1].balance` (which `prev` read) did read it. The same holds for an
`IF` branch not taken (`tests/fixtures/if.vx`: `b = 5`, `a = b - 10`,
`x = IF(a > 0, b, 0)`):

```console
$ vinex explain if.vx x
x = IF(a > 0, b, 0)
  = IF((-5) > 0, b, 0)
  = 0
```

(`get if.vx x a` gives `x = 0`, `a = -5`, *observed*; `reads` lists `a` only.)

Refusals are `usage` errors, exit 2, nothing explained:

```console
$ vinex explain pricing.vx prise
error[usage]: `prise` is not a value or a table cell in pricing.vx
  hint: did you mean `price`?
$ vinex explain pricing.vx customers
error[usage]: `customers` is a table; explain one of its cells, such as `customers[1].mrr`
$ vinex explain pricing.vx 'customers[2]'
error[usage]: `customers[2]` is a row; explain one of its cells, such as `customers[2].mrr`
$ vinex explain pricing.vx customers.mrr
error[usage]: `customers.mrr` is a column; explain one of its cells, such as `customers[1].mrr`
$ vinex explain pricing.vx 'ltv * 2'
error[usage]: explain takes a value or a table cell, not an expression
  hint: for an expression, use `vinex eval -f pricing.vx "ltv * 2"`
```

The row a target names is found by the rule `set` uses today (§3.1, "Target rows"):
these are `set`'s messages, *observed* with `set pricing.vx '<target>=1'`:

```console
$ vinex explain pricing.vx 'customers[seats > 20].mrr'
error[usage]: customers[seats > 20].mrr: 2 rows match; select one row
$ vinex explain pricing.vx 'customers[plan == "x"].mrr'
error[usage]: customers[plan == "x"].mrr: no row matches
$ vinex explain pricing.vx 'customers[9].mrr'
error[usage]: customers[9].mrr: row 9 is out of range (1 to 3)
$ vinex explain tb.vx 't[since > d].k'
error[usage]: t[since > d].k: comparison with a blank value
```

(`tb.vx`: a table `t` with a blank `since` in row 2.)

`--json` (*wrapped*):

```json
{"schema":1,"ok":true,"errors":[],"warnings":[],
 "explain":{"col":1,"description":"Lifetime value of one customer","file":"pricing.vx",
  "formula":"price / churn","kind":"formula","line":14,"name":"ltv",
  "reads":[{"col":1,"display":"29 USD/month","file":"pricing.vx","line":6,"name":"price","text":"price"},
           {"col":1,"display":"4%/month","file":"pricing.vx","line":8,"name":"churn","text":"churn"}],
  "section":"Unit economics","substituted":"29 USD/month / 4%/month",
  "value":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}}
```

- `kind`: `"input"`, `"formula"` (values); `"data"`, `"cell-formula"` (a `=` cell in a
  data column), `"computed"`, `"override"` (cells). An override adds `column_formula`
  (text) and `column_value` (a Value), as `check --overrides` reports them.
- `line`/`col`: a value at its name (as `inputs`), a cell where its text starts (as
  `cause` frames), an override at its `=` (as `overrides`).
- `reads`: each reference in the formula that evaluating this formula read (D14), once
  per `text`, in order of first appearance; exactly the references substituted. `text`
  as written, `name` as `get` names it (`seats` in a row of `customers` is
  `customers[2].seats`; `prev(balance)` is `cash[1].balance`; `customers.mrr` is
  itself), or `null` when there is no such name (`prev(balance)` in row 1, `display`
  `blank`; `row()`, `display` the row number); `display` (cut at 200 characters with
  `…`, as substituted); and where it is declared (a column: its header; `null` with a
  `null` name). A table is listed (`display` `table (3 rows)`) but never substituted
  in the text.
- `value` is what was asked for, never cut (M5 D15); `reads` is bounded by the formula's
  length. `description` and `section` are `null` when absent, `description`'s lines
  joined by a space (as `inputs`).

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

### Design §1.5 `vinex fmt <file>… [--check]`

Rewrites each file in the canonical layout of SPEC §14.7 (new, §3.6): the version line,
trailing spaces, built-in names in uppercase, `!=` for `<>`, aligned `=` and `# =>` in
each block of declarations, padded tables with a separator row; a line, name or cell
too wide to align is left out of its block's or column's alignment (D15). It never
changes what the file means, and checks that before writing (§3.6, "Meaning"). It
doesn't evaluate.

Streams, as `calc`'s (*observed* for `calc --check`): the report lines (`would change`,
`would insert`, diagnostics) and each file's summary go to stderr; stdout is empty,
except the document with `fmt -` (not with `fmt --check -`) and the JSON report with
`--json`.

`tests/fixtures/messy.vx` (`·` marks trailing spaces):

```vinex skip
price=29 USD/month···
discount = 10%
net_price = price*(1-discount)  # => 26.10 USD/month
label = if(net_price <> price, "discounted", "full")  # => "discounted"

table plans
| name | seats | total = seats*net_price
| pro | 12 | 313.20 USD/month
| team | 40 |
big = rows(plans where seats > 20)  # => 1
```

```console
$ vinex fmt --check messy.vx
messy.vx:1: would insert: `# vinex 0.1`
messy.vx:1: would change: `price=29 USD/month   ` → `price     = 29 USD/month`
messy.vx:2: would change: `discount = 10%` → `discount  = 10%`
messy.vx:3: would change: `net_price = price*(1-discount)  # => 26.10 USD/month` → `net_price = price*(1-discount)                            # => 26.10 USD/month`
messy.vx:4: would change: `label = if(net_price <> price, "discounted", "full")  # => "discounted"` → `label     = IF(net_price != price, "discounted", "full")  # => "discounted"`
messy.vx:7: would change: `| name | seats | total = seats*net_price` → `| name | seats | total = seats*net_price |`
messy.vx:8: would insert: `| ---- | ----- | ----------------------- |`
messy.vx:8: would change: `| pro | 12 | 313.20 USD/month` → `| pro  | 12    | 313.20 USD/month        |`
messy.vx:9: would change: `| team | 40 |` → `| team | 40    |                         |`
messy.vx:10: would change: `big = rows(plans where seats > 20)  # => 1` → `big = ROWS(plans where seats > 20)  # => 1`
messy.vx: failed, 10 line(s) not formatted
$ echo $?
3
$ vinex fmt messy.vx
messy.vx: ok, reformatted 10 line(s)
$ cat messy.vx
# vinex 0.1
price     = 29 USD/month
discount  = 10%
net_price = price*(1-discount)                            # => 26.10 USD/month
label     = IF(net_price != price, "discounted", "full")  # => "discounted"

table plans
| name | seats | total = seats*net_price |
| ---- | ----- | ----------------------- |
| pro  | 12    | 313.20 USD/month        |
| team | 40    |                         |
big = ROWS(plans where seats > 20)  # => 1
$ vinex fmt messy.vx
messy.vx: ok
```

(The formatted text is the POC's output, §10 Q1; `check` on it reports no warning, where
the original had `pragma` and `short-row`, and `calc --check` reports the same one stale
cell, `team`'s total, before and after. Expressions keep their spacing: `price*(1-discount)`
is untouched, D8.)

`pricing.vx` changes on 6 lines: `price`, `churn`, `cac` align to their own block's
widest name (`price =`, `churn =`, `cac   =`), and the `# =>` of `payback`, `ltv_cac` and
`total_mrr` move into their blocks' columns:

```console
$ vinex fmt pricing.vx
pricing.vx: ok, reformatted 6 line(s)
$ sed -n 6,9p pricing.vx; sed -n 14,16p pricing.vx; sed -n 27,28p pricing.vx
price = 29 USD/month
# Share of customers lost each month
churn = 4%/month
cac   = 180 USD
ltv     = price / churn  # => 725 USD
payback = cac / price    # => 6.2069 months
ltv_cac = ltv / cac      # => 4.0278
total_mrr = SUM(customers.mrr)          # => 4,276 USD/month
big       = customers where seats > 20  # => table (2 rows)
```

A parse error refuses the whole file (D7):

```console
$ cat broken.vx
# vinex 0.1
a = (1 + 2
b =  3
$ vinex fmt broken.vx
broken.vx:2:5: error[parse]: unclosed `(`
 2 | a = (1 + 2
   |     ^
  hint: close it with `)`
broken.vx: failed, 1 error(s); nothing was written
$ echo $?
1
```

`fmt -` prints the formatted document to stdout (as `calc -`); `--check` with `-` prints
only the report. `--json` gives `files` as `calc` does (*wrapped*):

```json
{"schema":1,"ok":true,"errors":[],"warnings":[],"files":[{"changes":[
  {"line":1,"new":"# vinex 0.1","old":null},
  {"line":1,"new":"price     = 29 USD/month","old":"price=29 USD/month   "},
  …,
  {"line":8,"new":"| ---- | ----- | ----------------------- |","old":null},
  {"line":8,"new":"| pro  | 12    | 313.20 USD/month        |","old":"| pro | 12 | 313.20 USD/month"},
  …],"file":"messy.vx","ok":true,"written":true}]}
```

`line` is the line in the file as read; an inserted line (`old` `null`) is listed before
the line it is inserted before, with that line's number. In a Markdown file only
`vinex` and `vinex isolated` blocks are formatted; prose, `skip` blocks and blocks
`calc` doesn't write (`fence-indent`, `fence-container`) are left as they are.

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

### Design §3.2 §14.2 Examples

Corrected: the `explain` example gains the description line (§3's `ltv` has one; the
current three lines are not what D2 prints):

```console
$ vinex explain model.vx ltv
# Lifetime value of one customer
ltv = price / churn
    = 29 USD/month / 4%/month
    = 725 USD
```

The `add` example gains its second line, `saved model.vx; run \`vinex calc model.vx\` to
update annotations`. New: one `delete` and one `fmt --check` example from §1.4–§1.5.
The `query` example is right as written (*observed* with `get`).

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

### Design §8.3 Existing tests that change

- `tests/mcp.rs` case 23 calls `vinex_explain` as an unknown tool: it becomes
  `vinex_nosuch` (phase 1). `six_tools` and its callers check `vinex::tools::TOOLS` in
  order (phase 1); `READ_TOOLS` gains `vinex_explain` and `vinex_query`.
- Tests that assert columns in `examples/pricing.vx` (stale-annotation `col`s in
  `tests/mcp.rs` and `tests/cli.rs`) change when phase 4 formats it; the values don't.

### Case ids and the phase that delivers each (the `PENDING` list)

A case delivered over several phases is split into one sub-case per tool, named
`<n>-<tool>`; each leaves `PENDING` in the phase that delivers its tool.

| Phase | Case ids |
|---|---|
| 1 | `1` `2` `3` `4` `4a` `5` `5a` `6` `30-explain` `32-explain` |
| 2 | `7` `8` `9` `29-query` `30-query` `32-query` `33-query` |
| 3 | `10` `11` `11a` `12` `13` `14` `15` `16` `17` `18` `18a` `19` `20` `24-add` `24-delete` `25-add` `25-delete` `26-add` `26-delete` `27` `28-add` `29-delete` `30-add` `30-delete` `32-add` `32-delete` `33-add` `33-delete` `34` |
| 4 | `21` `22` `23` `23a` `23b` `23c` `23d` `23e` `23f` `24-fmt` `25-fmt` `26-fmt` `28-fmt` `30-fmt` `31` `32-fmt` |

`32-<tool>` is case 32 for that tool's case (2, 8, 11, 18, 21's `--check`). `30-<tool>`
is case 30 with that tool. `28-add` and `28-fmt` are case 28's two commands; `29-query`
and `29-delete` its two halves.

### Design §11.2 Unknowns (U1 is this phase's)

| # | Unknown | Resolution |
|---|---|---|
| U1 | Whether the read recorder (§2) reaches every reference form (`customers.mrr` as a column, `t[pred].col` after the condition, `prev(col, k)`, `@name` inside `where`), tells the explained frame from another row's frame of the same column formula, tells a tested row's column from an outer name, and costs nothing measurable for the other commands | Phase 1's first tests, one per form; `get`'s timings on the §5 shapes before and after (no more than 2% slower). Fallback for a form the recorder can't reach: leave it as written and out of `reads` (never a value it didn't read) |
| U2 | What `doc.rs` must start recording for `fmt` (separator alignment kinds, declaration line ranges, grid cell lines) without slowing parsing | Phase 4's first task, with the parse timings of `decls.vx` and the 1,000,000-row table before and after (no more than 5% slower) |
| U3 | Idempotence and meaning beyond the POC's corpus (CRLF, BOM, tabs, indented fences, wide characters) | The fuzz target (§6) and unit tests per rule; any rule the fuzzer breaks is fixed in the rule text and SPEC in the same phase |
| U4 | Insertion into Markdown blocks: every way a block can be indented maps back | Phase 3's engine tests: fences indented 0–3 spaces, a tab under one (refused as `set --write` is) |
| U5 | D4's before/after comparison on 100,000 rows within 6 s | Phase 3 timing; fallback: compare only the values and cells that read the edited table (the static dependency graph knows them) |
| U6 | `calc` pads computed cells by characters, `fmt` by display width: after `fmt`, `calc` on wide characters would misalign | Phase 4 switches `report::cell_text` to display width (a `calc` change for wide characters only; CHANGELOG "Changed") |

### Design §12. CHANGELOG entries (this phase writes the `explain` one)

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

### Task 1: Fixtures, part 1

**Files:**
- `tests/fixtures/pricing.vx` (new)
- `tests/fixtures/team.vx` (new)
- `tests/fixtures/cash.vx` (new)
- `tests/fixtures/c.vx` (new)
- `tests/fixtures/if.vx` (new)

**What to implement:** the files of Design §8.1, byte for byte: `pricing.vx` is
`git show 5b52405:examples/pricing.vx` (not re-formatted when the example is, in phase
4); `team.vx` is §1.3's block; `cash.vx` is SPEC §9.5's `cash` example with
`# vinex 0.1` first; `c.vx` is §1.1's; `if.vx` is `# vinex 0.1`, `b = 5`,
`a = b - 10`, `x = IF(a > 0, b, 0)`. Each ends with one LF. Test data, no code: the
E2E test (task 3) reads them.

**Acceptance criteria:**
- [x] `git show 5b52405:examples/pricing.vx | cmp - tests/fixtures/pricing.vx` exits 0.
- [x] `vinex calc --check` exits 0 on `pricing.vx`, `team.vx` and `cash.vx`.
- [x] `vinex get tests/fixtures/c.vx total` prints the `div-zero` error and exits 1;
      `vinex get tests/fixtures/if.vx x a` prints `x = 0` and `a = -5`.

### Task 2: Fixtures, part 2

**Files:**
- `tests/fixtures/messy.vx` (new)
- `tests/fixtures/broken.vx` (new)
- `tests/fixtures/notes.md` (new)
- `tests/fixtures/tb.vx` (new)
- `tests/fixtures/u.vx` (new)

**What to implement:** Design §8.1's files: `messy.vx` is §1.5's block with its three
trailing spaces after `price=29 USD/month` (the `·` marks) and no version line;
`broken.vx` is §1.5's; `notes.md` is §8.1's (the outer four-backtick fence is not part
of the file); `tb.vx` and `u.vx` as §8.1 lists them, one declaration or row per line.
The repository's `.gitattributes` (`* text=auto eol=lf`) keeps LF endings and trailing
spaces; check `git diff --cached` shows the three spaces.

**Acceptance criteria:**
- [x] `head -1 tests/fixtures/messy.vx | od -c` shows three spaces before the LF.
- [x] `vinex check broken.vx` reports `error[parse]` at 2:5, exit 1.
- [x] `vinex calc --check notes.md` exits 0; `vinex get tb.vx 't[since > d]'` exits 1 with
      `error[blank]`; `vinex get u.vx n 'u[2].a'` prints `n = 2`, `u[2].a = "-"`.

### Task 3: The E2E acceptance test, red, and the M5 tests it moves

**Files:**
- `tests/fixtures/ml.vx` (new)
- `tests/fixtures/conf.vx` (new)
- `tests/fixtures/active.vx` (new)
- `tests/read_edit.rs` (new)
- `tests/mcp.rs` (modified)

**What to implement:**
- The last three fixtures of Design §8.1 (`conf.vx`: the `і` is U+0456; `active.vx`: the
  last `vinex isolated` block of SPEC §9.6 at `5b52405`, the lines between its fences).
- `tests/read_edit.rs`, modelled on `tests/mcp.rs`: a module doc naming Design §8; `mod
  common;`; `const PENDING: &[&str]` holding **every** case id of the table above;
  `const NO_HANG` (120 s) and `PENDING_LIMIT` (10 s); a `Case { id, run: fn(&Cx) ->
  Outcome }` list with one entry per case id; each case copies the fixtures it needs into
  a scratch directory (as `tests/mcp.rs`' `scratch`: under `std::env::temp_dir()`, named
  by process id and case id, removed afterwards), runs the CLI with
  `common::vinex` or the server with `common::Mcp::start` (scratch `HOME`/`USERPROFILE`),
  and compares stdout, stderr, exit code and file bytes **exactly**, as Design §8.2 says.
  Every `--json` stdout also goes through the schema overlay check. `big.vx` (cases 29)
  and the generated tables (cases 28, 23f) are written by the case. A pending case is
  run with `PENDING_LIMIT` and must fail (a crash fails the test either way); a delivered
  case must pass. The test fails, naming the ids, when a pending case passes or a
  delivered one fails. Cases that need Unix (`chmod`, symlinks) are `cfg`-gated per
  Design §8.2; Windows runs the read-only variant of 25.
- `tests/mcp.rs` (Design §8.3): case 23's unknown tool becomes `vinex_nosuch`;
  `six_tools` and its callers check `vinex::tools::TOOLS` names in order instead of a
  fixed six (so phases 1–4 can append); nothing else changes.

Write the cases from Design §8.2 and §1 exactly; where a case says "§1.3's outputs",
the expected text is that section's console block, line for line.

**Acceptance criteria:**
- [x] `cargo nextest run --test read_edit` passes with every case pending, and each case
      fails when run alone outside `PENDING` (check a sample of five by hand, one per
      phase, and say which in the Handover).
- [x] Removing one id from `PENDING` makes the test fail and name it.
- [x] `cargo nextest run --test mcp` passes; case 23's request names `vinex_nosuch`.
- [x] Timing: the whole `read_edit` test with everything pending takes under 60 s on the
      debug build (pending cases are bounded by `PENDING_LIMIT`).

### Task 4: `src/explain.rs`: references and the read recorder

**Files:**
- `src/explain.rs` (new)
- `src/eval.rs` (modified)
- `src/lib.rs` (modified)

**What to implement** (Design §2's `src/explain.rs` bullet, §3.1's `explain` paragraph,
D14):
- A reference is a `Name`, `$name` or `@name` node, a member/index chain rooted in one
  (`customers.mrr`, `subs[n].plan`), a `prev(…)` or `row()` call. A function's name, a
  unit and a table are never substituted.
- The **read recorder**: an `Option<Recorder>` on the `Evaluator`, `None` except for
  `explain`. `Recorder` holds the explained key (a value, or a cell: table, row, column)
  and, per reference node of the explained formula (by node identity), the values it was
  reached with. A reference node records **only** when evaluated in the explained key's
  own frame (a column formula's nodes are shared by every row: `prev` evaluating
  `cash[1].balance` while explaining `cash[2].balance` records nothing) and only when it
  resolves outside every row being tested (a column of the row a `where`, `[…]` or
  `sort by` tests, innermost or enclosing, SPEC §9.5 steps 1–2, and `@name` reaching
  such a row, stay as written; `@name` reaching the explained cell's own row is
  recorded). A node reached with more than one value is dropped from the record. Nodes
  never reached (an `IF` branch not taken, the right of a `??` whose left had a value)
  record nothing.
- `explain::references(formula) -> Vec<Reference>` (text, span) and
  `explain::substitute(source, refs, record) -> Option<String>` (the substituted line,
  `None` when nothing was recorded): each recorded reference replaced by its display,
  a display starting with `-` in parentheses, one over 200 characters cut with `…`.
  The formula text is rebuilt from the source with comments removed and each line
  break, with the indentation around it, made one space (none after `(` or `[` and
  before `)` or `]`).
- `reads`: one entry per recorded `text`, in order of first appearance: `text`, `name`
  as `get` names it (or `None`: `prev(balance)` in row 1 with display `blank`; `row()`,
  display the row number), the display, and where it is declared (a column: its header).

Unit tests in `src/explain.rs`, one at a time, each seen failing first. **U1 first**: a
failing test for `cash[2].balance`'s `opening` (not recorded) and `if.vx`'s `b` (not
recorded).

**Acceptance criteria:**
- [x] Unit tests: `cash[2].balance` records `prev(balance)` (5,000 USD, name
      `cash[1].balance`) and `flow` (1,200 USD), not `opening`; `cash[1].balance` records
      `prev(balance)` (`blank`, name `None`), `opening`, `flow` (`-5,000 USD`, shown
      `(-5,000 USD)`); `if.vx`'s `x` records `a` only (shown `(-5)`); `active.vx`'s
      `active` records nothing (`customer` and `id` resolve to tested rows); `customers[2].mrr`
      records `seats` (`customers[2].seats`) and `seat_price`; a reference reached twice
      with different values is dropped; `row()` records the row number.
- [x] Unit test: the formula text of `b = (2 +` / `  3)  # => 5` is `(2 + 3)`.
- [x] Timing (N × M: the recorder's check at every reference node of every evaluation):
      `get` on `perf.py`'s `share.vx` (100,000 rows) and `balance.vx` (1,000,000 rows),
      release build, median of 5: no more than 2% slower than at the base.
- [x] Timing: `explain x` with `x = ROWS(t where amount > 5)` over a 1,000,000-row table
      evaluates the filter once (the step count equals `get x`'s: `--max-steps` set to
      exactly what `get x` needs is enough for `explain x`).

### Task 5: `vinex explain`

**Files:**
- `src/commands.rs` (modified)
- `src/main.rs` (modified)
- `schema/v1.json` (modified)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)
- `tests/contract.rs` (modified, only if its list of commands with `$defs` needs the new one)

**What to implement:** `pub fn explain(out: &mut Output, surface: Surface, arg: FileArg,
name: &str, json: bool) -> u8`, and the clap subcommand `explain <file> <name>` with
`--json` and the global limit flags as `get` has them. Exactly Design §1.1 and §3.1:
- One fresh `Evaluator` evaluates the explained value with the recorder (task 4); then the
  stale check continues in the **same** evaluator (as `get` does), so the file is
  evaluated once in all.
- Text layout (D2): `## <section>` and `# <description>` lines when present (a cell: its
  table's), `<name> = <formula>`, `= <substituted>` when it differs, `= <value>` when
  it differs from the line above, `  note: a per-row override; the column's formula, …,
  gives …` for an override; continuation lines indented by the name's display width; a
  cell shown by its row number. On stdout; errors and stale warnings on stderr as `get`.
- Static error in the declaration: `b = <text after = as written>`, `  = !parse`,
  `reads` empty, the error as `get` reports it (exit 1).
- Refusals (`usage`, exit 2, nothing explained): not a value or cell (with the closest
  name), a table, a row, a column, an expression; target rows by **`set`'s code**
  (refactor it into one function `set` and `explain` call; phase 3's `delete` will too),
  so the four target-row messages are `set`'s.
- `--json`: `explain` object as §1.1 (keys sorted; `kind`, `line`/`col`, `reads`,
  `section`/`description` `null` when absent, `substituted` `null` when no line,
  `value` never cut, `column_formula`/`column_value` for an override).
- `schema/v1.json`: `$defs/explain` (closed, as the overlay requires).

**Acceptance criteria:**
- [x] Cases `1` `2` `3` `4` `4a` `5` `5a` `6` pass and leave `PENDING`.
- [x] `set`'s target-row messages are unchanged (`tests/cli.rs` passes untouched).
- [x] Ran `vinex explain tests/fixtures/pricing.vx ltv` and `… --json` on the debug build;
      the output, pasted in the Handover, equals §1.1.
- [x] Timing (Design §5, phase-1 rows, release build): `explain x` with `x = SUM(t.v)`
      over a 1,000,000-row column and 10,000 annotated readers ≤ 1.2 × `get x`, JSON
      under 2 KB; `explain 't[-1].balance'` at the end of a 1,000,000-row `prev()` chain
      ≤ 1.2 × `get` of the same cell; `explain x` with `x = ROWS(t where amount > 5)` over
      1,000,000 rows ≤ 1.2 × `get x`.

### Task 6: MCP `vinex_explain`, the instructions, the README

**Files:**
- `src/tools.rs` (modified)
- `SPEC.md` (modified: §15.3, §15.4, §15.7)
- `README.md` (modified: the MCP tool list, "Not built yet")
- `tests/mcp.rs` (modified: `READ_TOOLS` gains `vinex_explain`)
- `tests/read_edit.rs` (modified: cases leave `PENDING`)

**What to implement:** the tool row above; `run_explain` calling `commands::explain` with
`Surface::Mcp`; MCP wording (Design §1.6's "Wording" table: the expression refusal's hint
`call vinex_eval with {"expr": "ltv * 2", "file": "pricing.vx"}`). SPEC §15.3: the
table row, the annotations paragraph (`vinex_explain` read-only), its `inputSchema`
block after `vinex_inputs`'; §15.4: `vinex_explain`'s `value` never cut; §15.7 and
`INSTRUCTIONS`: the phase-1 text above. README: the tool list names `vinex_explain`;
"Not built yet" no longer lists `explain`.

**Acceptance criteria:**
- [x] Cases `30-explain` and `32-explain` pass and leave `PENDING`.
- [x] `tools/list` (both eras) lists seven tools, `vinex_explain` last, with the
      annotations above; M5's drift tests 1, 2 and 3 pass (each seen failing once while
      SPEC or the README lagged).
- [x] `vinex agent-instructions` prints the phase-1 text.

### Task 7: SPEC §14, CHANGELOG, CLAUDE.md

**Files:**
- `SPEC.md` (modified: §14.1, §14.2, §14.3, §14.4)
- `CHANGELOG.md` (modified)
- `CLAUDE.md` (modified: layout rows)

**What to implement:** Design §3.1 for `explain` (the table row, the "Target rows"
paragraph, the `explain` paragraph), §3.2 (the corrected `explain` example), §3.3 for
`explain` (`$defs`, the envelope row, "When an error stops", "Which errors"), §3.4 row 1
for `explain`. CHANGELOG `## [Unreleased]` → `### Added`: the `explain` entry of Design
§12. CLAUDE.md layout: `src/explain.rs` ("`explain`: a formula's references, the read
recorder, the substituted text"), `tests/read_edit.rs` ("M6 acceptance test: the
read and edit commands through the binary (`PENDING` lists the cases not delivered
yet)"), `tests/fixtures/` ("files the M6 acceptance test copies").

**Acceptance criteria:**
- [x] `cargo run -q -- calc --check SPEC.md` exits 0; the corrected §14.2 example is a
      `vinex skip` console block equal to `vinex explain` on §3's file.
- [x] `PENDING` holds exactly the phase 2, 3 and 4 ids of the table above.

## New CI checks

None. `tests/read_edit.rs` runs inside the existing `gates` job, which already runs on
every pull request; it first runs in CI when phase 2 opens the draft pull request.

## Phase acceptance

- [x] Every task's criteria ticked; `PENDING` holds exactly the phase 2–4 ids.
- [x] Every commit green on its own: `git rebase --exec '<gate>' <phase base>`.
- [x] SPEC updated in the same phase; `calc --check SPEC.md` passes.
- [x] Timings recorded (tasks 3, 4, 5).
- [x] Adversarial review in `reviews/m6-read-edit/phase-01-explain.md` (a fresh reviewer,
      given `git diff <first>^..<last>`, this file and SPEC §9.5, §11.1, §12.1, §14,
      §15.3–§15.7; not your summary); all blockers and should-fix findings resolved; a
      scoped fix re-review if there were blockers.
- [x] User-visible deviations listed for the human.

## Handover

### Commits

Base `64d01a8`; range `e70eb7b..fba5948` on `feat/read-edit-commands`.

| sha | message | task |
|-----|---------|------|
| `e70eb7b` | test(fixtures): M6 fixtures, part 1 | 1 |
| `32d35af` | test(fixtures): M6 fixtures, part 2 | 2 |
| `dcb99c6` | test(read-edit): M6 acceptance test, every case pending | 3 |
| `df08060` | feat(explain): references and the read recorder | 4 |
| `d3ade0f` | feat(explain): vinex explain <file> <name> | 5 |
| `d8a3617` | feat(explain): the vinex_explain MCP tool | 6 |
| `fba5948` | docs(spec): explain in SPEC §14, the CHANGELOG and CLAUDE.md | 7 |

### Gate (per commit)

`/tmp/vinex-gate.sh`:

```bash
#!/bin/bash
set -euo pipefail
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md && python3 -I scripts/oracle.py --check tests/builtins/ && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings && echo PASS
```

Every commit was made with `<gate> && git commit` (PASS each time). Then
`git rebase --exec '/tmp/vinex-gate.sh > /tmp/m6p1-rebase.log 2>&1' e70eb7b^`:

| sha | rebase --exec |
|-----|---------------|
| `e70eb7b` | PASS |
| `32d35af` | PASS |
| `dcb99c6` | PASS |
| `df08060` | failed once on `npm_launcher_exits_at_once_after_sigusr1` (a timing test; load average 22–28 on the machine at the time; it also failed 1 run in 3 alone at this commit, which doesn't touch the launcher); gate re-run at the commit: PASS (951 tests) |
| `d3ade0f` | PASS |
| `d8a3617` | failed once on `running_out_of_a_resource_stops_the_work_at_once` (timing; passed 3 of 3 alone); gate re-run at the commit: PASS (952 tests) |
| `fba5948` | PASS (952 tests); rebase ended clean, SHAs unchanged |

### Tests

- Before (base `64d01a8`): 938 tests. After (`fba5948`): `952 tests run: 952 passed,
  0 skipped` (11 unit tests in `src/explain.rs`, 1 in `src/tools.rs`, `read_edit`'s
  `m6_acceptance`, plus the M5 tests moved by task 3).
- `PENDING` at the end: exactly the phase 2, 3 and 4 ids of the table (52 ids, checked by
  script against the table).
- Pending cases fail when run alone outside `PENDING` (sample of five, one per phase):
  `1` and `30-explain` (phase 1) at `dcb99c6`, before `explain` existed; `7` (phase 2),
  `10` (phase 3), `21` (phase 4) at `fba5948`: each fails with exit 2 (the command
  doesn't exist yet), and the test names each case. Removing an id makes the test fail
  and name it ("case N now passes — remove it from PENDING" for a delivered one).

### Timings

**Release build (review F2; these are the numbers the criteria are judged on).** Machine:
macOS arm64 (Apple silicon), `cargo build --release` of the base (`64d01a8`) and of
`862ef19` (timing only), interleaved runs. The machine was shared with other work and
could not be made quiet: load average 19.3 at the start of the first set, 8.1 at its
end, 8.2 → 5.2 over the 11-run re-measure.

| shape | command | median | target |
|-------|---------|--------|--------|
| task 4: recorder's check at every reference node | `get share.vx t` (100,000 rows, `perf.py`), 11 runs | base 0.426 s, phase 0.434 s (+1.9%) | ≤ 2% slower |
| task 4: same | `get balance.vx 't[-1].balance'` (1,000,000 rows), 11 runs | base 2.111 s, phase 2.148 s (+1.8%) | ≤ 2% slower |
| task 4: filter evaluated once | `x = ROWS(t where amount > 5)`, 1,000,000 rows | `get x` needs exactly `--max-steps 3948453`; `explain x` passes with it; both fail at 3,948,452 | equal step counts |
| task 5: `x = SUM(t.v)`, 1,000,000-row column, 10,000 annotated readers, 5 runs | `get x` / `explain x` / `explain x --json` | 1.09 / 1.10 / 1.11 s (1.02×); JSON 530 B | ≤ 1.2 × get; JSON < 2 KB |
| task 5: end of a 1,000,000-row `prev()` chain, 5 runs | `get` / `explain 't[-1].balance'` | 2.16 / 2.16 s (1.00×) | ≤ 1.2 × get |
| task 5: `x = ROWS(t where amount > 5)`, 1,000,000 rows, 5 runs | `get x` / `explain x` | 1.23 / 1.25 s (1.02×) | ≤ 1.2 × get |

The first 5-run set gave task 4 at two decimals (share 0.44 → 0.45 s, balance 2.14 →
2.18 s); the 11-run re-measure at three decimals is the one above. Both task-4 shapes
are within the 2% but close to it, under that load.

Earlier, **debug build** (before the review; kept for the record) (the instructions for this phase
said debug; the phase file says release for tasks 4 and 5), medians of 5, while the
machine was shared (load average around 20).

| shape | command | time | target |
|-------|---------|------|--------|
| task 3: `read_edit` with everything pending | `cargo nextest run --test read_edit` | 1.9 s | < 60 s |
| task 4: recorder's check at every reference node | `check share.vx` (100,000 rows, `perf.py`) | base 3.547 s, phase 3.534 s | ≤ 2% slower |
| task 4: same | `get balance.vx 't[-1].balance'` (1,000,000 rows) | base 14.173 s, phase 14.220 s (+0.3%) | ≤ 2% slower |
| task 4: filter evaluated once | `x = ROWS(t where amount > 5)`, 1,000,000 rows | `get x` needs exactly `--max-steps 3948453`; `explain x` passes with it; both fail at 3,948,452 | equal step counts |
| task 5: `x = SUM(t.v)`, 1,000,000-row column, 10,000 annotated readers | `get x` / `explain x` / `explain x --json` | 7.55 / 7.57 / 7.55 s; JSON 530 B | ≤ 1.2 × get; JSON < 2 KB |
| task 5: end of a 1,000,000-row `prev()` chain | `get` / `explain 't[-1].balance'` | 14.12 / 14.49 s (1.03×) | ≤ 1.2 × get |
| task 5: `x = ROWS(t where amount > 5)`, 1,000,000 rows | `get x` / `explain x` | 8.26 / 8.52 s (1.03×) | ≤ 1.2 × get |
| extra: one formula with 200,000 references | `get` / `explain` / `explain --json` | 1.35 / 1.90 / 2.01 s | (none; checks the reference walk, the dedupe and the substitution stay linear) |

### New CI checks seen red

None (the phase adds none).

### Deviations

User-visible (for the human):

1. **Tables are not listed in `reads`.** Design §1.1 says a table "is listed… but never
   substituted", but case `4a` expects `reads: []` for a formula that reads a table; the
   case wins (tables and grids are neither substituted nor listed). Design §1.1 now
   says so (review F3), and SPEC §14.3.
2. Messages the design doesn't spell out, filled in the style of the ones it does:
   refusing a function, a grid and a grid cell; an unparseable name ("`x` is not a value
   or a table cell in <file>"); the expression hint quotes the expression in single
   quotes on the CLI when it holds `"`, `$`, `` ` ``, `\` or `!`
   (`vinex eval -f pricing.vx '$ltv'`).
3. A blank data cell's formula line shows `blank` (`t[2].a = blank`).
4. A file refused for its version (`# vinex 9`): errors only, no `explain` field, exit 1;
   after review F9 its error names nothing (it was named by the request, as `get`'s).
5. After the review: the name is trimmed and an empty one refused (F8); `big[1].mrr`
   gets a hint to explain `big` (F10); a list item read (`h[2]`) is named by its value,
   `h` (F7); `vinex_explain` keeps 1,000 `reads` with `reads_omitted` (F5).

All are recorded in the design's §16 "Deviations" and in SPEC §4.1, §14.1, §14.3,
§15.4 and the schema (review F3).

Internal:

- Task 4 also touched `src/value.rs` (`display_within`, the 200-character cut) and
  `src/doc.rs` (`TableDecl.header`, the header line for a cell's `line`); task 5 also
  `src/explain.rs` and `tests/common/mod.rs` (`explain` in the validated commands);
  task 6 also `src/commands.rs` (the MCP hint), `tests/cli.rs` (the instructions copy, now
  18 lines) and `tests/mcp.rs` case 5c (counts `tool_order()` instead of a fixed number).
- References carry spans only; `substitute` takes the formula text and its offset.
- Timings on a debug build (see Timings).
- Two timing tests outside this phase's code are flaky under heavy machine load (see
  Gate).

Run by hand and seen (debug build): `explain pricing.vx` `ltv`, `total_mrr`,
`'customers[2].mrr'`, `'customers[plan == "ent"].mrr'` (with the override note),
`'customers[2].seat_price'`, `churn`: equal to §1.1 line for line; `explain pricing.vx
ltv --json`: equal to §1.1's JSON; `c.vx total` (`!div-zero`, exit 1); `cash.vx
'cash[1].balance' --json`; the override `--json` (`col` 50, as `check --overrides`);
`notes.md` `total` and `'timesheet[1].cost' --json`; a `# vinex 9` file; the refusals
(no table, no column, a table, a row, a column, unparseable, an expression with and
without shell-special characters); `--max-steps 3` (resource error); SPEC §3's model
`explain ltv` equal to the corrected §14.2 block; `vinex agent-instructions`.

```console
$ vinex explain pricing.vx ltv
## Unit economics
# Lifetime value of one customer
ltv = price / churn
    = 29 USD/month / 4%/month
    = 725 USD
```

### Review

`reviews/m6-read-edit/phase-01-explain.md` (`76c052f`): changes requested, no blockers;
should-fix F1–F4, nits F5–F10. All addressed in `33021eb..862ef19` except F6, recorded
with its reason (one line per finding in the review's Resolution). No blockers, so no fix
re-review (phases.md, step 5d).

### Fixes after the review

| sha | message | finding |
|-----|---------|---------|
| `33021eb` | fix(explain): record the reads of a cell a target's condition evaluated | F1 |
| `101aa5b` | test(explain): kinds, overrides, blank cells, refusals and the shell quoting | F4 |
| `a870bb1` | fix(explain): a file for another version names nothing | F9 (F4's deviation-4 test) |
| `6dd4e6a` | fix(explain): trim the name, refuse an empty one, hint at a value holding a table | F8, F10 |
| `c1c5903` | fix(explain): name a list item read by the value it is read from | F7 |
| `9bec45a` | feat(explain): vinex_explain keeps the first 1,000 reads | F5 |
| `862ef19` | docs(explain): record phase 1's deviations in the design, SPEC and schema | F3 |

Each was committed after `/tmp/vinex-gate.sh` passed. Then `git rebase --exec
'/tmp/vinex-gate.sh > /tmp/m6p1-fixrebase.log 2>&1' 76c052f` (the fix commits only):
PASS at every commit, no re-runs needed, SHAs unchanged; tests 953, 956, 957, 959,
960, 961, 961. Test count at `862ef19`: **961** (952 before the fixes).

User-visible changes the fixes add (also in the design's §16): `explain` trims the name
and refuses an empty one; `big[1].mrr` gets a hint to explain `big`; a version-refused
file's error names nothing (deviation 4 changed: no longer "as `get`"); a list item read
(`h[2]`) is named `h` with its place; `vinex_explain` caps `reads` at 1,000 with
`reads_omitted`.
