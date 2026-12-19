# M6 — Read and edit commands

- **Status:** **signed off 2026-12-18** (draft 3, `3257814`): recommendation (a) for
  every decision D1–D15 (§13). The adversarial review
  (`reviews/m6-read-edit/design.md`: draft 1's 2 blockers, 11 should-fix, 11 nits;
  draft 2's re-review, 2 should-fix, 4 nits) is resolved here; its Resolution sections
  say where. Phase plans: `plans/m6-read-edit/phase-01-explain.md` …
  `phase-04-fmt.md`.
- **Date:** 2026-12-18
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M6: "One phase per capability, each with
  its MCP tool: `explain`; `query`; `add` and `delete`; `fmt` (with a fuzz target
  asserting idempotence). Acceptance per phase: exact output on `tests/fixtures/` files;
  `fmt` is idempotent on every example and on SPEC." Contract items 2 (CLI), 3 (JSON
  schema v1) and 4 (MCP tools) of roadmap §2 grow by five commands and five tools; the
  `fmt` fuzz target is one of roadmap §3's release targets; §7's threat model applies to
  three new writing commands.
- **Verified against:** `5b52405` (main, `0.1.0-alpha.2`), debug and release builds, on an
  Apple M1 Pro (10 cores), macOS 26.7, 2026-12-18. Every output marked *(observed)* was
  printed by that build (`get` of the same expression, or a hand-made "after" file run
  through `check`); the rest is what this design commits to.
- **Decision numbering:** `D1`–`D15` are this design's (§13). M5's are written "M5 D15".

## Goal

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

## 1. Surface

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

### 1.1 `vinex explain <file> <name>`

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
  `null` name). A table or a grid is neither substituted nor listed (case 4a; see
  §16): `explain` refuses one, so it is not something to explain next. An item of a
  value's list (`h[2]`) is named by the value it is read from (`h`), with its place.
- `value` is what was asked for, never cut (M5 D15); `reads` holds one entry per
  reference, each display at most 200 characters, and in `vinex mcp` results keeps its
  first 1,000 with `reads_omitted` counting the rest (M5 D15's by-product lists; §16). `description` and `section` are `null` when absent, `description`'s lines
  joined by a space (as `inputs`).

### 1.2 `vinex query <file> <table-expr>`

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

### 1.3 `vinex add <file> <table> <column>=<value>… [--force]`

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

### 1.4 `vinex delete <file> <table>[<row>] [--all] [--force]`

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

### 1.5 `vinex fmt <file>… [--check]`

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

### 1.6 MCP tools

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

### 1.7 Agent instructions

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

## 2. Code structure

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

## 3. Spec changes

The exact text phase by phase goes into SPEC in the phase that builds it (design rules).
Below, the decisions that text commits to; quoted text is verbatim.

### 3.1 §14.1 Commands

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

### 3.2 §14.2 Examples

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

### 3.3 §14.3 JSON output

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

### 3.4 §14.4 Exit codes

Row 1 gains: "`explain` and `query`: the value or table asked for is an error or holds
one, as `get`. `add` and `delete` with `--force`: the edit made a value or cell an error.
`fmt`: a static `parse`, `limit` or `fence-attribute` error, or formatted text over
50 MB (`limit`); nothing written." Row 3
already reads "`--check` found stale annotations or unformatted files".

### 3.5 §14.6 Limits and safety; §2; §11.1; §12.1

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

### 3.6 New §14.7 Formatting

The canonical layout is contract (roadmap §2 item 1 covers file semantics; this is the
CLI's output, item 2). Full text, to be written into SPEC in phase 4:

> `vinex fmt` lays a `.vx` file, or each `vinex` and `vinex isolated` block of a Markdown
> file, out canonically. It never changes what the file means and doesn't evaluate it.
> It formats nothing in a file with a static `parse`, `limit` or `fence-attribute` error
> (exit 1). In Markdown, prose, `skip` blocks and the blocks `calc` doesn't write
> ([§14.5](#145-markdown-files)) are left as they are. Each line keeps its line ending.
>
> **Width** is display width: 2 for East Asian wide and fullwidth characters, 0 for
> combining marks and other zero-width characters, 1 otherwise, as carets line up
> ([§12.3](#123-message-format)).
>
> 1. **Version line.** A `.vx` file without one gets `# vinex 0.1` as its first line,
>    as `calc` adds it.
> 2. **Trailing spaces** and tabs are removed from every line.
> 3. **Built-in functions** are written in uppercase where they are called (`sum(x)` →
>    `SUM(x)`, `prev(b)` → `PREV(b)`, D9), in every formula: values, functions, column
>    headers, cells and grids. Text, comments, `not`, and a name that isn't a call keep
>    their case.
> 4. **`<>`**, the operator in a formula, is written `!=` (text, comments and text
>    data cells keep it).
> 5. **Declarations.** The first line of a value declaration is its name, spaces, `= `
>    and the rest of the line from its first non-space character (`x=1` → `x = 1`); with
>    nothing after the `=` (a declaration that continues below), the line ends with
>    ` =`.
> 6. **Blocks.** A block is a run of lines holding value declarations (all their lines,
>    blank ones inside them included) and comment lines, ended by a blank line, a
>    section heading or any other line (a table, grid, `fn`, `unit`, `rate` or `import`).
>    In each block, every name is followed by spaces to the width of the widest, so the
>    `=` line up; a name wider than 40 isn't padded and doesn't count. Every annotation
>    (`# =>`, [§11.1](#111-annotations)) is on its declaration's last line, which may be
>    a line the declaration continues on; that line's text before the annotation (its
>    spaces and tabs at the end left out) is its **lead**. Each annotation starts two
>    spaces after the widest lead in the block; an annotation whose lead is wider than
>    80 starts two spaces after its lead and doesn't count for the block's width. An
>    annotation on another line of a declaration (stale; `calc` removes it,
>    [§11.1](#111-annotations)) is kept as written: not aligned, and its lead doesn't
>    count.
> 7. **Tables.** Each row is written `| a | b |`: one space each side of each cell, the
>    cell's text without its surrounding spaces and tabs, escapes kept, padded to the
>    column's width — the widest of its header if no wider than 80, and of its cells
>    no wider than 40; at least 3 — as the separator row aligns it: `---` and `:--` pad
>    on the right, `--:` on the left, `:-:` on both sides (one more on the right when
>    odd). A cell wider than the column isn't padded. A header wider than 80 sets the
>    width of its own cell and of the separator below it only. The separator row is
>    written with dashes to that width and its colons. A table without one gets one,
>    `---` in each column. A row with fewer cells than the header gets empty cells, and
>    its closing pipe; a row comment follows the closing pipe after two spaces. The
>    `table name` line keeps its text.
> 8. **Grids.** Cell lines keep their text; the annotations of each run of cell and
>    comment lines with no blank line between start in one column, as in rule 6 (the
>    same 80 limit).
> 9. Everything else is kept as written: comments, headings, blank lines, `fn`, `unit`,
>    `rate` and `import` lines, the lines a declaration continues on (apart from the
>    spaces before an annotation, rule 6), and the spacing inside every expression.
>
> **Size.** Formatted text larger than 50 MB, the file limit
> ([§14.6](#146-limits-and-safety)), is a `limit` error and nothing is written; `fmt`
> finds it out before building the text. The limits of rules 6–8 bound what one line
> or cell costs the others, but padding still grows a table by up to 80 columns a
> cell, so a large table of short cells can pass 50 MB: 800,000 rows of
> `| c123 | 42 | 3 |` (about 20 MB) under [§9.5](#95-name-resolution-inside-a-row)'s
> 63-wide `customer_total = …` header format to about 70 MB. Such a file stays valid
> and is left as it is; `fmt --check` reports the same `limit` (exit 1).
>
> **Meaning.** Before writing, `fmt` reads its text back: the same declarations, in the
> same order, with the same names, expressions (built-in names compared in any case,
> `<>` as `!=`), table columns and cells (a missing cell as an empty one), annotations,
> descriptions and sections, and the same static diagnostics apart from `pragma` and
> `short-row`. Diagnostics are compared by code, severity, the names they concern and
> their line, each line of the original taken to where formatting moved it (the version
> line and separator rows `fmt` inserts move the lines after them); not by column, which
> alignment moves, nor by message or hint text, which may quote a line number
> (`` `prіce` looks like `price` (line 1) ``). Otherwise it is an `internal` error and
> nothing is written. A second `fmt` changes nothing.
>
> So a formatted change can touch other lines of the same block: keep blocks short
> where minimal diffs matter.

Rules 1–9 are what the POC (§10 Q1) implemented, on SPEC, `examples/` and
`tests/builtins/`, with the width limits of rules 6–8 added in draft 2 (§10 Q4: they
change nothing in that corpus). Two cases the POC didn't model are now stated and get
fuzz seeds and tests: an annotation on a declaration's continuation line (rule 6, case
23e), and diagnostics that quote a line (Meaning, case 23d).

### 3.7 §15 MCP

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

### 3.8 Formatted examples

`examples/pricing.vx` is formatted in phase 4 (6 lines, §1.5), and so are SPEC §3 and
Appendix B (the first look and the complete example are what people copy). The README's
first look, a `skip` block copying SPEC §3, is changed to match the formatted §3 and
checked (`fmt --check` of its text, case 23b). The rest of SPEC keeps its layout:
several examples show input `fmt` would rewrite on purpose (§9.1's table without a
closing pipe or separator, rows that are short), so SPEC as a whole is not required to
be canonical, only `fmt`-idempotent and meaning-preserving (D12). D9's spelling is not
layout: SPEC writes `PREV(…)` and `ROW()` everywhere, prose and every example (about
10 places), in phase 4.

## 4. Threat model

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

## 5. Performance (N × M shapes)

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

## 6. Fuzz target `fmt`

`fuzz/fuzz_targets/fmt.rs`, modelled on `calc.rs`: an arbitrary document read as `.vx`
and as Markdown, under the same small limits. If `fmt` refuses (a parse error), nothing.
Otherwise assert: (1) **idempotence**: formatting the result changes nothing; (2)
**meaning**: every value's and cell's JSON is the same before and after, as `calc.rs`
observes them, compared as SPEC §14.7's "Meaning" compares diagnostics: every `line`
(of an error value, of a `cause` frame) taken through `fmt`'s line map, every `col`
left out, an error compared by code, severity, names and mapped line, not by message
or hint text; every other field exactly; (3) the meaning check never fails (an
`internal` error is a panic here: it would be a bug in the rules). A `limit` refusal
(rule "Size") counts as a refusal. Seeds in `fuzz/seeds/fmt/`: `messy.vx`,
`pricing.vx`, `ml.vx` (an annotation on a continuation line, case 23e), `conf.vx` (a
confusable name, no version line, case 23d), `c.vx` without its version line (an error
value whose line moves), a CRLF file, a BOM file, a Markdown file with an indented fence
and a tab, wide-character names and cells, a cell and an annotation lead over the width
limits, a multi-line declaration with a blank line inside, a table with no separator and
short rows. Runs in the CI fuzz job (120 s per target, as the others) and in M12's soak.

## 7. Write engine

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

## 8. E2E acceptance test

### 8.1 Fixtures and harness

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

### 8.2 Cases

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

### 8.3 Existing tests that change

- `tests/mcp.rs` case 23 calls `vinex_explain` as an unknown tool: it becomes
  `vinex_nosuch` (phase 1). `six_tools` and its callers check `vinex::tools::TOOLS` in
  order (phase 1); `READ_TOOLS` gains `vinex_explain` and `vinex_query`.
- Tests that assert columns in `examples/pricing.vx` (stale-annotation `col`s in
  `tests/mcp.rs` and `tests/cli.rs`) change when phase 4 formats it; the values don't.

## 9. Phases

Every phase: strict TDD, the full gate on every commit (`git rebase --exec`), `git
commit -s`, SPEC in the same phase, CHANGELOG under `[Unreleased]`, the README's "Not
built yet" and MCP tool list, `INSTRUCTIONS` and SPEC §15.7 (drift tests 1, 3, 5), the
schema `$defs`, adversarial review. No CI job changes except phase 4's fuzz target (made
red once, M5 rule).

**Phase 1 — `explain` (the thinnest end-to-end path).** (1) `tests/fixtures/`,
`tests/read_edit.rs` with every case of §8.2, the not-yet-delivered ones in `PENDING`;
`tests/mcp.rs`' case 23 and `six_tools` (§8.3). (2) `src/explain.rs`: references and
the read recorder (U1 first: failing tests for `cash[2].balance`'s `opening` and
`if.vx`'s `b`, both left as written); the formula text. (3) `vinex explain` text and
`--json`; refusals, target rows by `set`'s rule (shared code, not copied); SPEC
§14.1–§14.4 for `explain`, the "Target rows" paragraph, §14.2's corrected example;
`schema/v1.json` `explain`. (4) `vinex_explain`, §15.3, §15.7. Acceptance: cases 1–6
(5a included) and 30–32 for `explain`; §5's phase-1 timings.

**Phase 2 — `query`.** `vinex query`, `source` rows from the table view's row indices
(`TableVal.rows`, so no new evaluation); `table_markdown` by display width (a
`get` test with a wide character); `vinex_query`; the `--max-output` hint. Acceptance:
cases 7–9, 29 (query), 30–32 for `query`; §5's phase-2 timings.

**Phase 3 — `add` and `delete`.** (1) `files::apply`'s insert and remove, in `.vx` and
Markdown, in one pass (unit tests: CRLF, no final newline, indented fence, a removed
last line, 50,000 removals timed). (2) The before/after comparison (D4), shared. (3)
`vinex add` (cell rules and read-back from `set`, override form, padding D6, missing
separator, computed cells, streams and stale reporting as `set --write`). (4) `vinex
delete` (target rows, `--all`, listing, missing separator). (5) `vinex_add`,
`vinex_delete`, their argument checks (`minProperties`) and wording. SPEC §14.1's
paragraphs, §14.6 writing, §11.1, §12.1. Acceptance: cases 10–20 (11a, 18a included),
24–29 for these commands, 30–34; §5's phase-3 timings.

**Phase 4 — `fmt`.** (1) `doc.rs` records (§2) — U2 first. (2) `src/fmt.rs`: the rules
of §3.6 one at a time, each from a failing test; the size bound, the line map and the meaning check. (3) `vinex fmt`
(`--check`, `-`, several files, Markdown); `vinex_fmt`. (4) The fuzz target, its seeds
and its dictionary, seen red once on a pushed-then-dropped commit (a planted rule that
isn't idempotent: pad to the width + 1 on a second pass). (5) SPEC §14.7 and the rest of
§3.5–§3.8; `examples/pricing.vx`, SPEC §3 and Appendix B formatted, with the tests of
§8.3, the README's first look and `PREV`/`ROW` throughout SPEC (§3.8);
`report::cell_text` by display width. (6) `perf.py`'s cases. (7) The version and
CHANGELOG section if D13 is (a). Acceptance: cases 21–23f, 24–28 for `fmt`, 31, 32;
`PENDING` empty; the fuzz job green with `fmt`; §5's phase-4 timings.

Each new check is seen red once, for its own reason, on a temporary commit pushed and
then dropped (phases.md); the Handover links each red run:

| New check | Made red by (pushed, then dropped) |
|---|---|
| fuzz `fmt`, assertion (1) idempotence | a rule that pads one more space on its second pass |
| fuzz `fmt`, assertion (2) meaning | a planted rule 4 that writes `<>` as `==`, with `fmt`'s own meaning check switched off (so only the assertion can catch it) |
| fuzz `fmt`, assertion (3) the meaning check never fails | the same planted rule with the meaning check on: `fmt` answers `internal` |
| `perf.py`'s four starred cases (`perf` job) | a planted sleep past its ceiling in each of `query`, `add`, `delete` and `fmt`, one commit: `perf.py` runs every case and names every one over its limit (`over the limit or not finished: …`), so the run shows all four red |

After phase 4: rebase on `main`, gates, push, PR, CI green, stop (workflow.md).

## 10. POC results

All in `/tmp/m6poc`, removed afterwards; about 15 minutes of machine time.

**Q1. Are the layout rules of §3.6 idempotent on SPEC, the examples and the
characterisation files, and do they keep meaning?**
*Tried:* a 400-line Python model of rules 1–9 (line-level: built-in calls found by a
regular expression, not the AST; a declaration is a line `name = …` at column 0, its
continuation its indented lines), run on `SPEC.md` (its `vinex` and `vinex isolated`
blocks), `examples/pricing.vx`, `tests/builtins/*.vx` and `messy.vx`, then run again on
its output; each result checked with the real binary: `calc --check`, and `check --json`'s
diagnostics as `(code, line, message)` before and after.
*Learned:*
- **Idempotent on every file.** SPEC: 131 lines change in 31 of its 42 checked blocks
  (105 alignment lines, 26 table lines), `calc --check` still exits 0 and the
  diagnostics are identical. `examples/pricing.vx`: 6 lines. `tests/builtins/`: two
  files change (`excel.vx`, 93 lines: a grid's annotations line up behind its longest
  formula; `tables.vx`, 6), seven don't; the 18 and 6 deliberate errors are the same
  after.
- **SPEC's own examples aren't canonical**, by design or by drift: §3's first look
  aligns `=` across a blank line (`price   =` padded to `payback`'s width), which rule 6
  (from §14.6's "contiguous block") doesn't; tables with 1-wide columns (`| - |`) widen
  to 3 (D10); §9.1 shows a table without separator or closing pipes on purpose. Hence
  D12: SPEC needs idempotence and meaning, not canonical form.
- **Built-in case must come from the AST, not tokens**: `not (a) == b` is the keyword
  `not` over `(a) == b`; rewritten as `NOT(a) == b` it would be the function `NOT`
  compared with `b`. The meaning check would catch it; the rule (3) names calls only.
- A table without a separator gains a line, so the tables must be laid out after the
  line-indexed rules (the POC's first version misaligned the lines that followed).
- Not covered: CRLF, BOM, tabs, indented fences, multi-line declarations with blank
  lines inside, wide characters beyond §4.3's example: the fuzz target's seeds (§6).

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

**Q4. Do width limits bound `fmt`'s output without changing the corpus?** (draft 2,
review B1)
*Tried:* the Q1 model with rules 6–8's limits (names over 40 and annotation leads over
80 left out of their block's alignment; data cells over 40 left out of their column's
width; headers over 80 setting only their own cell and the separator), on the Q1 corpus, compared byte for byte with the
unlimited output; then on a 2,000-row `| id | v |` table with one 45-character cell
and on 2,000 annotated declarations plus one whose lead is a 150-item list.
*Learned:*
- **The corpus is unchanged** (SPEC, `examples/`, the nine `tests/builtins/` files,
  `messy.vx`): every output byte-identical. The widest annotated lines there
  (`text.vx`'s `TEXTJOIN` examples, leads up to 162) each sit alone in their block.
- **Headers need a higher limit than cells:** limiting them at 40 squeezed SPEC §9.5's
  `customer_total = SUM((orders where customer == @customer).amount)` column (63 wide)
  and §9.5's `balance = prev(balance) ?? opening + flow` (41) to 3-wide cells (draft 3,
  review R1). At 80 the corpus is unchanged, and a header over 80 grows only its own
  row and the separator (a 200-row table under a 185-wide header: idempotent, rows
  `| 1   | x   | 3   |`).
- Both shapes stay idempotent; the wide cell's row is unpadded and the other rows keep a
  3-wide column (24,979 → 30,092 bytes, all from `x` → `x  ` and the `id` column);
  the declarations keep their column.
- Not covered: the size bound itself (a 50 MB output); unit-tested with the limit as a
  parameter (§4).

## 11. Non-goals, unknowns, risks

### 11.1 Non-goals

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

### 11.2 Unknowns

| # | Unknown | Resolution |
|---|---|---|
| U1 | Whether the read recorder (§2) reaches every reference form (`customers.mrr` as a column, `t[pred].col` after the condition, `prev(col, k)`, `@name` inside `where`), tells the explained frame from another row's frame of the same column formula, tells a tested row's column from an outer name, and costs nothing measurable for the other commands | Phase 1's first tests, one per form; `get`'s timings on the §5 shapes before and after (no more than 2% slower). Fallback for a form the recorder can't reach: leave it as written and out of `reads` (never a value it didn't read) |
| U2 | What `doc.rs` must start recording for `fmt` (separator alignment kinds, declaration line ranges, grid cell lines) without slowing parsing | Phase 4's first task, with the parse timings of `decls.vx` and the 1,000,000-row table before and after (no more than 5% slower) |
| U3 | Idempotence and meaning beyond the POC's corpus (CRLF, BOM, tabs, indented fences, wide characters) | The fuzz target (§6) and unit tests per rule; any rule the fuzzer breaks is fixed in the rule text and SPEC in the same phase |
| U4 | Insertion into Markdown blocks: every way a block can be indented maps back | Phase 3's engine tests: fences indented 0–3 spaces, a tab under one (refused as `set --write` is) |
| U5 | D4's before/after comparison on 100,000 rows within 6 s | Phase 3 timing; fallback: compare only the values and cells that read the edited table (the static dependency graph knows them) |
| U6 | `calc` pads computed cells by characters, `fmt` by display width: after `fmt`, `calc` on wide characters would misalign | Phase 4 switches `report::cell_text` to display width (a `calc` change for wide characters only; CHANGELOG "Changed") |

### 11.3 Risks

| Risk | Mitigation |
|---|---|
| `fmt` changes meaning | The meaning check before every write; the fuzz target's meaning assertion; built-in case from the AST (Q1) |
| `fmt` diffs are noisy (one long line moves a block's `# =>`) | Rule 6's blocks end at blank lines, headings and other declarations; SPEC says to keep blocks short; `fmt` is never run by another command |
| `explain`'s substituted line misleads (a value shown that the formula didn't use) | D14: only what this formula's evaluation read is substituted (an untaken `IF` branch, the right of a satisfied `??`, stay as written); `reads` lists exactly what was substituted |
| An agent deletes the wrong rows | One-row rule without `all`; row numbers listed; D4 refuses new errors; `destructiveHint`; files are in git |
| `fmt`'s width limits surprise someone (a long description cell not padded) | They apply only past 40 (names, cells) and 80 (annotation leads); nothing in SPEC, `examples/` or `tests/builtins/` reaches them (§10 Q4) |
| Eleven tools cost tokens in every `tools/list` | Descriptions kept to one or two sentences; measured (bytes of `tools/list`) in phase 4's Handover |
| Formatting `examples/pricing.vx` breaks M5 tests that assert its columns | §8.3, in phase 4 |
| Contract growth before the freeze | Everything here is frozen at M12 with the rest; until then changes are reviewed like any |

## 12. CHANGELOG entries (under `[Unreleased]`)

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

## 13. Decisions for the human

**Signed off 2026-12-18 by the human: (a) for every decision, D1–D15**, as recommended
below (draft 3, `3257814`).

| # | Outcome |
|---|---|
| D1 | (a) `explain` one level, with `reads` |
| D2 | (a) section, description, formula, values, result, `note:` for overrides |
| D3 | (a) `query` takes tables only; JSON `source` rows |
| D4 | (a) `add`/`delete` refuse new errors (usage, exit 2); `--force` writes (exit 1) |
| D5 | (a) a computed column in `add` only as an `=` override |
| D6 | (a) the new row padded to the separator's widths |
| D7 | (a) `fmt` refuses a file with a parse error |
| D8 | (a) `fmt` lays out, never respaces expressions |
| D9 | (a) `PREV` and `ROW` uppercased like every built-in |
| D10 | (a) minimum column width 3 |
| D11 | (a) blocks end at blank lines, headings and non-declaration lines |
| D12 | (a) `examples/`, SPEC §3, Appendix B and the README's first look canonical; the rest of SPEC idempotent |
| D13 | (a) `0.1.0-alpha.3`, released after merge |
| D14 | (a) `explain` substitutes what this formula's evaluation read |
| D15 | (a) width limits (40/80, headers over 80 set only their row and separator) plus the 50 MB `limit` |

The table the human signed off:

| # | Decision | Options | Recommendation |
|---|---|---|---|
| D1 | How deep `explain` goes | (a) one level, `reads` naming what to explain next; (b) the whole tree down to inputs; (c) (a) plus `--depth N` | **(a)**: bounded output for any model; an agent walks `reads`; (b) on a 1,000,000-row `prev()` chain is a million steps of text; (c) adds a flag to freeze |
| D2 | `explain`'s text layout | (a) §1.1: section and description lines, formula, values, result, `note:` for overrides, lines omitted when equal; (b) SPEC's current three lines only | **(a)**: SPEC §4.2 promises descriptions in `explain`; mirrors `inputs`; §14.2 corrected |
| D3 | What `query` returns | (a) tables only; JSON `source` = declared table and row numbers; (b) any value (it would be `get`); (c) (a) without `source` | **(a)**: `source` is what makes `query` more than `get` for agents (query → `set`/`delete` by row number), at the cost of one pass over indices |
| D4 | An `add`/`delete` that makes a value or cell an error | (a) refuse (usage, exit 2; the would-be errors listed, in JSON after the refusal, §12.1 amended), `--force` writes (exit 1); (b) write and exit 1 listing the new errors; (c) write silently | **(a)**: an agent adding a second `ana` row turns `staff[name == "ana"]` into `ambiguous` (§1.3); it should hear before the file changes. Costs a before/after evaluation (≤ 6 s at 100,000 rows, U5). Errors only: a positional read that now names another row isn't caught (non-goal). `set` is unchanged (non-goal) |
| D5 | A computed column given to `add` | (a) only as an override, a value starting with `=`; (b) refused; (c) accepted with `--force` (but `--force` means D4 here) | **(a)**: explicit, same syntax as `set`'s overrides, and keeps `add`'s `--force` to one meaning (D4). Across commands `--force` does mean two things (`set`: a formula may be replaced; `add`/`delete`: write despite new errors); §14.1 says so |
| D6 | The added row's layout | (a) padded to the separator row's widths (its dashes and colons per column, compact or not) and alignment where values fit; (b) `\| a \| b \|` unpadded | **(a)**: the table stays readable without touching other lines; `fmt` finishes the job |
| D7 | `fmt` on a file with a parse error | (a) refuse the file (exit 1, nothing written); (b) format what parses, leave broken declarations as written | **(a)**: like `gofmt`; the meaning check needs every declaration parsed; (b) risks guessing where a broken declaration ends |
| D8 | What `fmt` lays out | (a) layout only (§3.6 rules 1–9), expressions keep their spacing; (b) also respace expressions (`price*(1-discount)` → `price * (1 - discount)`) | **(a)**: no reprinting of expressions, whose spacing is significant in places (`2026-01-01-7`, `5 USD/month`, `to km`); (b) can come later as its own feature with a printer and its own fuzz target |
| D9 | `prev` and `row` under rule 3 | (a) uppercase like every built-in (`PREV`, `ROW`; SPEC's prose and examples follow); (b) lowercase, the one exception | **(a)**: one rule, as §4.3 already states it, and both are built-ins in the code; costs rewriting `prev(`/`row(` in SPEC (10 places) and agent habits; (b) is defensible: they are vinex's, not Excel's (though Excel has `ROW()`) |
| D10 | Minimum table column width | (a) 3 (`---`), as `get` and `query` print tables and as most Markdown formatters do; (b) 1 | **(a)**: one layout for printed and formatted tables; one-letter columns (`\| k \|`) widen |
| D11 | Where `=`/`# =>` alignment blocks end | (a) blank lines (today's §14.6: "lines not separated by a blank line"), and, new, section headings and any line that isn't a value declaration or a comment (a table, grid, `fn`, `unit`, `rate`, `import`); comments don't end a block; (b) also comment lines | **(a)**: a description comment stays inside its block (`price`, `# Share…`, `churn` align together); the new ends keep a block from reaching across a table; (b) gives smaller diffs but splits described declarations |
| D12 | SPEC and examples under `fmt` | (a) `examples/`, SPEC §3 / Appendix B and the README's first look laid out canonically and checked (`fmt --check`, case 23b); the rest of SPEC keeps its layout, only idempotent and meaning-preserving; D9's `PREV`/`ROW` spelling applies to all of SPEC; (b) all of SPEC canonical | **(a)**: SPEC shows non-canonical input on purpose (§9.1) |
| D13 | Version | (a) `0.1.0-alpha.3` at the end of phase 4, released after merge (H2); (b) stay at alpha.2 | **(a)**: the npm and Homebrew configs then get the new tools; the README pins follow (M5 case 27) |
| D14 | What `explain` substitutes (review S2) | (a) the references evaluating **this formula** read, recorded while it is evaluated (§2); (b) any reference whose value is in the memo after evaluating it, i.e. read by it or by anything it read | **(a)**: what an agent reads as "the values used" is exactly that; (b) shows `IF(-5 > 0, 5, 0)` for `x = IF(a > 0, b, 0)` because `a` read `b`, and lists `b` in `reads` though `x` never read it. (a) costs one more evaluation of the one formula, from the memo |
| D15 | Bounding `fmt`'s padding (review B1, R1) | (a) width limits: names over 40 and annotation leads over 80 left out of their block's alignment, data cells over 40 out of their column's width, a header over 80 sets only its own cell and the separator; plus a 50 MB `limit` on the formatted text, checked before it is built, with the residual case stated in §14.7 (a large table of short cells under a header up to 80 wide); (b) the 50 MB `limit` alone; (c) (a), and over 50 MB fall back to no padding at all; (d) no bound | **(a)**: no bound short of padding nothing removes the residual (even the minimum width 3 can push a 49 MB table of 1-wide cells over); (a) makes it need hundreds of thousands of rows, and leaves the file valid and unchanged. (b) lets one wide cell refuse a million-row file; (c) makes a file's layout depend on its size, and can still pass 50 MB (`x=1` → `x = 1`); (d) can write a file vinex then refuses (`limit` at line 1). The limits change nothing in SPEC, `examples/` or `tests/builtins/` (§10 Q4); they are contract (§14.7) |

### Settled (done as described unless you object)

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

## 14. Human gates

| # | When | Step |
|---|---|---|
| H1 | done 2026-12-18 | Signed off (draft 3, `3257814`), (a) for D1–D15. |
| H2 | after the PR is merged, with D13 (a) | Release `0.1.0-alpha.3` as M5's H6 (dispatch `release.yml`, publish the draft, approve `crates-io` and `npm`, dispatch the tap's `update.yml`). |

## 15. Roadmap amendments

None needed: M6's scope and acceptance are as the roadmap states. `tests/fixtures/` is
created as the roadmap names it (M5 had used `examples/pricing.vx` instead, M5 §17).
`CLAUDE.md`'s layout table gains `src/explain.rs`, `src/fmt.rs`, `tests/read_edit.rs`
and `tests/fixtures/` as they appear.

## 16. Deviations (recorded as each phase ends)

Deviations from this signed-off design, found while building it. The user-visible ones
are put to the human at the end of their phase; the internal ones are listed in full in
each phase file's Handover and not repeated here.

**Phase 1** (`phase-01-explain.md`; accepted by its review, `reviews/m6-read-edit/
phase-01-explain.md`):
- **Tables and grids are not in `reads`.** §1.1 said a table is listed but never
  substituted; case 4a expects `reads: []` for a formula reading a table, and the case
  was followed: a table is neither listed nor substituted (§1.1 amended; SPEC §14.3).
- Messages this design didn't spell out, written in the style of those it does:
  `` `double` is a function; explain a value that calls it ``; `` `g` is a grid; explain
  takes a value or a table cell `` (and `a grid cell` for `g.B1`); `` `t[` is not a
  value or a table cell in f.vx `` (a name that doesn't parse); `` the name is empty;
  explain takes a value or a table cell ``; `set`'s `` no table `t` `` and `` no column
  `c` in `t` ``, with `` `big` is a value; explain it, or a cell of a table `` as the
  hint when `big` is a value. The expression hint quotes the expression for a POSIX
  shell: double quotes, or single ones when it holds `"`, `$`, `` ` ``, `\` or `!`
  (`vinex eval -f pricing.vx '$ltv'`). Blanks around the name are ignored, as `set`'s
  targets (SPEC §14.1).
- A blank data cell's formula is `blank` (`t[2].b = blank`; SPEC §14.1).
- A file written for another vinex version stops `explain` before the name is looked
  up: its `parse` error names nothing (`names: []`, no `affects:` line), with no
  `explain` field, exit 1 (SPEC §4.1, §14.3, the schema's `request-error`).
- An item of a value's list in `reads` (`h[2]`) is named by that value (`h`) and placed
  at its declaration, so it says what to explain next (review F7; SPEC §14.3).
- `vinex_explain` keeps the first 1,000 `reads` with `reads_omitted` (review F5; SPEC
  §14.3, §15.4).

**Phase 2** (`phase-02-query.md`; reviewed, `reviews/m6-read-edit/phase-02-query.md`,
which accepted the deviations below):
- Wording this design left open, filled in its style:
  - the not-a-table refusal names the type as JSON's `type` with `a` for every type
    (`` `customers[1]` is a row ``, `` `x` is a bool ``, `` `x` is a blank ``); the
    CLI hint quotes the file and the expression for a POSIX shell unless they are plain
    words (letters, digits, `_./-`): `` read it with `vinex get pricing.vx "t[1]"` ``;
  - `vinex_query` over `--max-output` keeps the message every tool gives ("the result
    is larger than 1K; ask for less … or restart vinex mcp with a higher
    --max-output") and its hint is `` the table is never cut; narrow the query with
    `select` and `limit` `` (§1.6 gave only its end).
- `query --json` of an expression that is an error (`nosuch where x > 1`): `source` is
  `null` and `value` is the error value, as `get` puts it in `values` (SPEC §14.3,
  `$defs/query`). §1.2 didn't say.
- SPEC §12.1's `usage` row also names `explain`'s refusals (phase 1 had left it), with
  `query`'s.
- After the review: the not-a-table hint puts `--` before the file and the expression
  when one starts with `-` (`` vinex get -- p.vx -ltv ``), and keeps `--markdown` for
  stdin read as Markdown (`` vinex get --markdown - hourly ``) (review F3, F4; SPEC
  §14.1).

**Phase 3** (`phase-03-add-delete.md`; reviewed, `reviews/m6-read-edit/phase-03-add-delete.md`,
with a fix re-review):
- Wording this design left open, filled in its style:
  - `delete` naming a cell: `` `customers[2].mrr` is a cell; name its row:
    `customers[2]` ``; naming something that isn't a table row (`ltv`, `1 + 1`):
    `` `ltv` is not a table row, like `t[2]` or `t[name == "x"]` ``;
  - the D4 refusal when the file would gain a static error: `… would add 1 error to the
    file; …`, and with both kinds `… would make 2 values an error and add 1 error to
    the file; …` (§1.3 gave only the values' form).
- `delete --all` matching nothing, `--json`: `"deleted": []` and `"written": false`
  (§1.4 gave its text and exit code; SPEC §14.3).
- CHANGELOG `### Changed` says `vinex mcp` serves ten tools until phase 4 adds
  `vinex_fmt` (§12 says eleven, for the whole feature).
- `edit::new_errors` takes what the file as read leaves (`errors_before`) rather than
  both files, so the 1,000,000-row `delete` of §5 fits the default 2G memory limit
  (internal).
- After the review (`reviews/m6-read-edit/phase-03-add-delete.md`): a write that would
  make a file larger than 50 MB is refused (`error[limit]`, exit 2), for `calc` and
  `set --write` too; refusal wording for an empty table, an empty target, a column and
  `add`'s `col==value`; `delete` evaluates the document as read without the rows instead
  of parsing the edited text (internal).
- After the fix re-review: printing a document over 50 MB is refused as the write is
  (`add -`, `set - --write`, `calc -`: `error[limit]`, exit 2, nothing on stdout; R2,
  SPEC §14.6 "Size").

**Phase 4** (`phase-04-fmt.md`; reviewed, `reviews/m6-read-edit/phase-04-fmt.md`):
- **A data cell that is only `#` is written `"#"`** (user-visible; review B1). §3.6's
  rule 7 padded it to `| #   |`, which reads as a row comment (SPEC §9.1): the meaning
  check refused such a file with `internal`. `"#"` is the same text, as `add` and `calc`
  write it. SPEC §14.7 rule 7 says so. A computed column's cell that is only `#` is
  not quoted, since that would make a stale cell up to date where the column gives
  the text `#`: its table keeps its layout, rules 2–4 aside, until `calc` rewrites the
  cell (fix re-review R1).
- Rule 7 also says that separator cells beyond the header's are dropped (the table
  reads none of them), and "Size" that `fmt` finds a too-large result before laying out
  blocks and tables (rules 6–8), not before building any text: lines rules 2–5 change
  are built first, bounded by the input (review N3).
- A step is charged per table cell `fmt` lays out, as well as per line, so the limits
  stop a table of wide rows promptly (review S1; SPEC §14.6).
- `perf.py`'s `fmt` ceilings are 6 s and 15 s, not §5's 3 s and 6 s (the laptop's
  targets, met there; Windows' runner took 3.77 s and 8.81 s), and a third case,
  `fmt_cols.vx` (10 rows × 32,000 formula cells, 10 s), times review S1's shape
  (internal).
- Known issue, not M6's: a single row of 128,000 cells parses in about 20 s whatever
  `--timeout` says (`check` too), so one `vinex mcp` call can overrun its 30 s default.
  Recorded in `fuzz/KNOWN.md` and roadmap §13, to fix before the 0.1 freeze.
- `tools/list` (§11.3's risk): 11,807 bytes in the 2026-07-28 era and 11,655 in the
  2025-11-25 era; the five new tools take 5,529 of them.
