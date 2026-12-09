# Phase 2: Characters and identifiers

## Context
Milestone M2, design `plans/m2-text-safety.md` — read §1.1, §1.2, §2, §4. Phase 1 handled
encoding. This phase decides which code points are allowed where, normalises identifiers and
escapes invisible characters in all output. Rules: `CLAUDE.md`, `.claude/rules/` (strict TDD; gates green before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, Windows clippy). Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare `git stash`. Update SPEC with the behaviour. Time adversarial inputs (huge files of the new error/warning cases) and report them. List user-visible deviations at the end.

## Tasks
1. Character classes (reordering, line-structure, tags, invisible, middle dots) and their
   rules in code, comments and strings/bare cells (design §1.1 table); `warning[invisible-text]`
   (ZWJ and variation selectors exempt). U+FEFF after the start of the file (a second BOM, or
   one mid-file) is an invisible character like any other: `error[parse]` naming U+FEFF in
   code, shown as `\u{feff}` (case 15c pins both). Files: `src/lexer.rs`, `src/doc.rs`, new
   `src/text.rs`, `SPEC.md` §4.2, §4.4, §12.1.
2. Escaping of every class in diagnostics, annotations, cells and JSON text fields (not JSON
   `value`). Files: `src/value.rs`, `src/report.rs`, `SPEC.md` §11, §14.3.
3. Identifiers: normalise to NFKC first, then UAX #31 XID minus invisible/middle dots;
   keywords ASCII-only (a name normalising to one is a parse error); every comparison sees
   the normalised form. Dependencies `unicode-ident`, `unicode-normalization` pinned with
   `=`; a test that their Unicode version is 18.0 and matches SPEC §4.1. Files:
   `src/lexer.rs`, `src/util.rs`, `Cargo.toml`, `SPEC.md` §4.3.

## Phase acceptance
- [x] cases 6–15d delivered
- [x] no change on SPEC, README, examples; differential run vs the pre-phase commit over
      the fuzz corpus shows only the documented breaking changes
- [x] gates green; deviations listed

## Notes (implementation)

- **Task 1** (`02ac0df`): new `src/text.rs` holds the classes (`Default_Ignorable_Code_Point`
  of Unicode 18.0 written out as a `match`), character names and messages. Reordering,
  line-structure and tag characters are refused **everywhere** by one pass over every line
  in `parse_doc` (first per line; the lexer refuses the same characters in code and strings,
  and the repeated report at the same place is dropped, keeping the declaration's name). The
  lexer refuses all five classes in code (`\n` between the lines of a declaration and CRLF
  excepted). `invisible-text` is reported **once per declaration, table column or grid**
  (design didn't say how often). Files beyond the five: `src/lib.rs` (module), and
  `src/report.rs`/`tests/cli.rs` whose tests wrote raw controls that are now errors.
- **Task 2** (`e3c6d64`): `value::is_control` is replaced by `text::is_escaped`. Besides the
  planned files, `src/main.rs` (JSON descriptions, sections, `old`/`new` of changes, error
  JSON) and `tests/cli.rs`.
- **Task 3** split in two (more than five files): `6ddbab9` lexer + dependencies + SPEC
  §4.1/§4.3 (`unicode-ident =1.0.27`, `unicode-normalization =0.1.26`, both Unicode 18.0;
  `text::tests::unicode_versions_match_the_spec`), and `c360e22` names read outside the lexer
  (column headers, `table`/`grid` names, `set`/`get` name arguments) in `src/doc.rs`,
  `src/main.rs`, `src/util.rs` (`is_ident` removed). Case 8 (`Ω`/`Ω`) needed nothing more
  than NFKC in the lexer.
- **Perf** (`194efa8`): classes as a `match`, scans skip characters by lead byte, an allowed
  invisible character no longer builds its name.
- **Fuzz finding** (`bd7be0f`): the `calc` target found that calc rewrote an annotation
  holding a raw ESC, so the error vanished. A line with a refused character is now neither
  edited nor reported as a change by `calc` (SPEC §4.2).

### Deviations

User-visible:
1. `calc` leaves a line holding a reordering, line-structure or tag character unwritten
   (annotation and computed cells), and doesn't list it as a change (fuzz finding above).
2. ~~ZWJ and variation selectors never escaped~~ — withdrawn after review B2: they are exempt
   only inside an emoji (ZWJ between two `Extended_Pictographic`, VS15/VS16 after one or a
   keycap base); elsewhere `invisible-text` and escaped. Diagnostic source lines escape every
   one of them (caret alignment).
3. The hint of a refused character is the same everywhere: "to keep it in text, write
   `\u{202e}`; otherwise delete it" (also in comments).
4. `invisible-text` once per declaration, table column or grid; message "text contains U+200B
   ZERO WIDTH SPACE, which is invisible", hint "if it is meant to be there, write it as
   `\u{200b}`".
5. JSON text fields escaped also include `file`, `section`, and a change's `old`/`new`; and
   (review B1) every JSON string writes these characters as `\uXXXX` escapes.
6. `set --write` refuses invisible characters too: "the value must not contain control or
   invisible characters" (was "control characters").
7. `get`/`set` print a name argument in its normalised form (`ｐｒｉｃｅ` → `price`).
8. A column name that isn't a name: non-ASCII ones get the identifier message ("`½` is not a
   name: as NFKC it is `1⁄2`, …"); ASCII ones keep "is not a valid column name".

Internal: a `table`/`grid` word that isn't a name (`table foo-bar`, accepted before M2 as the
name `foo-bar`) is still accepted unnormalised; worth fixing later (it can't be referenced).

### Differential check (pre-phase `7575997` vs phase end, `calc --check --json`, debug)

50,684 inputs (fuzz corpora calc/document/eval/expr/lexer/markdown, SPEC.md, README.md,
examples): SPEC, README and examples identical. Differences only in inputs holding raw
reordering/line-structure/tag characters (new `parse` errors; exit 3→1 in 34, 0→1 in 1),
in JSON text fields now escaped (`fence-attribute` messages, `old`), and in the messages of
inputs that were already errors because of non-ASCII identifier runs (`۶g91`, a mark after
`SUM`, `·`/U+FEFF now named): same exit code, same values.

### Timing (release, Apple M1 Pro; before → after M2 phase 2, `check`)

| Input (≈45 MB unless said) | before | after |
|---|---|---|
| 1.45 M declarations `ｐｒｉｃｅ_N = N` (NFKC) | 3.92 s | 4.65 s |
| one 15.7 M-character fullwidth name | 0.79 s | 1.40 s |
| 1.98 M declarations `café_N` decomposed (error before) | 5.37 s | 5.93 s |
| one string of 15.7 M × U+200B (text limit error + warning) | 0.46 s | 0.68 s |
| 3 M × U+200B in one string (3 MB) | 0.09 s | 0.13 s |
| one string of 23.6 M × `é` | 0.46 s | 0.62 s |
| table, 100,000 rows of cells with U+200B (2 MB) | 0.14 s | 0.18 s |
| 2.5 M declarations each warning `invisible-text` | 3.21 s, resource (2G) | 3.50 s, resource (2G) |
| 2.5 M comment lines each with U+202E | 0.79 s | 10.4 s, resource (2G) |
| 200,000 comment lines with U+202E (5 MB) | 0.05 s | 0.66 s, 200,000 errors |

Millions of diagnostics run out of the 2G memory limit as before M2 (4.4 M `x y` parse
errors: resource error after 3.7 s); each refused-character error costs about what any
parse error does (rendering dominates).


### Fuzz and the ACL flake

- Fuzz (`-max_len=4096 -timeout=10 -rss_limit_mb=2048`, CI's flags): lexer 91 s (1.6 M runs),
  document 91 s, expr 91 s, markdown 91 s, eval 61 s: no finding; calc found the annotation
  case above, then 121 s clean after the fix.
- `calc_keeps_acls_and_extended_attributes` was not reproduced: 480 runs of the whole CLI
  suite (12 at once, alongside the 50,000-file differential run) and 1,920 runs of the test
  alone (32 at once), all passed. No change made; the test already prints the file's ACL
  and extended attributes when it fails, which is what's needed to find the cause.

### After the review (`5af8ce1`..`0a34d84`)

Fixes for B1, B2, S1–S4, N1–N3 (see the review's Resolution). More user-visible changes:
an invisible character after `\` in a string warns; a fence whose first word is `vinex` with
invisible characters in it is `fence-attribute`, a refused character on a vinex fence line is
`parse`; names in messages are cut at 200 characters; unknown unit `m2` hints `m^2`; a
duplicate parameter is `duplicate-name`; `--rate` codes are normalised. `unicode-security
=0.1.3` is a dev-dependency (Unicode 18.0 data for the ignorable-table test).


## Sign-off

2026-12-09: the human approved phase 2's user-visible deviations (calc leaves lines with a
refused character unwritten; one hint everywhere; `invisible-text` once per declaration,
column or grid; JSON escapes the dangerous classes everywhere; `set --write` refuses
invisible characters; names shown normalised; the identifier message for non-ASCII
columns; an invisible character after `\` warns; `unicode-security` as a test dependency),
with deviation 2 replaced by the emoji-only ZWJ/variation-selector rule.
