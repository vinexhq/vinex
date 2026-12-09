# Phase 3: Look-alike names

## Context
Milestone M2, design `plans/m2-text-safety.md` — read §1.3, §4, §6. Phases 1–2 decode files
and normalise identifiers. This phase adds `confusable-name` and `case-name`. Rules: `CLAUDE.md`, `.claude/rules/` (strict TDD; gates green before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, Windows clippy). Commit trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; don't push; never bare `git stash`. Update SPEC with the behaviour. Time adversarial inputs (huge files of the new error/warning cases) and report them. List user-visible deviations at the end.

## Tasks
1. [x] `confusable-name`: UTS #39 skeletons over every declared name (values, functions, tables,
   grids, units, parameters, all columns) and the built-in functions (lowercase skeleton) and
   units; only pairs with a non-ASCII name; one warning per group, members capped at 20.
   Dependency `unicode-security` pinned with `=` (version test extended). Files: new
   `src/lookalike.rs`, `src/report.rs`, `Cargo.toml`, `SPEC.md` §4.3, §12.1.
2. [x] `case-name`: same scope, Unicode default case folding after NFKC. Files:
   `src/lookalike.rs`, `SPEC.md`.
3. [x] Noise check: run `check` over SPEC, README, examples and the fuzz corpus; show the hit
   list in the phase report. Timing: case 22 against the recorded pre-M2 time.

## Phase acceptance
- [x] cases 16–22 delivered; `PENDING` empty
- [x] noise report in the phase file; gates green; deviations listed

## Carried over from the phase 2 fix re-review (nits)

4. [x] R1: one form for a file name across a `check --json` report (the per-file `file` and each
   error's `file` agree), and every JSON `message` follows SPEC §14.3 (`\u{…}` in messages).
5. [x] R2: a ZWJ between two emoji that don't form a recognised emoji ZWJ sequence (`"👍‍👍"`)
   warns `invisible-text` (use the emoji-zwj-sequences list, or an RGI check).
6. [x] A fence whose info word is `vinex` in another case (```` ```Vinex ````) is a
   `fence-attribute` error (pre-existing; a typo must not silently turn a block off).

## Notes (implementation)

- **Task 1** (`5a59c69`, `15d6270`, `39181f4`): `doc.names` records every declared name
  (values, functions, parameters, tables, columns, grids, units) with its place;
  `src/lookalike.rs` groups names by UTS #39 skeleton with union–find, one warning per group
  at its first non-ASCII name, at most 20 listed. Built-in functions are compared in
  lowercase **and** uppercase (`fn АВЅ` needs uppercase, `fn аbs` lowercase); built-in units
  as written. `unicode-security =0.1.3` is a normal dependency, covered by
  `unicode_versions_match_the_spec`. Files beyond five in `15d6270`: `src/lib.rs` (module).
- **Task 2** (`ee30661`): `case-name`, scopes: top level (values, functions, tables, grids),
  units, one function's parameters, one table's columns. Folding is lowercase(uppercase(
  lowercase(c))) per character, `ı` kept, then NFC (agrees with Python's `str.casefold`
  equivalence classes over every assigned code point after NFKC).
- **Perf** (`84433ea`): case 22 failed at `ee30661` (4.53 against the bound 4.44). Skeletons
  are now built character by character from a per-check cache where no combining mark can
  reorder (else the full skeleton; `cached_skeletons_are_skeletons`), ASCII and built-in names
  are only looked up against the non-ASCII skeletons, groups are indexed, folding skips NFC
  when the result is already NFC.
- **SPEC** (`3c341aa`): a declared name that is also a built-in one (`fn abs`) takes its place
  in the group; the separate "hidden built-ins" set is gone (a value `ABS` no longer hides the
  function `ABS`).
- **Perf, rendering** (`d7436d2`): 50,000 `case-name` warnings on 250-character table headers
  took 6.6 s, almost all in the caret window escaping every character; printable ASCII is now
  shown as itself (2.7 s). Pre-existing, linear; found by the adversarial timing.
- **Item 4** (`c800048`): JSON `file` (every error's, and a file error's) and `get` errors'
  `name` are exact, like the report's own `file` and the `values` keys; argument (`set`/`get`)
  and `resource` messages are `\u{…}`-escaped like every other message. SPEC §14.3 says so.
- **Item 5** (`af6a401`): new `src/emoji.rs`: the 261 `RGI_Emoji_ZWJ_Sequence`s of Emoji 18.0
  (from `emoji-zwj-sequences.txt`, 2026-01-09), skin tones and variation selectors removed,
  2–4 emoji each, sorted. A ZWJ is exempt only when its run (at most 4 emoji each side) is one
  of them. Unicode data licence: add to the M4 third-party notices with the crates' data.
  Files beyond five: `src/doc.rs`, `src/value.rs` (their tests used `👨‍👩`, not a sequence).
- **Item 6** (`7d3126c`): a first fence word equal to `vinex` ignoring ASCII case (and
  invisible characters, as before) is a vinex fence with an unknown attribute.

### Deviations

User-visible:
1. The `confusable-name` hint names the character's **script**, not its Unicode name:
   "`prіce` contains U+0456 (Cyrillic)" (design §1.3 showed "U+0456 CYRILLIC SMALL LETTER
   BYELORUSSIAN-UKRAINIAN I"; no name table for every character is shipped).
2. Function names are compared with built-ins in lowercase **and** uppercase (design: the
   lowercase form) — the design's own `fn АВЅ` example needs the uppercase one.
3. Messages: "`prіce` looks like `price` (line 1)", "… looks like the built-in function `ABS`" /
   "the built-in unit `s`"; "`price` differs only by case from `Price` (line 1)", hint "names
   are case-sensitive: these are different names", at the group's **second** name. Units are a
   `case-name` scope of their own, and each function's parameters.
4. ~~A declared name with a built-in's name replaces the built-in in its group~~ — withdrawn
   after review S2: `fn abs` / `fn Sum` is now `error[duplicate-name]` ("conflicts with the
   built-in function `ABS`").
5. JSON: an error's `file` and a `get` error's `name` are now exact (phase 2 deviation 5 had
   made `file` escaped); `set`/`get` argument and `resource` messages are now `\u{…}`-escaped.
6. A ZWJ is exempt only inside an RGI emoji ZWJ sequence: `"👍‍👍"` and `"👨‍👩"` (not a
   sequence) now warn `invisible-text` and display `\u{200d}`.
7. ```` ```Vinex ```` (any case) is now a `fence-attribute` error (exit 1) instead of prose.

8. After the review (`reviews/m2-text-safety/phase-03-look-alikes.md`, Resolution): a name
   that looks like a keyword is `error[parse]` (B2); a unit's plural is compared (B3); the
   warning is on the name that mixes scripts, hint "`x` has U+… (Script) where `y` (line n)
   has U+…" (S1, replaces deviation 1's hint text); look-alike, punctuated and braced `vinex`
   fence words are `fence-attribute` (S3, N5); `case-name` only for names of 3+ characters
   (S5); VS15 and misplaced skin tones break an emoji ZWJ sequence (N1); look-alike warnings
   carry `name` in JSON (N4). Cell-reference look-alikes deferred with grids (S4).

Internal: none beyond the notes above.

### Noise check (`check --json`, debug, at `7d3126c`'s code for look-alikes)

57,208 files: SPEC.md, README.md, `examples/*`, and every fuzz corpus (calc 14,275,
document 11,006, eval 10,582, expr 5,483, lexer 9,785 as `.vx`; markdown 6,074 as `.md`).
**`confusable-name`: 0 hits. `case-name`: 11 hits**, all in fuzzer mutations of seed files
that duplicate a name with one letter's case flipped (true positives); none in SPEC, README
or examples:

| Corpus file | Line:col | Message |
|-------------|----------|---------|
| calc/0965b24b… | 41:1 | `revenue_tOtal` differs only by case from `revenue_total` (line 28) |
| calc/90fab253… | 48:1 | `revenue_tOtal` differs only by case from `revenue_total` (line 35) |
| calc/c1d55f29… | 25:1 | `payback` differs only by case from `paybAck` (line 12) |
| calc/cea7b65e… | 49:7 | `customerS` differs only by case from `customers` (line 32) |
| calc/ddff5237… | 8:1 | `us_price` differs only by case from `us_pRice` (line 3) |
| document/c1d55f29… | 25:1 | `payback` differs only by case from `paybAck` (line 12) |
| document/c3c8383d… | 47:7 | `customerS` differs only by case from `customers` (line 41) |
| document/cea7b65e… | 49:7 | `customerS` differs only by case from `customers` (line 32) |
| document/e4d306ff… | 25:1 | `payback` differs only by case from `paybAck` (line 12) |
| eval/c1d55f29… | 25:1 | `payback` differs only by case from `paybAck` (line 12) |
| eval/cea7b65e… | 49:7 | `customerS` differs only by case from `customers` (line 32) |

### Timings (debug, Apple M1 Pro; `check`, best of 2; phase-2 end `49f5be6` in brackets)

- **Case 22** (100,000 distinct names, half non-ASCII, over a 100,000-row table): ratio
  **3.59–3.79** (2.14–2.27 s / 0.59–0.60 s); bound 1.5 × 2.96 = 4.44; phase-2 end 3.27
  (1.96 s); at `ee30661` 4.53 (failing).
- 100,000 names in **one confusable group** (17-letter Latin/Cyrillic mixes): 4.12 s [3.19],
  one warning, 20 listed "and 99,979 more".
- 100,000 names in **one case group**: 2.21 s [2.09], one warning.
- One table of **20,000 columns** (half Cyrillic, all distinct): 1.62 s [1.62]; 20,000
  columns in one confusable group: 1.68 s [1.57], one warning.
- 2,000 tables × 50 columns, 25 case pairs each (**50,000 `case-name` warnings**): 2.64 s
  [0.57, no warnings]; 6.6 s before `d7436d2`; linear (1,000 / 2,000 / 4,000 tables:
  3.3 / 6.6 / 13.2 s before the fix). 100,000 top-level names in 50,000 case pairs: 2.45 s.
- Emoji: a 300,000-emoji ZWJ run 0.82 s; 100,000 families 0.57 s; 300 emoji each with 1,000
  variation selectors 0.17 s.

### Fuzz (end of phase)

`lexer` 76 s (1,678,794 runs) and `document` 76 s (33,002 runs), CI flags
(`-timeout=10 -rss_limit_mb=2048 -max_len=4096`, dictionaries): no finding. After the review
fixes: `calc` 66 s (22,347), `markdown` 66 s (25,979), `lexer` 66 s (1,604,166), `document`
66 s (31,736): no finding.
