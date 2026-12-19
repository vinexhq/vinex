# vinex — Specification v0.1 (draft 2)

> A plain-text, reactive calculation format that LLMs and humans can both read,
> write, diff and trust. Spreadsheets, the way Markdown does documents.

Copyright © 2026 The vinex contributors. This specification is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Status: **draft**. Everything here may change before 1.0. Open questions are
collected in [§17](#17-open-questions).

---

## Contents

1. [Goals and non-goals](#1-goals-and-non-goals)
2. [Design principles](#2-design-principles)
3. [A first look](#3-a-first-look)
4. [Files and lexical structure](#4-files-and-lexical-structure)
5. [Values and types](#5-values-and-types)
6. [Declarations](#6-declarations)
7. [Expressions](#7-expressions)
8. [Numbers, precision and units](#8-numbers-precision-and-units)
9. [Tables](#9-tables)
10. [Grids](#10-grids)
11. [Result annotations and display](#11-result-annotations-and-display)
12. [Errors](#12-errors)
13. [Standard library](#13-standard-library)
14. [CLI](#14-cli)
15. [MCP server and agent integration](#15-mcp-server-and-agent-integration)
16. [Excel import and export](#16-excel-import-and-export)
17. [Open questions](#17-open-questions)
18. [Appendix A: grammar](#appendix-a-grammar)
19. [Appendix B: complete example](#appendix-b-complete-example)

---

## 1. Goals and non-goals

### Goals

- **Text-native.** A `.vx` file is UTF-8 text that reads well raw, renders
  sensibly as Markdown, and produces small, meaningful diffs.
- **Correct by default.** Exact decimal arithmetic, dimensional analysis on
  units and currencies, no silent coercions.
- **Reactive.** A file is a dependency graph, not a script. Declaration order
  does not matter; changing an input recomputes everything that depends on it.
- **Agent-first tooling.** A small CLI and MCP server with JSON output, stable
  error codes and error messages that tell the model how to fix the problem.
- **Safe to run.** Evaluation is pure: no network, clock or randomness, and
  file access limited to `import` inside a project root ([§14.6](#146-limits-and-safety)).
- **Excel round-trip.** Any `.xlsx` can be imported, verified against Excel's
  cached values. Any `.vx` can be exported, with every loss listed in a report.

### Non-goals (v0.1)

- Formatting, styling, charts, pivot tables, macros.
- A GUI. Renderers and editors may come later; the format must stand alone.
- Being a general-purpose programming language. No loops, no mutation, no I/O.
- Live data connectors inside the language (those belong to tooling).
- Temperatures and other units with offsets ([§17](#17-open-questions)).

---

## 2. Design principles

1. **Names, not coordinates.** `revenue - costs`, never `=B7-C7`. Grid
   coordinates exist only inside grids, as an import fallback ([§10](#10-grids)).
2. **Borrow syntax models already know.** Excel function names, Markdown
   tables, Python/JS-style operators. Invent nothing that isn't needed.
3. **Explicit over clever.** Currencies never convert implicitly. `TODAY()`
   doesn't exist; you declare `as_of = 2026-12-07`. `price + 7%` is an error with
   a hint, not a guess.
4. **One fact per line.** Inputs, formulas and results each live on one line.
   Commands that change a value (`set`, `add`, `delete`, `calc`) touch only the lines
   involved. Only `vinex fmt` realigns neighbouring lines ([§14.7](#147-formatting)).
5. **Computed output is never input.** Results written into the file
   ([§11](#11-result-annotations-and-display)) are ignored by the parser.
   Tools warn when they are stale.
6. **Partial failure.** One broken declaration does not prevent the rest of the
   file from evaluating.
7. **Strict by default, Excel-compatible where imported.** Named values and
   tables follow strict rules. Grids and `excel` tables follow Excel's
   coercion rules so imports can be faithful.

---

## 3. A first look

```vinex isolated
# vinex 0.1
# Pricing model for the Pro plan

price = 29 USD/month
churn = 4%/month
cac   = 180 USD

# Lifetime value of one customer
ltv     = price / churn  # => 725 USD
payback = cac / price    # => 6.2069 months
ltv_cac = ltv / cac      # => 4.0278

table customers
| plan | seats | seat_price: USD/month | mrr = seats * seat_price |
| ---- | ----: | --------------------: | -----------------------: |
| pro  |    12 |                    29 |            348 USD/month |
| team |    40 |                  23.2 |            928 USD/month |
| ent  |   200 |                    18 |         = 3000 USD/month |  # negotiated flat fee

total_mrr = SUM(customers.mrr)          # => 4,276 USD/month
big       = customers where seats > 20  # => table (2 rows)
```

The units do real work: `USD/month ÷ %/month` gives `USD`, and
`USD ÷ USD/month` gives `months`. A mistake such as `ltv = price * churn` would
show up immediately as a nonsensical unit.

---

## 4. Files and lexical structure

### 4.1 Files

- Extension: `.vx`. Media type: `text/x-vinex`. Encoding: UTF-8, LF or CRLF.
  A leading byte order mark (`EF BB BF`, which editors on Windows write) is
  accepted in `.vx` files, Markdown and stdin: it is not part of the first
  line, and a write keeps it at the start of the file, before a version line
  `calc` inserts. Text that isn't UTF-8 is a `parse` error, and nothing else from
  the file is printed (not even the line it is on); the file is never written
  (`calc`, `set --write`):
  - UTF-16 or UTF-32 — a byte order mark `FF FE` or `FE FF`, or a NUL byte
    among the first four bytes (with no UTF-8 byte order mark) — at 1:1:
    `this file is UTF-16 or UTF-32; vinex reads UTF-8`, hint `save it as UTF-8`;
  - a byte that isn't UTF-8, or a NUL byte, anywhere else (Markdown prose
    included), at the line and column of the first one: `invalid UTF-8: byte
    0xFF`, `a NUL byte (U+0000): this isn't UTF-8 text`.

  ```
  data.vx:2:5: error[parse]: invalid UTF-8: byte 0xFF
  ```
- Character properties (which characters make a name, NFKC, the invisible
  characters of [§4.2](#42-comments-headings-and-descriptions), case
  folding, look-alike skeletons and emoji sequences) are those of
  **Unicode 18.0**. A later Unicode version is adopted deliberately, as a
  language change.
- Version pragma on the first line: `# vinex 0.1`. If it is missing, tools
  assume the latest version and warn, and `vinex fmt` and `vinex calc` insert
  it. Files should always carry it, so results stay reproducible when
  semantics change. The rules:
  - The pragma is the **first non-blank line** (after a byte order mark).
    There, `# vinex` followed by text starting with a digit must be exactly
    `N.N` (trailing spaces allowed); anything else (`# vinex 0.1 pricing
    model`, `# vinex 1`) is a malformed version line, a `parse` error.
  - A later line of the file's leading comment block (the comment and blank
    lines before the first declaration) counts only when it is exactly
    `# vinex N.N`; `# vinex 2 seats per user` there is a comment.
  - A version other than 0.1 is a `parse` error at its line ("this file is
    written for vinex 0.2; this vinex reads 0.1"), and so is a malformed
    one: nothing else in the file is read, evaluated or written (`calc` and
    `set --write` leave it byte-identical), and `get`, `eval -f` and `set`
    exit 1 with every requested value being that error (a `set` with only
    `--rate EUR=…` requests `--rate EUR`); `explain` exits 1 with that error
    alone, naming nothing (the name isn't looked up).
  - A `# vinex 0.1` that isn't the first non-blank line warns `pragma` ("the
    version line must come first", or "a second version line" when the first
    already is one); `calc` doesn't insert a second one.
  - Markdown documents need no pragma. A `# vinex X.Y` at the start of a
    `vinex` block is the pragma of that block's namespace (the shared
    namespace for shared blocks), refused the same way for another version
    ("this block is written for vinex 0.2; …").

  ```console
  $ vinex check old.vx
  old.vx:1:1: error[parse]: this file is written for vinex 0.2; this vinex reads 0.1
   1 | # vinex 0.2
     | ^^^^^^^^^^^
  old.vx: failed, 1 error(s)
  ```
- vinex code may also be embedded in Markdown as fenced blocks
  ([§14.5](#145-markdown-files)).

### 4.2 Comments, headings and descriptions

- `#` starts a comment that runs to end of line, except inside a string and
  inside a table cell ([§9.1](#91-syntax)). In grid cells it does start a
  comment, so quote grid text containing `#` ([§10.1](#101-syntax)).
- A line starting with `##` is a **section heading** (`## Assumptions`).
  Tools report the section each declaration belongs to.
- A block of `#` comment lines **immediately above** a declaration (no blank
  line between) is its **description**. A section heading or a blank line ends
  the block, so in `# note` / `## Assumptions` / `price = …`, "note" is not
  the description of `price`. Tools expose descriptions in `vinex inputs`, `vinex explain`
  and MCP results.
- `# =>` at the end of a declaration line begins a result annotation
  ([§11](#11-result-annotations-and-display)). On a line of its own it is an
  ordinary comment.
- **Characters that change how text displays** are refused wherever they are
  — comments, descriptions, headings, row comments, strings, cells, code and
  vinex fence lines ([§14.5](#145-markdown-files); Markdown prose is not
  checked) —
  so a file means what it looks like (Trojan Source, CVE-2021-42574). Each is
  a `parse` error at the character, naming it, with a hint giving its `\u{…}`
  escape; `calc` leaves a line holding one as it is (it doesn't rewrite its
  annotation or computed cells), so the error stays until a person fixes it:
  - **reordering controls**: the bidirectional embeddings, overrides and
    isolates U+202A–U+202E and U+2066–U+2069;
  - **line-structure controls**: C0 control characters except tab, DEL, C1
    (U+0080–U+009F, among them U+0085 NEXT LINE), U+2028 LINE SEPARATOR and
    U+2029 PARAGRAPH SEPARATOR;
  - **tag characters** U+E0000–U+E007F, invisible copies of ASCII. The
    subdivision flags (🏴 + tags, the flag of Scotland) are made of them:
    write those tags escaped in text (`"🏴\u{e0067}\u{e0062}…\u{e007f}"`).

  Comments may hold the other **invisible characters** (every other
  `Default_Ignorable_Code_Point`: zero width space, ZWNJ, ZWJ, the marks
  U+200E, U+200F and U+061C, word joiner, U+FEFF after the start of the file,
  variation selectors, Hangul fillers…) and middle dots, because real prose
  needs them (ZWNJ in Persian, RLM in Hebrew, emoji variation selectors).

  ```
  model.vx:2:8: error[parse]: U+202E RIGHT-TO-LEFT OVERRIDE can make code display differently than it runs
   2 | # note \u{202e} here
     |        ^^^^^^^^
    hint: to keep it in text, write `\u{202e}`; otherwise delete it
  ```

### 4.3 Identifiers and keywords

- Identifiers ([UAX #31](https://www.unicode.org/reports/tr31/)): a run of
  letters, digits, marks, `_` and compatibility characters (`²`, `ｐ`,
  `𝑝`) is normalised to **NFKC** first; the result must then be
  `[\p{XID_Start}_][\p{XID_Continue}]*` with no invisible character or
  middle dot ([§4.2](#42-comments-headings-and-descriptions); `a·b` would read
  as `a` times `b`), otherwise it is a `parse` error. Unicode letters are
  allowed (`preço`, `receita_total`). Convention: `snake_case`.
- **A name is its NFKC form**, wherever it is written — declarations,
  references, `$name` and `@name`, column headers, parameters, units, CLI
  name arguments: `café` written precomposed or as `cafe` and a combining
  accent is one name; fullwidth `ｐｒｉｃｅ` and math italic `𝑝𝑟𝑖𝑐𝑒` are
  `price`; `x²` is `x2`; the micro sign `µ` is Greek `μ`; the ohm sign `Ω`
  is the letter `Ω`, so declaring both is a `duplicate-name` error. Output
  shows the normalised name; `calc` and `set` never rewrite how a name is
  written. Text values are never normalised.

- Case-sensitive. `vinex check` warns `case-name` when two names declared
  in the same scope, each at least three characters long, differ only by
  case (after NFKC, by Unicode default case folding): `Price` and `price`;
  `straße` and `STRASSE`; two columns `Total` and `total` of one table.
  Shorter names are notation (`T` and `t`, `m` and `M`) and don't warn. Top-level names (values, functions, tables, grids),
  units, the parameters of one function and the columns of one table are
  each a scope: a column `Total` and a value `total` don't warn. One warning
  per group, at its second name.
- **Look-alike names** warn `confusable-name`: two declared names whose
  [UTS #39](https://www.unicode.org/reports/tr39/) skeletons are equal
  (`price` and `prіce` with a Cyrillic `і`), compared over every name the
  file declares — values, functions, parameters, tables, columns, grids and
  units, with a unit's plural (`ѕeats` looks like `seats`, the plural of
  `unit seat`) — and the built-in functions and units with their aliases
  (`ѕ` looks like the unit `s`),
  when at least one of them isn't ASCII (`rn` and `m`, or `I` and `l`, are
  ordinary names). Built-in function names are case-insensitive, so they
  are compared in lowercase and in uppercase: `fn аbs` and `fn АВЅ`
  (Cyrillic) both look like `ABS`; declared names, functions included, are
  compared as written. One warning per group of look-alikes, listing the
  others (at most 20, then "and N more"). It is on the declared name that
  mixes scripts most — the most characters outside the script most of its
  letters are in (`größе` with a Cyrillic `е`, not `größe`), the later one
  if several do — and its hint names the first character where it differs
  from the name that mixes them least:

  ```console
  $ cat conf.vx
  # vinex 0.1
  price = 1
  prіce = 2
  $ vinex check conf.vx
  conf.vx:3:1: warning[confusable-name]: `prіce` looks like `price` (line 2)
   3 | prіce = 2
     | ^^^^^
    hint: `prіce` has U+0456 (Cyrillic) where `price` (line 2) has U+0069
  conf.vx: ok, 1 warning(s)
  ```

  A few Greek letters are look-alikes of Latin ones under UTS #39 and warn
  beside them, as they should: `ρ` and `p`, `ν` and `v`, `γ` and `y`, `υ`
  and `u`, `ο` and `o`; `Β` or `Ι` alone looks like the unit `B` or `l`.
  Spell one out (`rho`). Most Greek letters (`α β δ μ σ τ φ ω Δ Σ Ω`) look
  like no Latin letter and are quiet.
- **Reserved words** (never usable as names): `and or not true false blank`.
  In Excel mode (grids and `excel` tables, [§10.2](#102-excel-mode)) `TRUE` and
  `FALSE`, in any letter case, are the booleans in formulas; `$TRUE` reaches a
  top-level value of that name. Outside Excel mode `TRUE` is an ordinary name (an
  undeclared `TRUE` is `unknown-name` with the hint "did you mean `true`?").
- Keywords, reserved or contextual, are ASCII: a name whose NFKC form is one
  (`𝐭𝐫𝐮𝐞`, `ｔｏ`), or whose UTS #39 skeleton is one's (`truе` or `lіmit`,
  with a Cyrillic letter), is a `parse` error ("looks like the keyword
  `true`"): `IF(truе, 1, 2)` would read as `IF(true, 1, 2)`.
- **Contextual keywords** are ordinary identifiers everywhere else:
  - `table grid fn import unit rate` start a declaration only at the start of
    a line and only when the next token is not `=`. So `rate = 5%` and
    `limit = 100 USD` are ordinary value declarations.
  - `to where sort by asc desc select limit` are operators only in operator
    position, that is directly after a complete operand. In operand position
    they are names: `t where seats > limit limit 5` is legal, if unkind.
  - Unit names may not be keywords, reserved or contextual (`unit table` is
    a `parse` error at `table`); columns and parameters may not be reserved
    words (a column `and`, `fn h(true)`).
- Table and grid names must be identifiers: `table sales-2026` is a `parse`
  error at the name, and the block is skipped.
- Built-in function names are case-insensitive (`SUM`, `sum` and `Sum` are the
  same; a function you declare can't take one of them, [§6.2](#62-functions));
  `vinex fmt` writes built-in functions in uppercase.
- Names shaped like cell references (`Q1`, `FY27`, `H2`) are ordinary
  identifiers outside grids. Inside grids see [§10](#10-grids). In 0.1 a
  name that only looks like a cell reference (`А1`, with a Cyrillic `А`) is
  not reported: grids are unstable in 0.1.

```vinex isolated
# vinex 0.1
ｐｒｉｃｅ = 10
x² = 3
total = price * x2   # => 30
```

### 4.4 Literals

| Kind      | Examples                                    | Notes |
|-----------|---------------------------------------------|-------|
| Number    | `42`, `3.14`, `1_000_000`, `1.5e6`, `.5`    | `.` is always the decimal point. In expressions `_` is the only digit separator, because `,` separates function arguments. `_` goes only between two digits: `1_`, `1__2`, `1_.5` and `1._5` are `parse` errors ("invalid number"), wherever a number is read. Data cells also accept `,` grouping ([§9.3](#93-data-cells)). At most 1,000 digits, leading zeros included (exponent digits, `_` and `,` not counted), and a non-zero number's magnitude must be within 10⁻¹⁰⁰⁰⁰ … 10¹⁰⁰⁰⁰, bounds included. In an expression, only the value counts, after `%`, `‰` or a dimensionless unit has scaled the written number: `1e-10000%` is out of range, `1e10002%` (exactly 10¹⁰⁰⁰⁰) is not. In a data cell, the written number must be in range too, so `1e10002` in a `%` column is a `limit` error. Otherwise a `limit` error. This applies wherever a number is read: expressions, data and grid cells, `VALUE()`, CLI values. |
| Percent   | `7%`, `0.5%`, `4%/month`                    | `7%` ≡ `0.07`, dimensionless, shown as a percent. `%` and `‰` attach to the number with no space. |
| Basis points | `25 bp`                                  | `bp` is an ordinary unit word: `25 bp` ≡ `0.0025`. |
| Quantity  | `29 USD`, `5 km/h`, `9.81 m/s^2`            | A number, a space, then a unit expression ([§8.3](#83-units)). |
| Text      | `"hello"`, `"say \"hi\""`, `"\u{e9}"`        | Escapes: `\" \\ \n \t \|`, and `\u{…}` with 1 to 6 hex digits naming a Unicode scalar value (`\u{1b}` is ESC); a malformed `\u{…}` is a `parse` error, and so is any other escape (`\q`, `\r`: "unknown escape"). A string ends on its line: a line break inside the quotes is a `parse` error ("text can't span lines"); write `\n`. Reordering, line-structure and tag characters written raw are `parse` errors ([§4.2](#42-comments-headings-and-descriptions)); their escapes (`\u{202e}`, `\u{2028}`) are the way to put them in text. Any other invisible character written raw in a string or a bare text cell is kept, with a warning (`invisible-text`, once per declaration, table column or grid), except inside an emoji (UTS #51): a zero width joiner inside a recognised emoji ZWJ sequence (`RGI_Emoji_ZWJ_Sequence` of Emoji 18.0, with VS16 and skin tones on the emoji that take them; VS15 or a skin tone elsewhere breaks it), and VS15/VS16 right after an `Extended_Pictographic` character or before the keycap mark U+20E3 (`"👨‍👩‍👧 ❤️ 🏳️‍🌈 1️⃣"`). Anywhere else a joiner or a variation selector is an invisible character like any other: `"admin"` + U+200D warns and displays as `"admin\u{200d}"`, and so does a joiner between two emoji that no recognised sequence joins (`"👍\u{200d}👍"` shows as two thumbs, unlike `"👍👍"`). Text is displayed with the same escapes, control characters included ([§14.6](#146-limits-and-safety)), so displayed text reads back as the same text. |
| Boolean   | `true`, `false`                             | |
| Date      | `2026-12-07`                                | `YYYY-MM-DD`, from `0001-01-01` to `9999-12-31`. Four or more digits, `-`, digits, `-`, digits with no spaces is always a date token (`2026-1-5`, `20260-01-01` too); anything but a valid `YYYY-MM-DD` date in that range is a `parse` error, never subtraction. Write `2026 - 12 - 7` for subtraction. A shorter first group is a number: `100-20-5` is `75`. |
| Blank     | `blank`                                     | Rarely needed; empty table cells are blank. |
| List      | `[1, 2, 3]`, `[10 USD, 20 USD]`             | |

Currency **symbols** (`$`, `€`, `R$`) are not supported, because `$` is
ambiguous (USD, CAD, AUD…). Use ISO 4217 codes. `$` before a digit, a space
or the end of the expression, and any currency symbol character (Unicode
category `Sc`: `€`, `¥`, `₹`, `₩`…) outside text, is a `parse` error at the
symbol: "currency symbols are not supported; use ISO codes such as USD".

```vinex isolated
# vinex 0.1
week_before = 2026-01-01-7 days   # => 2025-12-25
n           = 100-20-5            # => 75
escaped     = "a\u{1b}" & "b"     # => "a\u{1b}b"
length      = LEN(escaped)        # => 3
```

```
error[parse]: 2026-02-29 is not a valid date (February 2026 has 28 days)
  | 2026-02-29
  | ^^^^^^^^^^
  hint: for subtraction, put spaces around `-`: 2026 - 02 - 29
```

### 4.5 Lines and continuation

Each declaration starts at column 0. A value, `fn`, `unit` or `rate`
declaration continues onto each following line that is **blank**,
**indented**, or — while a `(` or `[` is open — at column 0, **unless** that
line starts a declaration (`name =`, not `==`; `table`, `grid`, `fn`, `unit`,
`rate` or `import` followed by a name or path) or a `##` heading, at column 0
or indented. An indented line that starts a declaration, or starts with `=`
(not `==`), is a declaration indented by mistake: it ends the one above and
is itself a `parse` error, "unexpected indentation". Blank and
comment lines at its end aren't part of it. Inside an open bracket a
column-0 `)`, `]` or `# comment` line continues it. An indented comment line
after a declaration is a comment, not part of it:

```vinex skip
gross_margin =
    (revenue - cogs)

    / revenue
```

A bracket still open where the declaration ends is a `parse` error at the
bracket, "unclosed `(`" (or `[`), and the next declaration is read as usual:

```vinex skip
a = SUM(1, 2        # error[parse]: unclosed `(`, at the `(`

b = 10              # still declared
```

So a missing `)` reaches no further than the next column-0 declaration or
heading. Tables end at the first line that doesn't start with `|`
([§9.1](#91-syntax)); grids at the first non-blank line that isn't indented
([§10.1](#101-syntax)).

```vinex isolated
# vinex 0.1
total = SUM([
  1,

  2
]) +
    3

    + (4 +
# a comment inside the bracket
5
)  # => 15
```

Expressions nest at most **256** deep: each open bracket, function call, index
and each operator of a unary chain (`-`, `+`, `not`, the right side of `^`)
counts one level. A chain of binary operators (`1 + 1 + … + 1`, `a * b * c`)
is not nesting and doesn't count; very long chains are bounded separately in
a later version (until then about 100,000 operators in one expression can
exhaust the stack). Deeper nesting is a static `limit` error
("expression is nested more than 256 deep") at the token that opens the 257th
level.

---

## 5. Values and types

| Type      | Description |
|-----------|-------------|
| `number`  | Exact rational with an optional **unit** and a display hint. "Quantity" just means a number with a unit. |
| `text`    | Unicode string. |
| `bool`    | `true` / `false`. |
| `date`    | Calendar date (proleptic Gregorian, no time zone). Date-times are deferred. |
| `blank`   | The absence of a value (an empty cell). |
| `error`   | A runtime error value with a code ([§12](#12-errors)). |
| `list`    | Ordered sequence of values. A table column is a list. |
| `row`     | One table row; fields accessed with `.col`. |
| `table`   | Named columns of equal length. |

Outside Excel mode there is no implicit conversion between types:

- `"5" + 1` is a `type` error; use `VALUE("5") + 1`.
- `true + 1` is a `type` error; use `IF(flag, 1, 0)`.
- `IF(seats, …)` is a `type` error: conditions must be `bool`. Write
  `IF(seats > 0, …)`. So must the conditions of `IFS` and the arguments of `AND`,
  `OR`, `XOR` and `NOT` (`AND(1)` is a `type` error).
- Text comparison is case-sensitive: `"a" == "A"` is `false`. Use
  `LOWER(a) == LOWER(b)` for a case-insensitive comparison.
- Text orders by Unicode code point, case-sensitive like `==`, in `<`, `>`, `<=`, `>=`
  and `sort by`: `"Zebra" < "apple"` is `true`. Text compares code point by code
  point, so a prefix orders first (`"" < "a"`, `"a" < "aa"`). Values of different
  kinds don't order: `"a" < 1` is a `type` error. A case-insensitive `<` would disagree
  with `==`, and collations depend on versioned tables. For another order, sort by a
  computed column (`key = LOWER(name)`). `MIN` and `MAX` take numbers and dates: text
  there is a `type` error. Excel mode compares the lowercase text
  ([§10.2](#102-excel-mode)).
- The one exception: the character functions (`LEN`, `LEFT`, `RIGHT`, `MID`, `FIND`,
  `SUBSTITUTE`, `UPPER`, `LOWER`, `PROPER`, `TRIM`) read a plain number (also a percent
  or per mille) as its canonical text, the JSON `value` of [§14.3](#143-json-output):
  `LEN(1234567)` is `7`. A quantity with a unit, a date or a bool there is a `type`
  error ([§13.3](#133-text-functions)).

Grids and `excel` tables use Excel's rules instead ([§10.2](#102-excel-mode)).

---

## 6. Declarations

A file is a set of top-level declarations. Value, function, table, grid and
import-alias names share one namespace and must be unique (`duplicate-name`).
Order is irrelevant.

### 6.1 Values

```vinex skip
name = expression
```

A value declaration is an **input** if its expression references no names and
calls no functions (literals and operators only, e.g. `fee = 2 * 5 USD`).
Otherwise it is a **formula**. `vinex set` acts on inputs; it overrides
formulas only with `--force`.

### 6.2 Functions

```vinex skip
fn margin(revenue, cost) = (revenue - cost) / revenue
fn with_tax(amount, rate) = amount * (1 + rate)
```

- Pure, single-expression. Parameters shadow top-level names.
- May reference top-level names and other functions.
- Recursion, direct or indirect, is a `cycle` error
  ([§6.6](#66-dependency-graph)).
- User function names follow identifier rules and are case-sensitive. A
  name that is a built-in function's in any case (`fn abs`, `fn Sum`) is a
  `duplicate-name` error ("`abs` conflicts with the built-in function
  `ABS`"): built-in names are case-insensitive, so `abs(…)` and `ABS(…)`
  would call different functions.
- Parameters are names separated by commas (`fn g(x y)` is a `parse` error
  at `y`), each at most once (`fn f(a, a)` is `duplicate-name`), and none a
  reserved word (`fn h(true)` is a `parse` error at `true`).
- A call to a function whose declaration was rejected is that
  declaration's error, never "unknown function":

  ```console
  $ cat f.vx
  # vinex 0.1
  fn f(a, a) = a
  r = f(1, 2)
  $ vinex get f.vx r
  f.vx:2:9: error[duplicate-name]: parameter `a` appears twice in `f`
   2 | fn f(a, a) = a
     |         ^
    affects: r
  ```

### 6.3 Units and rates

```vinex skip
unit seat                       # new base dimension
unit dozen = 12                 # dimensionless scale
unit sprint = 2 weeks           # derived from an existing unit

rate EUR = 1.08 USD             # currency rate, see §8.5
```

A unit's size and a rate must be positive: `unit z = 0 m`, `unit z = -2 m`,
`rate EUR = 0 USD` and `rate GBP = -2 USD` are `domain` errors at the
declaration ("a unit's size must be positive", "a rate must be positive"),
and so is `vinex set --rate "EUR=0 USD"` (a usage error, exit 2). A derived
unit's dimensions follow the unit-exponent limit of [§8.3](#83-units):
`unit b = 1 a^100` where `a` is `m^100` is a `limit` error. A unit's size, in
its base units, is a number like any other: within 10⁻¹⁰⁰⁰⁰ … 10¹⁰⁰⁰⁰, or a
`limit` error at the declaration ("a unit's size is out of range"). Every
conversion factor (between units, a rate to a power, or a chain of rates) is
estimated before it is built: a factor or a result beyond 10^±10000 is a
`limit` error, so `unit a = 1e9000 m` is valid but `1 a^100 to m^100` is not.

A unit's name must not be a built-in unit name or alias ([§8.3](#83-units);
compared case-sensitively, as unit names are): `unit hour` is a
`duplicate-name` error, "`hour` is a built-in unit (`h`)", while `unit Hour`
is a new unit. A declared unit is written in the plural for any amount but 1,
and accepted in the plural on input: English's regular plural, `+es` after
`s`, `x`, `z`, `ch` or `sh` (`box` → `boxes`), a consonant and `y` becoming
`ies` (`city` → `cities`, but `key` → `keys`), otherwise `+s`. Another plural
is declared in parentheses after the name: `unit person (people)`, and
`unit dozen (dozen) = 12` for one that doesn't change. A unit named like
another unit's name or plural (`unit box`, then `unit boxes`) is a
`duplicate-name` error.

```vinex isolated
# vinex 0.1
unit box
unit person (people)
unit dozen (dozen) = 12
crates = 3 box * 1              # => 3 boxes
team   = 2 people + 1 person    # => 3 people
eggs   = 2 dozen to dozen       # => 2 dozen
```

A unit or rate declared twice must be declared the same way: identical
duplicates are allowed (as across imports, [§6.5](#65-imports)), differing
ones are a `duplicate-name` error at the later name in file order (whatever
order units are resolved in), the hint naming the line of the first, which
is the one that applies. A rate is shown as the first declaration writes it:

```
rates.vx:3:6: error[duplicate-name]: rate EUR is already declared as 1.08 USD
 3 | rate EUR = 1.10 USD
   |      ^^^
  hint: first declared on line 2
```

One rate converts both ways, so a pair declared in both directions
(`rate EUR = 1.08 USD`, then `rate USD = 0.93 EUR`) is a `duplicate-name`
error at the later name ("the rate between USD and EUR is already declared
as rate EUR = 1.08 USD", hint "first declared on line 2; one rate converts
both ways"), and a rate from a currency to itself (`rate EUR = 1.08 EUR`) is a
`parse` error.

```vinex isolated
# vinex 0.1
unit planck        = 1.616255e-35 m
unit planck_volume = 1 planck^3
v = 1e100 planck_volume to m^3 > 0 m^3   # => true
```

### 6.4 Tables and grids

`table name` and `grid name` blocks declare tables ([§9](#9-tables)) and grids
([§10](#10-grids)).

### 6.5 Imports

```vinex skip
import "assumptions.vx" as a
import "shared/fx.vx" as fx

price_eur = a.price to EUR
```

- Paths are relative to the importing file and must resolve, after following
  symlinks, inside the **project root** ([§14.6](#146-limits-and-safety)).
  Anything else is an `import` error. No URLs.
- Imported names are accessed through the alias only.
- `unit` and `rate` declarations are the exception: they take effect in the
  importing file too. Declaring the same unit or rate twice, across files or
  within one, is allowed only if the definitions are identical; otherwise it
  is a `duplicate-name` error.
- `vinex set` on the importing file cannot change an imported input; it
  must target the file that declares it.
- Import cycles are an `import` error.

### 6.6 Dependency graph

Evaluation is **demand-driven**: a value, cell or column is evaluated when
something reads it, once. Only what is actually read is a dependency: `IF`
reads only the branch it takes ([§7.3](#73-conditionals)). Dependencies are
per **cell**, not per table, so a computed column may read earlier rows of
its own table ([§9.5](#95-name-resolution-inside-a-row)). A table value is a
view whose cells are read only when used, so a table operator depends only on
the columns it reads ([§9.6](#96-table-operators)). Long chains, such as a
running balance over a million rows, need no recursion.

A **cycle** is a value, cell or column that, while being evaluated, reads
itself, directly or through what it reads. Each member of the cycle is a
`cycle` error with the cycle's path (`a → b → c → a`), starting at the member
that comes first in the file and located at its formula. A dependency in a
branch that isn't taken doesn't count:

```vinex isolated
# vinex 0.1
use_b = false
a = IF(use_b, b, 1)  # => 1
b = a + 1            # => 2
```

**A cycle wins at the point of reading.** A value that reads a member of a
cycle is that `cycle` error too, whatever it does with what it read:
`IFERROR`, `ISERROR` or `COUNT` can't turn a cycle into something else
([§12.2](#122-semantics)). So a file's values never depend on which value is
evaluated first:

```vinex skip
a = IFERROR(b, 0)   # !cycle: circular dependency: a → b → a
b = a + 1           # !cycle, the same error
c = ISERROR(a)      # !cycle, the same error
```

**Function recursion** is found within the evaluation of one value: a call to
a function that is already being called while evaluating that value is a
`cycle` error that gives the call path (`f → g → f`).
Calling a function again while evaluating a different value it reads is not
recursion:

```vinex isolated
# vinex 0.1
fn f(x) = IF(x > 0, x + a, 0)
b = f(1)  # => 1
a = f(0)  # => 0
```

`check` reports each cycle once, at its first member. A cycle inside a
computed column is reported once for the formula, with the number of cells it
affects. A table indexing its own rows with a computed index
(`sales[ROW() + 1].revenue`) and `INDIRECT`/`OFFSET` in grids
([§10.3](#103-evaluation)) can make a cycle on some cells only; `PREV()` only
looks backwards, so it can never make one.

---

## 7. Expressions

### 7.1 Operators (highest precedence first)

| Level | Operators | Assoc. | Notes |
|---|---|---|---|
| 1 | literal, name, `( )`, call `f(x)`, member `a.b`, index `a[i]` | left | |
| 2 | `??` | left | `x ?? d`: `d` if `x` is blank, otherwise `x`. Binds tightly: `a ?? 0 + b ?? 0` is `(a ?? 0) + (b ?? 0)`, and `x ?? 2 * 3` is `(x ?? 2) * 3`, unlike JS and C#. The right side may have a sign: `x ?? -1`. |
| 3 | `^` | right | `2^3^2 = 2^9`. Excel is left-associative; the importer adds parentheses. |
| 4 | unary `-`, `+` | — | **`-2^2 = -4`** (maths convention; Excel gives `4`, so the importer adds parentheses) |
| 5 | `*`, `/` | left | |
| 6 | `+`, `-` | left | |
| 7 | `to` | — | Unit conversion ([§7.2](#72-conversion-with-to)). |
| 8 | `&` | left | Text concatenation; numbers are formatted with their display rules (in Excel mode, Excel's General format: [§10.2](#102-excel-mode)). |
| 9 | `==` `!=` `<` `<=` `>` `>=` | none | `<>` accepted as `!=`; `fmt` rewrites it. Chaining `a < b < c` is a parse error. |
| 10 | `not` | — | |
| 11 | `and` | left | Short-circuit. |
| 12 | `or` | left | Short-circuit. |
| 13 | `where`, `sort by`, `select`, `limit` | left | Table operators ([§9.6](#96-table-operators)). |

`=` is **only** declaration. Equality is `==`. A single `=` inside an
expression is a `parse` error with the hint "use `==` for comparison".

### 7.2 Conversion with `to`

`x to unit` converts the **whole arithmetic expression on its left**:
`a + b to km` is `(a + b) to km`. Because a unit expression contains no spaces
([§8.3](#83-units)), the unit ends at the first space. Arithmetic may not
follow a `to` clause without parentheses:

```vinex skip
total = (a to km) + (b to km)       # ok
total = a to km + b to km           # parse error, hint: add parentheses
label = "ARR: " & total_arr to EUR  # ok: `to` binds tighter than `&`
```

`to %` and `to %/month` convert to percent display, `to ‰` to per mille
([§8.2](#82-percent)).

### 7.3 Conditionals

Use Excel's functions, which every model knows:

```vinex skip
discount = IF(seats >= 100, 20%, IF(seats >= 20, 10%, 0%))
tier     = IFS(seats >= 100, "enterprise", seats >= 20, "team", true, "pro")
```

`IF` evaluates only the branch it takes, so the other one may contain an error.

### 7.4 Member and index access

- `module.name`: imported name
- `table.col`: column as a list
- `table[3]`: 3rd row (**1-based**, like Excel); `table[-1]` is the last row
- `table[plan == "pro"]`: the **single** row matching the predicate.
  No match → `not-found`; more than one → `ambiguous`.
- **Index or condition.** `t[…]` is a row condition when it names a column
  of `t` (a bare name read as [§9.5](#95-name-resolution-inside-a-row) step
  1, outside conditions nested in it), and otherwise a row index:
  `t[ISBLANK(since)]` is a condition, `t[n]` with a top-level `n` an index.
  A nested `u[…]` of a declared table `u` is decided by the same rule, and
  when it is an index its names count for the outer bracket: in
  `t[u[k].x == 20]`, `u` having no column `k`, `k` is `t`'s column and the
  bracket a condition. A nested `where`, or `…[…]` of anything else, is
  taken as a condition.
  A condition must be `true` or `false` for each row ("the row condition
  must be true or false", with a hint naming the column that makes it one
  and how to write a row number instead: `[@parent]` for the current row's
  value, `[$parent]` for a top-level one), an index a whole number ("a row
  index must be a whole number", with a hint saying the bracket names no
  column of the table).

```vinex isolated
# vinex 0.1
table subs
| plan | since: date |
| ---- | ----------- |
| a    | 2026-01-01  |
| b    |             |
n       = 1
first   = subs[n].plan                 # => "a"
undated = subs[ISBLANK(since)].plan    # => "b"
```
- `row.col`: field of a row
- `list[i]`: element (1-based)
- `grid.B2`, `grid.B1:B12`: grid cell or range ([§10](#10-grids))

---

## 8. Numbers, precision and units

### 8.1 Exact arithmetic

Numbers are **exact rationals**. `0.1 + 0.2 == 0.3` is `true`.
`1 / 3 * 3 == 1` is `true`.

Three rules bound every number:

1. **Exact while small.** A number stays an exact fraction while its
   numerator and denominator have at most **1,000 digits** each.
2. **Rounded during the computation, not after.** A value becomes an
   **inexact** decimal with 34 significant digits (IEEE 754 decimal128
   precision, rounded half to even) when an operation's result is irrational (`SQRT`, `LN`, `EXP`,
   `LOG`, `^` with a non-integer exponent, and the solvers `IRR`, `XIRR` and
   `RATE`), or when its exact result would pass the 1,000-digit bound (long
   compounding chains, for example). Such results are computed inexactly
   rather than built exactly and then rounded. `x^n` with an integer `n` of
   any size uses repeated squaring, about log₂ n multiplications; once past
   the bound, intermediate values carry 34 + ⌈log₁₀ n⌉ + 10 digits, so at
   least 30 digits of the result are correct. Finance compounding
   (`(1 + rate)^n` in `PMT`, `PV`, `FV`) uses the same power. `NPV` adds its
   values from the last, dividing by `1 + rate` after each: computed exactly
   while `(1 + rate)^n` and the sum stay within the bound (then rounded to
   34 digits if any value is inexact), otherwise with the same working
   digits, so its error is below 10⁻³⁰ of the largest partial sum (not of
   the result, which cancellation can make far smaller): a few operations
   per value, and a tail too small to count is never built.
3. **A fixed magnitude range.** Every non-zero number has magnitude between
   10⁻¹⁰⁰⁰⁰ and 10¹⁰⁰⁰⁰, bounds included. A result outside it is a `limit`
   error ("result is out of range (beyond 10^10000)", or "below
   10^-10000"); powers are refused before they are built. The bound is on
   results: the quotient inside `MOD`, `FLOOR` and `CEILING` may be smaller
   ([§13.4](#134-numbers-lookups-and-counts)).

Literals are exact as written: their limit is 1,000 written digits
([§4.4](#44-literals)), so `1e5000` is exact, while `1e5000 + 1`, an operation
whose exact result has more than 1,000 digits, is inexact.

```vinex isolated
# vinex 0.1
growth = (1 + 4.5%/12)^360          # => 3.8477
e      = (1 + 1e-33)^(10^33) > 2.7  # => true
```

```
$ vinex eval "10^4294967296"
error[limit]: result is out of range (beyond 10^10000)
```

`EXP`, `LN`, `LOG`, `LOG10`, `SQRT` and `^` with a non-integer exponent work
across the whole range (`EXP(-1000)` is 5.0759588975e-435, `LN(1e400)` is
921.0340371976) with at least 16 correct digits; their result is a `limit`
error only when it is itself beyond 10^±10000. (Correct rounding to 34 digits
comes later.)

Inexactness propagates and is reported in JSON output (`"exact": false`).

`ROUND` uses round-half-away-from-zero (Excel behaviour). `ROUNDBANK` provides
round-half-to-even. (Inexact results are rounded to 34 digits half to even,
whatever function produced them; `ROUND` only decides how its own digit count
is applied.)

`ROUND`, `ROUNDUP`, `ROUNDDOWN` and `ROUNDBANK` take any whole digit count
`n` (beyond the 64-bit range it saturates):

- `n` at or beyond the value's exact decimal places returns the value
  unchanged (`ROUND(1.5, 4294967296)` → `1.5`);
- for a value without a finite decimal expansion (`1/3`), `n > 1000` returns
  the value rounded to 34 significant digits, inexact (the exact answer would
  pass the 1,000-digit bound);
- `n < -10000` gives `0`, since every number is below 10¹⁰⁰⁰⁰; `ROUNDUP` of a
  non-zero value is then out of range, a `limit` error.

```vinex isolated
# vinex 0.1
a = ROUND(1.5, 100000000)                  # => 1.5
b = ROUND(1234, -9223372036854775808)      # => 0
c = ROUND(1234.5678, -2)                   # => 1,200
```

### 8.2 Percent

`7%` is the number `0.07` with a percent **display hint**. The hint is kept by
`+`/`-` between two percent values, by `to %`; by `SUM`, `MIN`, `MAX`, `AVERAGE`
and `MEDIAN` when every number they read is a percent (`MIN(5%, 1)` is `0.05`); by
the functions that change or pick one value, which keep that value's hint: `ABS`,
`ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`, `INT`, `FLOOR` and `CEILING` (the first
argument's), `FIRST`, `LAST`, `XLOOKUP`, `IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`,
`VALUE`; and by `MOD` when both arguments are percents. Every other operation drops it
(`PRODUCT(10%, 20%)` is `0.02`).

A percent per time is written as such in messages and by `UNITOF`, never as its
unit (`year^-1`): `UNITOF(6%/year)` is `"%/year"`, so `NUMBER(x, UNITOF(x))` is `6`;
`4%/month + 1%` is "cannot add %/month and a dimensionless percent", hint "to add
percentage points per month, write `4%/month + 1%/month`"; `6%/year to %` is "cannot
convert %/year to %", hint "to a monthly rate: `to %/month`".

Per mille works the same way: `5‰` is `0.005` shown as per mille, `to ‰`
converts, and a `‰` column scales bare numbers by 1/1000 ([§9.2](#92-header-cells)).
`+`/`-` keep `‰` between two per mille values, and give a percent when one
side is a percent.

```vinex isolated
# vinex 0.1
share = 0.005 to ‰      # => 5‰
sum   = 5‰ + 2‰         # => 7‰
mix   = 5‰ + 1%         # => 1.5%
low   = MIN(5%, 2%)     # => 2%
mixed = MIN(5%, 1)      # => 0.05
mid   = MEDIAN(5%, 10%) # => 7.5%
```

```vinex skip
margin = (revenue - cost) / revenue to %     # => 42.3%
```

Percent is dimensionless, so `price + 7%` (USD + dimensionless) is a
`unit-mismatch` error:

```
error[unit-mismatch]: cannot add USD/month and a dimensionless percent
  hint: to increase by 7%, write  price * (1 + 7%)
```

### 8.3 Units

#### Syntax

A unit expression follows a numeric literal after one space, and contains
**no spaces itself**: `km/h`, `m/s^2`, `USD/month`, `kg*m/s^2`. Only unit names
may appear in it, plus integer exponents after `^`. It continues across every
`*` and `/` written without spaces before a name, and each such name must be
a unit: `100 USD/users` is an `unknown-unit` error at `users`, with the hint
"to divide by the value `users`, write `100 USD / users`" when `users` is a
value (or a function's parameter). In a grid, `2 USD*A1` is likewise an
`unknown-unit` error at `A1`, hint "to multiply by the cell `A1`, write
`2 USD * A1`". With spaces (`100 USD / users`), or a number after the operator
(`20 days/2`), it is arithmetic. Repeated dimensions in a literal's unit
combine left to right, the first unit of each dimension winning as in `*`
(below): `1 km*m` is `0.001 km^2`, `3 h/min` is `180`.

```vinex isolated
# vinex 0.1
area = 2 * 1 km*m       # => 0.002 km^2
side = SQRT(4 km*m)     # => 0.0632456 km
```

A unit's exponent, in a literal (`m^2`, `m^60*m^60` counts as `m^120`) or in
any result (`(1 m)^200`, `1 m^100 * 1 m`), is within ±100; beyond that is a
`limit` error ("unit exponent is out of range (beyond ±100)").

Units can only appear after a numeric literal, after `to`, in `unit`/`rate`
declarations and in table column headers, so unit names never clash with value
names. To give a computed number a unit, multiply: `n * 1 day`,
`count * 1 seat`.

#### Built-in units (v0.1)

| Dimension   | Units |
|-------------|-------|
| dimensionless | `%`, `‰`, `bp` |
| length      | `m km cm mm um nm mi yd ft in` |
| mass        | `g kg mg t lb oz` |
| time        | `s ms min h day week month year` (`month` = 1/12 year, `year` = 365.2425 days) |
| data        | `bit B KB MB GB TB PB` (powers of 1000), `KiB MiB GiB TiB` (powers of 1024) |
| volume      | `L mL m^3 gal` (US) |
| energy, power | `J kJ kWh W kW MW` |
| currency    | every ISO 4217 code (`USD EUR BRL JPY …`). Each currency is its own dimension. |

Currencies are the codes of ISO 4217 List One as published by SIX on
2026-09-17 (withdrawn codes from List Three of 2026-01-01), generated into
the implementation by `scripts/iso4217.py`; `XTS` (testing) and `XXX` (no
currency) are left out, and say so in their `unknown-unit` hint. A currency shows its minor unit's decimals
([§11.2](#112-display-rules)): `JPY` none, `USD` 2, `KWD` 3, `CLF` and `UYW`
4; a code with no minor unit (`XAU`, `XDR`) shows like a plain number. A
withdrawn code is an `unknown-unit` error whose hint names its successor:
`1 ZWL` → "`ZWL` was withdrawn from ISO 4217 in 2024-09; use `ZWG`" (`ANG` →
`XCG`, `BGN` → `EUR`).

Each unit is also accepted under these names (case-sensitive, like every
unit name):

| Unit | Also written |
|------|--------------|
| `m` `km` `cm` `mm` `um` `nm` | `meter(s)` `metre(s)`, `kilometer(s)` `kilometre(s)`, `centimeter(s)` `centimetre(s)`, `millimeter(s)` `millimetre(s)`, `micrometer(s)` `micrometre(s)`, `nanometer(s)` `nanometre(s)` |
| `mi` `yd` `ft` `in` | `mile(s)`, `yard(s)`, `foot` `feet`, `inch` `inches` |
| `g` `kg` `mg` `t` `lb` `oz` | `gram(s)` `gramme(s)`, `kilogram(s)` `kilogramme(s)`, `milligram(s)` `milligramme(s)`, `tonne(s)`, `lbs` `pound(s)`, `ounce(s)` |
| `s` `ms` `min` `h` | `sec(s)` `second(s)`, `millisecond(s)`, `mins` `minute(s)`, `hr(s)` `hour(s)` |
| `day` `week` `month` `year` | `days`, `weeks`, `months`, `years` `yr(s)` |
| `bit` `B` `KB` `MB` `GB` `TB` `PB` | `bits`, `byte(s)`, `kilobyte(s)`, `megabyte(s)`, `gigabyte(s)`, `terabyte(s)`, `petabyte(s)` |
| `L` `mL` `gal` | `l` `liter(s)` `litre(s)`, `ml` `milliliter(s)` `millilitre(s)`, `gallon(s)` |
| `J` `kJ` `W` `kW` `MW` | `joule(s)`, `kilojoule(s)`, `watt(s)`, `kilowatt(s)`, `megawatt(s)` |

Display uses the plural of a full word (`day`, `week`, `month`, `year` and
declared units) when the value isn't 1 (`6.2069 months`, `3 boxes`).

An unknown unit's hint suggests the nearest units ignoring case, within two
edits, those nearer in case first, one name per unit and at most 3: `3 foo`
→ "did you mean `foot`?". Currency codes are suggested only for input in
upper case, or that differs from a code by case alone (`3 usd` → `USD`).

#### Unit algebra

1. `+`, `-` and comparisons need **compatible** dimensions. The result takes
   the unit of the left operand: `1 km + 500 m` → `1.5 km`.
2. `*` and `/` multiply dimensions, adding or subtracting exponents. For each
   dimension the result keeps the **first unit that introduced it**, reading
   left to right; other units of that dimension are converted to it before
   combining:
   - `2 min * 60 km/h` → time is in `min`, so `60 km/h` = `1 km/min`, giving `2 km`
   - `3 km * 500 m` → `1.5 km^2`
   - `100 USD / 4 USD` → `25` (dimension cancels)
3. Currencies and custom base units (`unit seat`) are separate dimensions and
   never convert implicitly ([§8.5](#85-currencies)).
4. `x to unit` converts within a dimension, and otherwise raises
   `unit-mismatch`. `x / 1 km` or `NUMBER(x, "km")` gives a plain number;
   `NUMBER` converts as `to` does, so `NUMBER(5 USD, "kg")` is `unit-mismatch`.
5. Functions declare how units flow: `SUM`, `MIN`, `MAX` need compatible
   units; `SQRT` halves exponents (`SQRT(9 m^2)` → `3 m`) and raises
   `unit-mismatch` if any exponent is odd; `LN`, `EXP`, `LOG` and trigonometry
   need dimensionless arguments; `SIGN` gives a plain number (`SIGN(-5 USD)` is
   `-1`). Finance functions: [§13.2](#132-finance-functions-and-units).
   `MOD`, `FLOOR` and `CEILING` keep their first argument's unit; the second is in a
   compatible unit (converted, first unit wins) or plain, taken in the first's unit
   (`MOD(10 USD, 3)` is `1 USD`). A percent isn't taken in a unit, as with `+`:
   `MOD(4%/month, 1%)` is `unit-mismatch` with the hint `1%/month`.
6. **Calendar and fixed time.** `month` is 1/12 of a 365.2425-day year, which
   is not a calendar month. A conversion between calendar time (`month`,
   `year`, and units declared from them, `unit quarter = 3 months`) and
   fixed-length time (`ms`, `s`, `min`, `h`, `day`, `week`, and units declared
   from them) gives its value and warns `convention`
   ([§12.1](#121-codes)); `month` ↔ `year` and fixed ↔ fixed never warn.
   Every conversion counts: a unit literal that combines them (`20 days/month`,
   `1 h*month`, also in a cell or read by `VALUE`); `to`; aligning units for `+`, `-` and comparisons,
   including those made by `where`, `sort by` and `t[pred]`; the first unit
   winning in `*` and `/` (`1 day * 5 USD/month`); finance period arguments,
   payments and `NPV` values (`PMT(0.5%/month, 52 weeks, 1000 USD)`,
   `FV(0.5%/month, 30 years, -100 USD/week)`,
   [§13.2](#132-finance-functions-and-units)); `SUM`, `MIN` and `MAX` over mixed
   units; a data cell converted into its column's unit (`1 month` in a
   `d: days` column); a computed column's result converted into its header's
   unit (`d: days = m`). The warning is given once per formula (or column, for
   data cells) and unit pair, at the converting expression (at the first such
   data cell): a computed column of 100,000 rows warns once. `1 year to months`
   and `PMT(6%/year to %/month, 30 years, 300000 USD)` don't warn.

   ```console
   $ vinex eval "3 months to days"
   91.3106 days
   <expr>:1:10: warning[convention]: months to days uses 1 month = 30.436875 days (1/12 of a 365.2425-day year)
    1 | 3 months to days
      |          ^^^^^^^
     hint: for calendar months, use EDATE(date, n)
   ```

### 8.4 Dates

Dates range from `0001-01-01` to `9999-12-31` (proleptic Gregorian calendar).
A computed date outside that range (`DATE(10000, 1, 1)`,
`2026-01-01 + 10000000 days`, `EDATE(d, n)` past year 9999, `DATE(2026, 1e30, 1)`)
is a `domain` error: "date is out of range (0001-01-01 to 9999-12-31)". In a
`date` column, a cell written like a date that isn't one (`2026-02-29`) is a
`type` error that says why ("2026-02-29 is not a valid date (February 2026
has 28 days)"); in other columns it stays text. Whole
numbers of any size are accepted as years, months and days; a fraction is an
`arg` error. The same holds for every built-in argument that must be a whole
number ([§13.4](#134-numbers-lookups-and-counts)). Arithmetic on dates
never overflows or wraps.

`DATE(year, month, day)` takes the year as written: `DATE(26, 1, 1)` is `0026-01-01`.
Months and days overflow into the next or previous year or month, as in Excel
(`DATE(2026, 13, 1)` is `2027-01-01`, `DATE(2026, 2, 29)` is `2026-03-01`,
`DATE(2026, 0, 0)` is `2025-11-30`), and the range applies to the result, not to
the year: `DATE(0, 13, 1)` is `0001-01-01`, `DATE(10000, -1, 1)` is `9999-11-01`,
`DATE(-1, 25, 1)` is `0001-01-01`, `DATE(0, 1, 1)` is a `domain` error. In Excel mode
([§10.2](#102-excel-mode)) a year from 0 to 1899 adds 1900, as Excel does
(`DATE(108, 1, 2)` is `2008-01-02`), and a year below 0 or of 10000 and above is a
`domain` error, Excel's `#NUM!`: "Excel's DATE takes a year from 0 to 9999, found
10000".

- `date - date` → number in `days`. `DAYS(end, start)` returns the same.
- `date + n` and `date - n`, where `n` is a fixed-length time (`days`,
  `weeks`, `h`, `min`, `s`, `ms`, or a unit declared from them) that is a
  whole number of days (`24 h`, `86400 s`, `2 weeks`) → date. A fraction of
  a day is a `type` error: "dates move by whole days; 36 h is 1.5 days". To
  add a computed count, give it a unit: `start + n * 1 day`.
- `date + 3 months`, `date + 1 year` and units declared from them
  (`date + 1 quarter` with `unit quarter = 3 months`) are errors with the
  hint "use `EDATE(date, n)`", because calendar months have different
  lengths.
- There is no `TODAY()`/`NOW()`: calling one is an `unknown-name` error
  ([§13.1](#131-functions)). Declare an input such as `as_of = 2026-12-07`, so
  evaluation is reproducible.

Excel mode follows Excel's date-serial rules instead ([§10.2](#102-excel-mode)).

### 8.5 Currencies

Currencies **never convert implicitly**, even when a rate is known. Conversion
needs an explicit `to`.

```vinex isolated
# vinex 0.1
rate EUR = 1.08 USD

us_price = 29 USD
eu_price = 25 EUR
total    = us_price + (eu_price to USD)  # => 56 USD
```

`us_price + eu_price` would be `error[unit-mismatch]` with the hint
"convert one side with `to USD`", and so would `us_price > eu_price` (a comparison
hints the left side's currency too; `MIN`, `MAX` and the other built-ins that compare
take the arguments in the order written). The hint is given only when the two sides
differ by a currency alone: `25 EUR > 1 USD/month` has none.

- `rate X = n Y` declares that 1 X = n Y. Rates work in both directions
  (`to EUR` from USD divides by 1.08).
- Conversions may chain through declared rates (EUR → USD → BRL). With no
  path between two currencies, `1 EUR to JPY` is a `unit-mismatch` error,
  "no rate converts EUR to JPY", hint "declare how many JPY one EUR is worth:
  `rate EUR = n JPY`".
- Declared rates must agree: around every loop of rates (EUR → USD → BRL →
  EUR) the rates multiply to exactly 1, so whether a file's rates agree
  never depends on currency names or declaration order (a loop whose
  product passes the number limits of [§4.4](#44-literals) counts as
  disagreeing). Currencies connected
  by rates form a **component**; in a component with a loop that doesn't
  agree, **every** conversion between two of its currencies is a
  `rate-conflict` error, whatever path it would take, while conversions in
  other components work. So results never depend on the order rates are
  declared in. The conflict is reported once per component, without
  evaluating, at the last rate in file order that lies on a loop, listing
  the rates on loops; conversions in the component are errors located there.
  In practice rates form a tree: quotes rounded to 4 decimals never close a
  loop exactly, so declare one path between two currencies:

  ```
  rates.vx:4:6: error[rate-conflict]: rates disagree around a loop: EUR → USD (line 2), USD → BRL (line 3), EUR → BRL (line 4)
   4 | rate EUR = 5.5 BRL
     |      ^^^
    hint: vinex converts through a tree of rates; keep one path between two currencies by deleting one of the rates on the loop
  ```
- No rates are built in. Live rates are a tooling concern: `vinex fx update`
  ([§14](#14-cli)) writes `rate` lines with a dated comment, so the file stays
  self-contained and reproducible.

---

## 9. Tables

### 9.1 Syntax

A table is a `table name` line followed by a GitHub-flavoured Markdown table.
It ends at the first line that does not start with `|`. Rows start at column
0: an indented `|` line is a `parse` error, "unexpected indentation", and is
not a row. The header needs at least one column (`parse` "a table needs at
least one column"). Header, separator and data rows may omit their closing
pipe (`| a | b`), and header and separator rows may carry a row comment, by
the rule for data rows below.

```vinex isolated
# vinex 0.1
table customers
| plan | seats | seat_price: USD/month | since: date | mrr = seats * seat_price |
| ---- | ----: | --------------------: | ----------- | -----------------------: |
| pro  |    12 |                    29 | 2026-01-15  |            348 USD/month |
| team |    40 |                  23.2 | 2026-03-01  |            928 USD/month |
| ent  |   200 |                    18 | 2026-06-10  |         = 3000 USD/month |  # negotiated
```

- The separator row (`| --- |`) is optional when parsing; `vinex fmt` always
  writes it so the file renders as a table on GitHub. A row of only dashes
  and colons right after the header is the separator, so with none written a
  first data row `| - |` is taken as one: write `"-"` for a dash value.

```vinex isolated
# vinex 0.1
table u
| a | b
| - | - |  # separator comment
| 1 | 2
second = u[1].b   # => 2
```
- Cells are delimited only by `|`. A `#` **inside a cell is literal text**
  (`Item #3`), including inside formula cells, so a formula cell cannot carry a
  comment; put it after the row instead.
- `|` inside a cell must be escaped as `\|`.
- **Row comments.** In a row, a `#` that is the first non-space character
  after a pipe starts the row comment when a space, a tab or the end of the
  line follows it, **or** when no `|` follows it on the line. The rest of the
  line is comment, even if it contains `|`. So `| #ff0000 | red |` is two
  cells, while `| 2 |  # note | see appendix` and `| 2 |  #todo` are one cell
  and a comment. Text that would read as a comment is quoted: `"# 3"`.
- **Cell counting uses the header.** With `n` columns, a row's cells are the
  text between its first `n + 1` unescaped `|` before the row comment.
  Anything else before the comment is a `parse` error, "row has more cells
  than the header". A row with fewer cells is padded with
  blanks and `check` warns (`short-row`).
- **Row completion.** When `calc` or `set --write` writes a cell in a row
  that has fewer cells than the header, or no closing pipe, it rebuilds that
  row: the existing cells are kept verbatim, missing data cells are written
  empty, missing computed cells are filled, the closing pipe is added, and
  the row comment follows unchanged. Rows never gain more cells than the
  header, and separator rows are never touched.

```vinex skip
# before calc
table t
| a | b = a * 2 | c = a * 3 |
| - | --------- | --------- |
| 1 |
| 2 |  # note | see appendix
| 3 | 6

# after calc; a second calc changes nothing
table t
| a | b = a * 2 | c = a * 3 |
| - | --------- | --------- |
| 1 | 2 | 3 |
| 2 | 4 | 6 |  # note | see appendix
| 3 | 6 | 9 |
```

- `table name excel` declares a table in **Excel mode**
  ([§10.2](#102-excel-mode)), unstable in 0.1 ([§10](#10-grids)). The
  importer produces these for Excel Tables. Hand-written tables should stay
  strict.

```vinex isolated
# vinex 0.1
table colors
| hex     | name | n | twice = n * 2 |
| ------- | ---- | - | ------------- |
| #ff0000 | red  | 1 | 2             |
| #00ff00 | lime | 2 | 4             |  # note | still the comment
first = colors[1].hex   # => "#ff0000"
total = SUM(colors.n)   # => 3
```

### 9.2 Header cells

| Header form              | Meaning |
|--------------------------|---------|
| `name`                   | Data column. Cell types are inferred. |
| `name: type`             | Data column with a type: `number text date bool`. |
| `name: unit`             | Data column; bare numbers get this unit (`seat_price: USD/month`, `churn: %`, `churn: %/month`). In a `%` column, `4` means `4%`, and in a `‰` column `5` means `5‰`; in a `%/month` column, `4` and `4%` both mean `4%/month`. A cell written with a unit is converted into the column's unit and isn't scaled again: `2 dozen` in a `dozen` column is `24`, as `2` is; `25 bp` in a `%` column is `0.25%`; `1 km` in an `m` column is `1,000 m`. A formula cell (`= 1/3`) whose result is a plain number gets the unit too, unscaled (in a `%` column it is converted, so `= 0.04` is `4%`); other results convert within the dimension. |
| `name = expression`      | **Computed column**: evaluated once per row. |
| `name: unit = expression`| Computed column. The result is converted to `unit` within the same dimension. A different currency is a `unit-mismatch` error with the hint "write `= (expression) to USD`". The header never converts currencies. |

Column names follow identifier rules and must be unique within the table.
A unit in a header is a unit expression as after `to` ([§7.2](#72-conversion-with-to)),
so `p: percent` is an `unknown-unit` error at `percent` (hint "write `%`").

```vinex isolated
# vinex 0.1
table prices
| item | price: USD | churn: % | fee: ‰ |
| ---- | ---------- | -------- | ------ |
| a    | 29.999     | 4        | 5      |
| b    | = 1/3      | = 0.04   | 0.5%   |
| c    | 5 USD      | 25 bp    |        |
third  = prices[2].price * 3   # => 1 USD
same   = prices[1].churn == prices[2].churn   # => true
spread = prices[3].churn       # => 0.25%
fee    = prices[1].fee         # => 5‰
equal  = prices[1].fee == prices[2].fee   # => true
```

### 9.3 Data cells

A cell in a data column is parsed, in order, as:

1. empty → `blank`
2. starting with `=` → formula
3. number, percent or quantity. Here `,` grouping is accepted in the
   integer part (`1,204,000`, `4,276 USD/month`), so results copied from
   display output read back correctly: a first group of 1 to 3 digits not
   starting with `0`, then strict groups of three. `1,000.123,456` and
   `0,001` (perhaps a decimal comma) are text.
4. date
5. `true` / `false`
6. a quoted string
7. otherwise **bare text** (`pro`, `São Paulo`, `Item #3`)

A data cell is a literal ([§4.4](#44-literals)), never an expression:
`(500)` is the text `(500)`, and in a typed column a `type` error, with the
hint "for a negative number write -500" in a column of numbers (one with a
unit, or `number`). In a `: text` column every
non-empty cell is text as written (`02134` is `"02134"`, `true` is
`"true"`), a quoted cell is the text inside the quotes (`""` is the empty
text), and an empty cell is still `blank`.

```vinex isolated
# vinex 0.1
table people
| zip: text | note  | n         |
| --------- | ----- | --------- |
| 02134     | (500) | 1,204,000 |
| true      |       | 0,001     |
first_zip = people[1].zip   # => "02134"
second    = people[2].zip   # => "true"
note      = people[1].note  # => "(500)"
grouped   = people[1].n     # => 1,204,000
comma     = people[2].n     # => "0,001"
```

In a grid or an `excel` table ([§10.2](#102-excel-mode)), a cell `TRUE` or `FALSE`
(any letter case, unquoted) is a boolean, except in a `: text` column.

Quote text that would otherwise parse as something else: `"12"`, `"true"`.
A quoted cell uses the text escapes of [§4.4](#44-literals) (`\"`, `\\`,
`\n`, `\t`, `\u{…}`), and in any cell `|` is written `\|`. Any other escape in
a quoted cell (`"x\qy"`), or a malformed `\u{…}`, is a `parse` error at the
cell; an unquoted cell keeps its backslashes (`C:\temp`).
A typed column (`: number`, `: USD`, …) rejects incompatible cells with a
`type` error on that cell, naming the column's unit in full: "column `churn`
holds %/month values, found EUR". A formula's result is checked the same way,
in a cell (`= "x"` in a `: number` column) or a computed column
(`k: USD = "w"`): "column `n` holds number values, found text", at the
formula.

### 9.4 Computed columns and overrides

- In a computed column, a cell **without** a leading `=` is **output**: the
  last computed value, written by `vinex calc` and ignored by the parser (the
  same rule as `# =>` annotations).
- Output is the display form ([§11.2](#112-display-rules)), with `|` written
  `\|`, and text written the way a data cell holds it: **bare** when bare
  text reads back as the same text, otherwise **quoted** with escapes. Text
  is quoted when it is empty, contains a control or invisible character
  ([§14.6](#146-limits-and-safety)), starts with `=`
  or `"`, starts with `#` followed by a space or a tab (or is just `#`), has
  leading or trailing spaces, or would read as another literal (`12`,
  `true`, `2026-01-01`, `5 USD`). So output is never mistaken for an
  override or a row comment, and a row stays on one line (see the example
  below).
- A cell **with** a leading `=` is a **per-row override** for that row only:
  `= 3000 USD/month` or `= seats * seat_price * 0.8`. `vinex check --overrides`
  lists them, each with what the column's formula would give in that row
  ([§14.1](#141-commands)). An unquoted `=…` cell is an override, whoever
  wrote it; computed text starting with `=` is written quoted (`"=100"`). This is the vinex equivalent of "the one row someone edited by
  hand in Excel", made visible.

```vinex isolated
table t
| k | s = k & "\n\|x" | eq = "=" & k | tag = "#" & k |
| - | --------------- | ------------ | ------------- |
| 1 | "1\n\|x"        | "=1"         | #1            |
```

### 9.5 Name resolution inside a row

In a formula, a bare name means the first of:

1. in a row condition (`t where condition`, `t[condition]`): a column of
   **the row being tested**;
2. a column of each **enclosing** tested row, innermost first (a condition
   inside a condition, [§9.6](#96-table-operators));
3. in a computed column or cell formula: a column of **the current row**;
4. in a function body: a **parameter**;
5. a **top-level** name.

`$name` forces top-level resolution when a column or parameter has the same
name. `check` warns about shadowing that is easy to miss (`shadowed-name`,
[§12.1](#121-codes)): a column hiding a parameter or a top-level name, unless
the same formula writes `$name` (its author knows the bare name is the
column); and a condition comparing a column of the row being tested with
itself (`customer == customer`) when an enclosing row has that column too, a
forgotten `@`. A parameter named like a top-level value is declared right
there, and is not warned about; nor is a column of the tested row hiding one of
an enclosing or the current row, which is what `@name` is for. So in a computed column, a
condition that names a column of its own table means that row's column,
even when a top-level value has the same name: write `$name` for the
top-level one. The column names after `sort by`,
`select` and `.` belong to the table they apply to.

`@name` skips step 1: it is column `name` of the nearest **enclosing** row
that has one, an outer tested row or the current row of a computed column.
It is how a condition compares a column of the row being tested with the same
column of the row around it. `@name` with no enclosing row (in a plain
value, a function body or a grid, outside two nested conditions) is a
`parse` error; with enclosing rows none of which has `name`, an
`unknown-name` error.

```vinex isolated
# vinex 0.1
table orders
| customer | amount | customer_total = SUM((orders where customer == @customer).amount) |
| -------- | -----: | ----------------------------------------------------------------: |
| a        |      1 |                                                                 3 |
| a        |      2 |                                                                 3 |
| b        |      4 |                                                                 4 |
```

```vinex isolated
# vinex 0.1
n = 1000

table customers
| id | seats |
| -- | ----: |
| 1  |    10 |
| 2  |    25 |
| 3  |    30 |

fn big(tab, n) = ROWS(tab where seats > n)
x = big(customers, 20)                          # => 2
y = ROWS(customers where seats > n)             # => 0
z = ROWS(customers where seats > $n / 50)       # => 2
```

Row functions:

- `PREV(col)`: the previous row's value of `col`; `PREV(col, k)`: the value
  `k` rows back. Before the first row the result is `blank`, so a starting
  value is written with `??`.
- `ROW()`: the current 1-based row number.
- Outside a table's computed column or cell formula, `ROW()` and `PREV()` are an
  `arg` error: "row() only works inside a table's computed column" (`prev()` the same).
- Inside a row condition, `ROW()` and `PREV()` still mean the row of the
  computed column or cell formula, never the row being tested (a tested row
  of a filtered or sorted table has no "previous row"):

```vinex isolated
# vinex 0.1
table u
| k | n = ROWS(u where k <= ROW()) | p = ROWS(u where k > (PREV(k) ?? 0)) |
| - | ---------------------------- | ------------------------------------ |
| 1 |                            1 |                                    3 |
| 2 |                            2 |                                    2 |
| 3 |                            3 |                                    1 |
```

- A formula may also name its own table: `sales[ROW() - 12].revenue`.
  Indexes outside the table give `blank` from `PREV` and `ref` from `[ ]`.
  Looking forward (`ROW() + 1`) is allowed but can create a runtime `cycle`
  ([§6.6](#66-dependency-graph)).

```vinex isolated
# vinex 0.1
opening = 10_000 USD

table cash
| month: date | flow: USD | balance = PREV(balance) ?? opening + flow |
| ----------- | --------: | ----------------------------------------: |
| 2027-01-01  |     -5000 |                                 5,000 USD |
| 2027-02-01  |      1200 |                                 6,200 USD |
```

A computed column may use earlier rows of itself; that is not a cycle. A
cycle within a single row is.

### 9.6 Table operators

Table expressions return tables and can be chained (lowest precedence):

```vinex skip
big     = customers where seats > 20
top3    = customers sort by mrr desc limit 3
summary = customers where plan != "pro" select plan, mrr
```

- `t where predicate`: rows for which the predicate (in row context,
  [§9.5](#95-name-resolution-inside-a-row)) is `true`.
  If the predicate gives an error for any row, including a `blank` error,
  the whole expression is that error, with the row number in the message
  (the innermost condition's row, when conditions nest).
  Rows are never dropped silently. Handle blanks explicitly:
  `where not ISBLANK(since) and since > d` (`and` short-circuits) or
  `where (since ?? 1900-01-01) > d`. A comparison with a blank cell of the
  rows tested names its column and hints both ways out:

  ```
  t.vx:8:14: error[blank]: row 2: `r` is blank: comparison with a blank value
   8 | eu = t where r == "EU"
     |              ^^^^^^^^^
    hint: skip blank rows with `where not ISBLANK(r) and r == "EU"`, or give a default with `where (r ?? "") == "EU"`
  ```
- `t sort by col [asc|desc], …`: stable sort. Blanks sort last. A key
  cell that is an error makes the whole expression that error (the first,
  located where it started, with the cell in its cause).
- `t select col, …`: keep only these columns, in this order. A column
  selected twice is a `duplicate-name` error at the second.
- `t limit n`: first `n` rows.

Inside call arguments and `[ … ]` lists, `,` ends a `sort by` or `select`
list: it separates the arguments. `IF(c, t select a, b)` is
`IF(c, (t select a), b)`, and `ROWS(t sort by a desc, n)` is `ROWS` with two
arguments (an `arg` error). To select or sort by several columns in an
argument, parenthesise: `ROWS((t select a, b))`. When the next argument is a
bare name that is also a column of that table, `check` warns
`ambiguous-select`.

Aggregates take columns: `SUM(customers.mrr)`,
`AVERAGE((customers where plan == "team").seats)`.
Excel's conditional aggregates (`SUMIFS`, `COUNTIFS`, …) are also available.

A condition may hold another one, which sees the outer row's columns
(a **correlated** condition): `customers where ROWS(orders where customer ==
id) > 0` keeps the customers with orders; `customer` is a column of the
orders row being tested, `id` one of the customers row.

A table value is a **view** of rows and columns of a declared table: its cells
are evaluated only when something reads them. `where` reads the columns its
condition uses, `sort by` its key columns, `t[i].col` and `.col` one column.
`select`, `limit`, `t[i]`, `ROWS`, `FIRST`, `LAST`, `ISERROR`, `ISBLANK`,
`ISNUMBER` and `ISTEXT` read none (so `ISERROR(t)` is `false` even when some
of `t`'s cells are errors: a table is not an error), nor do `IF`, `IFERROR`,
`SWITCH` and the like, which pass a table through. Other functions that take
a table (`SUM(t)`, `COUNT(t)`, `CONCAT(t)`, …) and showing a table read
all of its cells (`&` with a table is a `type` error, [§12.2](#122-semantics)). So a computed column may filter or sort its own table, as
long as it doesn't read its own value for the row being computed:

```vinex isolated
# vinex 0.1
table orders
| customer | amount | top = (orders sort by amount desc)[1].amount | big = ROWS(orders where amount > 1) |
| -------- | -----: | -------------------------------------------: | ----------------------------------: |
| 1        |      1 |                                            4 |                                   2 |
| 3        |      2 |                                            4 |                                   2 |
| 3        |      4 |                                            4 |                                   2 |

table customers
| id |
| -- |
| 1  |
| 2  |
| 3  |

active = (customers where ROWS(orders where customer == id) > 0).id  # => [1, 3]
```

### 9.7 Blank handling

Outside Excel mode, a missing input should not quietly become zero or empty
text, so using a `blank` is a `blank` error:

- arithmetic, `&`, `to` (`x to km`), and every comparison, `blank == blank`
  included (hint `ISBLANK(x)`);
- a blank argument to a built-in (`LEN(x)`, `CONCAT("a", x)`, `YEAR(x)`),
  except `ISBLANK`, `ISERROR`, `ISNUMBER` and `ISTEXT`, which look at it, and
  the aggregates (`SUM`, `PRODUCT`, `MIN`, `MAX`, `AVERAGE`, `MEDIAN`,
  `COUNT`, `COUNTA`, `COUNTBLANK`), which skip blanks, in lists and columns
  too;
- a blank lookup key (`XLOOKUP(x, …)`, `SWITCH(x, …)`); blank cells in a
  lookup list never match.

`x ?? d`, the branches of `IF`, `IFS` and `SWITCH`, and the values of
`IFERROR` and `IFNA` pass a blank through. The empty text `""` is text, not a
blank: `ISBLANK("")` is `false`. Use `x ?? 0` to opt into a
default.

```vinex isolated
# vinex 0.1
x     = blank
total = SUM([1, x, 2])                    # => 3
size  = IFERROR(LEN(x), 0)                # => 0
known = ISBLANK(x)                        # => true
empty = ISBLANK("")                       # => false
found = XLOOKUP(2, [x, 2], ["a", "b"])    # => "b"
same  = ISERROR(x == blank)               # => true
```

---

## 10. Grids

A grid is a sparse block of cells with A1 references, mainly produced by
`vinex import` for sheets without a clear table structure. Hand-written files
should prefer named values and tables.

> **Unstable in 0.1.** Grids and Excel mode (grids and `table … excel`,
> [§10.2](#102-excel-mode)) are not part of the 0.1 compatibility promise: their
> syntax and results may change in any 0.1.x release, until 0.2's importer
> checks them against the values Excel computed.

### 10.1 Syntax

```vinex isolated
# vinex 0.1
grid forecast
  A1: Revenue
  B1: 100
  B2: = B1 * 1.1        # => 110
  B3: = B2 * 1.1        # => 121
  B4: = SUM(B1:B3)      # => 331

revenue_total = forecast.B4  # => 331
```

- The block ends at the first non-indented line. One cell per line:
  `REF: value` or `REF: = formula`, with a single cell reference: anything
  else (`A1:B1: 7`) is a `parse` error, "a grid line is `REF: value`".
  Columns go up to `XFD` and rows up to 1,048,576, as in Excel; a reference
  past them is a `parse` error ("`XFE1` is past column XFD") wherever it is
  written: a grid line, a formula (`A2000000`), `forecast.XFE1`, either end of
  a range (`A1:XFE1`, `ZZZ:ZZZ`, `1:2000000`).
- Cell values follow table data-cell rules ([§9.3](#93-data-cells)), except
  that `#` starts a comment; quote text that contains `#`.
- **Cell references are only recognised inside grids** and after a grid name
  (`forecast.B2`). Inside a grid, `B2`, `B1:B12`, `A:A` and `1:1` refer to that
  grid's cells (`A:A` is column A from row 1 to the grid's last declared row,
  `1:1` is row 1 from column A to its last declared column; a range holds at
  most 1,000,000 cells, otherwise a `limit` error, "range too large", that
  wins at the point of reading: `COUNTA(A:A)` and `ISERROR(A:A)` are that
  error too, and so is `A:A` in a grid with a row past 1,000,000), and other grids are referenced as `other.B2`. A cell-shaped
  name refers to the cell; use `$Q1` to reach a top-level value named `Q1`.

```vinex isolated
# vinex 0.1
grid g
  A1: 1
  A2: 2
  B1: 3
  C1: = SUM(A:A)   # => 3
  C2: = SUM(1:1)   # => 7

column_a = SUM(g.A:A)   # => 3
```

- From outside: `forecast.B4`, `SUM(forecast.B1:B12)`, `SUM(forecast.A:A)`.
  A whole row (`1:1`) is written only inside its grid: `forecast.1:1` is a
  `parse` error whose hint says so.
- `$` absolute markers (`$B$1`) are removed on import; they mean nothing
  without copy-paste.

### 10.2 Excel mode

Inside grids and `excel` tables, values follow Excel's rules so imported
formulas give Excel's results:

- blanks are `0` in arithmetic and `""` in text, in operators and in every built-in
  argument (`ABS(A9)` of an empty cell is `0`)
- `TRUE` and `FALSE` (any case) are booleans ([§4.3](#43-identifiers-and-keywords)),
  `1`/`0` in arithmetic; numbers are true when non-zero in conditions, and the text
  `"TRUE"`/`"FALSE"` (any case) too (`IF("TRUE", 1, 2)` is `1`; other text is `type`)
- text that reads as a number is converted in arithmetic (`"5" + 1 = 6`)
- **dates are serial numbers** on Excel's calendar, where January 1, 1900 is serial 1
  (`2026-01-01` is 46023): in arithmetic (date ± number → date, date − date → plain
  number, a date anywhere else is its serial: `A5 * 1` is `46,023`), in comparisons
  with numbers (`A5 > 40000`), and as function arguments; they display as dates.
  Excel counts a 29 February 1900 that never existed (serial 60), so from 1900-03-01
  (serial 61) a serial is one more than the days since 1900-01-01, and its serial 0
  is "1900-01-00". As a date, serial 60 is `1900-02-28` and serial 0 `1899-12-31`;
  `YEAR`, `MONTH` and `DAY` of those serials give Excel's parts (`DAY(60)` is `29`;
  `YEAR(A9)`, `MONTH(A9)` and `DAY(A9)` of an empty cell are `1900`, `1` and `0`, so
  `DATE(YEAR(A9), MONTH(A9) + 1, 1)` is `1900-02-01`; a date, or its text, keeps its
  own: `YEAR(1899-12-31)` is `1,899`), and `WEEKDAY` before
  1900-03-01 gives Excel's weekday, a day early. A plain number where a date
  is needed is the date of that serial, its fraction a time of the day
  (`YEAR(45000.5)` is `2,023`); a negative one is `domain` ("a date serial must be 0
  or more, found -1"), as Excel's `#NUM!`, except `EDATE`'s start: `type`, as its page
  gives `#VALUE!` for a start that isn't a valid date. A bool is serial 1 or 0
  (`DAYS(TRUE, FALSE)` is `1`); a number with a unit, given or read from text, is no
  serial: `type` (`YEAR(5 USD)`, `YEAR("5 USD")`).
  `DATE`'s year from 0 to 1899 adds 1900 (`DATE(26, 1, 1)` is `1926-01-01`); below 0
  or above 9999 is `domain` ([§8.4](#84-dates))
- a plain fraction where a whole number is needed is truncated toward zero
  (`LEFT("abc", 1.9)` is `"a"`, `EDATE(d, 1.5)` moves one month; one with a unit is
  `arg`, as outside Excel mode): the arguments
  [§13.4](#134-numbers-lookups-and-counts) lists, except `PREV`'s lag, a list index and
  `limit`, which aren't Excel's
- `0^0` and `POWER(0, 0)` are `domain` (Excel's `#NUM!`); the finance `type` is `1`
  when non-zero; `ISNUMBER(date)` is `true`
- text comparison compares the lowercase text (`"A" < "a"` is `false`,
  `"a" == "A"` is `true`); `sort by` is stable, so equal keys keep their order. A
  blank compared with text, a bool or a number is `""`, `FALSE` or `0`
  (`A9 >= ""` is `true`)
- **the reference rule**: `SUM`, `PRODUCT`, `AVERAGE`, `MEDIAN`, `MIN`, `MAX` and
  `COUNT` skip text and booleans that come from a **reference** — a cell reference or
  range, or in an `excel` table a column read in its row — and convert them only when
  given directly, as a literal or a computed value: with `A3: true` and `A4: "5"`,
  `SUM(A3)` is `0`, `MAX(A4, 3)` is `3`, `SUM(TRUE, 1)` is `2`, `COUNT(TRUE, "5")` is
  `2`. `AND`, `OR` and `XOR` read booleans and numbers (non-zero is true) from
  references and skip only text and blanks there: `AND(A3)` is `true`; given no
  logical value at all they are `arg` (Excel's `#VALUE!`): `AND(A9)` of an empty cell.
  Ranges count dates as their serials
- `NPV`'s values are only numbers, as Microsoft's `NPV` page says: blanks, booleans
  and text are skipped whether given or read from a reference, so they are not
  periods (`NPV(10%, 110, A3, A9, A4, 121)` is `200`); dates are their serials
- `COUNT` skips error arguments, `COUNTA` counts them and `COUNTBLANK`
  doesn't, as Excel does (`COUNT(A1, A2)` with `A2` an error is `1`); `COUNTBLANK`
  counts cells holding `""` too; other functions return the first error
  ([§12.2](#122-semantics))
- lookups never match an empty cell, as Excel's don't:
  `XLOOKUP(0, A3:A4, A1:A2, "none")` with `A3:A4` empty is `"none"` (a blank
  key or `SWITCH` subject is `0` or `""`, as in arithmetic and text)
- `&`, `CONCAT`, `TEXTJOIN` and the character functions format numbers with Excel's
  **General format**: at most 15 significant digits, rounded half away from zero, no
  trailing zeros or point, no grouping (`"x" & 1/3` is `"x0.333333333333333"`,
  `"x" & 1234567` is `"x1234567"`, `LEN(1/3)` is `17`); scientific
  (`1.23456789012346E+17`, `1E-10`) when the rounded magnitude is at least 10¹⁵ or
  below 10⁻⁹. Booleans are `"TRUE"`/`"FALSE"`, dates their serial, blanks `""`. A
  quantity with a unit in a character function is `type`; `&`, `CONCAT` and
  `TEXTJOIN` write it as displayed
- `TEXT` of a date with a number format is its serial (`TEXT(A5, "0")` is
  `"46023"`), of a plain number with a date format the date of that serial; a blank is `0`,
  numeric text is formatted, other text returned unchanged. Its format is text: a
  blank is `""`, a number its General format (`TEXT(1.5, 0)` is `"2"`), and an empty
  format makes `""`
- **argument coercion**: each built-in argument converts by what the parameter takes
  (table below)
- `INDEX`, `MATCH`, `OFFSET`, `INDIRECT` and positional `VLOOKUP`/`HLOOKUP`
  are available

**Argument coercion in Excel mode.** A list, a row, a table or an error is left to
the built-in; the aggregates, the counts, `AND`, `OR`, `XOR` and `NPV`'s values read
their arguments themselves (above).

| Parameter takes | blank | bool | text | date | number |
|-----------------|-------|------|------|------|--------|
| a number | `0` | `1` / `0` | read as a data cell (`"5"` → 5, `"2026-01-01"` → 46023), else `type` | its serial | — |
| text | `""` | `"TRUE"` / `"FALSE"` | — | its serial, General | General format |
| a date | serial 0 (`1899-12-31`) | serial 1 / 0 | read as a data cell (`"2026-01-01"`, `"46023"`), else `type` | — | a plain number: the date with that serial |
| a condition | `false` | — | `"TRUE"`/`"FALSE"` in any case, else `type` | its serial: non-zero is `true` | non-zero is `true` |

Numbers are the arguments of the maths and finance functions, `DATE`'s parts and the
counts and positions of `LEFT`, `RIGHT`, `MID`, `FIND`, `SUBSTITUTE`, `WEEKDAY`,
`EDATE` and `EOMONTH`; dates the first argument of `YEAR`, `MONTH`, `DAY`, `WEEKDAY`,
`EDATE`, `EOMONTH` and both of `DAYS`; text the character functions' text, `TEXT`'s
format, and
`CONCAT`'s and `TEXTJOIN`'s parts and separator, in a range too; conditions those of
`IF`, `IFS`, `NOT`, `TEXTJOIN`'s `ignore_empty`, `where` and given arguments of `AND`,
`OR` and `XOR`. Excel's documented results that vinex doesn't give are listed in
[§13.6](#136-differences-from-excel).

What stays vinex: exact arithmetic, operator precedence (the importer adds
parentheses where Excel differs) and the no-implicit-currency rule. A grid
produced by the faithful import pass has no units.

```vinex isolated
# vinex 0.1
grid g
  A1: TRUE
  A2: 2026-01-01
  B1: = A1 + true + False   # => 2
  B2: = A2 * 1              # => 46,023
  B3: = A2 > 40000          # => true
  B4: = ABS(A9) + LEN(A9)   # => 0
  B5: = YEAR(45000)         # => 2,023
  B6: = YEAR(A9)            # => 1,900
  A3: true
  A4: "5"
  B7: = SUM(A3) + MAX(A4, 3)   # => 3
  B8: = SUM(TRUE, 1)           # => 2
  B9: = AND(A3, A4, A9)        # => true
  B10: = "x" & 1/3             # => "x0.333333333333333"
  B11: = TEXT(A2, "0")         # => "46023"
  B12: = A9 >= ""              # => true
  B13: = IF("TRUE", DATE(26, 1, 1), 0)   # => 1926-01-01
  B14: = LEFT("abc", 1.9)      # => "a"
  B15: = ISERROR(0^0)          # => true
  B16: = NPV(10%, 110, A3, A9, A4, 121)   # => 200
  B17: = DATE(YEAR(A9), MONTH(A9) + 1, 1)   # => 1900-02-01
```

In an `excel` table a column read in its row is a reference: `SUM(a, b)` skips the
`TRUE` in `a` and the `""` in `b`, while `SUM(TRUE, b)` counts the given `TRUE`;
`COUNT` counts given booleans and numeric text, and `COUNTBLANK` counts the `""`.

```vinex isolated
# vinex 0.1
table t excel
| a    | b   | s = SUM(a, b) | g = SUM(TRUE, b) | n = COUNT(TRUE, "5") | k = COUNTBLANK(b) |
| ---- | --- | ------------- | ---------------- | -------------------- | ----------------- |
| TRUE | 5   | 5             | 6                | 2                    | 0                 |
| 3    | ""  | 3             | 1                | 2                    | 1                 |
```

### 10.3 Evaluation

Grids are evaluated lazily, cell by cell. Static references (`B2`, `B1:B12`)
enter the dependency graph when the file is built. References created by
`OFFSET` and `INDIRECT` are resolved at runtime, and a cycle through them is a
runtime `cycle` error on the cells involved.

### 10.4 Naming cells

`revenue_2027 = forecast.B13` at top level gives a cell a name. The readable
import pass ([§16.3](#163-readable-pass)) does this for you.

---

## 11. Result annotations and display

### 11.1 Annotations

`vinex calc` writes each top-level value's result after `# =>` at the end of
its line (or the last line of a multi-line declaration). It also fills
computed-column cells (written as in [§9.4](#94-computed-columns-and-overrides))
and grid formula annotations.

```vinex skip
ltv = price / churn            # => 725 USD
ltv = price / churn  # main KPI  # => 725 USD   (user comment kept)
bad = 1 / 0                    # => !div-zero
big = customers where seats > 20   # => table (2 rows)
```

- **Which `# =>` is the annotation.** A line's comment starts at its first
  `#` outside strings. If the comment starts with `# =>`, that is the
  annotation; otherwise the annotation is the last `# =>` preceded by two or
  more spaces or a tab (`calc` always writes two). So
  `# main KPI  # => 725 USD` has one, while `# tip: write # => to see results`
  and `syntax is "# => value"` have none: `calc` appends one after them.
- `calc` replaces everything from the annotation's `# =>` to the end of the
  line, keeping the annotation's column if one exists, otherwise placing it
  two spaces after the code (and after a comment). It never realigns other
  lines.
- An annotation belongs on the last line of a declaration. One on another of
  its lines is stale, and `calc` removes it with the spaces before it. A
  line holding only a comment has no annotation: `# =>` there, inside a
  declaration or after it, is an ordinary comment.
- Annotations are **never parsed as input**. Deleting them all changes nothing.
- Every command that reads a file (`get`, `eval -f`, `set`, `inputs`,
  `query`, `explain`, `add`, `delete`, `check`, and their MCP equivalents) reports an
  annotation that differs from the current value as a `stale-annotation`
  warning, counting every `vinex` block of a Markdown file, `isolated` ones
  included. `check` gives one per annotation, at its `# =>` (or the cell's
  text); the others one summary at the first, with the count and at most 20
  line numbers: `m.vx:5:22: warning[stale-annotation]: 3 stale annotations
  (lines 5, 9, 12)`, hint `` run `vinex calc m.vx` `` ([§12.1](#121-codes)). In JSON every command
  lists one warning per stale annotation. `set --write`, `add` and `delete`
  report the annotations that were stale in the file as read, at their lines
  in the file as it is when the command ends, a cell named by its row there
  (a computed cell of a deleted row is not reported); the ones their edit makes stale are not listed (the
  `saved …` line says to run `calc`). `fmt`, which evaluates nothing, doesn't.
- `vinex calc --check` exits with code 3 if any annotation is stale, so CI can
  keep committed results up to date.
- A literal input (a literal of [§4.4](#44-literals), optionally negated, or
  a list of them: `fee = 20 USD`, `l = [1, -2]`) is not annotated, since its
  value is already visible: an annotation on one is stale, and `calc` removes
  it with the spaces before it. Other inputs, constant expressions, are
  annotated (`fee = 2 * 5 USD  # => 10 USD`). A grid cell that holds a
  value rather than a formula (`A1: 5`, `A2: Revenue`) is a literal input
  too.
- Value declarations and grid formulas are annotated; nothing else is. On a
  `fn`, `unit` or `rate` line, or after a table row, `# =>` is an ordinary
  comment: `calc` neither writes nor checks it.
- When `calc` removes an annotation, it cuts the line at the first `# =>` the
  rule above could pick, so nothing left behind becomes an annotation:
  `lit = 5  # n  # => 1  # => 4` becomes `lit = 5  # n`.

```vinex skip
# before calc
x = 1 +  # => 99
    2
lit = 5  # => 4

# after calc; a second calc changes nothing
x = 1 +
    2  # => 3
lit = 5
```

`check` reports an annotation `calc` would remove as `stale-annotation`:
"`4` is removed: a literal input isn't annotated", and `calc --check` as
"would change: `4` → removed". In JSON, its change has `new` `""` and
`"removed": true` (a computed cell that becomes empty also has `new` `""`,
without `removed`).

```vinex isolated
# vinex 0.1
tip = 1 + 1  # tip: write # => to see results  # => 2
kpi = 2 * 3  # main KPI  # => 6
```

### 11.2 Display rules

Display text is for humans and LLMs reading the file. JSON output carries the
exact value.

- Thousands separators `,` and decimal point `.`, regardless of locale: long
  digit strings are hard for both humans and LLMs to read. Data cells accept
  this form back ([§9.3](#93-data-cells)); expressions do not.
- Currencies: the currency's minor unit (USD 2 decimals, JPY 0), with `.00`
  dropped for whole amounts: `725 USD`, `12.50 USD`.
- Percent and per mille: up to 2 decimals, trailing zeros trimmed: `4%`,
  `42.31%`, `5‰`.
- Small amounts: when a currency's minor unit (`d` decimals) or a percent's
  or per mille's 2 decimals would show a non-zero value as 0 or with one
  significant digit (its magnitude is below `10^(1-d)`: 0.1 USD, 10 JPY,
  0.1%) and rounding to them changes it, it shows 3 significant digits
  instead, trailing zeros trimmed: `0.015 USD`, `0.0004 USD/kWh`, `0.4 JPY`,
  `0.0137%`. `0.05 USD` is exact at 2 decimals and `0.123 USD` is above
  0.1 USD, so they show as usual (`0.05 USD`, `0.12 USD`).
- Display rounds half away from zero (`0.125 USD` is `0.13 USD`); the
  arithmetic's half-even rounding ([§8.1](#81-exact-arithmetic)) is
  unaffected.

```vinex isolated
# vinex 0.1
energy = 0.0004 USD/kWh * 1  # => 0.0004 USD/kWh
fee    = 0.015 USD * 1       # => 0.015 USD
tiny   = 0.000137 to %       # => 0.0137%
cents  = 12.345 USD * 1      # => 12.35 USD
round  = 5.001 USD * 1       # => 5 USD
half   = 0.125 USD * 1       # => 0.13 USD
third  = 1/3 to %            # => 33.33%
```
- Units after the number and a space, plural for a single full-word unit:
  `6.2 months`, `5 km/h`. A unit with only negative exponents is written
  with them, never plural: `5 / 1 s` is `5 s^-1`, `1 / (1 s * 1 m)` is
  `1 s^-1*m^-1`; both read back, in an expression and in a data cell. A
  percent per something keeps its `/`: `4%/month`.

```vinex isolated
# vinex 0.1
freq = 5 / 1 s  # => 5 s^-1
back = freq * 1 s  # => 5

table t
| f      |
| ------ |
| 5 s^-1 |

same = t[1].f == freq  # => true
```

- Other numbers: 4 decimal places, or 6 significant digits when that shows
  more (small numbers); trailing zeros trimmed. `6.2069`, `0.000123457`.
- Huge and tiny: a shown number (after scaling for `%` and `‰`, and
  rounded as the rules above round it) with magnitude at least 10²¹, or
  non-zero and below 10⁻⁶, is written in
  scientific form: 6 significant digits (3 when the small-amount rule above
  applies), trailing zeros trimmed, `e`, the exponent, no grouping:
  `1e30`, `1.60694e60`, `1.5e25 USD`, `2e-8 USD`, `1e-10%`. Below 10²¹ every
  digit shows (`3,300,000,000,000,000 IDR`); `0.000001` is plain, `1e-7`
  scientific; `10^21 - 0.00001` rounds to `1e21` and `0.00000099999999` to
  `0.000001`, so every display reads back as itself. The form reads back as a literal and as a data cell. JSON
  `value` keeps up to 34 digits ([§14.3](#143-json-output)).

```vinex isolated
# vinex 0.1
big     = 2^200                 # => 1.60694e60
budget  = 3.3e15 IDR * 1        # => 3,300,000,000,000,000 IDR
debt    = 1.5e25 USD * 1        # => 1.5e25 USD
tiny    = 1e-30 * 1             # => 1e-30
cost    = 2e-8 USD * 1          # => 2e-8 USD
micro   = 1e-6 * 1              # => 0.000001
less    = 1e-7 * 1              # => 1e-7
same    = 1.60694e60 == ROUND(big / 1e55, 0) * 1e55  # => true
```
- Dates: ISO `2026-12-07`. Text: quoted, with the escapes of
  [§4.4](#44-literals); control, reordering, tag and invisible characters
  are shown as `\u{…}` escapes ([§14.6](#146-limits-and-safety)), so
  `"admin\u{200b}"` doesn't display as `"admin"`. Lists: `[1, 2, 3]`
  (truncated after 10 items). Tables: `table (N rows)`.
- Rows: `row (a: 1, b: 2)`. A row of a table that is already being shown
  around it (a table whose column holds its own rows, `r = t[1]` in `t`)
  shows as `row (…)`, so a value that holds itself shows in a line; rows of
  other tables show in full.
- Lists, rows and tables nested more than 256 levels deep (the nesting limit
  of an expression, [§4.5](#45-lines-and-continuation); only values that hold
  each other, such as `v2 = [v1]`, go deeper) show as `…`.
- Text made from a value (`&`, `CONCAT`, `TEXTJOIN`) uses this display, `…`
  and `row (…)` included, unless the value holds an error
  ([§12.2](#122-semantics)).
- `--precision N` and `--exact` override this on the CLI.

---

## 12. Errors

### 12.1 Codes

| Code             | Kind    | When |
|------------------|---------|------|
| `parse`          | static  | Syntax error, a file that isn't UTF-8 text ([§4.1](#41-files)), or a character that changes how text displays ([§4.2](#42-comments-headings-and-descriptions)). |
| `unknown-name`   | static  | Name or function not defined, or a function vinex doesn't provide (`TODAY`, `NOW`, `RAND`, `RANDBETWEEN`, [§13.1](#131-functions)). Hint lists the closest names. `check` finds an unknown name or function without evaluating, wherever it is written (`IF(false, nosuch, 1)`, a function that is never called), resolving names as in [§9.5](#95-name-resolution-inside-a-row). The rows a condition tests are known when its table is a declared table, or a value, `where`, `sort by`, `limit` or `select` of one; in a condition over any other table (a function's parameter), a name that is a column of some declared table is checked when evaluated. Wins at the point of reading ([§12.2](#122-semantics)). |
| `duplicate-name` | static  | Name defined twice, a unit or rate declared twice with differing definitions (identical ones are allowed, [§6.3](#63-units-and-rates)), a rate between two currencies declared in both directions, or a function parameter named twice (`fn f(ｘ, x)`: one name, [§4.3](#43-identifiers-and-keywords)). |
| `cycle`          | runtime | A value, cell or column that reads itself while being evaluated, or a function that calls itself within one value's evaluation; the path is reported ([§6.6](#66-dependency-graph)). Wins at the point of reading ([§12.2](#122-semantics)). |
| `unknown-unit`   | static  | Unit not defined. Hint lists similar units. |
| `rate-conflict`  | static  | Declared rates disagree around a loop ([§8.5](#85-currencies)): one error per component of currencies connected by rates, at the last rate on a loop in file order, listing the rates on loops; hint "vinex converts through a tree of rates; keep one path between two currencies by deleting one of the rates on the loop". Every conversion between two currencies of that component is this error. |
| `import`         | static  | Missing file, path outside the project root, or import cycle. |
| `fence-attribute` | static | A ```` ```vinex ```` fence with an attribute other than `isolated` or `skip` (e.g. ```` ```vinex isolate ````), or a lone carriage return on its fence line; the block is not evaluated ([§14.5](#145-markdown-files)). |
| `type`           | runtime | Wrong value type for the operation, including a built-in argument of the wrong kind: text, a bool or a date where a number is needed (`ABS("a")`, `ROUND(1, true)`), a number or text where a date is needed (`YEAR(45000)`), a value that isn't a table or list where one is needed (`ROWS(5)`). |
| `unit-mismatch`  | runtime | Incompatible dimensions or currencies. |
| `div-zero`       | runtime | Division by zero. |
| `blank`          | runtime | Using a blank outside Excel mode: arithmetic, comparison, `to`, a built-in's argument or a lookup key ([§9.7](#97-blank-handling)). |
| `not-found`      | runtime | Lookup, `FIND` or `t[pred]` matched nothing (Excel `#N/A`; `#VALUE!` for `FIND`), or `FIRST` or `LAST` of an empty table or list ([§13.1](#131-functions)). |
| `ambiguous`      | runtime | `t[pred]` matched more than one row. |
| `ref`            | both    | Invalid row index, column or cell. A column named after `.`, `sort by` or `select` on a **known shape** is checked without evaluating, wherever it is written (`IF(false, SUM(items.qtty), 1)`): "no column `qtty` in `items`", hint the closest column (or the columns), at the column name. The known shapes, exhaustively: a declared table; a value whose formula is a known shape; `where`, `sort by`, `limit` and `select` of a known shape; and its rows `t[i]` and `t[pred]`. Nothing else — function results, `IF`/`IFERROR` results, parameters, lists — is a known shape; a column missing there is found when evaluating, an ordinary `ref`. A static `ref` wins at the point of reading ([§12.2](#122-semantics)). |
| `arg`            | runtime | The wrong number of function arguments, or an argument of the right kind whose form a built-in doesn't accept: a fraction where a whole number is needed ([§13.4](#134-numbers-lookups-and-counts)), a value outside the allowed range (`LEFT("abc", -1)`). For finance functions ([§13.2](#132-finance-functions-and-units)): a payment timing other than 0 or 1; a present or future value that isn't an amount (`300000 USD/month`); a payment or `NPV` value whose time exponent is neither 0 nor −1, or one per time with a rate that has no period; an `NPV` value per a longer period than the rate's; a payment per a longer period than the rate's that isn't a whole number of periods, or a period count that isn't a whole number of such payments; `type` 1 with a payment per a shorter period. |
| `domain`         | both    | Maths domain error (`SQRT(-1)`, `LN(0)`), a solver didn't converge, a date out of range ([§8.4](#84-dates)), or a `WEEKDAY` type Excel doesn't have ([§13.5](#135-date-functions)). Static for a unit size or rate that isn't positive ([§6.3](#63-units-and-rates)). |
| `limit`          | both    | Structural limit exceeded ([§14.6](#146-limits-and-safety); a file or stdin larger than 50 MB is static, at line 1, and nothing from it is printed), a result beyond 10^±10000 ([§8.1](#81-exact-arithmetic)) or a unit exponent beyond ±100 ([§8.3](#83-units)). Nesting deeper than 256 ([§4.5](#45-lines-and-continuation)) is static. A number beyond the literal limits ([§4.4](#44-literals)) is static in an expression, a runtime error value when it is read from a data or grid cell or by `VALUE()` (so `IFERROR(VALUE("1e999999"), 0)` is `0`), and a request-level `limit` error (exit 2) in a CLI value ([§14.1](#141-commands)). |

Request-level errors are not about a file's content. They stop work on that
file (exit 2, [§14.4](#144-exit-codes)); when a command is given several files
(`check`, `calc`), the others are still processed. With `--json` anywhere on
the command line they are the JSON report's only error (except a refused
`add` or `delete`, [§14.1](#141-commands): its `usage` error comes first,
followed by the errors the edit would have made; in text these are printed
first and the refusal last); `--help`, and
`--version` before the command, are not errors (they print text and exit 0,
`--json` or not; [§14](#14-cli)):

| Code   | When |
|--------|------|
| `usage` | The command line is wrong: an unknown option or a missing argument (with the command's usage lines), `--markdown` without `-`, or a `set` request it refuses ([§14.1](#141-commands)): a target or value that doesn't parse, a target that isn't an input or a cell, a formula without `--force`, an assignment or `--rate` given twice, a `--rate` refusal, a multi-line or control-character value with `--write`, or a read-back refusal; what `explain` refuses to explain, a `query` that isn't a table, what `add`
or `delete` refuses (an unknown table or column, a column given twice, a
row that isn't one row), an `add` or `delete` that would make an error
without `--force`; an MCP tool's arguments that don't match its schema ([§15.4](#154-results)). `` error[usage]: `nosuch` is not a value in p.vx ``. |
| `limit` | A write that would make a file larger than 50 MB ([§14.6](#146-limits-and-safety)), no position; `fmt`'s formatted text larger than 50 MB ([§14.7](#147-formatting)), no position. A value given to `set` beyond the literal limits ([§4.4](#44-literals)): no file, its line and column within the value, named by its target (`price`, `t[2].b`, `--rate EUR`); in text `` <value of price>:1:5: error[limit]: … `` with the value and a caret. |
| `path` | A file vinex won't or can't read or write: refused ([§14.6](#146-limits-and-safety)), missing, unreadable or unwritable; or, for `get`, `set`, `inputs`, `explain`, `query` and `eval -f`, a Markdown file with no shared `vinex` block ([§14.5](#145-markdown-files)); or a root `vinex mcp` refuses ([§15.1](#151-starting-the-server)); or a file outside the MCP root ([§15.5](#155-files)); or a file changed since it was read ([§14.6](#146-limits-and-safety)). Nothing from the file is printed. |
| `internal` | A vinex bug caught before writing (e.g. two edits to the same text, or `fmt`'s formatted text that wouldn't mean the same, [§14.7](#147-formatting)): `internal error: …; nothing was written (please report this)`. Nothing is written. |
| `resource` | The work on a file ran out of a resource limit (evaluation steps, memory or time, [§14.6](#146-limits-and-safety)), or the size of an MCP result (`--max-output`): `` `model.vx` needs more than 10,000,000,000 evaluation steps; raise the limit with --max-steps ``, `` `model.vx` took longer than 30s; raise the limit with --timeout ``. Nothing else from the file is printed and it is not written. |

Warnings don't change the exit code:

| Code   | When |
|--------|------|
| `pragma` | The version line `# vinex 0.1` is missing from a `.vx` file (`calc` adds it), or is not its first non-blank line ([§4.1](#41-files)). |
| `short-row` | A table row has fewer cells than its header ([§9.1](#91-syntax)). |
| `confusable-name` | A declared name looks like another one or a built-in function or unit: their UTS #39 skeletons are equal and one of them isn't ASCII ([§4.3](#43-identifiers-and-keywords)). Once per group of look-alikes. |
| `case-name` | Two names declared in the same scope differ only by case ([§4.3](#43-identifiers-and-keywords)). Once per group. |
| `invisible-text` | A string or bare text cell holds an invisible character written raw, so `role = "admin"` + U+200B is not `"admin"` though it looks it ([§4.4](#44-literals)). Once per declaration, table column or grid; the hint gives its `\u{…}` escape. |
| `ambiguous-select` | Inside call arguments or a `[ … ]` list, a `,` ended a `select` or `sort by` list and the next argument is a bare name that is a column of the table selected or sorted (a known shape, [§12.1](#121-codes)): `SUM(t select a, b)` sums `t select a` and `b`, where `b` may have been meant as a second column ([§9.6](#96-table-operators)). Hint: parenthesise, `(t select a, b)`, or `(t select a), b` to keep `b` as the next argument. Found without evaluating. |
| `shadowed-name` | A name means a column that hides a parameter or a top-level name of the same name, in a formula that doesn't write `$name` ([§9.5](#95-name-resolution-inside-a-row)); the hint gives `$name` for the top-level one, and `@name` where it keeps the column (of the current or an enclosing row), which silences the warning. Also a condition comparing a column of the row being tested with itself (`customer == customer`, `<`, `!=`, …) while an enclosing row has that column: hint `@customer` for the enclosing row's value. Found without evaluating, like `unknown-name`; a column hiding a name in a function body's condition over a table only known when the function is called is found when it is evaluated. In a function body, reported once per name and kind (a column hiding a parameter; a column hiding a top-level name; …); in a table column (its formula and the cell formulas in it), once per name and kind, with the cells it affects. |
| `fence-indent` | A ```` ```vinex ```` block whose content CommonMark reads differently from the file's bytes (a tab in the indentation an indented fence removes): evaluated, never written ([§14.5](#145-markdown-files)). |
| `unclosed-fence` | A ```` ```vinex ```` block with no closing fence: it runs to the end of the document ([§14.5](#145-markdown-files)). |
| `fence-container` | A ```` ```vinex ```` block inside a list item or a blockquote: it is not evaluated or written ([§14.5](#145-markdown-files)). |
| `stale-annotation` | An annotation or computed cell output that differs from its value ([§11.1](#111-annotations)), at its `# =>` (or the cell's text), naming the value or cell (`affects:` in text). Its hint is one command to paste: `` run `vinex calc 'my model.vx'` `` (the path quoted when a shell needs it; `--markdown -` for Markdown read from stdin). |
| `annotations-unchecked` | `get`, `eval -f`, `set` or `inputs` couldn't check the file's annotations: its check (which evaluates the whole file and shows each annotated value) ran out of a resource limit ([§14.6](#146-limits-and-safety)). The values asked for are still right. |
| `convention` | A conversion between calendar time (`month`, `year`, units declared from them) and fixed-length time (`ms`, `s`, `min`, `h`, `day`, `week`, units declared from them) uses `month` = 1/12 of a 365.2425-day year ([§8.3](#83-units)): "months to days uses 1 month = 30.436875 days (1/12 of a 365.2425-day year)", hint "for calendar months, use EDATE(date, n)"; for years, "years to days uses 1 year = 365.2425 days", hint "for calendar years, use EDATE(date, 12 * n)". Once per formula (or column, for data cells) and unit pair, at the converting expression (for data cells, the first such cell). `check` and `calc` report every one; `get`, `eval` and `set` those raised while evaluating what was asked (the values it reads, data cells included), and a cell `set` writes (they evaluate the request before checking the file's annotations). Never changes the exit code. |

### 12.2 Semantics

- Static errors affect only the declarations involved and their dependents.
- Runtime errors are **values**. Any operation on an error returns that error
  (the first in evaluation order). `IFERROR(x, d)` and `ISERROR(x)` handle
  them. Errors keep the location where they started, the place to fix
  them, and the values, cells and user-function calls they passed through
  to reach the value they are reported for (its **cause**): `total = ltv *
  2` with `ltv = price / churn` and `churn` 0 is the `div-zero` that
  started in `ltv`'s formula, reported for `total` through `ltv`
  ([§12.3](#123-message-format), [§14.3](#143-json-output)).
- **`cycle`, `unknown-name`, a static `ref` and a grid range too large to
  build (`limit`, [§10.1](#101-syntax)) win at the point of reading.**
  A value, cell or
  column whose evaluation reads a value that is one of them, or meets one
  itself, **is** that error, whatever it does with it: `IFERROR`, `IFNA`,
  `ISERROR`, `ISNUMBER`, `COUNT`, `&`, `XLOOKUP`, `AND`/`OR` and `??` can't
  catch or skip it. `IFERROR(nosuch, 0)` is `unknown-name`, and
  `IFERROR(SUM(items.qtty), 0)` is `ref` when `items` is a declared table
  without a column `qtty` ([§12.1](#121-codes)); a missing column found only
  when evaluating (`fn f(t) = IFERROR(SUM(t.qtty), 0)`) stays catchable. A
  static `ref` is met when its column is read: if what it is read from fails
  first (`IFERROR(items[99].qtty, 0)`, a row that doesn't exist), that error
  is what is read, and `IFERROR` catches it, though `check` still reports the
  column.
  Reading means
  evaluating. `IF`, `IFS` and `SWITCH` evaluate their conditions (`SWITCH`:
  its subject and the cases it tries) and only the branch they return;
  `IFERROR` and `IFNA` their first argument, and the second only when they
  return it; `XLOOKUP` its fallback only when nothing matches; `PREV(col, k)`
  only `k` and the cell it returns; `and`, `or` and `??` short-circuit
  ([§7.1](#71-operators-highest-precedence-first)). Every other built-in, and
  every user function, evaluates all its arguments before the call
  (`fn pick(c, a, b) = IF(c, a, b)`: `pick(true, 1, q)` reads `q`); an
  unknown or refused function evaluates none, and neither does a call with
  the wrong number of arguments, an `arg` error whatever the arguments hold
  (`ABS(1/0, 2)` is `arg`, not `div-zero`).
  A table read as a whole reads every cell.
- A built-in given an error as an argument returns it (the first, in
  argument order): `TEXT(1/0, "0.00")`, `COUNT(1, 1/0)` and
  `XLOOKUP(1/0, keys, values)` are `div-zero` (in Excel mode, the counts
  take errors as Excel does, [§10.2](#102-excel-mode)). The exceptions look at errors
  (`ISERROR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`) or see only what they
  evaluate (`IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, above):
  `SWITCH(1, 1/0, "x", "y")` is the `div-zero` of the case it tries. Errors
  inside a list or column argument are each function's to handle: `SUM`
  returns the first, `COUNT` doesn't count them.
- `XLOOKUP` and `SWITCH` match their key as `==` does, except that values
  of different kinds (a number and a text) and error cells never match; a
  quantity of another dimension is a `unit-mismatch`
  (`XLOOKUP(5, [1 USD, 5 USD], [3, 4])`).
- Text made from a value that holds an error, at any depth
  ([§11.2](#112-display-rules)), is that error: `"a" & [1, 1/0]` and
  `CONCAT([[1, 1/0]])` are `div-zero`. `&` with a table is a `type` error
  ("cannot join a table to text", hint `TEXTJOIN(", ", true, t.column)`),
  and so is a table where a text function takes text (`UPPER(t)`,
  `LEN(t)`: "cannot make text of a table"); `CONCAT` and `TEXTJOIN` read a
  table argument's cells.

```vinex isolated
# vinex 0.1
a = IFERROR(TEXT(1/0, "0.00"), "n/a")       # => "n/a"
b = ISERROR(SWITCH(1, 1/0, "x", "y"))       # => true
c = XLOOKUP("b", [1, "b"], [3, 4])          # => 4
d = IFERROR("total: " & [1, 1/0], "n/a")    # => "n/a"
```

### 12.3 Message format

Every command prints every error and warning in the compiler layout models
already know:

```
model.vx:9:18: error[unit-mismatch]: cannot add USD/month and a dimensionless percent
 9 | price_with_tax = price + 7%
   |                  ^^^^^^^^^^
  hint: to increase by 7%, write  price * (1 + 7%)
```

That is `<file>:<line>:<col>: <severity>[<code>]: <message>`, then the source
line after one space, the line number and ` | `, and a caret under the span in
the same gutter, lined up by display width (an East Asian wide character takes
two columns, a combining mark none; a tab is kept as a tab); then `  hint: …`
and `  affects: …`. The source line and
caret are left out when there is no position, the hint and `affects` when
there is nothing to say. A diagnostic with no position (a request-level
error, [§12.1](#121-codes)) is `error[<code>]: <message>`; one about a file
names the file in its message.

- A command-line expression is named `<expr>` when the command has one
  (`eval`), and `<expr N>` when it has several (`get f.vx 'a/0' 'b/0'` →
  `<expr 1>`, `<expr 2>`, N its position among the requested names); its
  line and column count within the expression. A value given to `set` is
  named `<value of churn>` by its target.
- `affects:` names what the diagnostic is reported for: the values, cells
  (`t[2].b`) and grid cells it affects, the first 20, then
  `and 99,980 more`. `check` and `calc` list them when there are several.
  `get`, `eval` and `set` name the requested values (or their cells), a
  command-line expression by its label (`affects: <expr 2>`), except for an
  error that started in the request's own command-line text (an expression,
  or a value given to `set`), which its label already names. An error several
  requests reach is printed once, naming each (in JSON, once per place and
  name). `set --get` takes expressions as `get` does. Each name is followed
  by the error's cause ([§14.3](#143-json-output)): up to 3 places, as
  `affects: total (through ltv)` or `affects: y (through g() at 3:5 → f()
  at 2:11)` (a call at its line and column; in a command-line expression,
  `f() at <expr 2>:1:1`), else the nearest and the first with how many are
  between: `affects: t[100000].run (through t[99999].run → … 99,997 more …
  → t[1].run)`. A request that is a read of one value or cell
  (`t[-1].run`) is named as that value or cell. Errors are printed once
  per place they started: the first 20 places in row order, then one line
  `… and 10 more cells with errors` counting the cells whose places weren't
  shown (JSON lists every cell).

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
```

Every error has a code, a location, and when possible a **hint containing
corrected code**.

---

## 13. Standard library

### 13.1 Functions

Function names and semantics match Excel unless stated otherwise. Units flow
as described in [§8.3](#83-units).

| Group | Functions |
|-------|-----------|
| Maths | `SUM PRODUCT MIN MAX ABS SIGN ROUND ROUNDUP ROUNDDOWN ROUNDBANK FLOOR CEILING INT MOD POWER SQRT EXP LN LOG LOG10 PI` |
| Statistics | `COUNT COUNTA COUNTBLANK AVERAGE MEDIAN MODE STDEV STDEVP VAR VARP PERCENTILE QUARTILE CORREL LARGE SMALL RANK` |
| Conditional aggregates | `SUMIF SUMIFS COUNTIF COUNTIFS AVERAGEIF AVERAGEIFS MINIFS MAXIFS` |
| Logic | `IF IFS SWITCH AND OR NOT XOR IFERROR IFNA ISBLANK ISERROR ISNUMBER ISTEXT` |
| Lookup | `XLOOKUP CHOOSE` everywhere; `VLOOKUP HLOOKUP INDEX MATCH OFFSET INDIRECT` in grids only |
| Text | `CONCAT TEXTJOIN LEN LEFT RIGHT MID UPPER LOWER PROPER TRIM SUBSTITUTE REPLACE FIND SEARCH TEXT VALUE` |
| Dates | `DATE YEAR MONTH DAY WEEKDAY EDATE EOMONTH DAYS DATEDIF NETWORKDAYS WORKDAY` |
| Finance | `PMT IPMT PPMT PV FV NPV XNPV IRR XIRR RATE NPER` |
| Tables & lists | `FILTER SORT UNIQUE ROWS SEQUENCE FIRST LAST` |
| Units | `NUMBER(x, "unit")` → plain number · `UNITOF(x)` → text |

Notes:

- Optional arguments: `LEFT(t, [n])`, `RIGHT(t, [n])`, `FIND(needle, text, [start])`,
  `SUBSTITUTE(text, old, new, [instance])` ([§13.3](#133-text-functions)),
  `WEEKDAY(date, [type])` ([§13.5](#135-date-functions)).
- `TEXT(x, format)` formats a number or a date with a subset of Excel's format codes
  ([§13.3](#133-text-functions)). It builds text; it doesn't change how annotations
  display ([§17](#17-open-questions)).
- `VALUE(x)` parses text as a data cell does ([§9.3](#93-data-cells)):
  numbers with optional `,` grouping, percents, quantities with units and
  dates; anything else is a `type` error (`VALUE("(5)")`). A number or a date
  is returned unchanged, exactly (`VALUE(1/3) * 3` is `1`); a bool, a list, a row
  or a table is a `type` error. Spaces around the text are ignored and a leading `-`
  negates: `VALUE(" -5 ")` is `-5`.
- `IF(c, x)` without a value for false gives `false` when `c` is false, as in Excel.
  `IFNA(x, d)` catches only `not-found` (Excel's `#N/A`); other errors pass through.
- `ROWS(x)` is the number of rows of a table or items of a list; `FIRST(x)` and
  `LAST(x)` are its first and last row or item, `not-found` when it has none
  ("the table is empty", "the list is empty"). Any other value is a `type` error
  (`ROWS(5)`).
- `NUMBER(x, "unit")` is `x` in `unit` as a plain number ([§8.3](#83-units));
  `UNITOF(x)` is the text of `x`'s unit, `""` for a plain number
  ([§8.2](#82-percent) for a percent per time).
- `DAYS` returns a quantity in `days` outside Excel mode and a plain number
  in Excel mode, matching `date - date` in each context.
- **Not provided:** `TODAY NOW RAND RANDBETWEEN` (non-deterministic). Calling
  one is an `unknown-name` error, as is calling a function that doesn't exist;
  like every `unknown-name`, it can't be caught ([§12.2](#122-semantics)), so a
  `TODAY()` can't be silenced (example below). The importer turns `TODAY()`
  into an `as_of` input and reports it.

```vinex skip
as_of = IFERROR(TODAY(), 2026-12-07)  # !unknown-name: TODAY() is not available
n = IFERROR(FOO(1), 0)                # !unknown-name: unknown function `FOO`
```

```vinex isolated
# vinex 0.1
count = ROWS([3, 2, 1])                # => 3
top   = FIRST([3, 2, 1])               # => 3
none  = IFNA(LAST([]), 0)              # => 0
unit  = UNITOF(5)                      # => ""
quiet = IF(false, 1)                   # => false
```

### 13.2 Finance functions and units

- **Rate arguments** are either dimensionless (a rate per period, Excel style) or a
  percent per time (`6%/year`, `0.5%/month`). The rate's time unit is **the period**:
  interest is added at the end of each period.
- When the rate has a period, a **period-count argument** (`nper`) may be a time
  quantity, converted to the rate's period (`30 years` with a `%/month` rate is `360`).
  A plain number is a count of periods. A time quantity with a dimensionless rate
  (`PMT(0.5%, 360 months, loan)`) is an `arg` error with the hint "give the rate a
  period: `0.5%/month`" (the rate as displayed, per the count's unit).
- **Amounts and values per time.** Let *time exponent* be the exponent of time in a
  unit's dimensions, however the unit is written. An **amount** has time exponent 0 (a
  currency, a plain number, `kg`, `USD/seat`); a value **per time** has −1 (`USD/month`,
  `km/h`), and its period is the one time unit it is written per (`W/kJ`, per time but
  per no time unit, is `arg` "… is per time but names no period"). Energy (`kWh`,
  `kW*h`) has time exponent −2, so it is neither. `pv` and `fv` are amounts
  (`PMT(0.5%/month, 360, 300000 USD/month)` is `arg`, hint "an amount has no period:
  write `300000 USD`"). `pmt` and the values of `NPV` are amounts (one per period) or
  per time; any other time exponent is `arg`. A value per time with a dimensionless rate
  is `arg` ("give the rate a period: `5%/month`").
- **One unit of money.** The money of one call (`pv`, `fv`, `pmt` without its period,
  every `NPV` value) has one unit, of any dimension: compatible units convert to the
  first one given; currencies never convert ([§8.5](#85-currencies)), so
  `PMT(5%, 10, 100 USD, 10 EUR)` is `unit-mismatch` even with a declared rate (with
  one, the hint "convert one of them with `to USD` first"; a hint is given only when
  following it gives a value). A plain `0` goes with any unit; another
  plain number beside a quantity is `unit-mismatch` (`PMT(5%, 10, 100 USD, 10)`: hint
  "write `10 USD`").
- **A payment per time** whose period `Q` differs in size from the rate's period `P`. A
  payment earns interest from the first period end at or after it is paid:
  - `Q` shorter than `P` (monthly payments, yearly rate): the payments made during a
    period are summed and earn from the period's end, which is converting the payment's
    unit: `FV(6%/year, 10 years, -100 USD/month)` is Excel's `FV(6%, 10, -1200)`,
    `15,816.95 USD`. `type` must be 0: with every payment earning from its period's
    end, `type` 1 would give the same value and silently be ignored, so it is `arg`
    with the hint "give the rate the payment's period: `6%/year to %/month`".
  - `Q` longer than `P` (yearly payments, monthly rate): each payment earns from the end
    of its own period. With `k = Q/P` periods per payment, `n` periods and `N = n/k`
    payments, Excel's formula applies at the rate per payment period
    `R = (1 + r)^k − 1`:
    `FV = −(pv·(1 + r)^n + pmt·(1 + R·type)·((1 + r)^n − 1) / R)`,
    `PV = −(fv + pmt·(1 + R·type)·((1 + r)^n − 1) / R) / (1 + r)^n`.
    `k` and `N` must be whole numbers, else `arg` ("30.5 years is not a whole number of
    yearly payments"; "a month is not a whole number of weeks").
  - `Q` the same size as `P`: Excel's formula unchanged, whatever their names (with
    `unit qtr = 3 months` and `unit quarter = 3 months`, `USD/quarter` payments and a
    `%/qtr` rate are one period).
  - **When `R = 0`** (a zero rate, or −200% with an even `k`) each payment is added:
    `FV = −(pv·(1 + r)^n + pmt·N)`, `PV = −(fv + pmt·N) / (1 + r)^n`; `type` makes no
    difference. `FV(0%/month, 30 years, -12000 USD/year)` is `360,000 USD`.
  - The values of `NPV` are each one period's cash flow: a value per a period shorter
    than or equal to the rate's is converted to the rate's period
    (`NPV(5%/month, 100 USD/month)` is `95.24 USD`); a longer period is `arg`.
- **`type`** (the payment timing) is `0` (end of period) or `1` (start); anything else
  is `arg` "the payment timing must be 0 (end of period) or 1 (start of period),
  found 2" (in Excel mode any non-zero number is `1`: [§10.2](#102-excel-mode)).
- **Results.** `FV`, `PV` and `NPV` are amounts in the money unit (`USD`, `USD/seat`,
  `kg`, plain). `PMT` (and `IPMT`, `PPMT`) is the money unit per period when the rate
  has one (`USD/month`; `month^-1` for plain money) and the unit alone otherwise. Excel's
  sign convention is kept (payments are negative).
- `IRR` returns a dimensionless per-period rate; `XIRR` returns `%/year`.
- **Zero periods and zero divisors.** `PMT` with zero periods is a `domain`
  error ("PMT needs a non-zero number of periods"); `FV` and `PV` with zero
  periods are valid (`FV(5%, 0, -100, -1000)` is `1,000`). A formula that
  would divide by zero is a `div-zero` error: `PMT` when `1 + rate × type = 0`
  or `(1 + rate)^periods = 1`, and `PV`, `NPV` (and `FV` with negative
  periods) with a rate of −100%.
- Converting a rate between periods with `to` is simple division
  (`6%/year to %/month` = `0.5%/month`), which is the nominal-rate convention
  used for loans. Compounded conversion needs explicit maths:
  `(1 + r)^(1/12) - 1`.

```vinex isolated
# vinex 0.1
loan    = 300_000 USD
payment = PMT(6%/year to %/month, 30 years, loan)          # => -1,798.65 USD/month
due     = PMT(0.5%/month, 360 months, loan, 0, 1)          # => -1,789.70 USD/month
saved   = FV(6%/year, 10 years, -100 USD/month)            # => 15,816.95 USD
monthly = FV(6%/year to %/month, 10 years, -100 USD/month) # => 16,387.93 USD
yearly  = FV(0.5%/month, 30 years, -12000 USD/year)        # => 977,189.38 USD
```

### 13.3 Text functions

- **What they read.** Character functions read text, and a plain number as its
  canonical text ([§5](#5-values-and-types)): at most 34 significant digits, no
  grouping, scientific when the decimal exponent is outside −6…33 (`LEN(1/3)` is `36`:
  `0.3333…` with 34 threes; `LEN(10%)` is `3`: `0.1`). The text of an inexact number may
  change when the 34-digit precision contract lands. A quantity with a unit is a `type`
  error with a hint (`LEN(5 USD)`: "for its digits use `TEXT(x, "0.00")`; for the
  number, `NUMBER(x, "USD")`"), and so, outside Excel mode, are a date (hint
  `TEXT(x, "yyyy-mm-dd")`) and a bool (hint `IF(x, "yes", "no")`); in Excel mode they,
  and numbers, are text as Excel writes them ([§10.2](#102-excel-mode)). A list, a row or a table is
  `type` in every mode, as it is for `TEXT` and `VALUE`: `LEN([1, 2])` "LEN takes text,
  found list" (hint `TEXTJOIN(", ", true, x)`), a row with the hint to read one of its
  cells (`x.name`), a table "cannot make text of a table".
- `&`, `CONCAT` and `TEXTJOIN` build labels from display text
  ([§11.2](#112-display-rules)): `"a" & 1234567` is `"a1,234,567"`, so
  `LEN("" & 1234567)` is `9` while `LEN(1234567)` is `7`. `CONCAT` takes at least one
  argument.
- **Characters** are Unicode code points, in every mode: `LEN("👍🏽")` is `2` (Excel
  counts UTF-16 units: 4).
- `UPPER`, `LOWER` and `PROPER` use Unicode's full case mappings, which may change the
  length: `UPPER("Straße")` is `"STRASSE"` (Excel's page doesn't document this).
- `PROPER` capitalises a letter that follows a non-letter and lowercases the others:
  `PROPER("hello-world o'neil 2-way")` is `"Hello-World O'Neil 2-Way"`. A letter is a
  Unicode `Alphabetic` character; a combining mark (General Category M) is part of the
  letter before it, so a decomposed `"e\u{301}cole"` gives `"E\u{301}cole"`, as the
  composed `"école"` gives `"École"`.
- `TRIM` removes leading and trailing spaces (U+0020) and collapses inner runs of spaces
  to one; tabs and other whitespace stay: `TRIM("  a \t b  ")` is `"a \t b"`.
- `LEFT(t, [n])`, `RIGHT(t, [n])`: `n` ≥ 0 (default 1); `MID(t, start, n)`: `start` ≥ 1,
  `n` ≥ 0; otherwise `arg` ("the start must be 1 or more, found 0"). A length beyond
  the text takes the rest of it, and a start beyond it gives `""`.
- `SUBSTITUTE(t, old, new, [instance])`: an empty `old` returns `t`; `instance` ≥ 1
  replaces only that occurrence, counted from the left without overlaps
  (`SUBSTITUTE("a-b-c", "-", "+", 2)` is `"a-b+c"`, `SUBSTITUTE("aaaa", "aa", "b", 2)`
  is `"aab"`; Excel's page doesn't say how it counts overlaps); `instance` < 1 is `arg`.
- `FIND(needle, text, [start])`: case-sensitive; `start` from 1 to `LEN(text) + 1`, else
  `arg`; an empty needle gives `start`; no match is `not-found` (so `IFNA` catches it;
  Excel gives `#VALUE!`).
- **`TEXT(x, format)`** for numbers: the format is `int [ "." frac ] [ "%" ]`.
  - `int` is `#`s then `0`s; a `,` between two placeholders turns on thousands
    grouping (`#,##0`, `0,000`); a `,` at either end of `int` (Excel's scaling comma)
    is `arg`. `frac` is `0`s then `#`s. At least one placeholder in all.
  - `0`s set the minimum digits, `#`s the optional decimals; the value is rounded half
    away from zero to the maximum decimals. With a `.` in the format the point is always
    printed (`TEXT(5, "0.##")` and `TEXT(5, "0.")` are `"5."`, as Excel). With no `0` in
    `int`, an integer part of 0 prints nothing (`TEXT(0, "#")` is `""`,
    `TEXT(0.5, "#.00")` is `".50"`).
  - A negative value whose printed digits are all zero prints no sign
    (`TEXT(-0.4, "0")` is `"0"`; Excel's result is undocumented). `%` multiplies by 100 (`TEXT(0.125, "0.0%")` is
    `"12.5%"`). A quantity is formatted in its own unit, the unit not written
    (`TEXT(5 USD, "0.00")` is `"5.00"`).
- **`TEXT` for dates**: the tokens `yyyy yy mmmm mmm mm m dddd ddd dd d`, matched
  case-insensitively (`"YYYY-MM-DD"` works), separated by `-`, `/`, `.`, `,` or spaces;
  English names; `m` and `mm` are months (vinex has no times).
  `TEXT(2026-03-05, "dddd d mmmm yyyy")` is `"Thursday 5 March 2026"`.
- **`TEXT` mismatches** are `type` with a hint: a date format for a number (hint: a
  number format such as `"0.00"`), a number format for a date (`"yyyy-mm-dd"`), text
  (`VALUE(x)`) or a bool (`IF(x, 1, 0)`) as `x`, and a format that isn't text
  (`TEXT(1234.5, 0.00)`: "TEXT's format is text, found number", hint: write the format
  in quotes, such as `"0.00"`, or `"yyyy-mm-dd"` for a date), in every mode. Any other
  format is `arg`, listing the supported forms ("supported: 0, #, #,##0, 0.00, 0.0#, 0%,
  and dates such as yyyy-mm-dd or d mmm yyyy").

```vinex isolated
# vinex 0.1
digits = LEN(1234567)               # => 7
label  = LEN("" & 1234567)          # => 9
third  = VALUE(1/3) * 3             # => 1
name   = PROPER("o'neil 2-way")     # => "O'Neil 2-Way"
second = SUBSTITUTE("a-b-c", "-", "+", 2)  # => "a-b+c"
money  = TEXT(1234.567, "#,##0.00") # => "1,234.57"
day    = TEXT(2026-03-05, "d mmm yyyy")  # => "5 Mar 2026"
```

### 13.4 Numbers, lookups and counts

- **Whole-number arguments.** `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK` digits,
  `LEFT`/`RIGHT`/`MID` lengths and start, `FIND` start, `SUBSTITUTE` instance, `DATE`'s
  parts, `EDATE`/`EOMONTH` months, `WEEKDAY`'s type and `PREV(col, k)`'s lag must be whole
  numbers, of any size (`LEFT("abc", 1e30)` is `"abc"`; a `PREV` lag beyond the first
  row is blank), and so must a list or row index and `limit` (`t limit 1e30` is every
  row; `[1, 2][1e30]` is `ref` "item 1e30 is out of range (1 to 2)"). Outside Excel mode a fraction is `arg`, showing it as it is, not as
  displayed (`LEFT(s, 1.9999999)`: "found 1.9999999"; a fraction whose 34 digits
  round to a whole number is written as one, `n/d`), with the hint to round the
  argument as written: `LEFT(s, n / 2)` with `n = 3` is "the length must be a whole
  number, found 1.5", hint "round it first: `ROUNDDOWN(n / 2)` (toward zero, as Excel
  does) or `ROUND(n / 2)`".
- `MOD(a, b) = a − b·FLOOR(a/b)`: the result has the divisor's sign (`MOD(-3, 2)` is
  `1`, `MOD(3, -2)` is `-1`); `b = 0` is `div-zero`. Units: [§8.3](#83-units) rule 5; a
  plain `a` with a unit `b`, other dimensions and two currencies are `unit-mismatch`
  ("MOD cannot mix USD and EUR", with the hint `to USD` when a rate is declared). A
  percent when both are percents (`MOD(25%, 10%)` is `5%`). Exact within
  [§8.1](#81-exact-arithmetic)'s range (Excel fails from a quotient of 2²⁷); a quotient
  `a/b` above 10^10000 in size is `limit`, and one below 10^-10000 is no error, since
  §8.1 bounds results, not this intermediate quotient (`MOD(1e-9999, 1e9999)` is
  `1e-9999`). An inexact argument is taken as its 34-digit
  value, so its remainder is that value's and inexact too: `MOD(SQRT(2) * 1e20, 1)` is
  `0` (Excel gives `#NUM!`).
- `FLOOR(x, s) = s·⌊x/s⌋` and `CEILING(x, s) = s·⌈x/s⌉`, both arguments required:
  `FLOOR(-2.5, -2)` is `-2`, `FLOOR(-2.5, 2)` `-4`, `CEILING(-2.5, -2)` `-4`,
  `CEILING(-2.5, 2)` `-2`. A positive `x` with a negative `s` is `domain`.
  `CEILING(x, 0)` is `0`, as Excel; `FLOOR(x, 0)` is `div-zero` (Excel's `#DIV/0!`).
  Units and range as `MOD`: `FLOOR(1e9999, 1e-9999)` is `limit`, while
  `CEILING(1e-9999, 1e9999)` is `1e9999`, however small `x/s` is. The result keeps `x`'s
  percent (`FLOOR(12.5%, 1%)` is `12%`).
- `0^0` and `POWER(0, 0)` are `1`, the mathematical convention (in Excel mode
  `domain`, Excel's `#NUM!`: [§10.2](#102-excel-mode)); `POWER(0, -1)` is `div-zero`.
- **Counts.** `COUNT` counts numbers (any unit) and dates; `COUNTA` every value but
  blanks (an error inside a list too); `COUNTBLANK` blanks (`""` is text, not blank,
  except in Excel mode: [§10.2](#102-excel-mode)).
- `XLOOKUP`'s lookup and return lists must have the same length, else `arg`, found
  before any item is read: "XLOOKUP's lookup list has 2 items and its return list 1".
- **Empty inputs.** `SUM` is `0`; `MIN` and `MAX` `0` (as Excel); `PRODUCT` `1`, the
  empty product, in Excel mode too ([§13.6](#136-differences-from-excel));
  `AVERAGE` is `div-zero`; `MEDIAN` is `domain` (Excel `#NUM!`); `LOG(x, 1)` is
  `div-zero` (Excel `#DIV/0!`). `AND`, `OR`, `XOR` with no `true`/`false` value are
  `true`, `false`, `false` (a filter that matches nothing; Excel gives `#VALUE!`, and
  so does Excel mode, as `arg`: [§10.2](#102-excel-mode)).
- **Excel's error values** map to vinex codes: `#DIV/0!` → `div-zero`, `#N/A` →
  `not-found`, `#NUM!` → `domain`, `#VALUE!` → `type` or `arg`, `#REF!` → `ref`,
  `#NAME?` → `unknown-name`.

```vinex isolated
# vinex 0.1
change = MOD(10 USD, 3)            # => 1 USD
price  = FLOOR(12.34 USD, 0.05)    # => 12.30 USD
up     = CEILING(-2.5, 2)          # => -2
dated  = COUNT([2026-01-01, 1])    # => 2
none   = AND([])                   # => true
tiny   = CEILING(1e-9999, 1e9999)  # => 1e9999
```

### 13.5 Date functions

- `DATE`: [§8.4](#84-dates). Its parts are whole numbers
  ([§13.4](#134-numbers-lookups-and-counts)).
- `WEEKDAY(date, [type])` with Excel's types: `1` (the default) Sunday = 1 … Saturday
  = 7; `2` Monday = 1 … Sunday = 7; `3` Monday = 0 … Sunday = 6; `11`–`17` Monday,
  Tuesday … Sunday = 1. Any other type is `domain` (Excel's `#NUM!`): "WEEKDAY's type
  must be 1, 2, 3 or 11 to 17, found 4".
- `EDATE(date, months)` and `EOMONTH(date, months)` move by calendar months (the day is
  clamped to the month's last day; `EOMONTH` gives the last day); `months` is a whole
  number.
- `YEAR`, `MONTH`, `DAY` read a date's parts; `DAYS(end, start)` is `end − start`
  ([§13.1](#131-functions)).

```vinex isolated
# vinex 0.1
early  = DATE(26, 1, 1)               # => 0026-01-01
wrap   = DATE(2026, 13, 1)            # => 2027-01-01
monday = WEEKDAY(2026-12-10, 2)       # => 4
```

### 13.6 Differences from Excel

Built-ins match Excel unless listed here. Characterisation files cite these entries.

**Outside Excel mode:**
- exact arithmetic instead of 15-digit floating point ([§8.1](#81-exact-arithmetic));
- no implicit conversion ([§5](#5-values-and-types)) except a plain number's canonical
  text in character functions, so a bool, a date or a quantity there is `type` (Excel:
  `LEFT(TRUE, 1)` is `"T"`; `LEN` of a date counts its serial);
- blanks are errors where a value is needed ([§9.7](#97-blank-handling)); errors in
  arguments ([§12.2](#122-semantics));
- a fraction where a whole number is needed is `arg` (Excel truncates);
- `DATE` years 0–1899 are those years (Excel adds 1900); a year below 0 or from 10000
  counts only through the result's range (`DATE(10000, -1, 1)` is `9999-11-01`; Excel
  `#NUM!`);
- text compares and orders by code point, case-sensitive (Excel: case-insensitive);
- `0^0` is `1` (Excel `#NUM!`);
- `MOD` is exact within [§8.1](#81-exact-arithmetic)'s range (Excel fails from a
  quotient of 2²⁷);
- `TEXT` of text is `type`; the finance `type` other than 0 or 1 is `arg`;
  `ISNUMBER(date)` is `false`;
- `&`, `CONCAT`, `TEXTJOIN` use display text (Excel: General format);
- `AND`, `OR`, `XOR` with no logical value are `true`, `false`, `false` (Excel
  `#VALUE!`);
- finance arguments carry units and periods ([§13.2](#132-finance-functions-and-units)).

**In both modes:**
- character functions count code points (Excel: UTF-16 units; `LEN("👍🏽")` is 2, not 4);
- `FIND` with no match is `not-found` (Excel `#VALUE!`), so `IFNA` catches it;
- `NPV` returns the first error among its values (Microsoft's `NPV` page: error values
  are ignored);
- Excel's 29 February 1900 (serial 60) is no date in vinex ([§10.2](#102-excel-mode)):
  as a date it is `1900-02-28`, so `WEEKDAY(60)` is `3` (Excel `4`), and a date moved
  by days, or two dates' difference, counts real days across it (`1900-03-01 -
  1900-02-28` is `1`, Excel `2`); a date before 1899-12-31 has a negative serial
  (Excel has none);
- in Excel mode a reference is one only by its syntax ([§10.2](#102-excel-mode)'s
  reference rule): a cell reference, a range, `grid.B2`, or in an `excel` table a
  column read in its row. A value that reaches a built-in through `IF`, `PREV`, a row
  (`t[1].a`) or a user function is a given value, so `SUM(IF(TRUE, A3, 0))` with
  `A3: true` is `1` (Excel's `IF` returns the reference: `0`), and `ROWS(A1)` of one
  cell is `type` (Excel `1`);
- dates have no time of day: a fraction of a day added to a date is `type` (Excel: a
  date and time);
- text order may differ from Excel's collation for punctuation and accented letters:
  Excel mode compares the lowercase text by code point, so `"~" < "a"`, `"é" < "f"` and
  `"ß" < "t"` are `false` (Excel's collation: TRUE, unverified);
- month and day names are English.

**Vinex rules where Excel's result is undocumented** (unverified until the 0.2
importer checks them against Excel's cached values):
- `FLOOR(x, 0)` is `div-zero`;
- `TEXT` of a negative value that rounds to zero prints no sign; `TEXT` of a bool is
  `type`; in Excel mode `TEXT` with an empty format is `""` (`arg` outside it);
- General format switches to scientific at 10¹⁵ and below 10⁻⁹;
- the finance `type` in Excel mode: non-zero is `1` (as LibreOffice);
- `IF("TRUE", …)` accepts the text as a condition;
- `VALUE` of an empty cell is `type`, as `VALUE("")`;
- `PRODUCT` given no number is `1`, the empty product, in Excel mode too (Microsoft's
  `PRODUCT` page doesn't say; Excel is reported to give `0`);
- a negative serial where a date is needed is `domain`, Excel's `#NUM!` (Microsoft's
  pages say so only for `EOMONTH`'s start);
- serial 0 is 1900-01-00, as Excel shows it: `YEAR` `1900`, `MONTH` `1`, `DAY` `0`
  (Microsoft's `DAY` page gives days from 1 to 31);
- `AVERAGE` counts a given bool or numeric text, as `SUM`, `MAX` and `COUNT` do
  (Microsoft's `AVERAGE` page says they are not counted, against its own rule for
  references).

```vinex isolated
# vinex 0.1
early = DATE(26, 1, 1)        # => 0026-01-01
zero  = 0^0                   # => 1
grid g
  A3: true
  B1: = DATE(26, 1, 1)        # => 1926-01-01
  B2: = ISERROR(0^0)          # => true
  B3: = "é" < "f"             # => false
  B4: = PRODUCT(A9)           # => 1
  B5: = SUM(IF(TRUE, A3, 0))  # => 1
```

---

## 14. CLI

Binary: `vinex`. Every command accepts `--json` (`vinex mcp` accepts it and ignores it:
its refusals are always text on stderr, [§15.1](#151-starting-the-server)), and the
resource limits
`--max-steps N`, `--max-memory SIZE` and `--timeout DURATION`
([§14.6](#146-limits-and-safety)).
File arguments accept `-` for
stdin, which is read as `.vx`, or as Markdown with `--markdown` (`--markdown`
with any other file argument, or none, is a usage error). A wrong command line
(an unknown option, a missing argument) is `error[usage]` followed by the
command's usage lines, or a JSON report with that one error when `--json` is
anywhere on the command line (its message names what is wrong, its hint gives
the tip and usage line); `--help` prints text and exits 0, and `vinex` alone
prints the help and exits 2. `--version` (or `-V`) before the command
(`vinex --version`, `vinex --json --version`) prints `vinex <version>` and a
newline, and exits 0; `<version>` is the crate's version, which in a release
build is the release's SemVer version (`vinex 0.1.0-alpha.2` for the second alpha). `--json` and the limits may come
before or after the command (`vinex --json check model.vx`).
Which files vinex reads and writes: [§14.6](#146-limits-and-safety).

### 14.1 Commands

| Command | Purpose |
|---------|---------|
| `vinex eval <expr> [-f file]` | Evaluate an expression, optionally in the context of a file. The "calculator" entry point. |
| `vinex get <file> <name\|expr>…` | Print values. |
| `vinex set <file> target=value… [--rate "EUR=1.10 USD"]… [--get name]… [--write] [--force]` | What-if. In-memory by default; `--write` saves. Targets: an input name, or a table cell (`customers[2].seats`, `customers[plan == "pro"].seats`). Formulas and computed cells need `--force`; on a computed cell it writes a `=` per-row override. `--rate` changes the `rate` declaration (below). `--get` takes one name or expression, as `get` accepts them (`customers[1].mrr`, `ltv * 2`), and may be repeated (`--get ltv --get payback`). |
| `vinex calc <file>… [--check]` | Recompute and write annotations, and add a missing version line. `--check`: don't write, exit 3 if stale. The summary says what changed: `model.vx: ok, updated 2 result(s), added the version line`. |
| `vinex check <file>… [--overrides]` | Parse, resolve and evaluate; report errors and warnings. Never writes. `--overrides` also lists every per-row override ([§9.4](#94-computed-columns-and-overrides)), one line each, `pricing.vx:25:50: override: customers[3].mrr = 3000 USD/month (the column formula gives 3,600 USD/month)`, and counts them in the summary (`pricing.vx: ok, 1 override(s)`); like the rest of `check`'s report, these lines go to stderr (`--json` puts them in `overrides` on stdout). It doesn't change the exit code. |
| `vinex inputs <file>` | List inputs with their values, sections and descriptions. Every input declaration is listed, one with a static error as that error (`b = !parse`); the file's static errors, the inputs' errors and its stale annotations are reported as `get` reports them. |
| `vinex explain <file> <name>` | Show how a value or table cell is computed: its formula, the formula with the values it read, and its value. |
| `vinex add <file> <table> col=value… [--force]` | Append a row. Refused if it would make a value or cell an error, unless `--force`. |
| `vinex delete <file> <table>[<index\|condition>] [--all] [--force]` | Delete a row. A condition must match exactly one row unless `--all` is given. Refused if it would make a value or cell an error, unless `--force`. |
| `vinex query <file> <table-expr>` | Evaluate a table expression; print it as a Markdown table, or with `--json` with the declared rows it came from. |
| `vinex fmt <file>… [--check]` | Lay files out canonically ([§14.7](#147-formatting)). `--check`: don't write, exit 3 if any line would change. |
| `vinex import <file.xlsx\|csv> [-o out.vx] [--readable] [--report]` | [§16](#16-excel-import-and-export). |
| `vinex export <file> -o out.xlsx\|csv` | [§16.6](#166-export). |
| `vinex fx update <file> [--base USD] [--source …]` | Replace `rate` lines with current rates. This is the only command that uses the network. |
| `vinex mcp --root <dir> [--max-output SIZE]` | Serve the commands as MCP tools on stdio ([§15](#15-mcp-server-and-agent-integration)). |
| `vinex agent-instructions` | Print the instructions for agents ([§15.7](#157-agent-instructions)). |

`calc -`, `set - --write`, `add -`, `delete -` and `fmt -` write the updated
document to stdout, never to a file; status lines, values and diagnostics go to stderr.
With `--json`, stdout is the JSON report and the document is its `content`
field (for `calc` and `fmt`, in the file's entry), with `"stdout": true` and
`"written": false`, since nothing is written to disk. The document is not
escaped.

**Streams.** `set --write`, `add` and `delete` print what they changed on
stdout (on stderr with `-`), then `` saved <file>; run `vinex calc <file>` to
update annotations `` on stderr (none with `-`); `calc` and `fmt` print their
report and summary on stderr. `--force` means, on `set`, that a formula may be replaced
by a value; on `add` and `delete`, that the edit is written though it makes
an error.

An assignment is split at its first `=` outside strings and brackets that
isn't part of `==`, `!=`, `<=` or `>=`: `'t[k == "a=b"].v=5'` sets `v`.
`t[1].b==5` is refused (`error[usage]`, hint "to write an override, write
`t[1].b= =5`").

Values given on the command line (`set`, `add`) are expressions, except that a
plain number with `,` grouping is accepted as in data cells. A value that doesn't
parse, or holds a number beyond the literal limits ([§4.4](#44-literals)), is a
usage error (exit 2, `error[usage]`, or `error[limit]` for the limits, located
in the value and named by its target) and nothing is written. Every refusal of `set` described
here is `error[usage]` ([§12.1](#121-codes)).

A value for a **table cell** is a data cell: `set` writes what was typed,
never a display form, read in this order:

1. empty → a blank cell; a data-cell literal ([§9.3](#93-data-cells): a
   number, negative number, percent, quantity, date, `true`/`false` or quoted
   text, `,` grouping allowed) → written as typed (`29.999`, `-7`, `5 USD`);
   quoted text is written as text is in a cell (bare when it reads back the
   same, [§9.4](#94-computed-columns-and-overrides));
2. starting with `=` → a formula cell, as typed;
3. an expression that is constant or refers only to names declared in the
   file (values, tables, grids, functions, the table's columns) → a formula
   cell `= …` (`1/3` → `= 1/3`, `price * 2` → `= price * 2`);
4. anything else → text (`startup`, `São Paulo`, `a|b` written `a\|b`).

So `plan=startup` writes the text `startup` when no name `startup` exists;
to store text that is also a declared name, quote it (`plan="price"`).
Writing a cell in a short row completes the row ([§9.1](#91-syntax)).

Two assignments that resolve to the same value or the same cell
(`customers[1].seats` and `customers[plan == "pro"].seats`) are refused
("`churn` is assigned more than once"), as is the same `--rate` given twice,
with or without `--write`. With `--write`, the value must be one line
(otherwise "the value must be a single line"), and a value assignment,
formula or rate may not contain control or invisible characters
([§14.6](#146-limits-and-safety)).

`--rate "EUR=1.10 USD" --write` edits the `rate EUR = … USD` declaration of
the evaluated namespace (the file, or a Markdown file's shared `vinex`
blocks), never prose, a `skip` block or another file. It is refused, naming
the lines, if the namespace declares that pair more than once; if `rate EUR`
converts to another currency ("`` `rate EUR` converts to USD (line 2); edit it
by hand ``"); and if only the reverse pair is declared (`rate USD = 0.92 EUR`:
"only the reverse rate is declared (line 2); edit it by hand"). A rate from a
currency to itself is refused with or without `--write`.

Before saving, `set` reads the edited file back and refuses if any target
doesn't hold the value that was set, or if any other value or cell differs
from what `set` computed, or the file gains a static error. Each of these refusals is a usage error
(exit 2) and nothing is written.

**Target rows** (`set`, `explain` and `delete`). A row named by index or
condition (`t[2]`, `t[-1]`, `t[plan == "pro"]`) must exist and be one row. An
index out of range, a condition that matches no row, one that matches several
(for `delete`, unless `--all`), and one that is an error for some row are
`error[usage]`, exit 2, nothing written: `` t[plan == "x"].b: no row matches ``,
`` t[b > 1].b: 2 rows match; select one row ``, `` t[9].b: row 9 is out of
range (1 to 3) ``, `` t[since > d].k: comparison with a blank value ``.

**add.** `vinex add <file> <table> <column>=<value>…` appends one row after
the table's last row: `added row 4 to customers (mrr = 145 USD/month)`, the
new row's computed cells in parentheses when it has any. The values are read
as `set` reads a table cell (above), with its restrictions: one line (`the
value must be a single line`), text with a control or invisible character
written as a quoted text with escapes, and the given cells read back from the
written file as given, or `set`'s refusal. Each column is named once (`` `plan`
is given more than once ``); an unknown table or column is refused with the
closest name (`` no column `seat` in `customers` ``, hint `` did you mean
`seats`? ``); nothing given is `nothing to add: give column=value`. Columns
not given are blank. A computed column takes only a per-row override, a value
starting with `=` (`` `customers.mrr` is a computed column; to override it in
this row, write `mrr= =600` ``). The new row's computed cells are filled with
their values, as `calc` writes cells; other annotations are left stale. The
row is padded to the widths of the table's separator row, with its alignment,
where a value fits: a column's width is the number of dashes and colons in its
separator cell (`| ----: |` is 5). Nothing else is realigned. A table without
a separator row gets one first, `| --- |` in each column, so the new row can't
be read as one ([§9.1](#91-syntax)). In a Markdown file the row is inserted
inside the block, with the block's indentation. With `--json`: `added`,
`table`, `value` (the new row) and `written`.

**delete.** `vinex delete <file> <table>[<row>]` removes the rows named by
index or condition, as `t[…]` reads it ([§7.4](#74-member-and-index-access)), by
the target-row rule above: one row, or with `--all` every row the condition
matches: `deleted row 2 of customers`, `deleted rows 2, 3 of customers` (more
than 20: the first 20 and `and N more`). Several matches without `--all` are
refused, listing them: `` customers[seats > 20]: 2 rows match (rows 2, 3) ``,
hint `` to delete them all, give --all; to delete one, name it:
customers[2] ``. With `--all` and no match, nothing is written and the exit
code is 0 (`deleted no rows of customers`). A table alone, or a cell, is
refused (`` `customers` is not a row; name one: `customers[2]` or
`customers[plan == "pro"]` ``). Each row's line is removed with its line
ending; a table without a separator row gets one first, as with `add`, so a
row of dashes can't become it. With `--json`: `deleted`, `table` and
`written`.

**No new errors** (`add` and `delete`). Before writing, `add` and `delete`
compare the file's values and cells with what they would be after the edit (a
deleted row's cells aside, the rows after it matched to their new numbers). If
any value or cell, or a cell of the new row, would be an error it isn't now,
or the file would gain a static error, they report those errors and write
nothing: `` error[usage]: adding this row to staff would make 1 value an
error; nothing was written `` (`deleting this row from …`, `these rows` for
several), hint `to write it anyway, give --force`, exit 2. In text the errors
come first and the refusal last; in JSON the refusal is `errors[0]`. `--force`
writes anyway, and the exit code is then 1. Positions are in the file as it is
when the command ends; an error in a new row that wasn't written has no
position and is named by its cell (`staff[3].rate`). A value or cell holding
an error in a list counts, named by its path (`l[1]`, `t[2].b[1]`), as
[§14.4](#144-exit-codes) counts it; an error the list held already is matched
by where it comes from (the value or cell it passed through last, followed
through the edit, else where it arose), not by its position, which the edit can
move (`l = t.b` after deleting `t[1]`). A static error the file had is matched
by its code, the name it is reported for and its line, followed through the
edit, never by its message (`rate-conflict` cites lines). Only errors are compared:
a value that reads the table by position (`staff[1].cost`) and now reads
another row is not reported.

**explain.** `<name>` is a value or a table cell as `set` names targets
(`ltv`, `t[2].b`, `t[plan == "pro"].b`; a cell is shown by its row number).
Blanks around the name are ignored. Not empty, a table, a row, a column, a
function, a grid, a grid cell or an expression (`error[usage]`, each saying
what it is; an expression's hint is the `eval` command for it, quoted for a
POSIX shell), and not a cell of a value holding a table (`big[1].mrr`: ``no
table `big` ``, with a hint to explain `big`). The explanation is on stdout: the value's section as a
`## …` line and its description as `# …` lines, when it has them (a cell: its
table's); then `<name> = <formula>`, the formula as written on one line
(comments removed, each line break with the indentation around it one space,
none after `(` or `[` and before `)` or `]`; a data cell's text, `blank`
when it is empty); then
`= <formula with values>` when it differs from the formula; then
`= <value>` when it differs from the line above; a per-row override adds
`note: a per-row override; the column's formula, <formula>, gives <value>`.
Continuation lines are indented by the name's display width. A reference — a
name, `$name`, `@name`, a member or index of one, `PREV(…)`, `ROW()` — is
replaced by its value's display when evaluating **this formula** read it (not
when only a value it read did); a reference this evaluation didn't read (in a
branch `IF` didn't take, right of a `??` whose left had a value) stays as
written, and so do: a reference that resolves to a row being tested (a column
of the row a `where`, `[…]` or `sort by` tests, the innermost or an enclosing
one, [§9.5](#95-name-resolution-inside-a-row) steps 1–2, and `@name` reaching
such a row); any other reference evaluated with more than one value; a table,
a function's name and a unit. `@name` reaching the explained cell's own row
has one value and is replaced. A display starting with `-` is put in
parentheses; one longer than 200 characters is cut with `…`. Errors and exit
code as `get` of that one name; a declaration with a static error is shown as
written after its `=`, then `= !parse`, with no values line.

**query.** `<table-expr>` is evaluated as `get` evaluates one request, and
must give a table (`where`, `sort by`, `limit`, `select`, [§9.6](#96-table-operators)):
anything else is `error[usage]`, exit 2, naming its type as JSON does, with the
`get` command to read it (`` `ltv` is a number, not a table ``, hint
`` read it with `vinex get pricing.vx ltv` ``; the file and the expression quoted
for a POSIX shell unless they are plain words, after `--` when one starts with `-`,
and with `--markdown` for stdin read as Markdown). Errors, warnings and the exit code
as `get`. The table is printed on stdout as `get` prints a table: one space
each side of a cell, each column as wide as its widest cell or header in
display width (as [§12.3](#123-message-format) lines up carets: an East Asian
wide character takes two columns, a combining mark none), at least 3, all-number
columns right-aligned (`---:`), the others left; error cells as `!code`. With
`--json`, `source` names the declared table the rows came from and their row
numbers (1-based, in the result's order), to name the rows to `set`
(`customers[3].seats=14`).

### 14.2 Examples

```console
$ vinex eval "1250 * 1.07^12"
2,815.2395

$ vinex eval "(42 km/h * 3 h) to mi"
78.2928 mi

$ vinex get model.vx ltv payback
ltv = 725 USD
payback = 6.2069 months

$ vinex set model.vx churn=3%/month --get ltv
ltv = 966.67 USD    (was 725 USD)

$ vinex set model.vx 'customers[plan == "pro"].seats=14' --get total_mrr
total_mrr = 4,334 USD/month    (was 4,276 USD/month)

$ vinex explain model.vx ltv
# Lifetime value of one customer
ltv = price / churn
    = 29 USD/month / 4%/month
    = 725 USD

$ vinex query model.vx "customers where seats > 20 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| team |   928 USD/month |
| ent  | 3,000 USD/month |

$ vinex add model.vx customers plan=startup seats=5 seat_price=29
added row 4 to customers (mrr = 145 USD/month)
saved model.vx; run `vinex calc model.vx` to update annotations

$ vinex delete model.vx 'customers[plan == "ent"]'
deleted row 3 of customers
saved model.vx; run `vinex calc model.vx` to update annotations

$ vinex fmt --check draft.vx
draft.vx:1: would insert: `# vinex 0.1`
draft.vx:2: would change: `cac = 180 USD` → `cac   = 180 USD`
draft.vx: failed, 2 line(s) not formatted
```

### 14.3 JSON output

With `--json`, every command prints one JSON object, described by the JSON
Schema (2020-12) [`schema/v1.json`](schema/v1.json): its `$defs` hold the
envelope of each command (`eval`, `get`, `set`, `check`, `calc`, `inputs`,
`explain`, `query`, `add`, `delete`, `fmt`, `agent-instructions`, and
`request-error`) and the shapes below.

```console
$ vinex eval "1 + 1" --json
{"schema":1,"ok":true,"errors":[],"warnings":[],"value":{"type":"number","value":"2","fraction":"2/1","unit":null,"display_hint":null,"exact":true,"display":"2"}}
```

**Envelope.**

| Field | Always | Meaning |
|-------|--------|---------|
| `schema` | yes | `1` |
| `ok` | yes | `true` exactly when `errors` is empty, which is exactly when the exit code is 0 or 3 ([§14.4](#144-exit-codes)): "no errors", not "up to date" (`calc --check` with stale annotations exits 3 with `ok` true) |
| `errors` | yes | diagnostics that make the exit code 1 or 2 (below) |
| `warnings` | yes | diagnostics |
| `value` | `eval`, `query`, `add` | the value; for `query`, the table, never cut (an error value when the expression is one); for `add`, the new row as `get 't[n]' --json` gives it after the write |
| `source` | `query` | `{"rows", "table"}`: the declared table the result's rows came from, and their row numbers, 1-based, in the result's order (`{"rows": [2, 3], "table": "customers"}`); `null` when the expression is an error |
| `values` | `get`, `set` | `get`: `{ request: Value }`; `set`: `{ request: {"value": Value, "was": Value} }`; keys are the names or expressions exactly as given |
| `table` | `add`, `delete` | the table's name |
| `added` | `add` | the new row's number |
| `deleted` | `delete` | the deleted rows' numbers before the deletion, ascending (`[]` when `--all` matched none) |
| `written` | `set`, `add`, `delete` | whether a file was written |
| `files` | `check`, `calc`, `fmt` | one entry per file argument: `{"file", "ok", "written", "changes"}`, `ok` meaning no error in that file; `changes` are `[{"line", "old", "new"}]`, the annotations and computed cells `calc` writes (or would write); `new` is `""` for an annotation `calc` removes, which also has `"removed": true` ([§11.1](#111-annotations)), and for a computed cell that becomes empty. For `fmt`, `changes` are whole lines ([§14.7](#147-formatting)): `line` is the line in the file as read, and an inserted line has `old` `null` and is listed before the line it is inserted before, with that line's number |
| `overrides` | `check --overrides` | every per-row override, in file order: `[{"name", "file", "line", "col", "formula", "value", "column_value"}]`; `line`/`col` locate the cell's `=`, `formula` is the text after it as written, `value` the cell's value and `column_value` what the column's formula gives in that row (its `parse` error when it doesn't parse) |
| `inputs` | `inputs` | `[{"name", "file", "line", "col", "section", "description", "value"}]` |
| `explain` | `explain` | `{"name", "kind", "file", "line", "col", "section", "description", "formula", "substituted", "reads", "value"}`: `kind` is `input` or `formula` (a value), `data`, `cell-formula`, `computed` or `override` (a cell); `line`/`col` locate a value's name, a cell's text, an override's `=`; `section` and `description` are `null` when absent (the description's lines joined by a space); `substituted` is the formula with each read replaced by its display, `null` when nothing was read; `reads` are `[{"text", "name", "display", "file", "line", "col"}]`, one per reference text evaluating the formula read, in order of first appearance (never a table or a grid, which is neither substituted nor explained): `name` as `get` names it (`customers[2].seats`, `cash[1].balance` for `PREV(balance)`; an item of a value's list, `h[2]`, by the value it is read from, `h`), or `null` with `file`, `line` and `col` when there is none (`PREV(balance)` before the first row, `ROW()`), `display` cut at 200 characters, and where it is declared (a column: its header); `value` is never cut. An override adds `column_formula` and `column_value`, as `overrides` gives them |
| `content`, `stdout` | `calc -`, `set - --write`, `add -`, `delete -`, `fmt -` | the document, and `true` ([§14.1](#141-commands); for `calc` and `fmt`, in the file's entry) |
| `instructions` | `agent-instructions` | the instructions for agents ([§15.7](#157-agent-instructions)) |

When an error stops `eval`, `get`, `set`, `inputs`, `explain`, `query`,
`add` or `delete` before it produces its result, its own fields are absent: a request-level error (`path`,
`resource`, `internal`, a usage error, [§12.1](#121-codes)), or an error that
stops reading the file (the 50 MB `limit`, or `parse` for a file that isn't
UTF-8 text, both exit 1), and for `explain`, a file written for another vinex
version (`parse`, exit 1, [§4.1](#41-files)). Such errors name nothing
(`names` is `[]`).
`check`, `calc` and `fmt` always give each file its entry in `files`, its
errors in `errors`.

**Which errors.** `check` and `calc`: one diagnostic per origin, for every
static error and every value or cell that is an error, with every affected
name in `names`. `get`, `eval` and `set`: one per requested value that is an
error, or that is a table or row holding one (one per erroring cell), the set
[§14.4](#144-exit-codes) uses for the exit code. Static errors elsewhere in
the file are not reported by `get` (only `check` sees the whole file).
`inputs`: one per input whose value is an error, and every static error.
`explain`: as `get` of the one name. `query`: as `get` of the expression.
`add` and `delete`: the errors their edit would make, every value or cell
that would be an error it isn't now and every static error the file would
gain (refused: after the `usage` refusal; with `--force`, made). `fmt`: the
file's static `parse`, `limit` and `fence-attribute` errors and the Markdown
structure warnings, nothing that needs evaluating.

**Diagnostic**: every error and warning has the same fields:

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
  "cause": [],
  "cause_omitted": 0
}
```

- `severity` is `"error"` or `"warning"`; `code` is one of [§12.1](#121-codes).
- `file`, `line`, `col` are where the problem **started**: the place to fix
  it. `line` and `col` are 1-based, `col` counting Unicode scalar values.
  `file` is the path as given whenever the problem is about a file, including
  `path`, `resource` and the 50 MB `limit`; it is `null` only for usage and
  `internal` errors and for command-line expressions, where `line` and `col`
  are within the expression's text. `line` and `col` are `null` when there is
  no position (`path`, `resource`, `internal`, `annotations-unchecked`, usage
  errors); the 50 MB `limit` is at line 1, `col` `null`.
- `names` is what the diagnostic is reported for: declarations and cells
  (`t[2].b`), or, for a command-line expression, the expression as written.
  In `check` and `calc`, every value whose formula holds the problem or whose
  value is that error (`["ltv", "total"]`). It doesn't mean each of them has
  an error value: `x = IF(false, nosuch, 1)` gives an `unknown-name` error
  named `x` while `x` is `1`. `[]` when nothing names it (a problem only in a
  function body no value reads).
- `cause` lists the values, cells and user-function calls an error passed
  through on its way to `names[0]`, nearest `names[0]` first, as
  `{"kind", "name", "file", "line", "col"}` frames:
  - `"value"`: a value, located where its formula starts;
  - `"cell"`: a table cell (`t[2].b`) or a grid cell (`g.A1`), located at
    the cell (its line, and the column where its text or formula starts);
  - `"call"`: a call to a user function the error came back from, named by
    the function and located at the call.

  With `fn f(x) = 1 / x` / `y = f(0)` on lines 2 and 3, `get y` reports the
  error at `1 / x` (2:11), with
  `cause` `[{"kind": "call", "name": "f", …, "line": 3, "col": 5}]`.

  **Which reads are followed.** A frame is recorded when an error is read
  from a value or cell whose value **is** that error, and when a user
  function returns one. Not followed: values and cells whose value **holds**
  the error in a list, row or table, and the other members of a cycle. So
  with `t` a table whose `t[2].b` is an error, `c = t.b`, `r = t[2]` and
  `x = [1, 1 / 0]`: `SUM(c)` and `r.b + 1` give `[t[2].b]` (neither `c` nor
  `r`), `SUM(x)` gives `[]`, and a member of a cycle gives `[]` (the error is
  located at the formula of the cycle's first member), its readers the
  member they read. `[]` therefore means **no followed read**: the error
  started in `names[0]`'s own formula, or reached it only in ways not
  followed; `file`, `line` and `col` always say where it started. `cause` is
  always `[]` in `check` and `calc` (one diagnostic per origin, every
  affected name in `names`). What a request is, it is reported as: `get f.vx
  't[-1].run'` is that cell, so its own cell isn't in its `cause`. At most 20
  frames: every frame of up to 20, else the 10 nearest `names[0]` and the 10
  nearest the origin, with `cause_omitted` counting those left out between
  them (`0` otherwise). An error value inside `values` has no `cause`.
- `errors_omitted`, `warnings_omitted`, `deleted_omitted` (in the envelope), `names_omitted`
  (in a diagnostic), `changes_omitted` (in a file entry) and `reads_omitted`
  (in `explain`) are optional
  integers, each after the list it counts: the items left out after a long
  list's first 1,000. They appear only in `vinex mcp` results, and are
  present only when above 0 ([§15.4](#154-results)); the command line never
  cuts a list.

**Value**: every value has `type` and `display`:

| `type` | Other fields |
|--------|--------------|
| `number` | `value`, `fraction`, `unit` (a unit expression, or `null`), `display_hint` (`"percent"`, `"permille"` or `null`), `exact` |
| `text` | `value` (the exact text) |
| `bool` | `value` (`true`/`false`) |
| `date` | `value` (`"YYYY-MM-DD"`) |
| `blank` | `value` (`null`) |
| `error` | `error`: `{"code", "message", "hint", "file", "line", "col"}`, where it started, located as diagnostics are |
| `list` | `items`, `truncated` |
| `row` | `columns`, `values`, `truncated` |
| `table` | `columns`, `rows` (arrays of values), `truncated` |
| `grid` | none |

- A number's `value` is canonical: at most 34 significant digits (it may be
  rounded), no trailing fractional zeros, no `-0`, no grouping; plain when
  the decimal exponent is from −6 to 33 (`"0.000001"`, `"725"`, `"12.5"`),
  otherwise scientific with a mantissa in [1, 10) (`"1e-7"`,
  `"1.606938044258990275541962092341163e60"` for `2^200`).
- `unit` is a unit expression (Appendix A) with canonical names (`"day"`,
  not `"days"`), its factors in the order the unit was built: `5 / 1 s` →
  `"s^-1"`, `4%/month` → `"month^-1"` with `display_hint` `"percent"`.
- `fraction` is authoritative when present: the exact value `"n/d"` in lowest
  terms, when the value is exact and its numerator and denominator each have
  at most 1,000 digits ([§8.1](#81-exact-arithmetic)); otherwise `null`, with
  `exact` unchanged (`1e5000` is exact: `"value": "1e5000"`, `"fraction":
  null`).
- `truncated` is `true` for a list, row or table shown short, as in its
  display ([§11.2](#112-display-rules)): a row or table of a table already
  being shown around it (`c = t` in table `t`), or one nested more than 256
  levels deep. It then has `display` and no `items`, `values` or `rows`:
  `{ "type": "row", "columns": [...], "display": "row (…)", "truncated": true }`,
  `{ "type": "list", "display": "…", "truncated": true }`.

**Text.** Every JSON string, keys included, in every command writes control,
reordering, tag and invisible characters as JSON escapes (`\u001b`,
`\u202e`, `\u200d`, a surrogate pair `\udb40\udc41` above U+FFFF), so the
output's bytes are safe on a terminal and decode to the exact text. Text
fields meant for reading (`display`, `message`, `hint`, `description`,
`section`, a change's `old` and `new`) also show them as `\u{…}` escapes, as
text output does ([§14.6](#146-limits-and-safety)); a text `value`, a `file`
and `names` (and the keys of `values`) are exact, so a file or name reads
back as written.

**An open schema.** The published schema allows properties it doesn't list,
and its sets of codes, value types, display hints and `cause` kinds are open.
Clients must ignore fields they don't know, show a value of an unknown `type`
by its `display`, and treat an unknown `code` by its `severity`. A later
vinex may add fields and values under `"schema": 1`; removing or renaming a
field, or changing its type or meaning, needs `"schema": 2`. vinex's own
tests validate every output against a closed version of the schema.

### 14.4 Exit codes

| Code | Meaning |
|------|---------|
| 0 | Success. |
| 1 | The file has errors: any static error, or any top-level value, table cell or grid cell whose value is an error. Errors caught by `IFERROR` and similar are not errors. Output is still produced: `calc` still writes the results, so a file with only a static error (`x = IF(false, nosuch, 1)`) gets `# => 1` written and `calc` exits 1. A list holding an error at any depth (up to 256), as a value or in a cell, counts like a table holding an error cell, named by its path (`x[2]`, `l[2][2]`, `t[2].c[2]`), even though the list is a value, not an error (`IFERROR(x, 0)` is the list); a list another value holds too is looked through once, and each other value holding it is named once by the path to it (`y[1]` for `y = [x]`, `w` for `w = IF(true, x, 0)`), under the shallowest error the list holds. For `get`, `eval` and `set`, a requested value that is an error, or a table, row or list holding one; those cells and items are named in `affects:` ([§12.3](#123-message-format); at most 20 places on stderr; all of them in JSON `errors`, each with its `names` (in `vinex mcp` results, at most 1,000 errors and 1,000 `names` each, with `errors_omitted` and `names_omitted` counting the rest, [§15.4](#154-results)), and `ok` is `false`). `inputs`: any static error, or an input whose value is an error. `explain` and `query`: the value, table cell or table asked for is an error or holds one, as `get`. `add` and `delete` with `--force`: the edit made a value or cell an error. `fmt`: a static `parse`, `limit` or `fence-attribute` error, or formatted text over 50 MB (`limit`); nothing written. |
| 2 | Usage error, unreadable file, I/O error, or a resource limit exceeded ([§14.6](#146-limits-and-safety)). |
| 3 | `--check` found stale annotations or unformatted files. |

When several apply, 2 takes precedence over 1, and 1 over 3.
Illustrative snippets with deliberate errors belong in `vinex skip` blocks
([§14.5](#145-markdown-files)).

### 14.5 Markdown files

Every command accepts `.md` and `.markdown` files (in any case). Blocks are
found as CommonMark finds them: a fenced code block (backticks or tildes)
whose info string's first word is `vinex` is a vinex block. Only those blocks
are read or written; everything else is left byte-for-byte untouched. Code
inside other fences (a four-backtick block showing a ```` ```vinex ```` example),
HTML blocks, indented code and inline code is never a vinex block. A leading
byte order mark is skipped, as CommonMark renderers do, and kept on write.

- **Top level only.** A vinex fence inside a list item or a blockquote is not
  evaluated or written, and gets a `fence-container` warning (none for
  `skip`).
- **Indentation** follows CommonMark: a fence indented by *n* spaces (at most 3)
  removes up to *n* spaces from each content line, and `calc` writes back into
  the original bytes. When CommonMark expands a tab in that indentation into
  spaces, the content isn't the file's bytes: the block is evaluated with a
  `fence-indent` warning, but `calc` doesn't write into it and `set --write`
  refuses (exit 2). Columns and quoted lines in messages about such a block
  follow CommonMark's text, not the file's bytes. Blank lines never make a
  block unwritable.
- **Unclosed fences** run to the end of the document, as in CommonMark, with an
  `unclosed-fence` warning.
- **Each block is a syntactic unit.** A declaration, table or grid never
  continues into the next block: a bracket still open at the end of a block is
  a `parse` error there, and the next block starts afresh.

The fence attribute decides how a block is evaluated:

| Fence | Meaning |
|-------|---------|
| ` ```vinex ` | Part of the document's shared namespace (all such blocks behave as one file). |
| ` ```vinex isolated ` | Evaluated on its own, in a separate namespace. |
| ` ```vinex skip ` | Not evaluated: syntax highlighting only. For fragments and deliberate errors. |

Any other attribute (` ```vinex isolate `) is a `fence-attribute` error and the
block is not evaluated, so a typo can't silently turn a block off. So is a lone
carriage return on a ` ```vinex ` fence line: Markdown doesn't end the line
there, so the next line would join the info string and the block would vanish.
A first word that reads as `vinex` — in another case (` ```Vinex `), with
invisible characters or marks in it (`vinex` + U+200B), or a look-alike of it
(its UTS #39 skeleton after NFKC: `vіnex` with a Cyrillic `і`, `ｖｉｎｅｘ`,
`vınex`), or followed by punctuation or braced (` ```vinex,isolated `,
` ```{vinex} `) — is a vinex fence with an unknown attribute, the same error,
never prose. A reordering, line-structure or tag character on a vinex fence line is
the `parse` error of [§4.2](#42-comments-headings-and-descriptions), and the
block is not evaluated. Markdown prose outside vinex blocks is not checked
for these characters.

Locations in messages refer to lines in the `.md` file. This spec uses
`isolated` for complete examples and `skip` for fragments, so
`vinex check SPEC.md` should pass.

### 14.6 Limits and safety

- Evaluation has no access to the network, the clock or randomness. File
  access is limited to resolving `import` inside the **project root**: the
  directory of the file given on the command line, or the current directory
  when reading from stdin (`-`). For `vinex mcp`, the project root is its
  `--root` ([§15.1](#151-starting-the-server)), and paths outside it are
  refused ([§15.5](#155-files)).
- **Structural limits** are part of what a file means: they are fixed, measured
  on the input, and the same on every machine. Exceeding one gives a `limit`
  error:

  | Limit | Value | Exceeded |
  |-------|------:|----------|
  | File or stdin | 50 MB | static, at line 1 (**Size**, below) |
  | Nesting of brackets, calls and unary operators | 256 levels | static ([§4.5](#45-lines-and-continuation)) |
  | Rows in a table | 10,000,000 | static, at the first row beyond; the table holds no rows and is a `limit` error wherever it is read |
  | Items in a list, arguments in a call | 10,000,000 | static, at the first item beyond |
  | Cells in a grid range | 1,000,000 | the range is a `limit` error |
  | Characters in a text | 10,000,000 | static for a literal; otherwise the value is a `limit` error: a data cell, or text made by `&`, `CONCAT`, `TEXTJOIN`, `SUBSTITUTE`, `UPPER`, `LOWER`, `PROPER`, `TEXT`, from a value's display ([§11.2](#112-display-rules)) or as the canonical text of a number a character function reads ([§13.3](#133-text-functions)), found before the text is built (`TEXT(1e9999, "0")` is 10,000 digits, within the limit) |

  A message that shows a value (`XLOOKUP`'s "… not found") cuts its display
  after about 1,000 characters with `…`.
- **Resource limits** depend on the machine and the implementation, so they
  never change a result, only whether a command finishes. Running out of one
  stops the work on that file: `error[resource]` (exit 2,
  [§12.1](#121-codes)), nothing else from the file is printed and it is not
  written. With several files (`check`, `calc`), the others are still
  processed: the budget is per file, so the order of the arguments never
  matters, and neither does the order in which values are asked for.

  | Limit | Default | Flag |
  |-------|--------:|------|
  | Evaluation steps, per file (per call for `vinex mcp`) | 10,000,000,000 | `--max-steps N` |
  | Memory in use | 2G | `--max-memory SIZE` (`512M`, `4G`, `64K`, or bytes) |
  | Wall-clock time, for the whole command (for `vinex mcp`, per call) | none (`vinex mcp`: `30s`) | `--timeout DURATION` (`30s`, `500ms`, `2m`) |
  | Size of an MCP result's JSON | `4M` | `--max-output SIZE` (`vinex mcp` only) |

  A step is a node of an expression evaluated, a cell a column, range or table
  operator reads, or a value given to a built-in (`SUM` over 1,000 values
  takes 1,000 steps; `XLOOKUP` counts the keys it compares and the value it
  returns, so an early match is cheap), with one more for every 100 bytes
  (UTF-8) of a text a built-in is given (alone or in a list) or makes (`LEN` of a 1,000,000-character text takes about
  10,000), or a line or table cell `fmt` lays out (so `--max-steps`, `--timeout` and an MCP
  cancellation reach `fmt`, which evaluates nothing). The default is roughly 15 minutes of work: it stops
  runaway formulas, not real models; `--timeout` is the usual way to bound
  time. Once the time is up, every file not yet done fails. Memory is every byte vinex has
  allocated, reading and parsing included, checked at every step and while
  output is built: a value can be shown in more ways than fit (`v2 = [v1,
  v1]`, …, 40 levels deep holds 2^40 numbers), and its display or JSON then
  runs out of memory. A plain number is stored once however many times it is
  written. When the check for stale annotations of `get`, `eval -f`, `set` or
  `inputs` (which evaluates the whole file, but shows only the values that
  carry an annotation) runs out, the values asked for are
  still printed, with `warning[annotations-unchecked]: annotations not
  checked: …`.
- **Reading.** vinex reads regular files whose name ends in `.vx`, `.md` or
  `.markdown` (in any case; `.md` and `.markdown` are Markdown), and stdin
  (`-`). This applies to every file argument, including `eval -f`. Symlinks are
  followed for reading: the file they resolve to must itself be a regular file
  with one of those extensions, and its name decides `.vx` or Markdown. A hard
  link is the file itself, so a hard link named `.vx` to any file is read (and
  written in place, keeping both names). The
  type is checked before the file is opened (a FIFO or device named `x.vx` is
  never opened) and again on the open file. Anything else is refused with
  `error[path]` (exit 2) and nothing from it is printed:

  ```
  error[path]: vinex reads .vx and Markdown files; refusing `secrets.env`
  ```

  A file that is read but isn't UTF-8 text is not a `path` error: it is
  `error[parse]` (exit 1, [§4.1](#41-files)).

- **Writing** (`calc`, `set --write`, `add`, `delete`, `fmt`). vinex writes only files it may read,
  never `-` (stdin goes to stdout instead, [§14.1](#141-commands)). It refuses,
  with `error[path]` (exit 2) and before evaluating, even when nothing would
  change:
  - a symlink: `` refusing to write through the symlink `link.vx`; run vinex
    on its target `` (`calc --check` and the commands that only read follow
    it);
  - a file the current user may not write: `` `locked.vx` is read-only ``.

  Normally a write **replaces** the file, which never leaves it half-written:
  the new content goes to a new file in the same directory,
  `.<name>.vinex-<random>`, created exclusively and readable only by its
  owner; it is flushed to disk, given the original's permissions, group, ACL
  and extended attributes, and then takes the original's place (a rename on
  Unix, `ReplaceFileW` on Windows, which keeps the file's attributes and
  security); the directory is flushed where the system supports it. On
  Windows, a file another program holds open can't be replaced: vinex retries
  for about a second, then fails (exit 2), keeping the original and removing
  the new file. If Windows removed the original but couldn't give the new file
  its name, the new file is moved into place, or kept and named in the error.

  Replacing gives the file a new identity, so vinex writes **in place**
  instead (the new content prepared in full first, then written over the old)
  when the file has several hard links, belongs to another user, has a group,
  ACL or extended attributes the new file can't be given exactly (on Unix
  systems other than Linux and macOS, always), or when no new file can be
  created in the directory. An in-place write is not atomic: a crash or a full
  disk during it can leave the file incomplete. Either way, a file swapped for
  a symlink or another file while vinex works is refused and not written.
  So is a file whose content changed since vinex read it, checked just before
  writing (another program saved it): `` `model.vx` changed since vinex read
  it; nothing was written ``, exit 2. An edit saved in the instant between
  that check and the write is still lost.

  A write changes only the lines it edits: every other line keeps its bytes
  and its own line ending (LF or CRLF, even when the file mixes them). A new
  line takes the ending of the line before it (the version line: the first
  line's), or LF; a row added after a last line with no ending gives that
  line the first line's ending (or LF) and ends without one. A deleted row's
  line is removed with its ending. `calc` on an empty `.vx` file writes
  exactly `# vinex 0.1` and a newline.
- **Output.** Diagnostics, file paths, source lines, descriptions, headings,
  `# =>` annotations, table cells and displayed values never contain these
  characters raw: C0 controls except tab, DEL, C1 controls (U+0080–U+009F),
  the bidirectional controls that reorder text (U+202A–U+202E,
  U+2066–U+2069), the line and paragraph separators (U+2028, U+2029), tag
  characters (U+E0000–U+E007F) and the other invisible characters
  (`Default_Ignorable_Code_Point`: U+200B, U+FEFF, U+3164, …), except a zero
  width joiner or variation selector inside an emoji ([§4.4](#44-literals)).
  A source line under a diagnostic shows every one of them escaped, emoji
  joiners too, so the caret lines up. They are shown as
  `\u{1b}`-style escapes, and the caret under a source line lines up with
  the escaped text. A source line longer than 200 characters is shown as a
  200-character window around the caret, with `…` where text was left out.
  JSON text fields (`display`, `message`, `hint`, `description`, `section`,
  a change's `old` and `new`) show the same escapes; a JSON `value` keeps the
  exact text. In all JSON output these characters are written as JSON
  escapes (`\u001b`, `\u202e`, `\u200b`; [§14.3](#143-json-output)), never
  raw. The document `calc -` and `set - --write` print to stdout as text is
  the file's content and is not escaped.

  ```
  esc.vx:2:5: error[type]: cannot multiply text and number
   2 | x = "a\u{1b}[31mb" * 2
     |     ^^^^^^^^^^^^^^^^^^
  ```

- **Size.** A file or stdin larger than 50 MB (a fixed limit) is a `limit`
  error at line 1 (exit 1): it is not evaluated, nothing from it is printed and
  it is never written. A write that would make a file larger than that
  (`calc`, `set --write`, `add`, `delete`) is refused, and nothing is
  written: `` error[limit]: `m.vx` would be larger than 50 MB, the most vinex
  reads; nothing was written ``, exit 2. A document printed in place of the
  file (`calc -`, `set - --write`, `add -`, `delete -`) is refused alike, and
  nothing is printed. `fmt` (and `fmt -`) finds it out before laying out
  blocks and tables, and it is the file's own `limit` error, exit 1: `` `m.vx` formatted
  would be larger than 50 MB, the most vinex reads; nothing was written ``
  ([§14.7](#147-formatting)).
- Writing commands (`calc`, `set --write`, `add`, `delete`) change only the
  lines they target, and never realign: a table may be left with uneven
  padding, and renders as Markdown all the same. `vinex fmt` is the only
  command that lays out other lines ([§14.7](#147-formatting)).

### 14.7 Formatting

`vinex fmt` lays a `.vx` file, or each `vinex` and `vinex isolated` block of a Markdown
file, out canonically. It never changes what the file means and doesn't evaluate it.
It formats nothing in a file with a static `parse`, `limit` or `fence-attribute` error
(exit 1). In Markdown, prose, `skip` blocks and the blocks `calc` doesn't write
([§14.5](#145-markdown-files)) are left as they are. Each line keeps its line ending.

**Width** is display width: 2 for East Asian wide and fullwidth characters, 0 for
combining marks and other zero-width characters, 1 otherwise, as carets line up
([§12.3](#123-message-format)).

1. **Version line.** A `.vx` file without one gets `# vinex 0.1` as its first line,
   as `calc` adds it.
2. **Trailing spaces** and tabs are removed from every line.
3. **Built-in functions** are written in uppercase where they are called (`sum(x)` →
   `SUM(x)`, `prev(b)` → `PREV(b)`), in every formula: values, functions, column
   headers, cells and grids. Text, comments, `not`, and a name that isn't a call keep
   their case.
4. **`<>`**, the operator in a formula, is written `!=` (text, comments and text
   data cells keep it).
5. **Declarations.** The first line of a value declaration is its name, spaces, `= `
   and the rest of the line from its first non-space character (`x=1` → `x = 1`); with
   nothing after the `=` (a declaration that continues below), the line ends with
   ` =`.
6. **Blocks.** A block is a run of lines holding value declarations (all their lines,
   blank ones inside them included) and comment lines, ended by a blank line, a
   section heading or any other line (a table, grid, `fn`, `unit`, `rate` or `import`).
   In each block, every name is followed by spaces to the width of the widest, so the
   `=` line up; a name wider than 40 isn't padded and doesn't count. Every annotation
   (`# =>`, [§11.1](#111-annotations)) is on its declaration's last line, which may be
   a line the declaration continues on; that line's text before the annotation (its
   spaces and tabs at the end left out) is its **lead**. Each annotation starts two
   spaces after the widest lead in the block; an annotation whose lead is wider than
   80 starts two spaces after its lead and doesn't count for the block's width. An
   annotation on another line of a declaration (stale; `calc` removes it,
   [§11.1](#111-annotations)) is kept as written: not aligned, and its lead doesn't
   count.
7. **Tables.** Each row is written `| a | b |`: one space each side of each cell, the
   cell's text without its surrounding spaces and tabs, escapes kept (a data cell
   that is only `#` is written `"#"`, the same text: padded, `| #   |` would start a
   row comment, [§9.1](#91-syntax); a table with a computed cell that is only `#`
   keeps its layout, rules 2–4 aside, until `calc` rewrites that cell: quoted, it
   would no longer be stale where its column gives the text `#`), padded to the
   column's width — the widest of its header if no wider than 80, and of its cells
   no wider than 40; at least 3 — as the separator row aligns it: `---` and `:--` pad
   on the right, `--:` on the left, `:-:` on both sides (one more on the right when
   odd). A cell wider than the column isn't padded. A header wider than 80 sets the
   width of its own cell and of the separator below it only. The separator row is
   written with dashes to that width and its colons; cells it has beyond the
   header's are dropped (the table reads none of them). A table without one gets
   one, `---` in each column. A row with fewer cells than the header gets empty cells, and
   its closing pipe; a row comment follows the closing pipe after two spaces. The
   `table name` line keeps its text.
8. **Grids.** Cell lines keep their text; the annotations of each run of cell and
   comment lines with no blank line between start in one column, as in rule 6 (the
   same 80 limit).
9. Everything else is kept as written: comments, headings, blank lines, `fn`, `unit`,
   `rate` and `import` lines, the lines a declaration continues on (apart from the
   spaces before an annotation, rule 6), and the spacing inside every expression.

**Size.** Formatted text larger than 50 MB, the file limit
([§14.6](#146-limits-and-safety)), is a `limit` error and nothing is written; `fmt`
finds it out before laying out blocks and tables (rules 6–8). The limits of rules 6–8 bound what one line
or cell costs the others, but padding still grows a table by up to 80 columns a
cell, so a large table of short cells can pass 50 MB: 800,000 rows of
`| c123 | 42 | 3 |` (about 20 MB) under [§9.5](#95-name-resolution-inside-a-row)'s
63-wide `customer_total = …` header format to about 70 MB. Such a file stays valid
and is left as it is; `fmt --check` reports the same `limit` (exit 1).

**Meaning.** Before writing, `fmt` reads its text back: the same declarations, in the
same order, with the same names, expressions (built-in names compared in any case,
`<>` as `!=`), table columns and cells (a missing cell as an empty one), annotations,
descriptions and sections, and the same static diagnostics apart from `pragma` and
`short-row`. Diagnostics are compared by code, severity, the names they concern and
their line, each line of the original taken to where formatting moved it (the version
line and separator rows `fmt` inserts move the lines after them); not by column, which
alignment moves, nor by message or hint text, which may quote a line number
(`` `prіce` looks like `price` (line 1) ``). Otherwise it is an `internal` error and
nothing is written. A second `fmt` changes nothing.

So a formatted change can touch other lines of the same block: keep blocks short
where minimal diffs matter.

---

## 15. MCP server and agent integration

`vinex mcp --root <dir>` serves vinex's commands to agents as tools of the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP), over stdio.
Each tool runs one command and returns the JSON report that command prints
with `--json` ([§14.3](#143-json-output)).

### 15.1 Starting the server

```
vinex mcp --root <dir> [--max-steps N] [--max-memory SIZE] [--timeout DURATION]
          [--max-output SIZE]
```

`--root` names the **root**: the one directory whose files the tools may read
and write. It is resolved fully when the server starts. The server refuses to
start, exit 2, without `--root` (`error[usage]`), and with a root
(`error[path]`, with a hint) that:

- doesn't exist or isn't a directory;
- is a filesystem, drive or share root (`/`, `C:\`, `\\server\share\`);
- is the user's home directory (`HOME`; on Windows `USERPROFILE`) or holds it
  (`/Users`, `/home`, `C:\Users`);
- is the mount point of the file system holding the home directory, or holds
  it (macOS: `/System/Volumes/Data`, `/System/Volumes`, `/System`);
- under WSL, is a mounted Windows drive, holds one, or is its `Users`
  directory or a directory in it (`/mnt/c`, `/mnt/c/Users`,
  `/mnt/c/Users/alice`, wherever the drives are mounted).

Directories are compared by identity, not by spelling, so another path to a
refused directory is refused too. Everything else is served, other mount
points included (a devcontainer's `/workspaces/<repo>`,
`/mnt/c/Users/alice/projects/p`). A home directory that isn't a directory
(`HOME=/etc/hosts`, or one that doesn't exist) is refused too (`error[path]`):
the root can't be checked against it. The hint asks for an existing directory: a
service user without a home (`HOME=/nonexistent`) can set any directory. With no home directory known at all
(`HOME` unset or empty and none from the system), only the filesystem-root
rule applies, and the server says so on stderr.

```console
$ vinex mcp
error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write
  hint: vinex mcp --root /path/to/project
```

A refusal is always text on stderr, with `--json` too: stdout carries only
protocol messages. `--markdown` is a usage error. Once started, the server
writes one line to stderr, `vinex mcp: serving <root> (vinex <version>)`.
Windows paths are shown without the `\\?\` prefix.

When stdin closes, the server answers the calls it has received, for at most one
`--timeout` ([§15.6](#156-calls-cancellation-and-limits)), and exits 0:

```console
$ printf '%s\n' '<initialize request>' '<tools/call request>' | vinex mcp --root .
```

prints both responses. When stdout is closed, it exits 0 at its next
response, which can't be written.

### 15.2 Protocol

- **Transport:** stdio. One message per line: UTF-8 JSON ending in `\n` (a
  `\r` before it is ignored, blank lines are skipped). Messages vinex writes
  never contain a raw line break or control character. A last line without
  `\n` is read. A line longer than 1 MiB is not read; it gets an `Invalid
  Request` error without `id`.
- **Revisions:** `2026-07-28`, served per request: a request whose `_meta`
  has `io.modelcontextprotocol/protocolVersion` is served by that revision,
  whatever came before it. For clients that start with `initialize`,
  `2025-11-25` and `2025-06-18`: the server answers with the version asked
  for if it is one of these, else `2025-11-25`, and serves the requests
  without that `_meta` by it. Results under `2026-07-28` carry
  `"resultType": "complete"` and `{"name": "vinex", "version": <version>}`
  as `io.modelcontextprotocol/serverInfo` in `_meta`. vinex sends no
  requests and no notifications of its own.

Which revision serves a request, first matching row (*modern `_meta`*: `_meta`
has `io.modelcontextprotocol/protocolVersion`):

| Request | Served |
|---------|--------|
| modern `_meta` whose version isn't a text, or without an object `io.modelcontextprotocol/clientCapabilities` | `-32602` |
| modern `_meta` naming a revision other than `2026-07-28` | `-32022` |
| modern `_meta` `2026-07-28`: `initialize` or `ping` | `-32601` |
| modern `_meta` `2026-07-28`: any other method | by `2026-07-28` |
| `initialize` | negotiates the revision, as above |
| `ping` | `{}` |
| `server/discover` | `-32602` |
| `tools/list`, `tools/call`, after `initialize` | by the negotiated revision |
| `tools/list`, `tools/call`, before any `initialize` | `-32602` |

| Method | Revisions | Result |
|--------|-----------|--------|
| `server/discover` | 2026-07-28 | `supportedVersions` `["2026-07-28"]`, `capabilities` `{"tools": {}}`, `instructions` ([§15.7](#157-agent-instructions)), `ttlMs` `3600000`, `cacheScope` `"public"` |
| `initialize` | 2025-11-25, 2025-06-18 | `protocolVersion`, `capabilities` `{"tools": {"listChanged": false}}`, `serverInfo` `{"name": "vinex", "version": <version>}`, `instructions` |
| `notifications/initialized` | 2025 | none |
| `ping` | 2025 | `{}` |
| `tools/list` | all | the tools of [§15.3](#153-tools), in its order, in one page; under 2026-07-28 also `ttlMs` `3600000`, `cacheScope` `"public"` |
| `tools/call` | all | [§15.4](#154-results) |
| `notifications/cancelled` | all | none |

A message without an `id` is a notification. Only the two above have an
effect; any other, `tools/call` included, is ignored: never run, never
answered. A `tools/call` reusing the `id` of a call waiting or running is
ignored too, with a line on stderr; the earlier call is unaffected. A message without `method` that has `result` or `error` (a
response) is ignored. Ids are a text or an integer (written without a fraction or an
exponent: `1.0` and `-0` are not ids) and are compared with their type:
`"1"` is not `1`. **Protocol errors** are JSON-RPC errors; a notification
never gets a response. When the request's `id` can't be read or isn't a text
or an integer, the error has no `id`; in a session that negotiated
`2025-06-18`, whose errors must have one, such a line gets no response.
Everything about a call's content,
including arguments that don't match a tool's schema, is a tool result
([§15.4](#154-results)).

| Code | When |
|------|------|
| `-32700` | A line that isn't JSON: not UTF-8, malformed, a text with a lone surrogate (`"\ud800"`), or nested deeper than 128; or a line holding, anywhere, a number beyond binary64's range (`1e400`). No `id`. |
| `-32600` | Not a JSON object (batches aren't supported), `jsonrpc` not `"2.0"`, `method` not a text, an `id` that is neither a text nor an integer, a key repeated in any object, or a line over 1 MiB. |
| `-32601` | A method not in the table above, or not in the request's revision. |
| `-32602` | `params` not an object; `tools/call` without a text `name`, with a name that isn't a vinex tool, or with `arguments` that aren't an object (absent means `{}`); the revision rows above. |
| `-32022` | Modern `_meta` names a revision other than `2026-07-28`; `data` is `{"supported": ["2026-07-28"], "requested": …}`: the earlier revisions have no per-request version and are reached through `initialize`. |
| `-32603` | 16 calls are already waiting, or an internal error outside a tool. |

### 15.3 Tools

| Tool | Runs | Writes |
|------|------|--------|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never |
| `vinex_get` | `vinex get <file> <name>…` | never |
| `vinex_set` | `vinex set <file> <target>=<value>… [--rate "<C>=<rate>"]… [--get <get>]… [--write] [--force]`, in the order the object lists them | when `write` is true |
| `vinex_check` | `vinex check <file> [--overrides]` | never |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` is true |
| `vinex_inputs` | `vinex inputs <file>` | never |
| `vinex_explain` | `vinex explain <file> <name>` | never |
| `vinex_query` | `vinex query <file> <query>` | never |
| `vinex_add` | `vinex add <file> <table> <column>=<value>… [--force]`, in the order the object lists them | always |
| `vinex_delete` | `vinex delete <file> <rows> [--all] [--force]` | when a row matches |
| `vinex_fmt` | `vinex fmt <file> [--check]` | unless `check` is true |

Annotations: `vinex_eval`, `vinex_get`, `vinex_check`, `vinex_inputs`,
`vinex_explain` and `vinex_query` are `readOnlyHint: true`; `vinex_set`, `vinex_calc` and `vinex_fmt` are `destructiveHint:
true` (they replace text: `calc` rewrites and removes `# =>` results and
computed cells, `fmt` lays lines out again) and `idempotentHint: true`; `vinex_add` is
`destructiveHint: false` (it only adds a row) and `idempotentHint: false` (a
retry adds a second row); `vinex_delete` is `destructiveHint: true` and
`idempotentHint: false`; every tool is `openWorldHint:
false`. Each tool's `outputSchema` is the report envelope (`schema`, `ok`,
`errors`, `warnings`). Each `inputSchema` (JSON Schema 2020-12) is exactly
the following; property descriptions are not part of the contract.

`vinex_eval`:

```json
{
  "type": "object",
  "properties": {
    "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
    "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
  },
  "required": ["expr"],
  "additionalProperties": false
}
```

`vinex_get`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "names": {"type": "array", "items": {"type": "string"}, "minItems": 1,
              "description": "Values, cells or expressions: \"ltv\", \"customers[2].mrr\", \"ltv * 2\""}
  },
  "required": ["file", "names"],
  "additionalProperties": false
}
```

`vinex_set`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "assignments": {"type": "object", "additionalProperties": {"type": "string"},
                    "description": "Target → value, both text: {\"churn\": \"3%/month\", \"customers[2].seats\": \"14\"}"},
    "rates": {"type": "object", "additionalProperties": {"type": "string"},
              "description": "Currency → rate: {\"EUR\": \"1.10 USD\"}"},
    "get": {"type": "array", "items": {"type": "string"},
            "description": "Values or expressions to show after the change, with what they were"},
    "write": {"type": "boolean", "default": false, "description": "Save the change to the file"},
    "force": {"type": "boolean", "default": false, "description": "Allow overriding formulas and computed cells"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_check`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_calc`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list what would change"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_inputs`:

```json
{
  "type": "object",
  "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_explain`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "name": {"type": "string", "description": "A value or table cell: \"ltv\", \"customers[2].mrr\""}
  },
  "required": ["file", "name"],
  "additionalProperties": false
}
```

`vinex_query`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "query": {"type": "string", "description": "A table expression: \"customers where seats > 20 sort by mrr desc select plan, mrr\""}
  },
  "required": ["file", "query"],
  "additionalProperties": false
}
```

`vinex_add`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "table": {"type": "string", "description": "A table of the file: \"customers\""},
    "cells": {"type": "object", "additionalProperties": {"type": "string"}, "minProperties": 1,
              "description": "Column → value, both text: {\"plan\": \"startup\", \"seats\": \"5\"}; a computed column only as an override, \"= 600 USD/month\""},
    "force": {"type": "boolean", "default": false, "description": "Write even if the new row makes a value or cell an error"}
  },
  "required": ["file", "table", "cells"],
  "additionalProperties": false
}
```

`vinex_delete`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "rows": {"type": "string", "description": "A row by number or condition: \"customers[2]\", \"customers[plan == \\\"team\\\"]\""},
    "all": {"type": "boolean", "default": false, "description": "Delete every row the condition matches (otherwise it must match one)"},
    "force": {"type": "boolean", "default": false, "description": "Write even if deleting makes a value or cell an error"}
  },
  "required": ["file", "rows"],
  "additionalProperties": false
}
```

`vinex_fmt`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list the lines that would change"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

Values are text: a JSON number where a text is expected is refused, so no
value passes through binary floating point. `vinex_set`'s `assignments`
(target → value) and `rates` (currency → rate) are objects of text, applied in
the order written; with neither, the call is refused before the file is
read: `nothing to set: give assignments or rates`. `vinex_add`'s `cells`
(column → value) is an object of text like `assignments`; empty, it is
refused before the file is read: `` `cells` is empty ``.

### 15.4 Results

- `structuredContent` is the command's JSON report ([§14.3](#143-json-output)),
  the same as `vinex <command> … --json` prints for the same arguments, apart
  from long lists (below) and hints that name the MCP way to act:
  `call vinex_calc with {"file": "pricing.vx"}`, `restart vinex mcp with a
  higher --timeout`. `file` is the path as given.
- `content` is one `text` item holding the same JSON.
- `isError` is `true` exactly when `ok` is `false`: an error in a value asked
  for (exit 1 on the command line), or a request-level error (exit 2):
  `usage`, `path`, `limit`, `resource` or `internal` ([§12.1](#121-codes)).
- Arguments that don't match the schema (a missing, unknown or mistyped
  argument, an empty `names` or `cells`) are a `usage` error, `file` `null`, checked
  before any file is read.
- A report list longer than 1,000 items (`changes`, `errors`, `warnings`, a
  diagnostic's `names`, `vinex_explain`'s `reads`, `vinex_delete`'s
  `deleted`) keeps its first 1,000, and the object holding it gets
  `<list>_omitted`, the number left out, only when that is above 0. What a
  call asks for is never cut (values, `vinex_inputs`' `inputs`,
  `vinex_check`'s `overrides`, `vinex_explain`'s `value`, `vinex_query`'s
  `value` and `source.rows`, `vinex_add`'s `value`): one too large for `--max-output` is
  `error[resource]`; for `vinex_query`, with the hint `` the table is never
  cut; narrow the query with `select` and `limit` ``.
- `vinex_calc` with `check` and stale results, and `vinex_fmt` with `check`
  and lines to lay out (exit 3 on the command line), are not errors; their
  `changes` list them.

### 15.5 Files

- `file` is a path under the root, relative to it or absolute. Refused with
  `error[path]`: `-` (stdin carries the protocol); on Windows, UNC and device
  paths (`\\server\…`, `\\.\…`, `\\?\…`), `C:x.vx`, `\x.vx`, and any other
  `:`.
- The path is walked from the root one name at a time, each directory held
  open, and nothing outside the root is looked at. A path that leaves the
  root at any point is refused, even if it comes back: a `..` at the root
  (`../root/x.vx`), or an absolute path that doesn't start with the root, as
  `--root` gave it or resolved (on macOS, with `--root /tmp/r`, both
  `/tmp/r/x.vx` and `/private/tmp/r/x.vx`; another spelling, such as other
  letter case, is refused). The answer is
  `` `../x.vx` is outside the root `…` ``. Symlinks inside the root are
  followed: a relative target from the link's directory, an absolute one only
  when it starts with the root. A link that leads out is refused with
  `` `link.vx` resolves outside the root `…` `` (its target is not named).
  On Windows `..` is folded before the walk, as Windows does
  (`a.vx\..\b.vx` is `b.vx`). Elsewhere `..` is the parent of the directory
  reached, and a name followed by another, or by a trailing `/`, must be a
  directory: `x.vx/../y.vx` and `x.vx/` are "Not a directory", as for the CLI.
  So a path outside the root gets the same answer whether it exists or not,
  and whether it can be read or not: only a path inside the root is reported
  as missing or unreadable. The file is opened through the directory the walk
  holds, never through a link, and must be the file the walk found; if it was
  swapped meanwhile, `` `x.vx` changed while vinex was reading it ``. Then
  [§14.6](#146-limits-and-safety) applies as to a file argument.
- A hard link is the file itself ([§14.6](#146-limits-and-safety)): one inside
  the root to a file outside it is read.
- `file` in the report is the path as given.
- If the root was moved or replaced while the server runs, a call fails with
  `path`.
- A write (`vinex_set` with `write`, `vinex_calc`, `vinex_add`,
  `vinex_delete`, `vinex_fmt` without `check`) goes through the directory
  the walk holds. It is refused, with `path` and nothing written, when the
  path's last name is a symlink (`` refusing to write through the symlink
  `in/link.vx`; run vinex on its target ``), and when, just before writing,
  the path walked again no longer leads to the file read, by the same name in
  the same directory: `` `x.vx` was moved or replaced since vinex read it;
  nothing was written ``. A directory renamed inside the root in the instant
  between that check and the write can still redirect that one write.
- Results carry text from the file (descriptions, sections, quoted source
  lines). vinex escapes control characters
  ([§14.6](#146-limits-and-safety)) but doesn't judge prose: a client treats
  results as data.

### 15.6 Calls, cancellation and limits

- Calls run one at a time, in the order received; at most 16 wait.
  `initialize`, `ping`, `server/discover` and `tools/list` are answered while
  a call runs.
- The limits of [§14.6](#146-limits-and-safety) apply to each call: its steps
  and its time (`--timeout` defaults to `30s` for `vinex mcp`); memory is the
  server's in use. `--max-output SIZE` (default `4M`) bounds a result's JSON,
  found as the result is made, before it takes the memory the rest would
  need. Running out of one is `error[resource]` and nothing is written: a
  call that writes builds its result before writing. A call's own `usage` or
  `path` error, or a file that can't be read, is never cut. Only server flags
  set the limits; a request can't change them.
- `notifications/cancelled` for a waiting call removes it; for the running
  call, stops it at its next evaluation step. No response is sent for a
  cancelled call. It writes nothing, unless it had started writing: then the
  write completes, still without a response, so a client that cancelled a
  writing call reads the file to know whether it was written.
- `--timeout` and cancellation act between evaluation steps: a call blocked
  reading a file (a network share, a cloud file being downloaded) isn't
  interrupted.
- When stdin closes, the calls received are answered for at most one
  `--timeout` in total; then the server cancels the rest and exits 0, without
  waiting for a call blocked reading a file. A call received before stdin
  closed may therefore write after the client is gone; when stdout is
  closed, nothing more runs. A response the client hasn't read when the
  server exits may be cut short: a client reads stdout until it closes.

### 15.7 Agent instructions

`vinex agent-instructions` prints this snippet for `CLAUDE.md`, `AGENTS.md`,
system prompts and skill files (with `--json`, as `instructions`). It is also
the server's `instructions`.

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

### 15.8 Client configuration

Every configuration pins a version and names the root
(`npx -y @vinexhq/vinex@<version> mcp --root <dir>`). Applications started from a
desktop (Claude Desktop, Cursor, VS Code) don't inherit the shell's `PATH`:
give the vinex binary, and the root, as absolute paths, in the
application's user-level configuration (an absolute path from one machine
doesn't belong in a file committed to a project). The README lists
configurations for Claude Code, Claude Desktop, Cursor and VS Code.

---

## 16. Excel import and export

### 16.1 Overview

```console
$ vinex import budget.xlsx --readable
✓ 1,204 formulas converted; 1,198 match Excel's cached values
⚠ 6 differ beyond the 15th significant digit (Excel uses binary floating point)
⚠ 3 cells have no cached value and could not be verified
⚠ Sheet "Forecast" kept as grid: no table structure detected
⚠ TODAY() replaced by input `as_of = 2026-11-28` (workbook last saved)
✗ Not imported: 2 charts, 1 pivot table, VBA module "Macro1"
→ budget.vx
```

Import runs in two passes. Both are **verified** ([§16.4](#164-verification)).
`--report` writes the full report as JSON.

### 16.2 Faithful pass (default, deterministic)

The faithful pass reproduces Excel exactly. Every sheet becomes a grid and
every Excel Table becomes a `table … excel`, both in Excel mode
([§10.2](#102-excel-mode)), and **no units are inferred**.

| Excel | vinex |
|-------|-------|
| Excel Table (ListObject) | `table name excel`; calculated columns → computed columns; cells that differ from the column formula → per-row overrides; structured references (`Table1[@qty]`) → row-context names |
| Defined name for a single cell | top-level value |
| Any other sheet | `grid`, named by the mangling rule below |
| `Sheet2!B4` | `sheet2.B4` |
| Dates (serials with a date format) | dates |
| `=` in formulas | `==` |
| `-A1^2` | `(-A1)^2` (Excel binds unary minus tighter) |
| `2^3^2` | `(2^3)^2` (Excel's `^` is left-associative) |
| `A1%` (postfix percent operator) | `(A1 / 100)` |
| `TODAY()` / `NOW()` | `as_of` input set to the workbook's last-saved date (`dcterms:modified`), falling back to the import date, with a warning |
| `RAND()` and friends | cell left as an error + warning |
| Implicit intersection `@`, range union `(A1,B1)`, range intersection `A1:B2 B1:C2` | converted where the result is a single range; otherwise the cell is left as an error + warning |
| Cell comments and notes | `#` comment above the cell |
| Data validation lists | a comment listing the allowed values |
| Iterative calculation (circular references) | `cycle` error + warning (not supported in v0.1) |
| Charts, pivots, formatting, VBA, Power Query, external links | dropped and listed in the report |

**Sheet name mangling:** lowercase; characters outside identifier rules become
`_`; runs of `_` collapse; a leading digit gets an `s_` prefix; reserved words
get a `_` suffix; collisions get `_2`, `_3`, … in sheet order. Excel Table
names and Table column names (`Unit Price (USD)` → `unit_price_usd`) follow the
same rule; column collisions are numbered within their table. The report lists
every mapping.

### 16.3 Readable pass (`--readable`)

Optional, run after the faithful pass. Heuristics, optionally assisted by an
LLM, rewrite grids into idiomatic vinex:

1. Detect rectangular regions with a header row → `table`.
2. Detect label + value pairs (`A5: Churn`, `B5: 4%`) → `churn = 4%`.
3. Replace cell references with names (`=B7*C7` → `units * price`).
4. Detect consistent formulas down a column → computed column; exceptions →
   overrides.
5. Infer units from number formats (`$#,##0` → USD, `R$` → BRL, `0.0%` →
   percent).
6. Remove the `excel` marker from tables, and turn grid regions into strict
   tables and values, only when the strict rules give the same results.

After **every** rewrite the file is re-verified, and the rewrite is rolled back
if anything changes. A unit inference that causes a `unit-mismatch` (a subtotal
formatted as currency added to an unformatted input, say) is dropped for that
region with a warning. Making a file readable can never change a number.

### 16.4 Verification

Each converted formula is evaluated and compared with Excel's cached value:

- Numbers match when `|a − b| ≤ 1e-9 × max(|a|, |b|)` or `|a − b| ≤ 1e-12`
  (the absolute floor handles values near zero).
- Cached error values are compared by kind: `#DIV/0!` ↔ `div-zero`,
  `#N/A` ↔ `not-found`, `#REF!` ↔ `ref`, `#VALUE!` ↔ `type`,
  `#NAME?` ↔ `unknown-name`, `#NUM!` ↔ `domain`.
- Cells without a cached value (files written by tools that don't calculate)
  are counted as **unverified**, not as matches.
- A formula that doesn't match keeps its converted formula, is listed in the
  report, and gets a comment:
  - grid cell or top-level value: at the end of its line,
    `B2: = B1 * 1.1  # ⚠ import: Excel 110.5, vinex 110`
  - table cell: after the row, since cells can't carry comments
    ([§9.1](#91-syntax)), naming each mismatching column,
    `| … |  # ⚠ import: mrr Excel 348.5, vinex 348; arr Excel 4182, vinex 4176`

  `vinex import --strict` exits 1 if any cell doesn't match.

### 16.5 CSV import

`vinex import data.csv` creates a single `table`. Types and units are inferred
per column (`--units col=USD` overrides).

### 16.6 Export

`vinex export model.vx -o model.xlsx` writes:

| vinex | Excel |
|-------|-------|
| top-level values | a `Model` sheet (name, formula, value, description), each value cell given a defined name |
| tables | Excel Tables with calculated columns; overrides as plain cells |
| grids | sheets |
| `rate` lines | a `Rates` sheet with defined names |
| currency and percent | number formats |
| other units | dropped from the value, noted in the header (`distance (km)`); `to` becomes multiplication by the conversion factor |
| `fn` | `LAMBDA` defined names (Excel 365), or inlined at each use with `--no-lambda` |
| `where`, `sort by`, `select`, `limit` | `FILTER`, `SORTBY`, `CHOOSECOLS`, `TAKE` (Excel 365) |
| `PREV(col, k)` | an `INDEX` into the same column, `k` rows up |
| `x ?? d` | `IF(ISBLANK(x), d, x)` |
| exact rationals | binary floating point |

Excel defined names are case-insensitive and may not look like cell
references, so names that collide (`Revenue`, `revenue`) or are cell-shaped
(`Q1`) get a `_` suffix (`Q1_`). The export report lists every renamed name and
every loss. `export -o file.csv` requires a single table (or `--table name`).

---

## 17. Open questions

1. **Implementation language.** TypeScript (npm, easy MCP, runs in browsers)
   vs Rust (single fast binary, WASM for browsers). The spec is independent of
   the choice; a conformance test suite will define behaviour.
2. **`month` as 1/12 year.** Resolved: `month` stays 1/12 of a 365.2425-day
   year, convenient for SaaS maths (`USD/month`), and converting it to or from
   fixed-length time warns `convention` ([§8.3](#83-units), unit algebra 6).
3. **Display formats.** v0.1 has fixed display rules. Do annotations need
   per-value formats, probably reusing `TEXT` format codes?
4. **Inline values in Markdown prose** (e.g. `` `=ltv` `` rendered as
   `725 USD`): useful for reports, but writing into prose is risky.
5. **Iterative calculation** (circular references in financial models such as
   interest on average balance): add an explicit `iterate` construct?
6. **Dynamic arrays and `LAMBDA`** from modern Excel: map to lists and `fn`?
7. **Grouping**: `customers group by plan summarize total = SUM(mrr)`, or rely
   on `SUMIFS`?
8. **Temperatures** and other units with offsets need separate units for
   absolute values and differences. Deferred until there is demand.

---

## Appendix A: grammar

Informal EBNF. Whitespace and comments are skipped between tokens except
where noted; `NL` is a newline not inside `( [`. Contextual keywords are
matched as described in [§4.3](#43-identifiers-and-keywords).

```ebnf
file        = { line } ;
line        = [ decl ] [ comment ] NL | heading NL ;
heading     = "##" { any } ;
decl        = value_decl | fn_decl | unit_decl | rate_decl
            | import_decl | table_decl | grid_decl ;

value_decl  = IDENT "=" expr ;
fn_decl     = "fn" IDENT "(" [ IDENT { "," IDENT } ] ")" "=" expr ;
unit_decl   = "unit" UNIT_NAME [ "(" UNIT_NAME ")" ] [ "=" quantity ] ;
(* the parenthesised name is the unit's plural *)
rate_decl   = "rate" CURRENCY "=" quantity ;
import_decl = "import" STRING "as" IDENT ;

table_decl  = "table" IDENT [ "excel" ] NL header_row [ sep_row ] { data_row } ;
(* every row starts with "|" at column 0; the closing "|" of a row is optional *)
header_row  = "|" header_cell { "|" header_cell } [ "|" [ comment ] ] NL ;
header_cell = IDENT [ ":" ( type_name | unit_expr | percent_unit ) ] [ "=" expr ] ;
type_name   = "number" | "text" | "date" | "bool" ;
sep_row     = "|" sep_cell { "|" sep_cell } [ "|" [ comment ] ] NL ;
sep_cell    = [ ":" ] "-" { "-" } [ ":" ] ;
data_row    = "|" cell { "|" cell } [ "|" [ comment ] ] NL ;  (* cell count: §9.1 *)
cell        = [ "=" expr | data_literal | bare_text ] ;   (* '#' is literal *)

grid_decl   = "grid" IDENT NL { INDENT CELL_REF ":" grid_value [ comment ] NL } ;
grid_value  = "=" grid_expr | data_literal | bare_text ;
(* grid_expr is expr with CELL_REF and CELL_RANGE also allowed as primaries;
   CELL_RANGE is CELL_REF ":" CELL_REF, COLUMN ":" COLUMN (A:C) or ROW ":" ROW (1:3);
   CELL_REF is a column of 1-3 letters up to XFD and a row up to 1,048,576 *)

expr        = table_expr ;
table_expr  = or_expr { "where" or_expr
                      | "sort" "by" sort_key { "," sort_key }
                      | "select" IDENT { "," IDENT }
                      | "limit" or_expr } ;
sort_key    = IDENT [ "asc" | "desc" ] ;
or_expr     = and_expr { "or" and_expr } ;
and_expr    = not_expr { "and" not_expr } ;
not_expr    = "not" not_expr | compare ;
compare     = concat [ ( "==" | "!=" | "<>" | "<" | "<=" | ">" | ">=" ) concat ] ;
concat      = convert { "&" convert } ;
convert     = additive [ "to" ( unit_expr | percent_unit ) ] ;
additive    = term { ( "+" | "-" ) term } ;
term        = unary { ( "*" | "/" ) unary } ;
unary       = ( "-" | "+" ) unary | power ;
power       = coalesce [ "^" unary ] ;
coalesce    = postfix { "??" [ "-" | "+" ] postfix } ;
postfix     = primary { "." IDENT [ ":" IDENT ]
                      | "[" expr "]" | "(" [ args ] ")" } ;
args        = expr { "," expr } ;   (* in args, "," ends a sort/select list: §9.6 *)
primary     = literal | IDENT | "$" IDENT | "@" IDENT
            | "(" expr ")" | "[" [ args ] "]" ;

literal     = quantity | percent | STRING | DATE | "true" | "false" | "blank" ;
data_literal = literal | GROUPED_NUMBER [ " " unit_expr ] ;  (* 1,204 USD *)
quantity    = NUMBER [ " " unit_expr ] ;          (* no space inside unit_expr *)
percent     = NUMBER ( "%" | "‰" ) [ "/" unit_expr ] ;
percent_unit = ( "%" | "‰" ) [ "/" unit_expr ] ;
unit_expr   = unit_factor { ( "*" | "/" ) unit_factor } ;
unit_factor = UNIT_NAME [ "^" [ "-" ] INTEGER ] ;
```

Nesting of `( [`, calls, indexes, unary operators and `^` exponents is at
most 256 deep ([§4.5](#45-lines-and-continuation)).

Outside grids, cell-shaped names lex as `IDENT`. A member access is a grid
cell (`forecast.B2`) or range (`forecast.B1:B12`) when the left side is a grid
and the names are cell-shaped; the `":" IDENT` form is valid only then. This is
checked after parsing.

---

## Appendix B: complete example

```vinex isolated
# vinex 0.1
# SaaS plan — FY2027
# Reviewed by finance on 2026-12-01.

rate EUR = 1.08 USD

as_of = 2026-12-07

## Assumptions

price       = 29 USD/month
churn       = 4%/month
cac         = 180 USD
annual_disc = 15%
tax         = 8.5%

## Unit economics

ltv          = price / churn                          # => 725 USD
payback      = cac / price                            # => 6.2069 months
ltv_cac      = ltv / cac                              # => 4.0278
annual_price = price * 12 months * (1 - annual_disc)  # => 295.80 USD

fn with_tax(amount) = amount * (1 + tax)

## Customers

table customers
| plan | seats | seat_price: USD/month | since: date | mrr = seats * seat_price | arr: USD = mrr * 12 months |
| ---- | ----: | --------------------: | ----------- | -----------------------: | -------------------------: |
| pro  |    12 |                    29 | 2026-01-15  |            348 USD/month |                  4,176 USD |
| team |    40 |                  23.2 | 2026-03-01  |            928 USD/month |                 11,136 USD |
| ent  |   200 |                    18 | 2026-06-10  |         = 3000 USD/month |                 36,000 USD |  # negotiated

total_mrr  = SUM(customers.mrr)                  # => 4,276 USD/month
total_arr  = SUM(customers.arr)                  # => 51,312 USD
arr_eur    = total_arr to EUR                    # => 47,511.11 EUR
billed     = with_tax(total_mrr)                 # => 4,639.46 USD/month
enterprise = customers[plan == "ent"].seats      # => 200
oldest     = MIN(customers.since)                # => 2026-01-15
tenure     = as_of - oldest                      # => 326 days
largest    = customers sort by mrr desc limit 1  # => table (1 row)
```
