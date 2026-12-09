# M2 — Text safety

- **Status:** draft 1 — awaiting adversarial design review and human sign-off
- **Date:** 2026-12-09
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M2
- **Audit findings owned:** A23 (names differing only by case), A28 (identifier characters per
  XID); the M1a phase 5 review's leading-BOM note for `.vx` files

## Goal

A `.vx` file means what it looks like. A reviewer reading a file in a pull request can't be
fooled by invisible characters, look-alike names or text that renders in a different order
than it is evaluated (Trojan Source, CVE-2021-42574), and files saved by common editors
(with a BOM, or in another encoding) get a clear answer instead of a confusing parse error.

## 1. Surface

### 1.1 Encoding

| Input | Today | After M2 |
|-------|-------|----------|
| UTF-8 with a BOM (`EF BB BF`) | `error[parse]: unexpected character` + pragma warning | accepted; the BOM is kept on write; the pragma check looks past it |
| UTF-16 (BOM `FF FE` / `FE FF`) | `error[path]: … invalid utf-8 sequence …` | `error[parse]` at 1:1: "this file is UTF-16; vinex reads UTF-8", hint "save it as UTF-8", exit 1 |
| invalid UTF-8 anywhere | `error[path]: … invalid utf-8 sequence …` | `error[parse]` at the line and column of the first invalid byte: "invalid UTF-8 (byte `0xFF`)", exit 1; nothing else from the file is shown |
| NUL and other C0 controls outside strings | `error[parse]` (escaped) | unchanged |

Markdown files already handle a BOM (M1a phase 5).

### 1.2 Identifiers

- Identifier characters follow Unicode `XID_Start` / `XID_Continue` (UAX #31), with `_`
  allowed at the start. Today's rule (`is_alphabetic`/`is_alphanumeric`) accepts and rejects
  slightly different sets (audit A28).
- **Identifiers are compared in Unicode NFC.** `café` typed with a precomposed `é` and with
  `e` + combining acute are the same name. Today the second is a parse error. Display keeps
  the spelling written at the declaration.

```vinex skip
café = 1
x = café + 1      # the same name: x = 2   (here ́ stands for the combining accent)
```

### 1.3 Bidirectional controls (Trojan Source)

The **embedding, override and isolate** controls (U+202A–U+202E, U+2066–U+2069) reorder how
text is shown:

| Where | After M2 |
|-------|----------|
| code, identifiers | `error[parse]` "a bidirectional control can make code display differently than it runs", already a parse error today (unexpected character) — message improved |
| comments (including descriptions and `# =>` annotations) | `error[parse]`, same message. Today they're **silently accepted**, which is exactly how Trojan Source hides code |
| text strings and bare text cells | `warning[bidi-text]` once per string; the value is kept |

The **marks** U+200E (LRM), U+200F (RLM) and U+061C (ALM) don't reorder runs; they are allowed
in comments and text, and are parse errors in code (they aren't identifier characters).

Diagnostics already show every one of these as `\u{…}` (M1a).

### 1.4 Look-alike names

| Warning | When | Example |
|---------|------|---------|
| `confusable-name` | two declared names (values, functions, tables, grids, columns of one table, parameters of one function) have the same UTS #39 skeleton but differ | `price` and `prіce` (Cyrillic `і`) — names both lines |
| `case-name` | two declared names in one namespace differ only by case | `Price` and `price` |
| `mixed-script-name` | one identifier mixes scripts beyond UTS #39 "Highly Restrictive" (e.g. Latin + Cyrillic; Han + Hiragana + Katakana is fine) | `prіce` alone, even with no `price` declared |

```console
$ vinex check conf.vx
conf.vx:2:1: warning[confusable-name]: `prіce` looks like `price` (line 1)
 2 | prіce = 2
   | ^^^^^
  hint: `prіce` contains U+0456 CYRILLIC SMALL LETTER BYELORUSSIAN-UKRAINIAN I
conf.vx:2:1: warning[mixed-script-name]: `prіce` mixes Latin and Cyrillic letters
```

All three are warnings: they don't change any value, and `check` still exits 0 when there's
nothing else wrong. One warning per pair (confusable, case) or per name (mixed script).

**Noise check (done at design time, per the M1b retrospective):** SPEC.md, README.md and
`examples/` declare no non-ASCII names and no two names differing only by case, so none of
the three warnings fires on them. Phase 3 re-runs this over the fuzz corpus and shows the hit
list in the phase report.

## 2. Spec changes

| Section | Change |
|---------|--------|
| §4.1 | UTF-8, optional BOM (kept on write); UTF-16 and invalid UTF-8 are `parse` errors with location |
| §4.2 | bidi embedding/override/isolate controls are not allowed in comments |
| §4.3 | identifiers per UAX #31 XID; compared in NFC; `case-name`, `confusable-name`, `mixed-script-name` warnings |
| §4.4 | bidi controls in text give `bidi-text` |
| §12.1 | warnings table: `case-name`, `confusable-name`, `mixed-script-name`, `bidi-text` |
| §14.6 | `path` is no longer used for encoding problems |

## 3. Non-goals

- Confusable checks across files (imports are M7) or against built-in function names.
- Normalising text values (strings keep their exact code points; only identifiers use NFC).
- Other encodings (Latin-1, Windows-1252): reported as invalid UTF-8.

## 4. Unknowns

| Unknown | Resolution |
|---------|------------|
| Dependencies | `unicode-ident` (XID; already compiled for `clap`'s derive macro, so no new download, though it becomes a runtime dependency), `unicode-normalization` (NFC), `unicode-security` (UTS #39 skeletons and mixed-script; also what rustc uses for the same lints). Measured binary-size cost recorded in phase 1. If `unicode-security` turns out heavy, POC: generate the skeleton table from `confusables.txt` at build time |
| Cost of skeletons on large files | Phase 3 times `check` on 100,000 distinct names; skeletons computed once per declared name, compared through a hash map |
| Lowercasing for `case-name` with non-ASCII | Use Unicode default case folding (`to_lowercase`), recorded in SPEC |

## 5. POC results

Pending — phase 1 (dependency size) and phase 3 (timings).

## 6. E2E acceptance test

`tests/text.rs` with a `PENDING` list, written in phase 1.

| # | Input | Expected |
|---|-------|----------|
| 1 | `.vx` starting with a UTF-8 BOM, with `# vinex 0.1` and `x = 1` | `check` ok, no warning; `calc` keeps the BOM |
| 2 | file starting `FF FE` | exit 1, `error[parse]` at 1:1 naming UTF-16, nothing else printed |
| 3 | `x = 1` then a line with byte `0xFF` at column 5 | exit 1, `error[parse]` at 2:5, the byte shown as `0xFF` |
| 4 | `café = 1` (NFC) and `x = café + 1` (NFD) | `x = 2` |
| 5 | identifiers starting with a digit-like non-XID char, and with `·` (XID_Continue) | parse error / accepted, per UAX #31 |
| 6 | a comment containing U+202E | exit 1, `error[parse]` with the bidi message |
| 7 | `x = 1 ‮+ 2` | exit 1, `error[parse]` with the bidi message |
| 8 | `s = "ab‮cd"` | `warning[bidi-text]`, `s` keeps its value |
| 9 | an RLM in a comment | ok, no warning |
| 10 | `price = 1`, `prіce = 2` | `confusable-name` naming lines 1 and 2, `mixed-script-name` for `prіce`, exit 0 |
| 11 | `Price = 1`, `price = 2` | `case-name` naming both lines |
| 12 | table with columns `Total` and `total` | `case-name` |
| 13 | `税金 = 1`, `ねだん = 2`, `preço = 3` | no warning |
| 14 | 100,000 distinct names | `check` within 2 s (debug) |
| 15 | SPEC.md, README.md, examples | no new diagnostic |

## 7. Phases

### Phase 1 — Encoding and identifiers

`tests/text.rs` with every case and `PENDING`; BOM; UTF-16 and invalid UTF-8 as located
`parse` errors; XID identifiers; NFC comparison; dependency POC.
Acceptance: cases 1–5, 15.

### Phase 2 — Bidirectional controls

Errors in code and comments; `bidi-text` in strings and text cells; marks allowed.
Acceptance: cases 6–9.

### Phase 3 — Look-alike names

`confusable-name`, `case-name`, `mixed-script-name`; noise check over the fuzz corpus shown in
the phase report; timing. Acceptance: cases 10–15.
