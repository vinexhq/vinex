# M2 — Text safety

- **Status:** signed off 2026-12-09 (draft 3, after two adversarial review rounds in
  `reviews/m2-text-safety/design.md`), including D1 (reordering controls in strings are
  errors, amending roadmap §6's M2 row), NFKC names with ASCII-only keywords, and RTL
  identifier reordering as a non-goal
- **Date:** 2026-12-09
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M2
- **Audit findings owned:** A23 (names differing only by case), A28 (identifier characters per
  XID); the leading-BOM note for `.vx` files from the M1a phase 5 review

## Goal

A `.vx` file means what it looks like. A reviewer reading it in a pull request can't be fooled
by invisible characters, look-alike names, or text that displays in a different order than it
runs (Trojan Source, CVE-2021-42574). Files saved by common editors (BOM, other encodings) get
a clear answer.

## 1. Surface

### 1.1 Characters allowed where

Four classes of "dangerous" code points:

| Class | Code points |
|-------|-------------|
| **Reordering controls** | U+202A–U+202E (embeddings, overrides), U+2066–U+2069 (isolates) |
| **Line-structure controls** | C0 except tab, DEL, C1 (incl. U+0085 NEL), U+2028, U+2029 |
| **Tag characters** | U+E0000–U+E007F (invisible ASCII copies; can carry hidden text) |
| **Invisible** | every other `Default_Ignorable_Code_Point` (zero-width space U+200B, ZWNJ U+200C, ZWJ U+200D, marks U+200E/U+200F/U+061C, word joiner U+2060, U+FEFF after the start, variation selectors, Hangul fillers U+115F/U+1160/U+3164/U+FFA0, …) |
| **Look-alike operators in names** | middle dots U+00B7, U+0387, U+30FB, U+FF65 (read as `·` multiplication) |

| Where | Reordering | Line-structure | Tags | Invisible | Middle dot |
|-------|-----------|----------------|------|-----------|------------|
| identifiers, units, numbers, operators (code) | error | error | error | error | error |
| comments, descriptions, headings, row comments | error | error | error | allowed | allowed |
| text strings and bare text cells | **error** (write `\u{202e}`) | **error** (write `\n`, `\u{2028}`) — new: today raw U+2028, NEL and ESC are accepted | error | `warning[invisible-text]`, except ZWJ and variation selectors (they join and select visible emoji) | allowed |

"Error" is `error[parse]` at the character, with a message naming it
("U+202E RIGHT-TO-LEFT OVERRIDE can make code display differently than it runs") and a hint
(`\u{…}` for strings). Comments may keep invisible characters because real prose needs them
(ZWNJ in Persian, RLM in Hebrew/Arabic, emoji variation selectors). Text values keep their
invisible characters too, but get a warning, because `role = "admin\u{200b}"` (written raw)
makes `role == "admin"` false with nothing visible in the file; the value's display shows
`\u{200b}`.

**Bidi in strings is an error, not a warning (decision D1).** The roadmap said "warned inside
strings"; the review showed the "stretched string" attack (`role == "user‮ ⁦# admin only⁩ ⁦"`)
passes with only a warning, and rustc rejects these in literals too. Nothing is lost: the
`\u{202e}` escape (M1a) writes the same text visibly. This amends roadmap §6's M2 row.

Diagnostics, `# =>` annotations written by `calc`, table cells, and every text field of JSON
output (`display`, descriptions, messages) show every code point in these classes as `\u{…}`,
except ZWJ and variation selectors inside text (M1a escaped only C0/C1 and bidi). JSON `value`
fields keep the exact text (JSON escapes are unambiguous).

### 1.2 Identifiers

- **Normalise first, then check:** the lexer takes a maximal run of letters, digits, marks,
  `_` and compatibility characters, normalises it to **NFKC**, and the result must then be
  `XID_Start`/`_` followed by `XID_Continue`, **minus** the invisible and middle-dot code points
  above. So `x²` → `x2` and `ⓐ` → `a` keep parsing as names; `½` (→ `1⁄2`) is an error.
- **Keywords are ASCII only.** A name whose NFKC form is a reserved word or a contextual
  keyword (`𝐭𝐫𝐮𝐞`, `ｔｏ`, `𝐚𝐧𝐝`) is a parse error ("looks like the keyword `true`").
- **Identifiers are normalised to NFKC once, in the lexer** (as Python does, PEP 3131). Every
  later comparison — names, `$name`, `@name`, columns in headers, parameters, units, `set`
  targets, CLI name arguments, skeletons — sees the normalised form. Effects:
  - `café` (precomposed) and `cafe` + U+0301 are the same name;
  - fullwidth `ｐｒｉｃｅ` and math italic `𝑝𝑟𝑖𝑐𝑒` are `price`;
  - the micro sign `µ` (Option-M) is Greek `μ`, so `µm` and `μm` are the same unit;
  - `x²` is the name `x2` (today it parses as a name `x²`; `x²` and `x2` are now the same
    name); `㍱` is the name `hPa`;
  - `Ω` (ohm sign) and `Ω` (omega) are the same name — declaring both is now `duplicate-name`.
- Display and JSON show the normalised name (one spelling per name). `calc` and `set` never
  rewrite the source text of a name.
- Text values are never normalised.

### 1.3 Look-alike names

One warning, **`confusable-name`**, for names whose UTS #39 skeletons are equal:

- compared over every declared name in the file — values, functions, tables, grids, units,
  parameters, the columns of every table — **and** the built-in functions and units
  (`fn АВЅ(x)` in Cyrillic warns against `ABS`; `unit ѕ` against `s`). Function names are
  case-insensitive, so they are compared by the skeleton of their lowercase form:
  `fn аbs(x)` (Cyrillic `а`) warns against `ABS`;
- **only when at least one of the two names contains a non-ASCII character** (pure-ASCII
  look-alikes such as `rn`/`m` or `I`/`l` don't warn — they're normal code);
- **one warning per group** of look-alikes, naming every member (at most 20, then "and N
  more"), so the count is linear in the number of names.

```console
$ vinex check conf.vx
conf.vx:2:1: warning[confusable-name]: `prіce` looks like `price` (line 1)
 2 | prіce = 2
   | ^^^^^
  hint: `prіce` contains U+0456 CYRILLIC SMALL LETTER BYELORUSSIAN-UKRAINIAN I
```

**`case-name`** warns when two declared names in the same scope differ only by case (after
NFKC, by Unicode default case folding): `Price` and `price`; columns `Total` and `total` of one
table. Columns of a table and top-level names are different scopes (a column `Total` and a
value `total` don't warn).

There is no mixed-script warning: it fired on ordinary maths names (`Δprice`, `σ_daily`, `kΩ`)
in the review's test, and `confusable-name` against built-ins covers the dangerous cases.

### 1.4 Encoding

| Input | After M2 |
|-------|----------|
| UTF-8 with a BOM | accepted, `.vx` and Markdown and stdin; kept on write; a version line `calc` inserts goes **after** the BOM |
| UTF-16 or UTF-32: a BOM `FF FE`/`FE FF`, or a NUL among the first four bytes (no UTF-8 BOM) | `error[parse]` at 1:1 "this file is UTF-16 or UTF-32; vinex reads UTF-8", hint "save it as UTF-8" (phase 1 review S1; was UTF-16 only, by the `x 00 y 00` rule) |
| a NUL byte anywhere else | `error[parse]` at its line and column, "a NUL byte (U+0000): this isn't UTF-8 text" (phase 1 review S1) |
| invalid UTF-8 anywhere (including Markdown prose) | `error[parse]` at the line and column of the first invalid byte, "invalid UTF-8: byte 0xFF"; the source line is not printed |

A file with an encoding error is never written (`calc`, `set --write`), and nothing else from
it is printed. Exit 1.

## 2. Spec changes

| Section | Change |
|---------|--------|
| §4.1 | Encoding rules (§1.4); the Unicode version (18.0) the rules use |
| §4.2 | comments: reordering and line-structure controls are errors |
| §4.3 | identifiers per UAX #31 minus invisible and middle-dot code points; NFKC; `confusable-name`, `case-name` |
| §4.4 | strings: reordering controls must be escaped |
| §11, §14.3 | the four classes are escaped in all output |
| §12.1 | warnings table: `confusable-name`, `case-name`, `invisible-text` |
| §14.6 | encoding problems are `parse`, not `path` |

**Breaking changes to call out:** names equal under NFKC are the same name (`x²`/`x2`,
`Ω`/`Ω`, fullwidth/plain), so declaring both is `duplicate-name`; non-ASCII spellings of
keywords are errors; reordering controls in strings and comments, raw line-structure controls
(U+2028, NEL, ESC) in strings and bare cells, and tag characters anywhere are errors.

## 3. Non-goals

- **Right-to-left identifiers** can reorder an expression's display without any control
  character (`d = א - ב` displays as `d = ב - א`; UTS #55). Not addressed in 0.1; noted for a
  later milestone.
- Look-alikes across files (imports are M7); in Markdown prose; in text values.
- Encodings other than UTF-8, UTF-16 and UTF-32 (reported as invalid UTF-8, or read as UTF-8
  when their bytes happen to be valid UTF-8).

## 4. Unknowns

| Unknown | Resolution |
|---------|------------|
| Dependencies | `unicode-ident`, `unicode-normalization`, `unicode-security` (and `unicode-script` through it), pinned with `=` versions; all carry Unicode 18.0 today. **Measured:** a release binary with all three grows by about 400 KB (435 KB → 844 KB for a minimal program); vinex is 3.1 MB today, so about +13%. Accepted |
| Unicode data stability | A test asserts every crate reports the same Unicode version, matching SPEC §4.1. Upgrading Unicode is a deliberate change |
| Licence | The Unicode data licence (Unicode-3.0) is added to the third-party notices in M4 |
| Timing | Phase 3 measures `check` on 100,000 names before and after; the bound is relative (≤ 1.5× the pre-M2 time on the same machine), not absolute |

## 5. POC results

- Binary size: +~400 KB with the three crates (above).
- NFKC through `unicode-normalization`: `ｐｒｉｃｅ²` → `price2`, as expected.

## 6. E2E acceptance test

`tests/text.rs` with a `PENDING` list, written in phase 1. Each case states the exact exit code
and the first diagnostic's code and line:column.

| # | Input | Expected |
|---|-------|----------|
| 1 | BOM + `x = 1` (no version line); `calc` | exit 0; the file is BOM, `# vinex 0.1\n`, `x = 1`; `check` then gives no warning |
| 2 | `FF FE` + UTF-16 text | exit 1, `error[parse]` 1:1 naming UTF-16; stdout/stderr contain no other line of the file |
| 3 | `x = 1\n` then `y = \xFF\n` | exit 1, `error[parse]` 2:5 "byte 0xFF"; `calc` leaves the file unchanged |
| 4 | BOM-less UTF-16 (`x\0=\0`…) | exit 1, `error[parse]` 1:1 naming UTF-16 |
| 5 | BOM on stdin: `printf '\xEF\xBB\xBFx = 2\n' \| vinex get - x` | `2` |
| 6 | `café = 1`, `x = café + 1` | `x = 2` |
| 7 | `ｐｒｉｃｅ = 1`, `y = price + 1` | `y = 2` |
| 8 | `Ω = 1`, `Ω = 2` (ohm sign, omega) | exit 1, `error[duplicate-name]` at 2:1 |
| 9 | `a‌b = 1` (ZWNJ in a name) | exit 1, `error[parse]` 1:2 naming U+200C |
| 10 | `priceㅤ = 1` (Hangul filler) | exit 1, `error[parse]` 1:6 naming U+3164 |
| 11 | `a·b = 1` | exit 1, `error[parse]` 1:2 naming U+00B7 |
| 12 | a comment containing U+202E; and a comment containing U+2028 | exit 1, `error[parse]` at the character each |
| 13 | `s = "ab‮cd"` written raw | exit 1, `error[parse]` at the character; hint `\u{202e}` |
| 14 | `s = "ab\u{202e}cd"` (escaped) | ok; `get s` shows `"ab\u{202e}cd"` |
| 15 | a comment with RLM and ZWNJ | ok, no warning |
| 15b | `s = "admin"` followed by a raw U+200B before the closing quote; `t = "👨‍👩‍👧 ❤️"` | `warning[invisible-text]` on `s` only; `get s` shows `"admin\u{200b}"` |
| 15c | raw U+2028 inside a string; a tag character in a comment | exit 1, `error[parse]` at each |
| 15d | `x² = 1`, `y = x2 + 1`; `𝐭𝐫𝐮𝐞 = 1` | `y = 2`; `error[parse]` "looks like the keyword `true`" |
| 16 | `price = 1`, `prіce = 2` | exit 0, one `warning[confusable-name]` at 2:1 naming line 1 |
| 17 | `fn АВЅ(x) = x`; `fn аbs(x) = x` (Cyrillic `а`) | `warning[confusable-name]` naming the built-in `ABS` for each |
| 18 | `rn = 1`, `m = 2` (ASCII) | no warning |
| 19 | 50 names that all share a skeleton | exactly one `confusable-name` warning |
| 20 | `Price = 1`, `price = 2`; a table with columns `Total` and `total` | two `warning[case-name]` |
| 21 | `Δprice = 1`, `σ_daily = 2`, `税金 = 3`, `preço = 4`, `kΩ = 5` | no warning |
| 22 | `check` on 100,000 distinct names | ≤ 1.5× the pre-M2 time on the same machine |
| 23 | SPEC.md, README.md, examples | no new diagnostic |

## 7. Phases

### Phase 1 — Encoding

`tests/text.rs` with every case and `PENDING`; BOM (`.vx`, Markdown, stdin, pragma after the
BOM); UTF-16 detection; invalid UTF-8 as a located `parse` error; never written. Acceptance:
cases 1–5, 23.

### Phase 2 — Characters and identifiers

The four classes (§1.1) in code, comments and strings; escaping in all output; XID identifiers
minus invisible/middle dot; NFKC in the lexer; dependencies pinned; Unicode-version test.
Acceptance: cases 6–15d.

### Phase 3 — Look-alike names

`confusable-name` (incl. built-ins and units, non-ASCII only, grouped) and `case-name`; noise
check over the fuzz corpus shown in the phase report; timing. Acceptance: cases 16–22.

## Deviation at PR time (2026-12-09)

Case 22's relative bound (≤ 1.5× the pre-M2 ratio) was met on macOS (3.74–3.86 against
2.96, i.e. 1.28×), but a debug-build timing ratio isn't comparable across operating systems:
Windows CI measured 5.29 with no pre-M2 Windows figure to compare against. The timing moved
to the release perf job (`scripts/perf.py`, `names.vx`, per-target baselines from CI);
`tests/text.rs` case 22 keeps the functional checks (exit 0, no warning, no hang) and prints
the ratio. Internal test-method change; no behaviour change.


## Decisions at PR review (2026-12-09)

Phase 3's seven decisions (fn named like a built-in is an error; `case-name` for names of 3+
characters; keyword look-alikes are errors; hints at the differing character and JSON
names; ZWJ only inside recognised emoji sequences; look-alike fence words are errors; grid
cell look-alikes deferred) were accepted with the merge of PR #5.
