# M3a — Correct language core and JSON contract

- **Status:** draft 1 — awaiting adversarial design review and human sign-off
- **Date:** 2026-12-10
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M3a (contract item 3: JSON schema v1;
  §6 rows for §11.2, §14.3 and §8.3)
- **Audit findings owned** (`plans/prototype-audit.md`, M3a section; scenarios in
  `plans/prototype-audit/area-{a,b,c}.md`): A3, A4, A7 (read side), A11, A12, A13, A14,
  A15, A17, A18, A19, A21, A22, A24, A25, A26, A29, A30, A31, A32, A33, A34, A35, A36, A38,
  A39, A40, A41, A44, B-S4, B-S5, B-S14, B-N4, B-N5, C4, C9, C10, C11, C12, C13, C14, C15,
  C16, C17, C21, C22, C24, C26, C27, C28, C29, C30, C31, C32, C33, C34, C35, C36, and the
  M1b phase 4 review note N4 (column names after `.`, `sort by`, `select`) — 59 items
- **Roadmap items owned:** JSON schema v1 with `cause` chains and a checked-in JSON Schema;
  error text identical to §12.3 everywhere; the `convention` warning (D5); compact display
  of huge and tiny magnitudes; `check --overrides`; `A:A` and `1:1` ranges; `inputs`
  reports errors and stale annotations; a current ISO 4217 table
- **Verified against:** `c4db55c` (this branch's base), debug build, 2026-12-10

## Goal

1. **One output contract.** Every command's `--json` has the same envelope, the same value
   shape, the same diagnostic shape (errors and warnings) and a `"schema": 1` field; a JSON
   Schema file in the repo describes it and the test suite validates every JSON output
   against it. Agents (M5) build on this.
2. **One error text.** Every command prints errors and warnings in the §12.3 layout, with a
   location, a code, and where an error came from.
3. **The language core means what the spec says.** Every open audit finding in this
   milestone is fixed, and every spec question the audit assigned here has a rule in SPEC.
4. **No silent conventions.** Converting between `month`/`year` and fixed-length time warns
   (`convention`); display never hides a non-zero value or prints 60 digits.

Message and hint wording below is illustrative (roadmap §2: wording isn't part of the 0.1
contract); codes, locations, JSON shapes, values, display text and exit codes are.

## 1. Surface

### 1.1 JSON schema v1

**Envelope.** Every command prints one JSON object:

| Field | Always | Meaning |
|-------|--------|---------|
| `schema` | yes | `1` |
| `ok` | yes | `true` exactly when `errors` is empty |
| `errors` | yes | array of diagnostics (below), every file's, in file then source order |
| `warnings` | yes | array of diagnostics |
| `value` | `eval` | the value |
| `values` | `get`, `set` | `get`: `{ request: Value }`; `set`: `{ request: {"value": Value, "was": Value} }` — keys are the names or expressions exactly as given |
| `written` | `set` | whether a file was written |
| `files` | `check`, `calc` | `[{"file", "ok", "written", "changes"}]`, one per file argument; `changes` is `[{"line", "old", "new"}]` (what `calc` writes or would write) |
| `overrides` | `check --overrides` | `[{"name", "file", "line", "col", "formula", "value", "column_value"}]` (§1.6) |
| `inputs` | `inputs` | `[{"name", "file", "line", "section", "description", "value"}]` |
| `content`, `stdout` | `calc -`, `set - --write` | the document, and `true` (as today; for `calc` in the file's entry) |

When a request-level error (`usage`, `path`, `resource`, `internal`) stops a command before
it produces its result, the command-specific fields are absent (`check` and `calc` still give
the file its `files` entry). Exit codes don't change (§14.4).

**Diagnostic** — one shape for every error and warning, in every command, including the
`error` of an error value:

```json
{
  "severity": "error",
  "code": "div-zero",
  "message": "division by zero",
  "hint": null,
  "file": "c.vx",
  "line": 4,
  "col": 7,
  "names": ["total"],
  "cause": [{ "name": "ltv", "file": "c.vx", "line": 4, "col": 7 }],
  "cause_omitted": 0
}
```

- `severity`: `"error"` or `"warning"`. `code`: §12.1.
- `file`, `line`, `col`: where the problem **started** — the place to fix it. `line` and
  `col` are 1-based; `col` counts Unicode scalar values (as today). For a file: the path as
  given (exact). For an expression given on the command line (`eval`, `get` and `set --get`
  expressions, `set` values): `file` is `null`, `line` is `1`. For request-level errors and
  file-level problems with no position (`path`, `resource`, `internal`, `usage`): all
  three are `null`.
- `names`: what the diagnostic is reported for — declarations, cells (`t[2].b`) and list
  items (`x[2]`); for a command-line expression, the expression as written. In `check` and
  `calc`, every value whose formula holds the problem or whose value is that error (today's
  comma-separated `name`, now an array, complete). `[]` when nothing names it (a problem in
  a function body no value reads, a request-level error).
- `cause`: how the error reached `names[0]` — the values and cells it was read through, from
  the nearest to the one where it started, each located where its formula starts. `[]` when
  it started in `names[0]`'s own formula, and always `[]` in `check`/`calc` (their
  diagnostics are one per origin, with every affected name in `names`). At most 20 frames:
  the 10 nearest `names[0]` and the 10 nearest the origin; `cause_omitted` counts the frames
  left out between them (`0` otherwise).
- Text fields (`message`, `hint`) escape control and invisible characters as `\u{…}`;
  `file` and `names` are exact (§14.3 today, unchanged).

**Value** — every value has `type` and `display`:

| `type` | Other fields |
|--------|--------------|
| `number` | `value` (decimal string, below), `fraction` (`"n/d"` when exact, else `null`), `unit` (a unit expression, or `null`), `display_hint` (`"percent"`, `"permille"` or `null`), `exact` |
| `text` | `value` (exact text) |
| `bool` | `value` (`true`/`false`) |
| `date` | `value` (`"YYYY-MM-DD"`) |
| `blank` | `value` (`null`) |
| `error` | `error` (a diagnostic, `severity` `"error"`) |
| `list` | `items` (values), `truncated` |
| `row` | `columns`, `values`, `truncated` |
| `table` | `columns`, `rows` (arrays of values), `truncated` |
| `grid` | — |

- `value` of a number: at most 34 significant digits, matching
  `^-?(0|[1-9][0-9]*)(\.[0-9]+)?(e-?[1-9][0-9]*)?$`; plain notation when the decimal
  exponent is from −6 to 33, scientific otherwise (`"1.606938044258990275541962092341163e60"`
  for `2^200`, today a 61-digit zero-padded string; `"1e-30"`).
- `unit` is always a valid `unit_expr` (Appendix A), so `value + " " + unit` reads back as the
  same quantity: `5 / 1 s` → `"s^-1"` (today `"/s"`), `4%/month` → `"month^-1"` with
  `display_hint` `"percent"` (today `"/month"`). Names are canonical (`"day"`, not
  `"days"`).
- `truncated` is always present on lists, rows and tables (`false` unless shown short,
  §14.3 today); a truncated one has `display` and no `items`/`values`/`rows`.

**Examples.**

```console
$ vinex eval "1 + 1" --json
{"schema":1,"ok":true,"errors":[],"warnings":[],"value":{"type":"number","value":"2","fraction":"2/1","unit":null,"display_hint":null,"exact":true,"display":"2"}}
```

With `c.vx`:

```vinex skip
# vinex 0.1
churn = 0%/month
price = 29 USD/month
ltv = price / churn
total = ltv * 2
```

```console
$ vinex get c.vx total --json        # pretty-printed here
{
  "schema": 1, "ok": false, "warnings": [],
  "errors": [{"severity": "error", "code": "div-zero", "message": "division by zero",
              "hint": null, "file": "c.vx", "line": 4, "col": 7, "names": ["total"],
              "cause": [{"name": "ltv", "file": "c.vx", "line": 4, "col": 7}],
              "cause_omitted": 0}],
  "values": {"total": {"type": "error", "display": "!div-zero", "error": { …the same… }}}
}
```

**Schema file.** `schema/v1.json` (JSON Schema 2020-12): `$defs` for the envelope of each
command (`eval`, `get`, `set`, `check`, `calc`, `inputs`, and the request-error envelope),
`Diagnostic`, `Frame`, `Value` (one branch per `type`), `FileReport`, `Change`, `Override`,
`Input`. Closed (`unevaluatedProperties: false`), so drift in our own output fails a test.
SPEC §14.3 is rewritten from it and links to it.

**Validated by every test.** A shared helper `tests/common/mod.rs` runs the binary for
every test file (`cli.rs`, `safety.rs`, `text.rs`, `evaluator.rs`, `order.rs`, and the new
`contract.rs`); whenever the arguments include `--json`, it validates stdout against the
schema's `$defs` for the subcommand and fails the calling test on any violation. No test
runs `CARGO_BIN_EXE_vinex` except through it (checked by a test that greps `tests/`).

**Evolution (decision D12).** Within schema 1, a later 0.1.x may add fields and new
`code` values; consumers must ignore fields they don't know. Removing or renaming a field,
or changing a field's type or meaning, needs `"schema": 2`.

**Usage errors are JSON too.** With `--json` anywhere on the command line, a usage error
(clap's, or `set`'s "`nosuch` is not a value") prints the request-error envelope with
code **`usage`** (new request-level code, exit 2). Today `set` reports these as `arg`,
which is also a runtime value code.

### 1.2 Error and warning text (§12.3 everywhere)

Every diagnostic of every command is printed in one layout:

```
<file>:<line>:<col>: <severity>[<code>]: <message>
 <line> | <source line>
 <pad>  | <caret under the span>
  hint: <hint>
  affects: <names>
```

The source line and caret are omitted when there is no position; `hint` and `affects` when
empty. A command-line expression is named `<expr>`. Request-level errors have no position:
`error[path]: …`. §12.3's example is changed to this exact gutter (one space, the line
number, ` | `), which `check` already prints.

```console
$ vinex get c.vx total
c.vx:4:7: error[div-zero]: division by zero
 4 | ltv = price / churn
   |       ^^^^^^^^^^^^^
  affects: total (through ltv)
$ vinex eval "29 USD + 7%"
<expr>:1:1: error[unit-mismatch]: cannot add USD and a dimensionless percent
 1 | 29 USD + 7%
   | ^^^^^^^^^^^
  hint: to increase by 7%, write  29 USD * (1 + 7%)
$ vinex set p.vx nosuch=1
error[usage]: `nosuch` is not a value in p.vx
```

Today `get` prints `total: error[div-zero]: …` / `--> line 4:7` / `| ltv = …` with no file
and no caret, `eval` prints no location, `set` prints `error: …` with no code, and the stale
summary is `warning: 1 stale annotation(s) …`. Changes:

- `get`, `eval -f`, `set` and `inputs` report stale annotations as one
  `warning[stale-annotation]` line located at the first one: `m.vx:5:22:
  warning[stale-annotation]: 3 stale annotations (lines 5, 9, 12)`, hint `run vinex calc
  m.vx`. JSON lists one warning per stale annotation, as `check` does. All `vinex` blocks
  of a Markdown file count, isolated ones included (C32).
- `check`'s stale-annotation warnings get a column (the `# =>`) and the source line.
- `affects:` always names cells (C35): `affects: t[1].b, t[2].b` instead of
  `affects 2 cells` (at most 20, then "and N more").
- Clap's own errors print `error[usage]: <clap's message>` followed by its usage lines.
- `warning: annotations not checked: …` becomes `warning[resource]: …`.

### 1.3 The `convention` warning

`month` is 1/12 of a 365.2425-day year (D5 keeps it). A conversion between a **calendar**
time unit (`month`, `year`, and units declared from them, `unit quarter = 3 months`) and a
**fixed** one (`ms`, `s`, `min`, `h`, `day`, `week`, and units declared from them) warns
`convention`; calendar ↔ calendar (`month` ↔ `year`) and fixed ↔ fixed never warn.

- Every conversion counts: `to`, aligning units for `+`, `-` and comparisons
  (`1 month + 1 day`), the first-unit-wins rule of `*` and `/` (`1 day * 5 USD/month`),
  finance period arguments (`PMT(0.5%/month, 52 weeks, …)`), and functions that combine
  units (`SUM([1 month, 1 day])`).
- Once per formula (value, column formula, cell formula, function body) and unit pair,
  located at the converting expression; a computed column over 100,000 rows warns once.
- Found while evaluating (units flow at runtime): `check` and `calc` report it for
  everything; `get`, `eval`, `set` and `inputs` for what they evaluated to answer (the
  requested values and what they read), not for the whole-file stale check. It never
  changes the exit code.

```console
$ vinex eval "3 months to days"
91.3106 days
<expr>:1:10: warning[convention]: months to days uses 1 month = 30.436875 days (1/12 of a 365.2425-day year)
 1 | 3 months to days
   |          ^^^^^^^
  hint: for calendar months, use EDATE(date, n)
```

The SPEC §13.2 `PMT(6%/year to %/month, 30 years, loan)` and Appendix B carry none (year ↔
month only). Noise check: §6.

### 1.4 Language rules (answers to the audit's M3a spec questions)

| Question (findings) | Rule (recommended) |
|---------------------|--------------------|
| Table operators inside function arguments (A12) | Inside call arguments and `[ … ]` lists, `,` ends a `sort by` or `select` list. `IF(c, t select a, b)` is `IF(c, (t select a), b)`; to select several columns in an argument, parenthesise: `ROWS((t select a, b))`. `ROWS(t sort by a desc, n)` is then `ROWS` with two arguments, an `arg` error. |
| Computed output that starts with `=` (A7) | Already settled by M1a (§9.4: written quoted, `"=100"`). An unquoted `=…` cell is an override, whoever wrote it; no compatibility reading (pre-v1). `check --overrides` lists overrides, so old ones are visible. |
| Which `# =>` is the annotation (A19) | The **last** `# =>` on the line that starts the comment or follows a space or tab. `syntax is "# => value"` has no annotation (a quote precedes it), so `calc` appends one. |
| Optional separator row; header without trailing pipe (A26, A38) | Header, separator and data rows all may omit the closing pipe. A row of only dashes/colons directly after the header is the separator (with none written, a first data row `\| - \|` is taken as one: write `"-"` for a dash value). Rows start at column 0 (an indented `\|` line is `unexpected indentation`). A header needs at least one column. Header and separator rows may carry a row comment, by the data-row rule. |
| Blank lines inside bracketed continuation (A40, A17) | A declaration ends at a blank line, brackets open or not, and at a column-0 line that starts a declaration (`name =`, `table`/`grid`/`fn`/`unit`/`rate`/`import` + name) or a `##` heading. A bracket still open there is `parse` "unclosed `(`" at the bracket. Column-0 closing brackets (`]` alone) still continue. (Decision D7.) |
| Pragma position (A15, A44) | The pragma is the first non-blank line (after a BOM). `# vinex X.Y` with another version is `parse` at 1:1 ("this file is written for vinex 0.2; this vinex reads 0.1"), and nothing else is evaluated or written. `# vinex` followed by text starting with a digit that isn't `N.N` is a malformed pragma (`parse`). A `# vinex 0.1` line later in the leading comment block warns `pragma` ("the version line must come first") and `calc` doesn't insert a second one. |
| User functions shadowing built-ins (A22) | Settled by M2: `duplicate-name`, compared case-insensitively. Calls to a rejected function get its error. |
| `: percent` header alias (A34) | Removed; `percent` is an unknown unit with hint `%`. |
| Small per-unit currency amounts (C11) | §1.5: a fixed-decimal display that leaves fewer than 2 significant digits of a non-zero value shows 3. (D5.) |
| Units with only negative exponents (C15) | Written with negative exponents: `5 s^-1`, JSON `"s^-1"`; never pluralised. It reads back in expressions and data cells. (D3.) |
| Percent display of tiny values; percent hint rules (C28, B-N1) | Display: the C11 rule (`0.001%`, `0.0137%`). Hint: kept by `+`/`-` between percents, `to %`, and by functions that return one of their arguments or a mean of them when every numeric argument is a percent (`SUM`, `MIN`, `MAX`, `AVERAGE`, `MEDIAN`, `ABS`, `ROUND…`, `FIRST`, `LAST`, `XLOOKUP` and `IF` results); dropped otherwise. Written in §8.2 here; per-function characterisation stays B-N1 in M3b. |
| Plurals of custom units (C26) | English regular plural (`box` → `boxes`, `bus` → `buses`, `city` → `cities`, otherwise `+s`), accepted on input and used in display; `unit person (people)` declares an irregular one, `unit dozen (dozen) = 12` an invariant one. (D11.) |
| A list that contains an error (C22) | The list is a value, not an error (`IFERROR(x, 0)` returns the list), but for exit codes and diagnostics a top-level list holding an error counts like a table holding an error cell: exit 1, reported with `names` `["x[2]"]`. Text made from it (`&`, `CONCAT`) is that error. |
| `blank == blank` (B-N5) | A `blank` error, like every comparison with a blank (§9.7 as written), hint `ISBLANK(x)`. (D6.) |
| Date arithmetic with hours, minutes, seconds (C36) | `date ± n` accepts any fixed-length time that is a whole number of days (`24 h`, `86400 s`, `2 weeks`); a fraction of a day is a `type` error ("dates move by whole days"); `month`/`year` keep the `EDATE` hint. (Today's behaviour, now specified.) |

Rules for questions the audit didn't list but the findings need:

| Topic (findings) | Rule |
|------------------|------|
| `t[…]`: index or condition (B-S14) | A bracket is a **condition** when it names a column of the table (resolved as §9.5 step 1), otherwise an **index**. `t[ISBLANK(since)]` is a condition; `t[n]` with a top-level `n` is an index; a condition must be `bool`, an index a whole number, and each error says which it was taken as. |
| Rates (C4, C12, C13) | Declared rates must agree: every loop of rates multiplies to 1 within one part in 10⁹, otherwise a static `rate-conflict` on the rate that closes the loop, naming it. "A direct rate always wins" is removed. A pair declared in both directions is `duplicate-name`; a rate from a currency to itself is `parse`. (D2.) |
| Units in a quantity literal (C9, C16) | After the space, the unit expression continues across `*` and `/` without spaces, and every name in it must be a unit: `100 USD/users` is `unknown-unit` (`users`), hint "to divide by the value `users`, write `100 USD / users`". Repeated dimensions combine left to right, first unit wins: `1 km*m` is `0.001 km^2`. |
| Built-in unit names (C14, C27) | `unit hour` (a built-in name or alias) is `duplicate-name` ("`hour` is a built-in unit (`h`)"). §8.3 lists the full alias set: each word unit's singular, plural and British spelling (`centimetre(s)`, `litre(s)`), and `hr(s)`, `min(s)`, `sec(s)`, `yr(s)`, `kilobyte(s)`… `petabyte(s)`, `kilowatt(s)`, `megawatt(s)`, `kilojoule(s)`, `kilowatt-hour` excluded (not an identifier). |
| Currencies (C24) | ISO 4217 List One as published by SIX on a pinned date (recorded in §8.3), generated into `src/iso4217.rs` by `scripts/iso4217.py`; minor units from the list (`CLF`, `UYW`: 4); codes with no minor unit (`XAU`, `XDR`) display like plain numbers; `XTS` and `XXX` excluded; a code withdrawn by that date is `unknown-unit` with its successor as hint (`ZWL` → `ZWG`, `ANG` → `XCG`). |
| Data cells (A3, A13, A14, A25, A33) | A data cell is a literal, never an expression: `(500)` is text in an untyped column and a `type` error in a typed one (hint "for a negative number write -500"). A cell written with a unit converts into the column's unit and isn't scaled again (`25 bp` in a `%` column is `0.25%`). A `%/month` column takes `4%` as `4%/month`. A `: text` column's cells are text as written (`02134` → `"02134"`). `,` grouping only in the integer part, first group 1–3 digits not starting with `0`. |
| Per mille (A4) | `‰` is a display hint like `%`: a `‰` column scales bare numbers by 1/1000 and shows `5‰`; `to ‰` converts; JSON `display_hint` `"permille"`. |
| Errors and blanks in arguments (B-S4, B-S5) | A built-in given an error in a scalar argument returns the first such error, except the functions that handle errors (`IFERROR`, `IFNA`, `ISERROR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`) and the lazy ones, which see only what they evaluate. Outside Excel mode, a blank scalar argument is a `blank` error except for `ISBLANK`, `??`, `IF`/`IFS`/`SWITCH` branches and `IFERROR`/`IFNA` values (passed through), and aggregates, which skip blanks inside lists and columns. `x to km` on a blank is a `blank` error. Per-function details stay in M3b. |
| Column names (B-N4, N4) | `select` with a column twice is `duplicate-name`. A column name after `.`, `sort by` or `select` on a table whose columns are known statically (§12.1's known shapes) is checked by `check` without evaluating: a static `ref` error ("no column `qtty` in `items`", hint `qty`), also in untaken branches. `ref` becomes "both" in §12.1. |
| Lexical details (A30, A31, A32, A35, A21, A22, A36) | `$` before a digit, a space or the end, and any currency symbol character (Unicode `Sc`: `¥`, `₹`, `₩`…) get "currency symbols are not supported; use ISO codes such as USD". An escape not in §4.4's list (`\q`, `\r`) is `parse`. `_` only between digits (`1_000`); `1_`, `1__2`, `1_.5`, `1._5` are `parse` "invalid number". Unit names may not be contextual keywords (`unit table`); columns and parameters may not be reserved words (`and`, `true`). Table and grid names must be identifiers (`parse` at the name). Parameters need commas. Duplicate units and rates are `duplicate-name` at the name, rates shown as display (`1.08 USD`), hint naming the first line. |
| Annotations (A18, A39, C10) | An annotation belongs on the last line of a declaration; one on another of its lines is stale and `calc` removes it. A literal input (a literal of §4.4, optionally negated, or a list of them) isn't annotated: an annotation on it is stale and `calc` removes it. Constant expressions (`2 * 5 USD`) are annotated. |
| Grids (A41, `A:A`, `1:1`) | A grid line is `REF: value` with one cell reference; columns up to `XFD`, rows up to 1,048,576 (Excel's), otherwise `parse`. `A:A` is column A from row 1 to the grid's last declared row; `1:1` is row 1 from column A to its last declared column; the range-cell limit applies. Grids stay unstable in 0.1. |

### 1.5 Display (§11.2)

| Case | Today | After |
|------|-------|-------|
| `0.0004 USD/kWh` | `0 USD/kWh` | `0.0004 USD/kWh` |
| `0.001%`; `0.000137 to %` | `0%`; `0.01%` | `0.001%`; `0.0137%` |
| `12.345 USD`; `1/3 to %` | `12.35 USD`; `33.33%` | unchanged |
| `1e30`; `2^200` | 31 and 61 digits with grouping | `1e30`; `1.60694e60` |
| `1e-30`; `1/7 * 1e-12` | 31 decimals; `0.000000000000142857` | `1e-30`; `1.42857e-13` |
| `123456789012345` | `123,456,789,012,345` | unchanged (below 10¹⁵) |
| `5 / 1 s` | `5/s` (reads back as text) | `5 s^-1` |
| `0.005 to ‰` | `0.5%` | `5‰` |

- **Small values (D5).** Currencies (minor unit), percent and per mille (2 decimals): when
  rounding leaves fewer than 2 significant digits of a non-zero value whose exact value has
  more, show 3 significant digits instead. Other numbers keep "4 decimals, or 6 significant
  digits when that shows more".
- **Huge and tiny (D4).** A shown number (after scaling for `%`/`‰`) with magnitude at least
  10¹⁵, or non-zero and below 10⁻⁶, is written in scientific form: 6 significant digits,
  trailing zeros trimmed, `e`, the exponent, no grouping (`1.5e20 USD`, `2e-7 USD`,
  `1e-10%`). It reads back as a literal and as a data cell.

### 1.6 CLI

- **`check --overrides`** (§9.4, §14.1; missing today): also lists every per-row override.
  ```console
  $ vinex check examples/pricing.vx --overrides
  examples/pricing.vx:25:50: override: customers[3].mrr = 3000 USD/month (the column formula gives 3,600 USD/month)
  examples/pricing.vx: ok, 1 override(s)
  ```
  JSON: `overrides` (§1.1), `formula` as written, `value` and `column_value` as values.
- **`inputs`** (C21): every input declaration is listed, including those with a static
  error (shown as the error: `b = !parse`); errors and stale annotations are reported; exit 1
  and `"ok": false` when there is an error.
- **`set`** (C31): `--get` takes one name or expression per flag and is repeatable
  (`--get ltv --get payback`), so it can't swallow assignments (D10); it accepts what `get`
  accepts (`customers[1].mrr`, `ltv * 2`). An assignment splits at its first `=` outside
  strings and brackets that isn't part of `==`, `!=`, `<=`, `>=`
  (`t[k == "a=b"].v=5` works). Usage errors are `error[usage]`.

## 2. Findings

Status today was checked by running each audit scenario against `c4db55c`. "Partly": the
remaining part is what this milestone does.

| ID | Today | Resolution | Phase |
|----|-------|------------|------:|
| A3 | open: `2 dozen` in a `dozen` column → 288; `25 bp` in `%` → 0.0025% | data-cell rule (§1.4) | 3 |
| A4 | open: `‰` column reads as `%` | per mille (§1.4) | 3 |
| A7 | partly: M1a writes `"=100"`; an old unquoted `=100` is an override | no reading change; `check --overrides` | 3 |
| A11 | done (M1a): `2026-02-30` is `parse` | regression case kept | — |
| A12 | open | operators in arguments (§1.4) | 2 |
| A13 | open: `02134` → `2,134` | `: text` (§1.4) | 3 |
| A14 | open: `(500)` → `500 USD` | data cells are literals | 3 |
| A15 | open: `# vinex 9.9` accepted; pragma on line 2 duplicated by `calc` | pragma rule | 2 |
| A17 | open: rest of file swallowed, error at `b` | continuation rule (D7) | 2 |
| A18 | open: stale `# =>` on a non-last line or a literal never found | annotation rule | 3 |
| A19 | open: `calc` truncates the comment | marker rule | 3 |
| A21 | open: `table sales-2026` silently unusable | `parse` at the name | 2 |
| A22 | partly (M2: built-in clash and duplicate parameter are `duplicate-name`): `fn g(x y)` and `fn h(true)` accepted; calls to a rejected `f` say "unknown function `F`" | `parse`; calls get the declaration's error | 2 |
| A24 | open: one error per row, at column 1 | one error per cell, at the cell | 3 |
| A25 | open: `holds /month, not ` | message and `4%` rule | 3 |
| A26 | open: header loses its last column | trailing pipe optional | 3 |
| A29 | done: `€` in a multi-line `fn` body at 3:11 | — | — |
| A30 | open: `$5` → "expected a name after `$`" | currency-symbol message | 2 |
| A31 | partly (M1a: raw newlines, `\u{…}`): `\q`, `\r` accepted | `parse` | 2 |
| A32 | open: `1__2` → 12 | `parse` | 2 |
| A33 | open: `1,000.123,456` → 1000.123456 | grouping rule | 3 |
| A34 | open | removed | 3 |
| A35 | partly (operator keywords rejected as units): `unit table`, column `and`, `fn h(true)` accepted | `parse` | 2 |
| A36 | open: `parse` code, `27/25 USD`, caret under `table` | `duplicate-name`, display, caret, first line | 2 |
| A38 | open (b now 0 rows; d now a `parse` error that drops the table) | table rules (§1.4) | 3 |
| A39 | open: `lst = [1, 2]  # => [1, 2]` | not annotated | 3 |
| A40 | open | continuation rule (D7) | 2 |
| A41 | open: `A1:B1: 7` → text `"B1: 7"`; `XFE1` accepted | grid rule | 3 |
| A44 | open (spec says "first line") | pragma rule | 2 |
| B-S4 | partly (M1b: `XLOOKUP(1, nosuch, …)` is `unknown-name`); 7 of 8 bullets open | argument rule | 5 |
| B-S5 | open | blank rule | 5 |
| B-S14 | changed: both cases now `unknown-name`; still decided by syntax | index/condition rule | 3 |
| B-N4 | open | `duplicate-name` | 2 |
| B-N5 | open: `x == x` → `true` for a blank | `blank` error (D6) | 5 |
| C4 | open: `r4.vx` → 5.40 BRL; `r5.vx` `a` converts while `b` conflicts | rate consistency (D2) | 4 |
| C9 | open: `100 USD/users` → 2 USD | `unknown-unit` | 4 |
| C10 | open: `fee = 20 USD  # => 10 USD` never stale | annotation rule | 3 |
| C11 | open | small-value rule (D5) | 5 |
| C12 | partly (M1a: `set --rate "EUR=2 EUR"` refused): reverse pair and self-rate in a file accepted | `duplicate-name`; `parse` | 4 |
| C13 | open: `check` ok on conflicting rates | static check | 4 |
| C14 | open: `unit hour` accepted | `duplicate-name` | 4 |
| C15 | open: `5/s`, `"unit":"/s"` | `s^-1` (D3) | 1 |
| C16 | open: `1 km*m`; `SQRT(4 km*m)` fails | combine in literals | 4 |
| C17 | done (M1a, §14.1 rule 3): `seats=5+1` writes `= 5+1` | — | — |
| C21 | open: exit 0, `"ok": true`, broken inputs dropped | `inputs` (§1.6) | 1 |
| C22 | open: `[1, !div-zero]`, exit 0 | list rule | 5 |
| C24 | open: `VED`, `ZWG`, `XCG`, `CLF` unknown; `ZWL`, `ANG` accepted | ISO table | 4 |
| C26 | open: `3 boxs` | plural rule (D11) | 4 |
| C27 | open: `centimetres`, `hrs`… unknown | alias set | 4 |
| C28 | open: `0.001%` → `0%` | small-value rule; §8.2 hint rule | 5 |
| C29 | done (M1a): out-of-range dates are `domain` | — | — |
| C30 | open: `2 hrs` → "`ARS`, `hr`, `BRL`" | case-aware ranking: currencies only for upper-case input, at most 3 | 4 |
| C31 | open (the `-x` needing `--` is clap's convention: rejected) | `set` parsing (§1.6, D10) | 2 |
| C32 | open | all blocks (§1.2) | 1 |
| C33 | open: `parse`, `11/10 USD`; hint `rate EUR = 1.08 JPY` | `duplicate-name`, display; hint `rate EUR = n JPY` | 4 |
| C34 | open: `"warnings":[]` beside `changes` | JSON warnings | 1 |
| C35 | open: `affects 2 cells` | names cells | 1 |
| C36 | open (spec says days/weeks) | whole-days rule | 4 |
| N4 | open: `IF(false, SUM(items.qtty), 1)` passes `check` | static `ref` | 2 |

**Totals:** 59 owned — **4 done** (A11, A29, C17, C29), **6 partly done** (A7, A22, A31, A35,
B-S4, C12), **49 open**; none deferred. One sub-item is rejected (C31's `-x` needing `--`,
clap's standard convention). B-N1's per-function implementation stays in M3b, as the audit
mapped it; M3a only writes its rule.

## 3. Spec changes

| Section | Change |
|---------|--------|
| §4.1 | Pragma: first non-blank line; unsupported and malformed versions are `parse`, file not evaluated or written; a misplaced pragma warns |
| §4.3 | Unit names: no contextual keywords (enforced); columns and parameters: no reserved words |
| §4.4 | Any escape not listed is `parse`; `_` only between digits; currency-symbol message covers `$` and `Sc` characters |
| §4.5 | Continuation ends at a blank line or a column-0 declaration or heading; unclosed-bracket error |
| §6.2, App. A `fn_decl` | Parameters separated by commas, no reserved words; calls to a rejected function get its error |
| §6.3, App. A `unit_decl` | Duplicate unit/rate codes; built-in names; reverse pairs; self-rates; `unit name (plural)` |
| §7.4 | Index vs condition rule |
| §8.2 | Percent hint rule; `‰` display hint and `to ‰` |
| §8.3 | Unit literals: only units, repeated dimensions combined; full alias list; ISO 4217 source and date; `convention` warning |
| §8.4 | Date ± any fixed-length whole number of days |
| §8.5 | Rates must agree (loops multiply to 1 within 10⁻⁹), static; "a direct rate always wins" removed |
| §9.1, App. A `header_row`, `data_row` | Trailing pipe optional everywhere; separator rule; rows at column 0; ≥ 1 column; row comments on header and separator |
| §9.2, §9.3 | `‰` columns; `4%` in `%/month`; `: text`; literals only; grouping rule; scale units converted once |
| §9.6, App. A `args` | `,` ends `sort by`/`select` in arguments; `select` columns unique |
| §9.7 | Blank rule for comparisons (incl. `==`), conversions and built-in arguments |
| §10.1 | Grid line rule; `A:A`, `1:1` bounds |
| §11.1 | Annotation marker; annotations only on the last line; literal inputs (incl. lists) not annotated, their annotations stale; every Markdown block checked; warning code `stale-annotation` (was written `stale-annotations`) |
| §11.2 | Small-value rule; scientific form beyond 10¹⁵ / below 10⁻⁶; reciprocal units; `‰` |
| §12.1 | Request-level `usage`; `ref` static for known columns; `rate-conflict` static at declarations; warnings `convention`, `stale-annotation`, `resource` (annotations not checked) |
| §12.2 | Errors in arguments propagate; `cause` |
| §12.3 | The exact layout of §1.2 for every command; `<expr>`; `affects` with `(through …)` |
| §14.1 | `check --overrides` output; `inputs` errors; `set --get` one per flag, target splitting |
| §14.3 | Rewritten as schema v1 (§1.1), linking `schema/v1.json`; evolution rule |
| §14.4 | A top-level list holding an error counts as an error; `inputs` exits 1 on errors |
| §17.2 | `month` as 1/12 year: resolved (kept, with the `convention` warning) |

### Breaking changes

**JSON** (every consumer must update; M5 builds on the new shape):
1. `"schema": 1` in every output; `errors` and `warnings` in every output (`set` and
   `inputs` had none).
2. Diagnostics: `name` (comma-separated string) → `names` (array); new `severity`, `cause`,
   `cause_omitted`; `file`/`line`/`col` always present (`get`, `eval` and `set` errors had
   none).
3. `get`'s `warnings` were strings; now diagnostics, one per stale annotation.
4. Error values: `code`/`message`/`hint` at the top of the value → `"error": { diagnostic }`.
5. `check`/`calc`: diagnostics move from each `files[]` entry to the top-level `errors` and
   `warnings` (each has `file`); entries gain `ok`; stale annotations appear in `warnings`.
6. `unit`: `"/s"` → `"s^-1"`, `"/month"` (percent per month) → `"month^-1"`.
7. `display_hint` may be `"permille"`.
8. Number `value`: scientific notation outside 10⁻⁶ … 10³⁴, never zero-padded.
9. `truncated` always present on lists, rows and tables.
10. `set` usage errors: code `arg` → `usage`; clap errors are JSON with `--json`.
11. `inputs`: `"ok": false` and exit 1 when there are errors; broken inputs listed.
12. `display` strings follow the new display rules (§1.5).

**Text output:** `get`, `eval`, `set` and `inputs` errors in the §12.3 layout; `affects`
names cells; `set --get a b` no longer reads `b` as a second name.

**Language:** `100 USD/users` (a value name in a unit) is an error; `1 km*m` is
`0.001 km^2`; inconsistent rates and reverse pairs are errors; `blank == blank` is an error;
a blank line ends a bracketed declaration; unknown escapes and loose `_` are errors;
`: percent` removed; `(500)` in a typed column is an error; unknown pragma versions refused;
`unit hour` refused; custom-unit plurals change (`3 boxes`).

## 4. Non-goals

- Per-function Excel semantics (M3b): characterisation tests, `XLOOKUP` length check, the
  percent hint per function (B-N1), messages B-N2/B-N3. M3a sets the general argument,
  blank and hint rules; M3b tests each function against them.
- Precision (M8): `exact` for `4^0.5`, the 1,000-digit bound (C25), 34-digit irrationals.
- Grid stabilisation (0.2): grids and Excel mode stay unstable; cell look-alikes deferred.
- Message and hint wording stability (roadmap §2), localisation, configurable display
  (`--precision`/`--exact`: M8), editor spans (`end_line`/`end_col`) in diagnostics — can be
  added later under D12.
- Silencing the `convention` warning per declaration.
- Accounting notation `(500)` as a negative number.

## 5. Unknowns

| Unknown | Resolution |
|---------|------------|
| A JSON Schema validator for the tests | Phase 1 POC: `jsonschema` (with `default-features = false`) vs `boon`, as a **dev-dependency** only (nothing ships): build time, dependency count, 2020-12 support. Fallback: a ~200-line validator in `tests/common` for the keywords the schema uses. (D8) |
| Cost of `cause` chains | Phase 1 POC: a shared list (one node per value the error passes through, O(1) each; output O(20)). Measured on a 100,000-row `prev()` chain whose row 1 is an error, and on 50,000 values reading one error: time and peak memory within 1.1× of the pre-phase build |
| ISO 4217 data | Phase 4: SIX List One (and List Three for successors) at a pinned publication date, fetched by `scripts/iso4217.py` at development time only; the generated table is checked in (no network in evaluation, §14.6) |
| Static rate consistency cost | Phase 4: spanning tree per connected component, one check per non-tree rate, exact rationals; timed on 300 currencies and 10,000 rates |
| Attributing `convention` in columns and function bodies | Phase 4: once per formula and unit pair, test on a 100,000-row column |
| Clap errors as JSON | Phase 1: look for `--json` in the raw arguments before clap parses them |
| Existing tests pinning old JSON and text | Updated in the phase that changes the output; each phase's differential run lists every changed output (§8) |

## 6. POC results

**Findings verification.** Every scenario of the 59 items run against `c4db55c` (results
in §2). Besides the audit's text: `check --overrides` doesn't exist; `get` reports no
warnings other than stale annotations; `check`'s cell errors still point at column 1.

**Today's JSON, by command** (the input to §1.1): `eval` → `{errors, ok, value}`; `get` →
`{errors, ok, values, warnings: [string]}`; `set` → `{ok, values: {v: {value, was}},
written}` with no `errors`, usage errors `{errors: [{code: "arg", message}], ok}`; `check` /
`calc` → `{files: [{changes, errors, file, warnings, written}], ok}`; `inputs` →
`{inputs, ok: true}` with errors only on stderr; `path` and `resource` errors carry
`file/line/col/name`, value errors don't; clap errors are text even with `--json`.

**`convention` noise check** (lesson from M1b). A scratch build logged every conversion
between `month`/`year`-based and fixed-length time units, run over SPEC.md, README.md,
`examples/` and the whole fuzz corpus (53,817 runnable files across the `calc`, `document`,
`eval`, `expr`, `lexer` and `markdown` corpora): **0 hits** in SPEC, README and examples
(the §13.2 `PMT` example and Appendix B convert only year ↔ month); **4 corpus files**, all
mutated fragments (`month → h`, `month → s`). `3 months to days` and
`1 day * 5 USD/month` hit; `1 year to months` doesn't.

**C9 noise check.** The same method logged every quantity literal whose unit continued
`/name` or `*name` with a name that isn't a unit: **0 hits** in SPEC, README and examples;
106 in 101 corpus files, all mutated typos (`USD/mononth`, `USD/mo`) that today silently
divide by an unknown value.

## 7. E2E acceptance test

`tests/contract.rs`, written in full in phase 1 with a `PENDING` list. Files are given
inline (each starts with `# vinex 0.1` unless the case is about the pragma).

| # | Ph | Input | Expected |
|---|---:|-------|----------|
| 1 | 1 | every `--json` run in every test file | validates against `schema/v1.json` (`tests/common`) |
| 2 | 1 | `eval "1 + 1" --json` | exactly the §1.1 object (any key order), exit 0 |
| 3 | 1 | `c.vx` (§1.1); `get c.vx total` | exit 1; stderr exactly the §1.2 block |
| 4 | 1 | `get c.vx total --json` | the §1.1 object: `names` `["total"]`, `cause` `[ltv at 4:7]`, `values.total.error` the same |
| 5 | 1 | `eval "29 USD + 7%"` (and `--json`) | `<expr>:1:1: error[unit-mismatch]` with source, caret, hint; JSON `file` null, `line` 1, `col` 1 |
| 6 | 1 | `set p.vx nosuch=1 --json`; `check --bogus x.vx --json` | exit 2; `errors[0].code` `usage`; text `error[usage]: …` |
| 7 | 1 | `in.vx`: `a = 1 / 0`, `b = = 2`, `c = 3 foo`; `inputs` | exit 1; lists `a = !div-zero`, `b = !parse`, `c = !unknown-unit`; JSON `ok` false, 3 errors, 3 inputs |
| 8 | 1 | `x = 1 + 1  # => 3`; `check --json` | `warnings[0]`: `stale-annotation` at 2:12; `files[0].changes` `[{line 2, old "3", new "2"}]` |
| 9 | 1 | `.md` with a stale annotation in a `vinex isolated` block; `get st.md a` | `warning[stale-annotation]` naming that line; exit 0 |
| 10 | 1 | `t` with `b = 1 / a` and rows `0`, `0`; `check` | `affects: t[1].b, t[2].b` |
| 11 | 1 | `eval "5 / 1 s"`; `eval "4%/month" --json`; data cell `5 s^-1` | `5 s^-1`; `unit` `"month^-1"`; the cell reads back as `5 s^-1` |
| 12 | 1 | 100,000-row `run = prev(run) ?? 0 + 1 / a` with `a` 0 in row 1 and 1 elsewhere; `get t[-1].run --json` | 20 `cause` frames, `cause_omitted` 99,979; time and memory ≤ 1.1× pre-phase |
| 13 | 2 | A12's file | `y`: `error[arg]` "ROWS takes 1 argument(s), got 2" at 7:5; `z`: a table with columns `["a"]` |
| 14 | 2 | `a = SUM(1, 2` / blank / `b = 10` / `c = b * 2` | `check`: exactly one error, `parse` "unclosed `(`" at 2:8; `get c` → `20` |
| 15 | 2 | `x = (1 +` / blank / `    2)` | `parse` "unclosed `(`" at 2:5 |
| 16 | 2 | `eval '$5'`, `'5 $'`, `'¥5'` | `parse` at the symbol, "currency symbols are not supported; use ISO codes such as USD" |
| 17 | 2 | `eval '"a\qb"'`; `1__2`; `1_`; `1._5` | `parse` at 1:3 "unknown escape"; `parse` "invalid number" ×3 |
| 18 | 2 | `unit table`; a column `and`; `fn h(true) = 1`; `fn g(x y) = x` | `parse` at the word each |
| 19 | 2 | `# vinex 0.2` / `x = 1` | `check` exit 1, `parse` at 1:1; `calc` leaves the file byte-identical |
| 20 | 2 | `# My model` / `# vinex 0.1` / `x = 1`; and two blank lines then `# vinex 0.1` | `warning[pragma]` at 2:1, `calc` inserts nothing; the second: no warning |
| 21 | 2 | `table sales-2026` / `\| a \|` / `\| 1 \|` | `parse` at 2:7 |
| 22 | 2 | `unit dozen = 12` / `unit dozen = 13`; `rate EUR = 1.08 USD` twice | `duplicate-name` at 3:6, hint naming line 2; message shows `1.08 USD` |
| 23 | 2 | `x = t select plan, plan` | `duplicate-name` at the second `plan` |
| 24 | 2 | `items` (`name`, `qty`); `a = IF(false, SUM(items.qtty), 1)` (and `sort by`, `select`) | `check` exit 1, static `ref` at the column, hint `qty`; `get a` → `1` |
| 25 | 2 | `examples/pricing.vx`: `set --get ltv churn=3%/month`; `set churn=3%/month --get 'ltv * 2'`; `set f.vx 't[k == "a=b"].v=5'` | `ltv = 966.67 USD    (was 725 USD)`; `ltv * 2 = 1,933.33 USD    (was 1,450 USD)`; the cell is set |
| 26 | 2 | `fn f(a a) = a` / `r = f(1, 2)` | `r` is the `duplicate-name` error; no "unknown function" |
| 27 | 3 | A3's table | `t[1].qty` `24`, `t[1].spread` `0.0025`, `t[1].r` `0.25%`; `check` ok |
| 28 | 3 | `pm: ‰` column with `5`; `eval "0.005 to ‰" --json` | `5‰`, `t[1].pm == 0.005` `true`; `display_hint` `"permille"` |
| 29 | 3 | `zip: text` with `02134`, `true` | `"02134"`, `"true"` |
| 30 | 3 | `amt: USD` with `(500)`; untyped with `(500)` | `type` at the cell, hint "-500"; `"(500)"` |
| 31 | 3 | A24's table | two errors: `type` at 5:3 and `type` at 5:16 |
| 32 | 3 | `churn: %/month` with `4%`, `5 EUR` | `4%/month`; "column `churn` holds %/month values, found EUR" |
| 33 | 3 | `\| a \| b` / `\| 1 \| 2` | two columns; `u[1].b` → `2` |
| 34 | 3 | cells `1,000.123,456`, `0,001` untyped | text both |
| 35 | 3 | `\| p: percent \|`; an indented row; a `\|` alone header; a header with `# note` | `unknown-unit` hint `%`; `parse` "unexpected indentation"; `parse` "a table needs at least one column"; ok |
| 36 | 3 | `lst = [1, 2]`; `calc` | the line unchanged |
| 37 | 3 | `x = 1 +  # => 99` / `    2` / `lit = 5  # => 4` | `check` 2 stale warnings (lines 2, 4); `calc` → `x = 1 +` / `    2  # => 3` / `lit = 5`; second `calc` and `calc --check` change nothing |
| 38 | 3 | `x = 1 + 1  # TODO: syntax is "# => value" here`; `calc` | the line gains `  # => 2` at its end, comment intact |
| 39 | 3 | `t` with `b = a * 2`, row 1 `= 5`; `check --overrides` (and `--json`) | one override `t[1].b`, formula `5`, `column_value` `2`, exit 0 |
| 40 | 3 | `t[ISBLANK(since)].plan`; `t[n].plan` with top-level `n = 2` | the row with a blank `since`; row 2 |
| 41 | 3 | grid `A1: 1`, `A2: 2`, `B1: 3`, `C1: = SUM(A:A)`, `C2: = SUM(1:1)`; `  A1:B1: 7`; `XFE1: 5` | `C1` `3`, `C2` `7` (A1 + B1 + C1); `parse` ×2 |
| 42 | 4 | `r4.vx` (C4) | `check` exit 1, static `rate-conflict` at line 6 naming the loop; `get r4.vx a` → `!rate-conflict` |
| 43 | 4 | `rate EUR = 1.08 USD` / `rate USD = 0.5 EUR`; `rate EUR = 1.08 EUR` | `duplicate-name` at 3:6; `parse` |
| 44 | 4 | `users = 50` / `per_user = 100 USD/users` | `unknown-unit` at 3:20, hint "write `100 USD / users`" |
| 45 | 4 | `unit hour` | `duplicate-name` "`hour` is a built-in unit (`h`)" |
| 46 | 4 | `1 km*m`; `SQRT(4 km*m)` | `0.001 km^2`; `0.0632456 km` |
| 47 | 4 | `1 VED`; `1 ZWL`; `1.23456 CLF`; `2 XAU` | `1 VED`; `unknown-unit` hint `ZWG`; `1.2346 CLF`; `2 XAU` |
| 48 | 4 | `unit box`, `3 box * 1`; `unit person (people)`, `2 person * 1` | `3 boxes`; `2 people` |
| 49 | 4 | `2 centimetres to m`; `2 hrs to min`; `1 kilobyte to B` | `0.02 m`; `120 min`; `1,000 B` |
| 50 | 4 | `3 foo`; `3 usd` | hint "did you mean `foot`?"; hint `USD` only |
| 51 | 4 | `1 EUR to JPY` with no rate | hint "declare how many JPY one EUR is worth: `rate EUR = n JPY`" |
| 52 | 4 | `2026-01-01 + 24 h`; `+ 36 h` | `2026-01-02`; `type`, "dates move by whole days" |
| 53 | 4 | `eval "3 months to days" --json`; `eval "1 year to months"`; SPEC §13.2 `PMT`; a 100,000-row column `d = m to days` | one `convention` warning at 1:10, value `91.3106 days`; none; none; exactly one warning |
| 54 | 5 | `0.0004 USD/kWh`; `0.001%`; `0.000137 to %`; `12.345 USD`; `1/3 to %` | `0.0004 USD/kWh`; `0.001%`; `0.0137%`; `12.35 USD`; `33.33%` |
| 55 | 5 | `1e30`; `2^200` (and `--json`); `1e-30`; `123456789012345`; `1e15 USD` | `1e30`; `1.60694e60`, `value` `"1.606938044258990275541962092341163e60"`; `1e-30`; `123,456,789,012,345`; `1e15 USD` |
| 56 | 5 | `XLOOKUP(1/0, [1,2], [3,4])`; `SWITCH(1, 1/0, "x", "y")`; `TEXT(1/0, "0.00")`; `"a" & [1, 1/0]`; `"a" & t`; `XLOOKUP(5, [1 USD, 5 USD], [3, 4])` | `div-zero` ×4; `type`; `unit-mismatch` |
| 57 | 5 | blank `x`: `CONCAT("a", x)`, `LEN(x)`, `x to km`, `SWITCH(x, 1, "a", "b")`, `x == blank` | `blank` ×5 (the last with hint `ISBLANK(x)`) |
| 58 | 5 | `x = [1, 1/0]`; `check --json` | exit 1, `div-zero` with `names` `["x[2]"]`; `IFERROR(x, 0)` is the list |
| 59 | all | SPEC.md, README.md, `examples/` | `calc --check` passes; no diagnostic other than those the phase lists |

## 8. Phases

Every phase: strict TDD; SPEC updated in the same phase; the cases it delivers leave
`PENDING`. **Each phase review includes a differential run** — the pre-phase and phase
builds over SPEC, README, `examples/` and the fuzz corpora (`check --json`, `get` of every
top-level name, `calc` to stdout) — and every difference must belong to a class the phase
lists. **Each phase times its adversarial shapes** (debug sizes in tests, release sizes
reported by the implementer) against the pre-phase build.

### Phase 1 — The output contract

Schema v1 everywhere (§1.1): envelope, diagnostics with `names` and `cause`, nested error
values, number `value` notation, `unit` as unit expressions with `s^-1` display (C15),
`truncated`; `schema/v1.json`; `tests/common` validating every `--json` run; §12.3 text for
every command, `<expr>`, `affects` with cells (C35), `(through …)`; `usage` code and clap
errors as JSON; `inputs` (C21); stale annotations as warnings everywhere and in every
Markdown block (C32, C34); `tests/contract.rs` with every case in `PENDING`; POCs (validator,
`cause` cost). SPEC §12.3, §14.3, §14.4, §11.1 (stale), §12.1 (`usage`).
Acceptance: cases 1–12, 59.
Shapes to time: case 12; `get t --json` on a 100,000-row table with an error in every cell;
`check --json` on 100,000 declarations each reading one error; `eval` of a 10,000,000-item
list `--json`.

### Phase 2 — Lexing, parsing and declarations

A12 (arguments), A15/A44 (pragma), A17/A40 (continuation), A21, A22, A30, A31, A32, A35,
A36, B-N4, N4 (static `ref` on known shapes), C31 (`set` parsing, `--get`). SPEC §4.1, §4.3,
§4.4, §4.5, §6.2, §6.3 (duplicates), §9.6, §12.1 (`ref` static), §14.1, Appendix A.
Acceptance: cases 13–26.
Shapes to time: an unclosed `(` on line 2 of a 10 MB file (one error, linear);
100,000 declarations; 100,000 `items.col` references to known and unknown columns.

### Phase 3 — Tables, grids and annotations

A3, A4 (columns, display hint, `to ‰`), A7 (`check --overrides`), A13, A14, A24, A25, A26,
A33, A34, A38, A39, A41, `A:A`/`1:1`, B-S14, A18, A19, C10. SPEC §7.4, §8.2 (`‰`), §9.1–9.4,
§10.1, §11.1, §14.1, Appendix A. Acceptance: cases 27–41.
Shapes to time: a 100,000-row table with typed columns (`USD`, `%`, `bp`, `text`, `date`)
and an error in every cell (one diagnostic per cell, linear); `check --overrides` with
100,000 overrides; 100,000 stale annotations on multi-line declarations; `SUM(A:A)` over a
1,000,000-cell grid column.

### Phase 4 — Units, rates and the `convention` warning

C4, C12, C13 (static rate consistency), C9, C14, C16, C24 (ISO table and script), C26, C27,
C30, C33, C36, `convention`. SPEC §6.3, §8.3, §8.4, §8.5, §12.1, §17.2, Appendix A
`unit_decl`. Acceptance: cases 42–53.
Shapes to time: 300 currencies with 10,000 rates (consistent, and with one conflict at the
end); a 100,000-row computed column converting months to days in every row (one warning);
a 100,000-row `SUM` over mixed `month`/`day` quantities.
Noise check repeated on the implementation: `convention` and the C9 rule over SPEC, README,
examples and the corpora, hit lists in the phase report.

### Phase 5 — Values, blanks, errors and display

B-S4, B-S5, B-N5, C22, C11, C28 (display; §8.2 hint rule text), compact magnitudes (§1.5),
`calc` writing them. SPEC §8.2, §9.7, §11.2, §12.2, §14.4. Acceptance: cases 54–58, and 59
for the whole milestone.
Shapes to time: displaying 50,000 values near 10^±10000 (no 10,000-digit formatting);
`"a" & list` over a 10,000,000-item list with an error at the end; `SUM` over a
1,000,000-row column with a blank in every row.

## 9. Decisions for the human

### Real choices (each with a recommendation)

| # | Decision | Recommendation |
|---|----------|----------------|
| D1 | Where an error is located when it is reported for another value | **Where it started** (the place to fix), with `cause` listing the values it passed through; not at the requested value |
| D2 | Rates that disagree | **Every loop of rates must agree** (static `rate-conflict`); drop "a direct rate always wins", which lets `x to BRL` and `(x to USD) to BRL` differ in one file |
| D3 | Units with only negative exponents | **`5 s^-1`** (reads back with today's grammar), rather than extending the grammar to read `5/s` |
| D4 | Huge and tiny numbers | **Scientific form at 10¹⁵ and above and below 10⁻⁶**, 6 significant digits (`1.60694e60`); the JSON `value` keeps 34 digits |
| D5 | Small amounts in currency and percent | **3 significant digits when rounding leaves fewer than 2** (`0.0004 USD/kWh`, `0.0137%`); `12.35 USD` and `33.33%` unchanged |
| D6 | `blank == blank` | **A `blank` error**, as §9.7 says (use `ISBLANK`), rather than `true` |
| D7 | Blank lines inside an open bracket | **End the declaration** (unclosed-bracket error), so one missing `)` can't swallow the file |
| D8 | Validating the JSON Schema in tests | **A test-only dev-dependency** (`jsonschema` or `boon`, chosen by the phase 1 POC); fallback a small in-repo validator |
| D9 | `check`/`calc` diagnostics | **At the top level** (each with `file`), like every other command; file entries keep status and changes |
| D10 | `set --get` | **One value per flag, repeatable** (`--get a --get b`), so it can't swallow assignments |
| D11 | Custom-unit plurals | **English regular plural** (`boxes`), with `unit person (people)` for irregular ones |
| D12 | Schema evolution | **Additive changes stay `schema: 1`** (new fields, new codes; consumers ignore unknown fields); removals and renames need `schema: 2` |

### Straightforward fixes (done as described unless you object)

- §1.4's remaining rules: operators in arguments (A12), annotation marker (A19), table
  edge cases (A26, A38), pragma (A15, A44), `: percent` removed (A34), list errors count
  for exit codes (C22), date ± whole days (C36), index vs condition (B-S14), data-cell
  literals (A3, A13, A14, A25, A33), per mille (A4), argument and blank rules (B-S4, B-S5),
  column checks (B-N4, N4), lexical rules (A21, A22, A30–A32, A35, A36), annotations
  (A18, A39, C10), grids (A41, `A:A`, `1:1`), unit literals (C9, C16), built-in unit names
  and aliases (C14, C27), ISO 4217 from SIX List One (C24), hints (C30, C33).
- Output: §12.3 layout everywhere, `usage` code, `inputs` errors and exit code,
  stale-annotation warnings everywhere, `check --overrides`.
- The `convention` warning exactly as roadmap §6 and D5 define it.
