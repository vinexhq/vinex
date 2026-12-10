# M3a — Correct language core and JSON contract

- **Status:** signed off 2026-12-10 (draft 3, after two adversarial review rounds in
  `reviews/m3a-language-core/design.md`), with decisions D1–D13 as recommended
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
  error text identical to §12.3 everywhere; the `convention` warning (roadmap D5); compact
  display of huge and tiny magnitudes; `check --overrides`; `A:A` and `1:1` ranges; `inputs`
  reports errors and stale annotations; a current ISO 4217 table
- **Verified against:** `c4db55c` (this branch's base), debug build, 2026-12-10
- **Decision numbering:** `D1`–`D13` are this design's (§9); the roadmap's are written
  "roadmap D5" etc.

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
| `ok` | yes | `true` exactly when `errors` is empty, which is exactly when the exit code is 0 or 3. It means "no errors", not "up to date": `calc --check` with stale annotations exits 3 with `ok` true; staleness shows as `stale-annotation` warnings and non-empty `files[].changes` |
| `errors` | yes | diagnostics (below) that set the exit code to 1 or 2 — see "which errors" |
| `warnings` | yes | diagnostics |
| `value` | `eval` | the value |
| `values` | `get`, `set` | `get`: `{ request: Value }`; `set`: `{ request: {"value": Value, "was": Value} }` — keys are the names or expressions exactly as given |
| `written` | `set` | whether a file was written |
| `files` | `check`, `calc` | `[{"file", "ok", "written", "changes"}]`, one per file argument; `changes` is `[{"line", "old", "new"}]` (what `calc` writes or would write) |
| `overrides` | `check --overrides` | `[{"name", "file", "line", "col", "formula", "value", "column_value"}]` (§1.6) |
| `inputs` | `inputs` | `[{"name", "file", "line", "col", "section", "description", "value"}]` |
| `content`, `stdout` | `calc -`, `set - --write` | the document, and `true` (as today; for `calc` in the file's entry) |

When a request-level error stops a command before it produces its result, the
command-specific fields are absent (`check` and `calc` still give each file its `files`
entry). Exit codes don't change (§14.4).

**Which errors** (S4). `check` and `calc`: one diagnostic per origin, for every static error
and every value, cell or list item that is an error, with every affected name in `names`.
`get`, `eval` and `set`: one diagnostic per requested value that is an error, or that is a
table, row or list holding one (one per erroring cell or item) — the exact set §14.4 already
uses for the exit code — plus request-level errors. Static errors elsewhere in the file are
not reported by `get` (only `check` sees the whole file); a static error **in** a requested
value is its value. `inputs`: one per input whose value is an error, plus every static error
(it reports on the whole file).

**Diagnostic** — one shape for every error and warning in `errors` and `warnings`:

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
  "cause": [{ "kind": "value", "name": "ltv", "file": "c.vx", "line": 4, "col": 7 }],
  "cause_omitted": 0
}
```

- `severity`: `"error"` or `"warning"`. `code`: §12.1.
- `file`, `line`, `col`: where the problem **started** — the place to fix it (D1). `line`
  and `col` are 1-based; `col` counts Unicode scalar values (as today).
  - `file` is the path as given (exact) whenever the problem is about a file, including
    `path`, `resource` and the 50 MB `limit` (B1). It is `null` only for `usage`,
    `internal` and command-line expressions.
  - `line`/`col` are `null` when there is no position: `path`, `resource`, `internal`,
    `usage`, `annotations-unchecked`. The 50 MB `limit` is at line 1, col `null`.
  - A command-line expression (`eval`, `get`/`set --get` expressions, `set` values): `file`
    `null`, `line`/`col` within the expression text (a multi-line argument counts its lines).
- `names`: what the diagnostic is reported for — declarations, cells (`t[2].b`) and list
  items (`x[2]`, `l[2][2]` at any depth up to the shown depth); for a command-line
  expression, the expression as written. In `check`/`calc`, every value whose formula holds
  the problem or whose value is that error (complete; today's comma-separated `name`). `[]`
  when nothing names it.
- `cause` (D1): how the error reached `names[0]` — from the nearest to the one where it
  started, the values and cells it was read through and the user-function calls it came
  back from. Each frame is `{"kind", "name", "file", "line", "col"}`:
  - `"value"`: located where its formula starts;
  - `"cell"`: located at the cell (its row's line and the cell's column, as A24 locates cell
    errors), named `t[2].b`;
  - `"call"`: a call to a user function, named by the function, located at the call site
    (`fn f(x) = 1 / x`, `y = f(0)`: `get y` → `cause` `[{"kind": "call", "name": "f",
    "line": 2, "col": 5}]`; the diagnostic itself is in `f`'s body).

  `[]` when it started in `names[0]`'s own formula, outside any call; always `[]` in
  `check`/`calc` (one diagnostic per origin, every affected name in `names`). At most 20
  frames: the 10 nearest `names[0]` and the 10 nearest the origin; `cause_omitted` counts
  those left out between them (`0` otherwise).
- Text fields (`message`, `hint`) escape control and invisible characters as `\u{…}`;
  `file` and `names` are exact (§14.3 today, unchanged).

**Value** — every value has `type` and `display`:

| `type` | Other fields |
|--------|--------------|
| `number` | `value` (decimal string, below), `fraction` (`"n/d"` or `null`, below), `unit` (a unit expression, or `null`), `display_hint` (`"percent"`, `"permille"` or `null`), `exact` |
| `text` | `value` (exact text) |
| `bool` | `value` (`true`/`false`) |
| `date` | `value` (`"YYYY-MM-DD"`) |
| `blank` | `value` (`null`) |
| `error` | `error`: `{"code", "message", "hint", "file", "line", "col"}` — where it started; no `severity`, `names` or `cause` (S2: those are in the envelope's `errors`, once per reported value) |
| `list` | `items` (values), `truncated` |
| `row` | `columns`, `values`, `truncated` |
| `table` | `columns`, `rows` (arrays of values), `truncated` |
| `grid` | — |

- `value` of a number, canonical: at most 34 significant digits, no trailing fractional
  zeros, no `-0`; plain notation when the decimal exponent is from −6 to 33 (`"0.000001"`,
  `"725"`, `"0.04"`), otherwise scientific with a mantissa in [1, 10)
  (`"1.606938044258990275541962092341163e60"` for `2^200`, today a 61-digit zero-padded
  string; `"1e-30"`). Regex in the schema: `^-?(0|[1-9][0-9]*)(\.[0-9]*[1-9])?$` or
  `^-?[1-9](\.[0-9]*[1-9])?e-?[1-9][0-9]*$`.
- `fraction` is authoritative when present: `"n/d"` in lowest terms when the value is exact
  and its numerator and denominator each have at most 1,000 digits (§8.1's exactness
  bound); otherwise `null`, `exact` unchanged (S18: `1e5000` is exact as written, its
  `value` `"1e5000"` is exact too, but its fraction would be 5,001 characters).
- `unit` is a valid `unit_expr` (Appendix A): `5 / 1 s` → `"s^-1"` (today `"/s"`),
  `4%/month` → `"month^-1"` with `display_hint` `"percent"` (today `"/month"`). Names are
  canonical (`"day"`, not `"days"`); the order of factors is the order the unit was built
  in, so equal units may be written differently (`"km*h"`, `"h*km"`). When `exact` is true
  and `fraction` is `"n/d"`, `(n/d) * 1 <unit>` reads back as the same value (a unit binds
  to the literal before it, so `1/3 s^-1` would not); `value` may be rounded.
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
              "cause": [{"kind": "value", "name": "ltv", "file": "c.vx", "line": 4, "col": 7}],
              "cause_omitted": 0}],
  "values": {"total": {"type": "error", "display": "!div-zero",
                       "error": {"code": "div-zero", "message": "division by zero",
                                 "hint": null, "file": "c.vx", "line": 4, "col": 7}}}
}
```

`get c.vx ltv total` gives two diagnostics (one per requested value): `ltv` with `cause`
`[]`, `total` with `cause` `[ltv]`.

**Schema file.** `schema/v1.json` (JSON Schema 2020-12): `$defs` for the envelope of each
command (`eval`, `get`, `set`, `check`, `calc`, `inputs`, and the request-error envelope),
`Diagnostic`, `Frame`, `ErrorRef`, `Value` (one branch per `type`), `FileReport`, `Change`,
`Override`, `Input`. SPEC §14.3 is rewritten from it and links to it.

- **Published schema is open** (B2): objects allow properties it doesn't list, and the
  `code`, `type`, `display_hint` and frame `kind` values are documented as open sets.
  Clients must ignore fields they don't know, and treat an unknown `type` as display-only
  (show `display`) and an unknown `code` by its `severity`. So a 0.2 that adds a field or
  a value doesn't break a client validating 0.1 output with this schema. The catch-all
  branch for an unknown `type` (and frame `kind`) requires a value **not** in the known
  set (`not: {enum: [...]}`), so a malformed known value (a `number` without `fraction`)
  still fails validation.
- **Tests use a closed overlay**: `tests/common` loads the schema and adds
  `unevaluatedProperties: false` to every object definition and turns the open enums into
  closed ones (the codes SPEC §12.1 lists), so any drift in our own output fails a test.

**Validated by every test.** A shared helper `tests/common/mod.rs` runs the binary for
every test file (`cli.rs`, `safety.rs`, `text.rs`, `evaluator.rs`, `order.rs`, and the new
`contract.rs`), with options for stdin, environment and time limits; whenever the arguments
include `--json`, it validates stdout against the closed overlay's `$defs` for the
subcommand and fails the calling test on any violation. No test runs `CARGO_BIN_EXE_vinex`
except through it (a test greps `tests/` for it).

**Stability (D12).** Roadmap §2 and `policies.md` hold: before the M12 freeze the shape may
still change; within 0.1.x it changes only to fix bugs. A 0.2 may add fields and values to
the open sets and stays `"schema": 1`; removing or renaming a field, or changing a field's
type or meaning, needs `"schema": 2`. `severity` stays `"error"`/`"warning"`.

**Request-level errors and their codes** (S11). With `--json` anywhere on the command line,
these print the request-error envelope (exit 2):

| Code | When |
|------|------|
| `usage` (new; today `set` says `arg`, clap prints text) | clap's argument errors; `--markdown` without `-`; `set`: a target or value that doesn't parse, a target that isn't an input or cell (`` `nosuch` is not a value in p.vx ``), a formula without `--force`, an assignment or `--rate` given twice, every `--rate` refusal of §14.1, a multi-line or control-character value with `--write`, the read-back refusals of §14.1 |
| `limit` | a CLI value beyond the literal limits (§12.1 already: "a usage error … `error[limit]`"), `file` `null`, `line`/`col` in the value |
| `path`, `resource`, `internal` | as today (§12.1), with `file` |

`--help` and `--version` are not errors: they print text and exit 0, `--json` or not.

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
empty. Request-level errors have no position: `error[path]: …`; a file-level one names its
file in the message. §12.3's example is changed to this exact gutter (one space, the line
number, ` | `), which `check` already prints.

**Command-line expressions** are named `<expr>` when the command has one (`eval`), and
`<expr N>` when it has several (`get f.vx 'a/0' 'b/0'` → `<expr 1>`, `<expr 2>`, N the
position among the requested names) (N12).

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

The `affects` line of `get`/`eval`/`set` shows the `cause` path: `(through ltv)`,
`(through f() at 2:5)`, `(through t[9].run → … 99,979 more … → t[1].run)`.

Today `get` prints `total: error[div-zero]: …` / `--> line 4:7` / `| ltv = …` with no file
and no caret, `eval` prints no location, `set` prints `error: …` with no code, and the stale
summary is `warning: 1 stale annotation(s) …`. Changes:

- `get`, `eval -f`, `set` and `inputs` report stale annotations as one
  `warning[stale-annotation]` line at the first one: `m.vx:5:22:
  warning[stale-annotation]: 3 stale annotations (lines 5, 9, 12)`, hint `run vinex calc
  m.vx`; at most 20 line numbers, then "and N more" (N4). JSON lists one warning per stale
  annotation, as `check` does. Every `vinex` block of a Markdown file counts, isolated ones
  included (C32).
- `check`'s stale-annotation warnings get a column (the `# =>`) and the source line.
- `affects:` always names cells (C35): `affects: t[1].b, t[2].b` instead of
  `affects 2 cells` (at most 20, then "and N more").
- Clap's own errors print `error[usage]: <clap's message>` followed by its usage lines.
- `warning: annotations not checked: …` becomes `warning[annotations-unchecked]: …` (N3: a
  new warning code, so `resource` stays a failure).

### 1.3 The `convention` warning

`month` is 1/12 of a 365.2425-day year (roadmap D5 keeps it). A conversion between a
**calendar** time unit (`month`, `year`, and units declared from them,
`unit quarter = 3 months`) and a **fixed** one (`ms`, `s`, `min`, `h`, `day`, `week`, and
units declared from them) warns `convention`; calendar ↔ calendar (`month` ↔ `year`) and
fixed ↔ fixed never warn.

Every conversion counts (S7):
- `to`; aligning units for `+`, `-` and comparisons (`1 month + 1 day`), including
  comparisons made inside `where`, `sort by`, `t[pred]`, `XLOOKUP`, `MATCH` and the
  conditional aggregates;
- the first-unit-wins rule of `*` and `/` (`1 day * 5 USD/month`);
- finance period arguments (`PMT(0.5%/month, 52 weeks, …)`) and functions that combine
  units (`SUM([1 month, 1 day])`, `MIN`, `MAX`);
- a data cell converted into its column's unit (`1 month` in a `: days` column) — once per
  column;
- a computed column's result converted into its header's unit (`d: days = m`) — once per
  column.

Once per formula (value, column formula, cell formula, function body) or column, and per
unit pair, located at the converting expression (for a data cell, at the first such cell);
a computed column over 100,000 rows warns once. It never changes the exit code.

**Which commands report it.** `check` and `calc`: every one. `get`, `eval`, `set` and
`inputs`: those raised while evaluating what was asked (the requested values and everything
they read). These commands evaluate the request **before** their whole-file stale check, so
every value the request reads is evaluated (and warns) during the request; warnings raised
after, by the stale check, are not reported. No per-value warning sets are kept. (§5: POC
and a timed shape.)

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
| Which `# =>` is the annotation (A19, S16) | If the line's comment (from its first `#` outside strings) starts with `# =>`, that is the annotation. Otherwise the annotation is the last `# =>` preceded by **two or more spaces or a tab** (`calc` always writes two). So `# main KPI  # => 725 USD` has one; `# tip: write # => to see results` and `syntax is "# => value"` have none, and `calc` appends one. When `calc` removes an annotation, it also removes the spaces before it. |
| Optional separator row; header without trailing pipe (A26, A38) | Header, separator and data rows all may omit the closing pipe. A row of only dashes/colons directly after the header is the separator (with none written, a first data row `\| - \|` is taken as one: write `"-"` for a dash value). Rows start at column 0 (an indented `\|` line is `unexpected indentation`). A header needs at least one column. Header and separator rows may carry a row comment, by the data-row rule. |
| Blank lines inside continuation (A40, A17) — D7 | **One rule for both kinds of continuation, for value, `fn`, `unit` and `rate` declarations** (tables end at the first line that doesn't start with `\|` at column 0, as A38's rule says; grids at the first non-blank, non-indented line, as today): such a declaration continues onto each following line that is blank, indented, or (while a `(` or `[` is open) at column 0 — **unless** that line starts a declaration (`name =` not followed by `=`, or `table`/`grid`/`fn`/`unit`/`rate`/`import` followed by a name) or a `##` heading. Trailing blank and comment lines aren't part of it. Column-0 `)`, `]` and `# comment` lines inside an open bracket continue. A bracket still open where the declaration ends is `parse` "unclosed `(`" at the bracket. So A17's `a = SUM(1, 2` / blank / `b = 10` stops at `b`, `l = [` / `  1,` / blank / `  2` / `]` keeps working (it does today), and `g =` / `    a` / blank / `    + b` is `a + b` (today `get g` silently gives `a` while `check` reports the orphan line). A missing `)` can swallow only blank, indented and column-0 `#`/`)`/`]` lines up to the next column-0 declaration or heading — every top-level construct starts with one — so the damage stays local and the error is at the bracket. |
| Pragma position (A15, A44, S12) | The pragma is the first non-blank line (after a BOM). A version line anywhere in the file's leading comment block is honoured: `# vinex X.Y` with a version other than 0.1 is `parse` at its line ("this file is written for vinex 0.2; this vinex reads 0.1"), and nothing else is evaluated or written. On the first non-blank line, `# vinex` followed by text starting with a digit must be exactly `N.N` (trailing spaces allowed), otherwise it is a malformed pragma (`parse`; `# vinex 0.1 pricing model` included). A later line of the leading block counts only when it is exactly `# vinex N.N`, so prose such as `# vinex 2 seats per user` is a comment. `get`, `eval -f` and `set` on a refused file exit 1, every requested value being that `parse` error. A `# vinex 0.1` that isn't the first non-blank line warns `pragma` ("the version line must come first") and `calc` doesn't insert a second one. **Markdown:** a document needs no pragma; a `# vinex X.Y` first line of a `vinex` block is a pragma for that block's namespace (the shared namespace for shared blocks), refused the same way for other versions. |
| User functions shadowing built-ins (A22) | Settled by M2: `duplicate-name`, compared case-insensitively. Calls to a rejected function get its error. |
| `: percent` header alias (A34) | Removed; `percent` is an unknown unit with hint `%`. |
| Small per-unit currency amounts (C11) | §1.5: shown with 3 significant digits when fixed decimals would show at most one. (D5.) |
| Units with only negative exponents (C15) | Written with negative exponents: `5 s^-1`, JSON `"s^-1"`; never pluralised. It reads back in expressions and data cells. (D3.) |
| Percent display of tiny values; percent hint rules (C28, B-N1) | Display: the D5 rule (`0.001%`, `0.0137%`). Hint: kept by `+`/`-` between percents, `to %`, and by functions that return one of their arguments or a mean of them when every numeric argument is a percent (`SUM`, `MIN`, `MAX`, `AVERAGE`, `MEDIAN`, `ABS`, `ROUND…`, `FIRST`, `LAST`, `XLOOKUP` and `IF` results); dropped otherwise. Written in §8.2 here; per-function characterisation stays B-N1 in M3b. |
| Plurals of custom units (C26, N10) | English regular plural: `+es` after `s`, `x`, `z`, `ch`, `sh` (`box` → `boxes`); consonant + `y` → `ies` (`city` → `cities`, but `key` → `keys`); otherwise `+s`. Accepted on input and used in display; `unit person (people)` declares an irregular one, `unit dozen (dozen) = 12` an invariant one. Declaring a unit whose name is another unit's name or plural (`unit box`, `unit boxes`) is `duplicate-name`. (D11.) |
| A list that contains an error (C22, N6) | The list is a value, not an error (`IFERROR(x, 0)` returns the list), but for exit codes and diagnostics a top-level list holding an error **at any depth** (up to the shown depth, 256) counts like a table holding an error cell: exit 1, reported with `names` `["x[2]"]`, `["l[2][2]"]`. Text made from it (`&`, `CONCAT`) is that error. |
| `blank == blank` (B-N5, S9) | A `blank` error, like every comparison with a blank (§9.7 as written), hint `ISBLANK(x)`. Conditions keep §9.6's rule (a blank error in any row is the expression's error; rows are never dropped silently); the error for a condition names the row and column and hints both ways out: `where not ISBLANK(r) and r == "EU"` or `where (r ?? "") == "EU"`. (D6.) |
| Date arithmetic with hours, minutes, seconds (C36) | `date ± n` accepts any fixed-length time that is a whole number of days (`24 h`, `86400 s`, `2 weeks`); a fraction of a day is a `type` error ("dates move by whole days"); `month`/`year` keep the `EDATE` hint. (Today's behaviour, now specified.) |

Rules for questions the audit didn't list but the findings need:

| Topic (findings) | Rule |
|------------------|------|
| `t[…]`: index or condition (B-S14) | A bracket is a **condition** when it names a column of the table (resolved as §9.5 step 1), otherwise an **index**. `t[ISBLANK(since)]` is a condition; `t[n]` with a top-level `n` is an index; a condition must be `bool`, an index a whole number, and each error says which it was taken as. |
| Rates (C4, C12, C13, S6) — D2 | Declared rates must agree: every loop of rates multiplies to 1 within one part in 10⁹. A component (currencies connected by rates) with a loop that doesn't is in conflict: **every** conversion between two of its currencies is `rate-conflict`, whatever path it would take, and conversions in other components work — so results don't depend on declaration order. One static `rate-conflict` per conflicting component, at the last rate in file order that lies on a loop (rates on loops don't depend on order), listing the rates on loops and hinting to delete one ("vinex converts through a tree of rates; keep one path between two currencies"). In practice this means rates form a tree: quotes rounded to 4 decimals never close a loop exactly. "A direct rate always wins" is removed. A pair declared in both directions is `duplicate-name`; a rate from a currency to itself is `parse`. Identical duplicate declarations stay allowed (§6.5). |
| Units in a quantity literal (C9, C16) | After the space, the unit expression continues across `*` and `/` without spaces, and every name in it must be a unit: `100 USD/users` is `unknown-unit` (`users`), hint "to divide by the value `users`, write `100 USD / users`". Repeated dimensions combine left to right, first unit wins: `1 km*m` is `0.001 km^2`. |
| Built-in unit names (C14, C27) | Declaring a unit whose name is a built-in unit name or alias, compared case-sensitively as unit names are (`unit hour`; `unit Hour` is fine), is `duplicate-name` ("`hour` is a built-in unit (`h`)"). §8.3 lists the full alias set: each word unit's singular, plural and British spelling (`centimetre(s)`, `litre(s)`), and `hr(s)`, `min(s)`, `sec(s)`, `yr(s)`, `kilobyte(s)`… `petabyte(s)`, `kilowatt(s)`, `megawatt(s)`, `kilojoule(s)`. |
| Currencies (C24) | ISO 4217 List One as published by SIX on a pinned date (recorded in §8.3), generated into `src/iso4217.rs` by `scripts/iso4217.py`; minor units from the list (`CLF`, `UYW`: 4); codes with no minor unit (`XAU`, `XDR`) display like plain numbers; `XTS` and `XXX` excluded; a code withdrawn by that date is `unknown-unit` with its successor as hint (`ZWL` → `ZWG`, `ANG` → `XCG`). |
| Data cells (A3, A13, A14, A25, A33, S17) | A data cell is a literal, never an expression: `(500)` is text in an untyped column and a `type` error in a typed one (hint "for a negative number write -500"). A cell written with a unit converts into the column's unit and isn't scaled again (`25 bp` in a `%` column is `0.25%`). A `%/month` column takes `4%` as `4%/month`. A `: text` column's cells are text as written (`02134` → `"02134"`); an empty cell is still `blank` (§9.3 rule 1) and `""` is the empty text. `,` grouping only in the integer part, first group 1–3 digits not starting with `0`. |
| Per mille (A4) | `‰` is a display hint like `%`: a `‰` column scales bare numbers by 1/1000 and shows `5‰`; `to ‰` converts; JSON `display_hint` `"permille"`. |
| Errors and blanks in arguments (B-S4, B-S5) | A built-in given an error in a scalar argument returns the first such error, except the functions that handle errors (`IFERROR`, `IFNA`, `ISERROR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`) and the lazy ones, which see only what they evaluate. `sort by` a column with an error cell is that cell's error (with its origin). Outside Excel mode, a blank scalar argument is a `blank` error except for `ISBLANK`, `??`, `IF`/`IFS`/`SWITCH` branches and `IFERROR`/`IFNA` values (passed through), and aggregates, which skip blanks inside lists and columns; a lookup key that is blank (`XLOOKUP(x, …)`) is a `blank` error, and blank cells in a lookup list never match. `x to km` on a blank is a `blank` error. Per-function details stay in M3b. |
| Column names (B-N4, N4, S5) | `select` with a column twice is `duplicate-name`. A column name after `.`, `sort by` or `select` on a table whose columns are known statically (§12.1's known shapes) is checked without evaluating: a static `ref` error ("no column `qtty` in `items`", hint `qty`), also in untaken branches, and — like `unknown-name` — it **wins at the point of reading**, so `IFERROR(SUM(items.qtty), 0)` is that error in `get` too, not `0`. A missing column found only when evaluating (a function's parameter) stays an ordinary, catchable `ref`. `ref` becomes "both" in §12.1. Because this changes values, §12.1's list of known shapes becomes normative and exhaustive (frozen at M12): a declared table; a name whose formula is a known shape; `where`, `sort by`, `limit` and `select` of a known shape; and the rows `t[i]` and `t[pred]` of one (their columns are known). Nothing else — function results, `IF`/`IFERROR` results, parameters, lists — is a known shape, even if a later analysis could infer it. |
| Lexical details (A30, A31, A32, A35, A21, A22, A36) | `$` before a digit, a space or the end, and any currency symbol character (Unicode `Sc`: `¥`, `₹`, `₩`…) get "currency symbols are not supported; use ISO codes such as USD". An escape not in §4.4's list (`\q`, `\r`) is `parse`. `_` only between digits (`1_000`); `1_`, `1__2`, `1_.5`, `1._5` are `parse` "invalid number". Unit names may not be contextual keywords (`unit table`); columns and parameters may not be reserved words (`and`, `true`). Table and grid names must be identifiers (`parse` at the name). Parameters need commas. Differing duplicate units and rates are `duplicate-name` at the name, rates shown as display (`1.08 USD`), hint naming the first line. |
| Annotations (A18, A39, C10) | An annotation belongs on the last line of a declaration; one on another of its lines is stale and `calc` removes it (with the spaces before it). A literal input (a literal of §4.4, optionally negated, or a list of them) isn't annotated: an annotation on it is stale and `calc` removes it. Constant expressions (`2 * 5 USD`) are annotated. |
| Grids (A41, `A:A`, `1:1`) | A grid line is `REF: value` with one cell reference; columns up to `XFD`, rows up to 1,048,576 (Excel's), otherwise `parse`. `A:A` is column A from row 1 to the grid's last declared row; `1:1` is row 1 from column A to its last declared column; the range-cell limit applies. Grids stay unstable in 0.1. |

### 1.5 Display (§11.2)

| Case | Today | After |
|------|-------|-------|
| `0.0004 USD/kWh`; `0.015 USD` | `0 USD/kWh`; `0.02 USD` | `0.0004 USD/kWh`; `0.015 USD` |
| `0.001%`; `0.000137 to %` | `0%`; `0.01%` | `0.001%`; `0.0137%` |
| `12.345 USD`; `5.001 USD`; `0.05 USD`; `1/3 to %` | `12.35 USD`; `5 USD`; `0.05 USD`; `33.33%` | unchanged |
| `1e30`; `2^200` | 31 and 61 digits with grouping | `1e30`; `1.60694e60` |
| `1e-30`; `1/7 * 1e-12` | 31 decimals; `0.000000000000142857` | `1e-30`; `1.42857e-13` |
| `3.3e15 IDR`; `123456789012345678901` | `3,300,000,000,000,000 IDR`; all digits | unchanged (below 10²¹) |
| `5 / 1 s` | `5/s` (reads back as text) | `5 s^-1` |
| `0.005 to ‰` | `0.5%` | `5‰` |

- **Rounding.** Display rounds half away from zero, as today (`0.125 USD` → `0.13 USD`,
  `12.345 USD` → `12.35 USD`); arithmetic's half-even rounding (§8.1) is unaffected.
- **Small values (D5, S1).** Currencies (their minor unit, `d` decimals), percent and per
  mille (`d` = 2): when a non-zero value's magnitude is below `10^(1-d)` — so `d` decimals
  would show it as 0 or with only one significant digit — and rounding to `d` decimals
  changes it, show 3 significant digits instead. `0.015 USD` (below 0.1) → `0.015 USD`;
  `0.05 USD` is exact at 2 decimals, unchanged; `0.123 USD` and `5.001 USD` are above 0.1,
  unchanged (`0.12 USD`, `5 USD`); `0.4 JPY` (`d` = 0, below 10) → `0.4 JPY`. Other numbers
  keep "4 decimals, or 6 significant digits when that shows more".
- **Huge and tiny (D4, N9).** A shown number (after scaling for `%`/`‰`) with magnitude at
  least 10²¹, or non-zero and below 10⁻⁶, is written in scientific form: 6 significant
  digits, trailing zeros trimmed, `e`, the exponent, no grouping (`1.5e25 USD`,
  `2e-8 USD`, `1e-10%`). These are JavaScript's thresholds: national budgets (`3.3e15 IDR`)
  and 64-bit-sized integers still print in full. It reads back as a literal and as a data
  cell. The small-value rule applies first.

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
  and `"ok": false` when there is an error. Entries gain `file` and `col` (N7).
- **`set`** (C31): `--get` takes one name or expression per flag and is repeatable
  (`--get ltv --get payback`), so it can't swallow assignments (D10); it accepts what `get`
  accepts (`customers[1].mrr`, `ltv * 2`). An assignment splits at its first `=` outside
  strings and brackets that isn't part of `==`, `!=`, `<=`, `>=`
  (`t[k == "a=b"].v=5` works). `t[1].b==5` is refused with the hint "to write an override,
  write `t[1].b= =5`" (N5). §14.1's synopsis becomes `[--get name]…`.

## 2. Findings

Status today was checked by running each audit scenario against `c4db55c`. "Partly": the
remaining part is what this milestone does. Phases: §8.

| ID | Today | Resolution | Phase |
|----|-------|------------|------:|
| A3 | open: `2 dozen` in a `dozen` column → 288; `25 bp` in `%` → 0.0025% | data-cell rule (§1.4) | 5 |
| A4 | open: `‰` column reads as `%` | per mille (§1.4) | 5 |
| A7 | partly: M1a writes `"=100"`; an old unquoted `=100` is an override | no reading change; `check --overrides` | 5 |
| A11 | done (M1a): `2026-02-30` is `parse` | regression case 15 | 4 |
| A12 | open | operators in arguments (§1.4) | 4 |
| A13 | open: `02134` → `2,134` | `: text` (§1.4) | 5 |
| A14 | open: `(500)` → `500 USD` | data cells are literals | 5 |
| A15 | open: `# vinex 9.9` accepted; pragma on line 2 duplicated by `calc` | pragma rule | 4 |
| A17 | open: rest of file swallowed, error at `b` | continuation rule (D7) | 4 |
| A18 | open: stale `# =>` on a non-last line or a literal never found | annotation rule | 5 |
| A19 | open: `calc` truncates the comment | marker rule | 5 |
| A21 | open: `table sales-2026` silently unusable | `parse` at the name | 4 |
| A22 | partly (M2: built-in clash and duplicate parameter are `duplicate-name`): `fn g(x y)` and `fn h(true)` accepted; calls to a rejected `f` say "unknown function `F`" | `parse`; calls get the declaration's error | 4 |
| A24 | open: one error per row, at column 1 | one error per cell, at the cell | 5 |
| A25 | open: `holds /month, not ` | message and `4%` rule | 5 |
| A26 | open: header loses its last column | trailing pipe optional | 5 |
| A29 | done: `€` in a multi-line `fn` body at 3:11 | — | — |
| A30 | open: `$5` → "expected a name after `$`" | currency-symbol message | 4 |
| A31 | partly (M1a: raw newlines, `\u{…}`): `\q`, `\r` accepted | `parse` | 4 |
| A32 | open: `1__2` → 12 | `parse` | 4 |
| A33 | open: `1,000.123,456` → 1000.123456 | grouping rule | 5 |
| A34 | open | removed | 5 |
| A35 | partly (operator keywords rejected as units): `unit table`, column `and`, `fn h(true)` accepted | `parse` | 4 |
| A36 | open: `parse` code, `27/25 USD`, caret under `table` | `duplicate-name`, display, caret, first line | 4 |
| A38 | open (b now 0 rows; d now a `parse` error that drops the table) | table rules (§1.4) | 5 |
| A39 | open: `lst = [1, 2]  # => [1, 2]` | not annotated | 5 |
| A40 | open | continuation rule (D7) | 4 |
| A41 | open: `A1:B1: 7` → text `"B1: 7"`; `XFE1` accepted | grid rule | 5 |
| A44 | open (spec says "first line") | pragma rule | 4 |
| B-S4 | partly (M1b: `XLOOKUP(1, nosuch, …)` is `unknown-name`); 7 of 8 bullets open | argument rule | 7 |
| B-S5 | open | blank rule | 7 |
| B-S14 | changed: both cases now `unknown-name`; still decided by syntax | index/condition rule | 5 |
| B-N4 | open | `duplicate-name` | 4 |
| B-N5 | open: `x == x` → `true` for a blank | `blank` error (D6) | 7 |
| C4 | open: `r4.vx` → 5.40 BRL; `r5.vx` `a` converts while `b` conflicts | rate consistency (D2) | 6 |
| C9 | open: `100 USD/users` → 2 USD | `unknown-unit` | 6 |
| C10 | open: `fee = 20 USD  # => 10 USD` never stale | annotation rule | 5 |
| C11 | open | small-value rule (D5) | 7 |
| C12 | partly (M1a: `set --rate "EUR=2 EUR"` refused): reverse pair and self-rate in a file accepted | `duplicate-name`; `parse` | 6 |
| C13 | open: `check` ok on conflicting rates | static check | 6 |
| C14 | open: `unit hour` accepted | `duplicate-name` | 6 |
| C15 | open: `5/s`, `"unit":"/s"` | `s^-1` (D3) | 3 |
| C16 | open: `1 km*m`; `SQRT(4 km*m)` fails | combine in literals | 6 |
| C17 | done (M1a, §14.1 rule 3): `seats=5+1` writes `= 5+1` | — | — |
| C21 | open: exit 0, `"ok": true`, broken inputs dropped | `inputs` (§1.6) | 2 |
| C22 | open: `[1, !div-zero]`, exit 0 | list rule | 7 |
| C24 | open: `VED`, `ZWG`, `XCG`, `CLF` unknown; `ZWL`, `ANG` accepted | ISO table | 6 |
| C26 | open: `3 boxs` | plural rule (D11) | 6 |
| C27 | open: `centimetres`, `hrs`… unknown | alias set | 6 |
| C28 | open: `0.001%` → `0%` | small-value rule; §8.2 hint rule | 7 |
| C29 | done (M1a): out-of-range dates are `domain` | — | — |
| C30 | open: `2 hrs` → "`ARS`, `hr`, `BRL`" | case-aware ranking: currencies only for upper-case input, at most 3 | 6 |
| C31 | open (the `-x` needing `--` is clap's convention: rejected) | `set` parsing (§1.6, D10) | 4 |
| C32 | open | all blocks (§1.2) | 2 |
| C33 | open: `parse`, `11/10 USD`; hint `rate EUR = 1.08 JPY` | `duplicate-name`, display; hint `rate EUR = n JPY` | 6 |
| C34 | open: `"warnings":[]` beside `changes` | JSON warnings | 2 |
| C35 | open: `affects 2 cells` | names cells | 2 |
| C36 | open (spec says days/weeks) | whole-days rule | 6 |
| N4 | open: `IF(false, SUM(items.qtty), 1)` passes `check` | static `ref`, wins at reading | 4 |

**Totals:** 59 owned — **4 done** (A11, A29, C17, C29), **6 partly done** (A7, A22, A31, A35,
B-S4, C12), **49 open**; none deferred. One sub-item is rejected (C31's `-x` needing `--`,
clap's standard convention). B-N1's per-function implementation stays in M3b, as the audit
mapped it; M3a only writes its rule.

## 3. Spec changes

| Section | Change |
|---------|--------|
| §4.1 | Pragma: first non-blank line; any version line in the leading comment block honoured; unsupported and malformed versions are `parse`, file not evaluated or written; a misplaced pragma warns; Markdown block pragmas |
| §4.3 | Unit names: no contextual keywords (enforced); columns and parameters: no reserved words |
| §4.4 | Any escape not listed is `parse`; `_` only between digits; currency-symbol message covers `$` and `Sc` characters |
| §4.5 | One continuation rule (blank, indented, or column 0 inside brackets; ends at a column-0 declaration or heading); unclosed-bracket error |
| §6.2, App. A `fn_decl` | Parameters separated by commas, no reserved words; calls to a rejected function get its error |
| §6.3, App. A `unit_decl` | Differing duplicate unit/rate codes; built-in names (case-sensitive); reverse pairs; self-rates; `unit name (plural)`; plural clashes |
| §7.4 | Index vs condition rule |
| §8.2 | Percent hint rule; `‰` display hint and `to ‰` |
| §8.3 | Unit literals: only units, repeated dimensions combined; full alias list; ISO 4217 source and date; `convention` warning and its triggers |
| §8.4 | Date ± any fixed-length whole number of days |
| §8.5 | Rates must agree around every loop; a conflicting component refuses every conversion in it; static; "a direct rate always wins" removed |
| §9.1, App. A `header_row`, `data_row` | Trailing pipe optional everywhere; separator rule; rows at column 0; ≥ 1 column; row comments on header and separator |
| §9.2, §9.3 | `‰` columns; `4%` in `%/month`; `: text` (empty is blank); literals only; grouping rule; scale units converted once |
| §9.6, App. A `args` | `,` ends `sort by`/`select` in arguments; `select` columns unique; condition errors with blanks hint both ways out |
| §9.7 | Blank rule for comparisons (incl. `==`), conversions, lookups and built-in arguments |
| §10.1 | Grid line rule; `A:A`, `1:1` bounds |
| §11.1 | Annotation marker; annotations only on the last line; literal inputs (incl. lists) not annotated, their annotations stale; every Markdown block checked; warning code `stale-annotation` (was written `stale-annotations`) |
| §11.2 | Display rounding mode; small-value rule; scientific form at 10²¹ / below 10⁻⁶; reciprocal units; `‰` |
| §12.1 | Request-level `usage` (and which refusals use it); `limit` for CLI values; `ref` static for known columns, winning at reading; `rate-conflict` static per component; warnings `convention`, `stale-annotation`, `annotations-unchecked`; `duplicate-name` wording ("differing" units and rates) |
| §12.2 | Errors in arguments propagate; static `ref` joins `cycle`/`unknown-name` in winning at the point of reading; `cause` |
| §12.3 | The exact layout of §1.2 for every command; `<expr>`/`<expr N>`; `affects` with `(through …)` |
| §14.1 | `check --overrides` output; `inputs` errors; `set --get` one per flag (synopsis `[--get name]…`), target splitting; `--help`/`--version` |
| §14.3 | Rewritten as schema v1 (§1.1), linking `schema/v1.json`; open schema, clients ignore unknown fields and values; stability rule |
| §14.4 | A top-level list holding an error (any depth) counts as an error; `inputs` exits 1 on errors |
| §17.2 | `month` as 1/12 year: resolved (kept, with the `convention` warning) |

### Breaking changes

**JSON** (every consumer must update; M5 builds on the new shape):
1. `"schema": 1` in every output; `errors` and `warnings` in every output (`set` and
   `inputs` had none).
2. Diagnostics: `name` (comma-separated string) → `names` (array); new `severity`, `cause`,
   `cause_omitted`; `file`/`line`/`col` always present (`get`, `eval` and `set` errors had
   none).
3. `get`'s `warnings` were strings; now diagnostics, one per stale annotation.
4. Error values: `code`/`message`/`hint` at the top of the value → `"error": {code, message,
   hint, file, line, col}`.
5. `check`/`calc`: diagnostics move from each `files[]` entry to the top-level `errors` and
   `warnings` (each keeps its `file`); entries gain `ok`; stale annotations appear in
   `warnings`.
6. `unit`: `"/s"` → `"s^-1"`, `"/month"` (percent per month) → `"month^-1"`.
7. `display_hint` may be `"permille"`.
8. Number `value`: canonical, scientific outside 10⁻⁶ … 10³⁴, never zero-padded;
   `fraction` `null` beyond 1,000 digits.
9. `truncated` always present on lists, rows and tables.
10. `set` usage errors: code `arg` → `usage`; clap errors are JSON with `--json`.
11. `inputs`: `"ok": false` and exit 1 when there are errors; broken inputs listed; entries
    gain `file`, `col`.
12. `display` strings follow the new display rules (§1.5).

**Text output:** `get`, `eval`, `set` and `inputs` errors in the §12.3 layout; `affects`
names cells; `warning:` lines gain codes (`stale-annotation`, `annotations-unchecked`);
`set --get a b` no longer reads `b` as a second name (§14.1 synopsis changes).

**Language and files** (S10):
- `100 USD/users` (a value name in a unit) is an error; `1 km*m` is `0.001 km^2`.
- Rate loops that don't agree, reverse pairs and self-rates are errors.
- `blank == blank` is an error.
- Indented lines after a blank line now continue the declaration above (today an error).
- Unknown escapes and loose `_` are errors; `: percent` removed; `(500)` in a typed column
  is an error; unknown pragma versions are refused, also on a later line of the leading
  comment block; reserved words as columns and parameters, contextual keywords as unit
  names, and parameters without commas are errors.
- `unit hour` (any built-in name or alias) is refused; **the new aliases and ISO codes
  make user units with those names `duplicate-name`** (`unit hr`, `unit sec`, `unit yrs`,
  `unit XAU`…); withdrawn codes (`ZWL`, `ANG`) become `unknown-unit`.
- Custom-unit plurals change (`3 boxes`); a unit named like another's plural is refused.
- Tables (corpus counts from §6; 0 in SPEC, README and examples): indented table rows
  become `parse` errors (542 files); a header without a trailing pipe **gains** its last
  column, so `| a | b` / `| 1 | 2` now has `b` (4,588 files); a first data row of dashes
  with no separator is taken as the separator; header and separator rows accept row
  comments.
- **Annotations on literal inputs (`x = 5  # => 5`) and on non-last lines become stale:
  `calc --check` exits 3 on files that have them until `calc` removes them.**
- Display text changes (§1.5), so existing annotations of small or huge values become
  stale.
- SPEC's `stale-annotations` warning is written `stale-annotation`.

## 4. Non-goals

- Per-function Excel semantics (M3b): characterisation tests, `XLOOKUP` length check, the
  percent hint per function (B-N1), messages B-N2/B-N3. M3a sets the general argument,
  blank and hint rules; M3b tests each function against them.
- Precision (M8): `exact` for `4^0.5`, the 1,000-digit bound (C25), 34-digit irrationals.
- Grid stabilisation (0.2): grids and Excel mode stay unstable; cell look-alikes deferred.
- Message and hint wording stability (roadmap §2), localisation, configurable display
  (`--precision`/`--exact`: M8), editor spans (`end_line`/`end_col`) in diagnostics, a
  canonical order of unit factors.
- Silencing the `convention` warning per declaration.
- Accounting notation `(500)` as a negative number.
- Treating comparisons with blanks as `false` in conditions (S9: §9.6's "rows are never
  dropped silently" stays).

## 5. Unknowns

| Unknown | Resolution |
|---------|------------|
| A JSON Schema validator for the tests | Phase 1 POC: `jsonschema` (with `default-features = false`) vs `boon`, as a **dev-dependency** only (nothing ships): build time, dependency count, 2020-12 support, and the closed overlay. Fallback: a ~200-line validator in `tests/common` for the keywords the schema uses. (D8) |
| Cost of `cause` chains | Phase 3 POC: a shared list (one node per value, cell or call the error passes through, O(1) each; the 10 frames nearest the origin kept with the list, so output is O(20) per diagnostic). Measured (release, reported in the phase file and `scripts/perf.py`) on a 100,000-row `prev()` chain whose row 1 is an error and on 50,000 values reading one error |
| Output size | Phase 1 and 3: `get t --json` on a 100,000-row table with an error in every cell (100,000 envelope diagnostics with `cause`, 100,000 short nested errors): size and peak memory reported; the memory limit fails the command cleanly (`resource`) rather than printing part of it |
| Attributing `convention` to a request | Phase 6 POC of the "request first, stale check after" order (§1.3): `get` of the last of 50,000 values that each read one converting value warns once, and the request's time is unchanged (perf script) |
| ISO 4217 data | Phase 6: SIX List One (and List Three for successors) at a pinned publication date, fetched by `scripts/iso4217.py` at development time only; the generated table is checked in (no network in evaluation, §14.6) |
| Static rate consistency cost | Phase 6: spanning tree per component, one exact check per non-tree rate, bridges found in linear time (for the error location); timed on 300 currencies and 10,000 rates |
| Clap errors as JSON | Phase 2: look for `--json` in the raw arguments before clap parses them; `--help`/`--version` excluded |
| Existing tests pinning old JSON and text | Updated in the phase that changes the output; each phase's differential run lists every changed output (§8) |

## 6. POC results

**Findings verification.** Every scenario of the 59 items run against `c4db55c` (results
in §2). Besides the audit's text: `check --overrides` doesn't exist; `get` reports no
warnings other than stale annotations; `check`'s cell errors still point at column 1.

**Request-first order (phase 6 POC, §1.3, §5).** *Question:* can `get`, `eval`, `set` and
`inputs` report the `convention` warnings their request raises without per-value warning
sets, by evaluating the request before the whole-file stale check, and at what cost?
*Tried:* the evaluator keeps the warnings it raises in order (once per formula or column
and unit pair; the text is made only when one is reported); a command reads how many
there are right after evaluating its request and reports that prefix. `get` and `eval`
already evaluated the request first. `set` evaluated it after its `--write` read-back,
which evaluates the whole file, so its request now comes first. `inputs` evaluates only
literal inputs, which never convert: it has nothing to report. *Learned:* it works with
no per-value sets: every evaluator starts empty, so each value the request reads is
evaluated, and warns, during the request; the stale check's later warnings are left out.
Cost, release, `get v50000` on 50,000 values each reading its own converting value
(100,000 declarations, 50,000 warnings raised in all): pre-phase 0.65 s, first version
0.82 s (1.26×: every warning's message was formatted when raised), with the text made
when reported 0.70 s (1.08×); one converting value read by all 50,000: 0.29 s → 0.30 s.

**Today's JSON, by command** (the input to §1.1): `eval` → `{errors, ok, value}`; `get` →
`{errors, ok, values, warnings: [string]}`; `set` → `{ok, values: {v: {value, was}},
written}` with no `errors`, usage errors `{errors: [{code: "arg", message}], ok}`; `check` /
`calc` → `{files: [{changes, errors, file, warnings, written}], ok}`; `inputs` →
`{inputs, ok: true}` with errors only on stderr; `path` and `resource` errors carry
`file/line/col/name`, value errors don't; clap errors are text even with `--json`.

**Noise checks** (M1b lesson). Two methods: an instrumented scratch build logging each
trigger, run with `check` (or `eval` for expression corpora) on SPEC.md, README.md,
`examples/` and the whole fuzz corpus (53,817 runnable files: `calc`, `document`, `eval`,
`expr`, `lexer`, `markdown`); and a text scan for the purely syntactic rules. The corpus is
mostly mutated fragments, so its hits measure how often a rule fires on noisy input, not
real-world breakage; the **SPEC, README and examples** column is the one that matters for
existing documents.

| Rule (finding) | SPEC, README, examples | Corpus files | Notes |
|----------------|-----------------------:|-------------:|-------|
| `convention` (roadmap D5) | 0 | 4 | mutated fragments (`month → h`, `month → s`); `3 months to days` and `1 day * 5 USD/month` hit, `1 year to months` doesn't |
| value name inside a unit (C9) | 0 | 101 | mutated typos (`USD/mononth`, `USD/mo`) that today divide by an unknown value |
| rate loops (D2, S6) | 0 (one file with rates, no loop) | 0 loops in 2,013 files with rates | no loop of 3+ currencies and no reverse pair anywhere; 472 files repeat an **identical** rate (stays allowed, §6.5). The corpus can't show how common hand-written triangles are — the reviewer's 4-decimal example is the argument for the hint |
| blank line inside an open bracket (D7) | 0 | 808 | these continue today and still continue under D7's rule; draft 1's "a blank line ends it" would have broken all 808 |
| `blank == blank` (D6) | 0 | 1 | |
| annotation on a non-last line (A18) | 0 | 1,045 | mutated grids whose `grid` line was lost, so indented grid lines join a value; most already have other errors |
| annotation on a literal input (C10, A39) | 0 | 30 | |
| unknown escape (A31) | 0 | 458 | |
| built-in unit name redeclared (C14) | 0 | 3 | |
| user unit named like a new alias or ISO code | 0 | 0 | names checked: the aliases of §1.4 and 27 codes new to the table |
| misplaced `# vinex 0.1` (A15) | 0 | 0 | |
| other or malformed pragma version (A15, S12) | 0 | 904 | mutated pragmas (`# vinex 0.[`, `# vinex 0 = …`) |
| parameters without commas (A22) | 0 | 100 | |
| contextual keyword as unit name (A35) | 0 | 3 | |
| reserved word as column or parameter (A35) | 0 | 0 | |
| header without trailing pipe (A26) | 0 | 4,588 | gains its last column (today lost) |
| indented table row (A38) | 0 | 542 | becomes `unexpected indentation` |

## 7. E2E acceptance test

`tests/contract.rs`, written in full in phase 1 with a `PENDING` list. Files are given
inline (each starts with `# vinex 0.1` unless the case is about the pragma). No case
asserts a time: timings go to `scripts/perf.py` and the phase reports (S14).

| # | Ph | Input | Expected |
|---|---:|-------|----------|
| 1 | 1 | every `--json` run in every test file | validates against the closed overlay of `schema/v1.json` (`tests/common`); the published schema accepts an output with an extra field |
| 2 | 1 | `eval "1 + 1" --json` | exactly the §1.1 object (any key order), exit 0 |
| 3 | 1 | `get c.vx total --json`; `get c.vx ltv total --json` | the §1.1 object, every field but `cause` and `cause_omitted` (case 14 owns them); two diagnostics |
| 4 | 1 | `check c.vx nosuch.vx missing.vx --json` | exit 2; two top-level `path` errors with `file` `"nosuch.vx"` and `"missing.vx"`, `line`/`col` null; `files[1].ok` and `files[2].ok` false (B1) |
| 5 | 1 | `eval "1e5000" --json`; `eval "2^200" --json` | `fraction` null, `exact` true, `value` `"1e5000"`; `value` `"1.606938044258990275541962092341163e60"` |
| 6 | 2 | `get c.vx total` | exit 1; stderr the §1.2 block up to the `affects` line (case 14 owns it) |
| 7 | 2 | `eval "29 USD + 7%"` (and `--json`); `get c.vx 'a/0' 'b/0'` | `<expr>:1:1: error[unit-mismatch]` with source, caret, hint; JSON `file` null, `line` 1, `col` 1; `<expr 1>`, `<expr 2>` |
| 8 | 2 | `set p.vx nosuch=1 --json`; `check --bogus x.vx --json`; `set p.vx x=1e999999 --json`; `get --help --json` | exit 2, `usage`; exit 2, `usage`; exit 2, `limit`; exit 0, help text |
| 9 | 2 | `in.vx`: `a = 1 / 0`, `b = = 2`, `c = 3 foo`; `inputs` | exit 1; lists `a = !div-zero`, `b = !parse`, `c = !unknown-unit`; JSON `ok` false, 3 errors, 3 inputs |
| 10 | 2 | `x = 1 + 1  # => 3`; `check --json` | `warnings[0]`: `stale-annotation` at 2:12; `files[0].changes` `[{line 2, old "3", new "2"}]` |
| 11 | 2 | `.md` with a stale annotation in a `vinex isolated` block; `get st.md a` | `warning[stale-annotation]` naming that line; exit 0 |
| 12 | 2 | `t` with `b = 1 / a` and rows `0`, `0`; `check` | `affects: t[1].b, t[2].b` |
| 13 | 3 | 100,000-row `run = prev(run) ?? 0 + 1 / a` with `a` 0 in row 1 and 1 elsewhere; `get t[-1].run --json` | 20 `cause` frames of kind `cell`, the last `t[1].run`; `cause_omitted` 99,979 |
| 14 | 3 | `fn f(x) = 1 / x` / `y = f(0)`; `get y --json`; `get c.vx total` | diagnostic at 2:11 (the body), `cause` `[{"kind": "call", "name": "f", "line": 3, "col": 5}]`; text `affects: total (through ltv)` |
| 15 | 3 | `eval "5 / 1 s"`; `eval "4%/month" --json`; data cell `5 s^-1` | `5 s^-1`; `unit` `"month^-1"`; the cell reads back as `5 s^-1` |
| 16 | 4 | `x = 2026-02-29` (roadmap criterion) | `parse` at 2:5 "2026-02-29 is not a valid date (February 2026 has 28 days)" |
| 17 | 4 | A12's file | `y`: `error[arg]` "ROWS takes 1 argument(s), got 2" at 7:5; `z`: a table with columns `["a"]` |
| 18 | 4 | `a = SUM(1, 2` / blank / `b = 10` / `c = b * 2` | `check`: exactly one error, `parse` "unclosed `(`" at 2:8; `get c` → `20` |
| 19 | 4 | `l = [` / `  1,` / blank / `  2` / `]`; `g =` / `    1` / blank / `    + 2`; `x = (1 +` / `# note` / `2` / `)` (all at column 0 after the first line) | `[1, 2]`; `3`, `check` ok; `3`, `check` ok |
| 20 | 4 | `eval '$5'`, `'5 $'`, `'¥5'` | `parse` at the symbol, "currency symbols are not supported; use ISO codes such as USD" |
| 21 | 4 | `eval '"a\qb"'`; `1__2`; `1_`; `1._5` | `parse` at 1:3 "unknown escape"; `parse` "invalid number" ×3 |
| 22 | 4 | `unit table`; a column `and`; `fn h(true) = 1`; `fn g(x y) = x` | `parse` at the word each |
| 23 | 4 | `# vinex 0.2` / `x = 1`; `# My model` / `# vinex 0.2` / `x = 1` | `check` exit 1, `parse` at 1:1 and at 2:1; `calc` leaves both files byte-identical |
| 24 | 4 | `# My model` / `# vinex 0.1` / `x = 1`; two blank lines then `# vinex 0.1`; a `.md` whose shared block starts `# vinex 0.2` | `warning[pragma]` at 2:1, `calc` inserts nothing; no warning; `parse` at that line, the block not evaluated |
| 25 | 4 | `table sales-2026` / `\| a \|` / `\| 1 \|` | `parse` at 2:7 |
| 26 | 4 | `unit dozen = 12` / `unit dozen = 13`; `rate EUR = 1.08 USD` / `rate EUR = 1.10 USD`; the same rate twice | `duplicate-name` at 3:6, hint naming line 2; message shows `1.08 USD`; identical: ok |
| 27 | 4 | `x = t select plan, plan` | `duplicate-name` at the second `plan` |
| 28 | 4 | `items` (`name`, `qty`); `a = IF(false, SUM(items.qtty), 1)` (and `sort by`, `select`); `b = IFERROR(SUM(items.qtty), 0)` | `check` exit 1, static `ref` at the column, hint `qty`; `get a` → `1`; `get b` → `!ref`, exit 1 |
| 29 | 4 | `examples/pricing.vx`: `set --get ltv churn=3%/month`; `set churn=3%/month --get 'ltv * 2'`; `set f.vx 't[k == "a=b"].v=5'`; `set f.vx 't[1].b==5'` | `ltv = 966.67 USD    (was 725 USD)`; `ltv * 2 = 1,933.33 USD    (was 1,450 USD)`; the cell is set; `usage` with the `= =5` hint |
| 30 | 4 | `fn f(a a) = a` / `r = f(1, 2)` | `r` is the `duplicate-name` error; no "unknown function" |
| 31 | 5 | A3's table | `t[1].qty` `24`, `t[1].spread` `0.0025`, `t[1].r` `0.25%`; `check` ok |
| 32 | 5 | `pm: ‰` column with `5`; `eval "0.005 to ‰" --json` | `5‰`, `t[1].pm == 0.005` `true`; `display_hint` `"permille"` |
| 33 | 5 | `zip: text` with `02134`, `true`, an empty cell, `""` | `"02134"`, `"true"`, `blank` (`LEN` → `!blank`), `""` (`LEN` → `0`) |
| 34 | 5 | `amt: USD` with `(500)`; untyped with `(500)` | `type` at the cell, hint "-500"; `"(500)"` |
| 35 | 5 | A24's table | two errors: `type` at 5:3 and `type` at 5:16 |
| 36 | 5 | `churn: %/month` with `4%`, `5 EUR` | `4%/month`; "column `churn` holds %/month values, found EUR" |
| 37 | 5 | `\| a \| b` / `\| 1 \| 2` | two columns; `u[1].b` → `2` |
| 38 | 5 | cells `1,000.123,456`, `0,001` untyped | text both |
| 39 | 5 | `\| p: percent \|`; an indented row; a `\|` alone header; a header with `# note` | `unknown-unit` hint `%`; `parse` "unexpected indentation"; `parse` "a table needs at least one column"; ok |
| 40 | 5 | `lst = [1, 2]`; `calc` | the line unchanged |
| 41 | 5 | `x = 1 +  # => 99` / `    2` / `lit = 5  # => 4` | `check` 2 stale warnings (lines 2, 4); `calc` → `x = 1 +` (trailing spaces removed) / `    2  # => 3` / `lit = 5`; second `calc` and `calc --check` change nothing |
| 42 | 5 | `x = 1 + 1  # TODO: syntax is "# => value" here`; `y = 1  # tip: write # => to see results`; `z = 2  # main KPI  # => 9`; `calc` | `x`, `y` gain `  # => 2` / `  # => 1` at the end, comments intact; `z`'s `9` → `2` |
| 43 | 5 | `t` with `b = a * 2`, row 1 `= 5`; `check --overrides` (and `--json`) | one override `t[1].b`, formula `5`, `column_value` `2`, exit 0 |
| 44 | 5 | `t[ISBLANK(since)].plan`; `t[n].plan` with top-level `n = 2` | the row with a blank `since`; row 2 |
| 45 | 5 | grid `g` with `  A1: 1`, `  A2: 2`, `  B1: 3`, `  C1: = SUM(A:A)`, `  C2: = SUM(1:1)`; `grid h` / `  A1:B1: 7`; `grid k` / `  XFE1: 5` (grid lines indented, as §10.1 requires) | `C1` `3`, `C2` `7` (A1 + B1 + C1); `parse` "a grid line is `REF: value`"; `parse` "past column XFD" |
| 46 | 6 | `r4.vx` (C4) plus `b = 1 EUR to USD`, and a separate `CHF`–`SEK` rate with `c = 1 CHF to SEK` | `check` exit 1, one static `rate-conflict` at line 6 listing the loop; `a` and `b` `!rate-conflict`; `c` converts; same result with the rate lines in reverse order |
| 47 | 6 | `rate EUR = 1.08 USD` / `rate USD = 0.5 EUR`; `rate EUR = 1.08 EUR` | `duplicate-name` at 3:6; `parse` |
| 48 | 6 | `users = 50` / `per_user = 100 USD/users` | `unknown-unit` at 3:20, hint "write `100 USD / users`" |
| 49 | 6 | `unit hour`; `unit Hour`; `unit box` / `unit boxes` | `duplicate-name` "`hour` is a built-in unit (`h`)"; ok; `duplicate-name` |
| 50 | 6 | `1 km*m`; `SQRT(4 km*m)` | `0.001 km^2`; `0.0632456 km` |
| 51 | 6 | `1 VED`; `1 ZWL`; `1.23456 CLF`; `2 XAU` | `1 VED`; `unknown-unit` hint `ZWG`; `1.2346 CLF`; `2 XAU` |
| 52 | 6 | `unit box`, `3 box * 1`; `unit key`, `3 key * 1`; `unit person (people)`, `2 person * 1` | `3 boxes`; `3 keys`; `2 people` |
| 53 | 6 | `2 centimetres to m`; `2 hrs to min`; `1 kilobyte to B` | `0.02 m`; `120 min`; `1,000 B` |
| 54 | 6 | `3 foo`; `3 usd` | hint "did you mean `foot`?"; hint `USD` only |
| 55 | 6 | `1 EUR to JPY` with no rate | hint "declare how many JPY one EUR is worth: `rate EUR = n JPY`" |
| 56 | 6 | `2026-01-01 + 24 h`; `+ 36 h` | `2026-01-02`; `type`, "dates move by whole days" |
| 57 | 6 | `eval "3 months to days" --json`; `eval "1 year to months"`; SPEC §13.2 `PMT`; a 1,000-row column `d = m to days`; a `days` column with a cell `1 month`; `t where d > 1 month` over a `days` column | one `convention` at 1:10, value `91.3106 days`; none; none; exactly one; one, at the cell; one, at the comparison |
| 58 | 7 | `0.0004 USD/kWh`; `0.015 USD`; `0.001%`; `0.000137 to %`; `12.345 USD`; `5.001 USD`; `0.125 USD`; `1/3 to %` | `0.0004 USD/kWh`; `0.015 USD`; `0.001%`; `0.0137%`; `12.35 USD`; `5 USD`; `0.13 USD`; `33.33%` |
| 59 | 7 | `1e30`; `2^200`; `1e-30`; `3.3e15 IDR`; `1e21 USD`; `1e-7`; `1e-6` | `1e30`; `1.60694e60`; `1e-30`; `3,300,000,000,000,000 IDR`; `1e21 USD`; `1e-7`; `0.000001` |
| 60 | 7 | `XLOOKUP(1/0, [1,2], [3,4])`; `SWITCH(1, 1/0, "x", "y")`; `TEXT(1/0, "0.00")`; `"a" & [1, 1/0]`; `"a" & t`; `XLOOKUP(5, [1 USD, 5 USD], [3, 4])`; `t sort by b` with `b` = `1/0` in row 2 | `div-zero` ×4; `type`; `unit-mismatch`; `div-zero` located at that cell |
| 61 | 7 | blank `x`: `CONCAT("a", x)`, `LEN(x)`, `x to km`, `SWITCH(x, 1, "a", "b")`, `XLOOKUP(x, t.a, t.b)`, `YEAR(x)`, `x == blank` | `blank` ×7 (the last with hint `ISBLANK(x)`) |
| 62 | 7 | `t` with `r` `EU`, blank, `US`; `eu = t where r == "EU"` | `blank` error naming row 2 and `r`, hint with `not ISBLANK(r) and …` and `(r ?? "") == …` |
| 63 | 7 | `x = [1, 1/0]`; `l = [1, [2, 1/0]]`; `check --json` | exit 1, `div-zero` with `names` `["x[2]"]` and `["l[2][2]"]`; `IFERROR(x, 0)` is the list |
| 64 | all | SPEC.md, README.md, `examples/` | `calc --check` passes; no diagnostic other than those the phase lists |

## 8. Phases

Every phase: strict TDD; SPEC updated in the same phase; the cases it delivers leave
`PENDING`. **Each phase review includes a differential run** — the pre-phase and phase
builds over SPEC, README, `examples/` and the fuzz corpora (`check --json`, `get` of every
top-level name, `calc` to stdout) — and every difference must belong to a class the phase
lists. **Each phase times its adversarial shapes** with release builds in
`scripts/perf.py` or the phase report (never as test assertions), against the pre-phase
build. Phases 1–3 replace draft 1's single contract phase (S13); each is a vertical slice a
user or agent can run.

### Phase 1 — JSON envelope, values and diagnostics

The thinnest contract: every command's `--json` gets the v1 envelope, the diagnostic shape
(with `cause` `[]` for now), nested error refs, number `value`/`fraction` rules and
`truncated`; top-level diagnostics for `check`/`calc` with `file` kept (B1);
`schema/v1.json` (open) and the closed overlay; `tests/common` validating every `--json`
run; `tests/contract.rs` with every case in `PENDING`; validator POC (D8). SPEC §14.3,
§14.4. Acceptance: cases 1–5.
Shapes: `get t --json` on a 100,000-row table with an error in every cell (size, memory);
`eval` of a 10,000,000-item list `--json`.

### Phase 2 — Error text and request errors

§12.3 layout for every command (`<expr>`/`<expr N>`, `affects` with cells — C35); `usage`
and `limit` request errors, clap errors as JSON, `--help`/`--version`; `inputs` (C21);
stale annotations as warnings everywhere and in every Markdown block (C32, C34), summary
capped; `annotations-unchecked`. SPEC §12.1, §12.3, §11.1 (stale), §14.1. Acceptance: cases
6–12.
Shapes: `check` on 100,000 stale annotations; `get` on a file with 100,000 stale
annotations (one capped line).

### Phase 3 — Where errors come from, and units that read back

`cause` chains (values, cells, calls; capped; POC); text `(through …)`; reciprocal units as
`s^-1` in display and JSON (C15); `unit` strings as unit expressions. SPEC §11.2 (units),
§12.2, §14.3. Acceptance: cases 13–15.
Shapes: case 13 at 1,000,000 rows; 50,000 values reading one error with `get --json` of all
of them.

### Phase 4 — Lexing, parsing and declarations

A12 (arguments), A15/A44/S12 (pragma), A17/A40 (continuation, D7), A21, A22, A30, A31, A32,
A35, A36, B-N4, N4 (static `ref`, winning at reading), C31 (`set` parsing, `--get`). SPEC
§4.1, §4.3, §4.4, §4.5, §6.2, §6.3 (duplicates), §9.6, §12.1, §12.2, §14.1, Appendix A.
Acceptance: cases 16–30.
Shapes: an unclosed `(` on line 2 of a 10 MB file (one error, linear); a 10 MB file of
indented continuation lines separated by blank lines; 100,000 declarations; 100,000
`items.col` references to known and unknown columns.

### Phase 5 — Tables, grids and annotations

A3, A4 (columns, display hint, `to ‰`), A7 (`check --overrides`), A13, A14, A24, A25, A26,
A33, A34, A38, A39, A41, `A:A`/`1:1`, B-S14, A18, A19, C10. SPEC §7.4, §8.2 (`‰`), §9.1–9.4,
§10.1, §11.1, §14.1, Appendix A. Acceptance: cases 31–45.
Shapes: a 100,000-row table with typed columns (`USD`, `%`, `bp`, `text`, `date`) and an
error in every cell (one diagnostic per cell, linear); `check --overrides` with 100,000
overrides; 100,000 stale annotations on multi-line declarations; `SUM(A:A)` over a
1,000,000-cell grid column.

### Phase 6 — Units, rates and the `convention` warning

C4, C12, C13 (static rate consistency per component), C9, C14, C16, C24 (ISO table and
script), C26, C27, C30, C33, C36, `convention` (all triggers of §1.3, request-first order).
SPEC §6.3, §8.3, §8.4, §8.5, §12.1, §17.2, Appendix A `unit_decl`. Acceptance: cases 46–57.
Shapes: 300 currencies with 10,000 rates (consistent, and with one conflict at the end); a
100,000-row computed column converting months to days in every row (one warning);
`get` of the last of 50,000 values each reading one converting value; a 100,000-row `SUM`
over mixed `month`/`day` quantities.
Noise check repeated on the implementation for every new error and warning of the phase,
hit lists in the phase report.

### Phase 7 — Values, blanks, errors and display

B-S4, B-S5, B-N5, C22, C11, C28 (display; §8.2 hint rule text), compact magnitudes and
display rounding (§1.5), `calc` writing them. SPEC §8.2, §9.6, §9.7, §11.2, §12.2, §14.4.
Acceptance: cases 58–63, and 64 for the whole milestone.
Shapes: displaying 50,000 values near 10^±10000 (no 10,000-digit formatting, also in JSON
`value`); `"a" & list` over a 10,000,000-item list with an error at the end; `SUM` over a
1,000,000-row column with a blank in every row.

## 9. Decisions for the human

### Real choices (each with a recommendation; ✱ = changed since draft 1)

| # | Decision | Recommendation |
|---|----------|----------------|
| D1 | Where an error is located when it is reported for another value | **Where it started** (the place to fix), with `cause` listing the values, cells and ✱ function calls (at the call site) it passed through |
| D2 ✱ | Rates that disagree | **Every loop of rates must agree**; a component with a conflict refuses every conversion in it (order-independent), with a hint to delete a rate. "A direct rate always wins" is dropped. Effectively rates form a tree. No loops in the corpus |
| D3 | Units with only negative exponents | **`5 s^-1`** (reads back with today's grammar) |
| D4 ✱ | Huge and tiny numbers | **Scientific form at 10²¹ and above and below 10⁻⁶** (JavaScript's thresholds: `1e-7` is `1e-7`, `1e-6` is `0.000001`; draft 1 had 10¹⁵), 6 significant digits; the JSON `value` keeps 34 |
| D5 ✱ | Small amounts in currency and percent | **3 significant digits when the value is below 10 units of its last decimal and rounding changes it** (`0.015 USD`, `0.0137%`); `5.001 USD` → `5 USD`, `12.35 USD` unchanged; display rounds half away from zero |
| D6 | `blank == blank` | **A `blank` error**, as §9.7 says; ✱ condition errors over blank cells hint both ways out, rows still never dropped silently |
| D7 ✱ | Blank lines and continuation | **One rule for value, `fn`, `unit` and `rate` declarations: blank lines never end one; a column-0 declaration or heading does**; tables and grids keep their own block rules (fixes A17 without breaking the 808 corpus files with blank lines in brackets; an indented line after a blank line now continues instead of silently splitting) |
| D8 | Validating the JSON Schema in tests | **A test-only dev-dependency** (`jsonschema` or `boon`, chosen by the phase 1 POC); fallback a small in-repo validator |
| D9 | `check`/`calc` diagnostics | **At the top level**, ✱ each keeping its `file` (also for `path`/`resource`) |
| D10 | `set --get` | **One value per flag, repeatable** (`--get a --get b`) |
| D11 | Custom-unit plurals | **English regular plural** (`boxes`, `keys`, `cities`), with `unit person (people)` |
| D12 ✱ | Schema evolution | **No changes within 0.1.x except bug fixes** (roadmap §2). The published schema is **open**: clients ignore unknown fields and treat unknown codes/types by `severity`/`display`, so 0.2 can add them under `"schema": 1`; tests validate against a closed overlay. Draft 1's "additive in 0.1.x" is withdrawn |
| D13 ✱ new | A column name statically known to be missing (`items.qtty`) | **Wins at the point of reading, like `unknown-name`**: `IFERROR` can't hide the typo in `get` either |

### Straightforward fixes (done as described unless you object)

- §1.4's remaining rules: operators in arguments (A12), annotation marker (A19, two
  spaces), table edge cases (A26, A38), pragma incl. later version lines and Markdown
  (A15, A44), `: percent` removed (A34), list errors at any depth count for exit codes
  (C22), date ± whole days (C36), index vs condition (B-S14), data-cell literals with empty
  `: text` cells blank (A3, A13, A14, A25, A33), per mille (A4), argument and blank rules
  (B-S4, B-S5), `select` duplicates (B-N4), lexical rules (A21, A22, A30–A32, A35, A36),
  annotations (A18, A39, C10), grids (A41, `A:A`, `1:1`), unit literals (C9, C16),
  built-in unit names, case-sensitive, and aliases (C14, C27), ISO 4217 from SIX List One
  (C24), hints (C30, C33).
- Output: §12.3 layout everywhere, `usage`/`limit` request codes, `inputs` errors and exit
  code, stale-annotation warnings everywhere (capped summary), `check --overrides`,
  `fraction` only within 1,000 digits, nested error values without `cause`.
- The `convention` warning exactly as roadmap §6 and roadmap D5 define it, with the
  triggers of §1.3.

## 10. Deviations during implementation

Each phase file's notes record its deviations in full (`plans/m3a-language-core/`). Phase 7's
user-visible ones:

- `ISERROR`, `ISNUMBER` and `ISTEXT` take a blank like `ISBLANK` (`ISNUMBER(x)` is
  `false`); aggregates take a blank given directly as well as in lists (`SUM(x, 1)` is 1).
- `XLOOKUP` and `SWITCH` match as `==` does, except that other kinds and error cells never
  match; a quantity of another dimension is `unit-mismatch` for both.
- `t sort by b` with an error cell is located where the error started (D1), the cell in its
  `cause`; case 60 asserted the cell's line and was corrected.
- A list holding an error is named once, from the first value holding it; another
  top-level value's own list is reported under that value's name.
- `&` with a table is a `type` error and reads no cell; the small-value rule's three digits
  carry into scientific form (`1.23e-7 USD`); `AVERAGE` keeps the percent hint.
