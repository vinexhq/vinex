# Phase 2: Characters and identifiers

- **Reviewer:** Claude Opus 5.5 (fresh agent, adversarial)
- **Commits:** 02ac0df..2e43db4 (diff `git diff 7575997..2e43db4`)
- **Date:** 2026-12-09

## Changes
- Cargo.toml, Cargo.lock, fuzz/Cargo.lock (`unicode-ident =1.0.27`, `unicode-normalization =0.1.26`, `tinyvec`)
- SPEC.md (§4.1, §4.2, §4.3, §4.4, §9.3, §11.2, §12.1, §14.3, §14.6)
- src/text.rs (new: classes, `refused`, `ident`, names of characters)
- src/lexer.rs (dangerous characters in code and strings; names as NFKC)
- src/doc.rs (line pass for refused characters, `invisible-text`, NFKC table/grid/column names)
- src/report.rs (`calc` doesn't edit a line with a refused character; JSON escaping of diagnostics)
- src/main.rs (escaping of JSON fields; NFKC `get`/`set` names)
- src/value.rs (`is_control` → `text::is_escaped`)
- src/util.rs (`is_ident` removed), src/lib.rs
- tests/cli.rs, tests/text.rs (PENDING down to 16, 17, 19, 20)

## Gates
- [x] `cargo test` passed at 2e43db4 (re-run by the reviewer); `calc --check SPEC.md README.md`
      and `check examples/*` ok. Clippy/fmt not re-run.

## Checklist
- [x] Delivers what the phase file asks for (cases 6–15d delivered)
- [ ] TDD compliance — each commit carries tests; red runs can't be seen from history. The
      JSON-escaping tests can't catch B1: `no_raw_controls` in `tests/cli.rs` only looks
      for C0/C1, never bidi, tag or invisible characters
- [ ] Matches SPEC.md — B1 (§14.6/§14.3 claim JSON escapes `​`), S1 (`file` field)
- [ ] Edge cases — B2 (ZWJ/VS after letters), S2 (escaped invisible), S3 (fence info)
- [x] Errors: right code, location and hint (nits N1, N2)
- [ ] No panics on user input; no unbounded recursion or quadratic paths — S4 (NFKC expansion
      echoed in messages beats the memory limit)

### What was tried and held

Built at 2e43db4 (debug and release) and at 7575997 (debug, scratch worktree) in
`/tmp/vx-m2-p2/`:

- `Default_Ignorable_Code_Point` table in `text.rs` checked by hand against
  DerivedCoreProperties: matches (unassigned U+2065, U+FFF0–FFF8, U+E0080–E0FFF included).
- Brute force over all code points: NFKC never *produces* a reordering, line-structure, tag
  or invisible character other than U+3164/U+FFA0 → U+1160 (already refused) and middle dots
  from `Ŀ`/`ŀ`/U+0387/U+FF65 (refused after NFKC: `ident` checks the normalised form).
- Every Cf/Zs/Zl/Zp/Cc/Co code point (137,702 lines `a<c>b_<hex> = 1`) is refused in a name.
  Only combining overlays (U+0334–0338, U+20D2…) are accepted — look-alikes, phase 3.
- NFKC used everywhere tried: `$`/`@`, columns, `prev()`, member access `r.ｐｒｉｃｅ`,
  `sort by`/`select`, units (`µm` = `μm`, column type `ｍ`, `NUMBER(x, "ｍ")`), function
  params, grid names and ranges (`g.Ａ1:Ａ2`), `set` value and table-cell targets
  (`ｔｂ[1].price=10`), `get` names. Duplicates under NFKC detected for values, tables, grids,
  units and columns. Non-ASCII keyword spellings refused in expressions, table and grid
  names (`table ｔｏ`, `grid 𝐭𝐫𝐮𝐞`).
- Escapes: `\u{…}` is decoded only in strings; texts built from escapes are escaped in every
  text output tried (`get`, `inputs`, `calc` annotations and computed cells, `XLOOKUP`
  not-found messages, `VALUE` errors); `NUMBER(1, "m\u{202e}")` is a parse error.
- Refused characters in comments, descriptions, headings, row comments, grid comments, table
  cells, Markdown blocks, CRLF files; `\` + RLO in a string; CLI `get`/`set`/`--rate`/
  `eval` arguments; file names in text output — all refused or escaped.
- Deviation 1: `calc` leaves the line, the error is still reported (exit 1), other lines are
  written; Markdown line numbers right. Didn't find a stale annotation hiding an error.
- 1.5 M combining marks in one name: 1.0 s, 200 MB (release). 200,000 comment lines with
  U+202E: 0.83 s, 426 MB; 500,000 `invisible-text` warnings: 3.2 s, 1.45 GB (both linear;
  memory per diagnostic is pre-existing, ~2–3 KB).

## Findings

### B1 — blocker: JSON output carries raw bidi, line-separator, tag and invisible characters; the spec says it doesn't

- **Where:** `src/main.rs:260` `print_json_text` (escapes only DEL and C1); SPEC §14.6
  ("a JSON `value` keeps the exact text (JSON escapes it as `\u001b`, `​`)"), new in
  this phase; design §1.1 ("JSON escapes are unambiguous").
- **Scenario:** `s = "a\u{202e}b\u{2028}c\u{e0041}"` (escapes, so no error);
  `vinex get --json f.vx s` → the `value` field holds raw U+202E, U+2028 and U+E0041
  (`od -c` shows `342 200 256`). Same for `inputs --json` (`"value":"x<U+200B>"`), `eval
  --json '"\u{202e}x"'`, and the **keys** of `get --json f.vx '"x<ZWSP>" & price'` or
  `get --json f.vx 'price + 1 <RLO>'` (key is the raw expression). Piping `--json` into a
  terminal or `less` shows reordered text — exactly what M2 exists to prevent — and U+2028
  raw in JSON breaks pre-ES2019 JavaScript consumers.
- **Expected:** per the spec, JSON escapes them (`‮`, ` `, `󠁁`); the
  parsed value is still exact.
- **Fix:** in `print_json_text`, escape every `text::is_escaped` character (and ZWJ/VS if B2
  changes) as `\uXXXX`, with a surrogate pair above U+FFFF. Extend `no_raw_controls` in
  `tests/cli.rs` to all of `is_escaped` and run it over every `--json` command.

### B2 — blocker: ZWJ and variation selectors after ordinary letters hide text with no warning and no escape

- **Where:** `src/text.rs:153` `warned_in_text`, `:142` `is_escaped` (`joins_or_selects`);
  deviation 2 widens it.
- **Scenario:** `role = "admin"` + raw U+200D (or U+FE0F) before the closing quote:
  `check` → `ok`, no warning; `get role` → `role = "admin‍"` (looks like `"admin"`, ZWJ
  raw); `ok = role == "admin"` → `false`. Same in a bare table cell (`| bob | admin‍ |`
  shown as `admin‍`), in `calc` annotations, JSON `display`, and `set --write
  'role="admin‍"'` is accepted. This is the design's own motivating attack (§1.1,
  `role = "admin\u{200b}"`) with a different invisible character.
- **Expected:** the exemption should cover only emoji sequences: `invisible-text` and a
  `\u{200d}` display when the ZWJ/VS isn't part of one.
- **Fix:** exempt ZWJ only between two `Extended_Pictographic` characters (allowing emoji
  modifiers/VS16 before it), and VS only after a character that has variation sequences
  (emoji; CJK ideographs for IVS; Mongolian letters for FVS) — or, simpler, only after a
  non-ASCII character that isn't a letter. Otherwise warn and escape. Update §4.4/§14.6.

### S1 — should-fix: several JSON text fields still carry raw RLO (deviation 5 is incomplete)

- **Where:** `src/main.rs:1175`, `:1287`, `:1346` (per-file `"file"` in `check`/`calc`),
  `:460` `resource_json` (`message`, `file`), `:641` `fail_with` in `set`/`get` (`message`).
- **Scenario:** `cp c.vx "x<RLO>y.vx"; vinex check --json "x<RLO>y.vx"` → the file
  report's `"file":"x<RLO>y.vx"` is raw while its errors' `file` is `x\\u{202e}y.vx`.
  `vinex --max-memory 8M check --json "big<RLO>.vx"` → raw RLO in `message` and `file`.
  `vinex set --json c.vx "pr<RLO>ice=3"` → `"message":"cannot parse target \`pr<RLO>ice\`…"`;
  `vinex set --json r.vx --rate "EUR=1.20 USD<RLO>"` → raw in `message`.
- **Expected:** SPEC §14.3/§14.6: `file`, `message` show `\u{…}` escapes.
- **Fix:** `esc` those fields; one test that runs every `--json` path with an RLO file name
  and argument and checks for no raw `is_escaped` character.

### S2 — should-fix: an invisible character after `\` in a string gets no warning

- **Where:** `src/text.rs:176` `invisible_in_strings` (skips the character after `\`);
  `src/lexer.rs:316` (`\` + any other char pushes the char).
- **Scenario:** `r2 = "ad\<U+200B>min"` displays in the file as `"ad\min"`, which reads as
  `"admin"` (`\m` is `m`); `check` → `ok`, no warning; value `"ad\u{200b}min"`;
  `r2 == "admin"` is false.
- **Expected:** `warning[invisible-text]` at the U+200B.
- **Fix:** check the escaped character too (the lexer already does for refused classes).
  Consider making `\` before anything but `" \ n t | u{` a parse error, so `\m` can't stand in
  for `m` at all (spec §4.4 lists only those escapes).

### S3 — should-fix: an invisible or reordering character in a fence's info string silently turns a vinex block off

- **Where:** `src/markdown.rs:83` (first word must equal `vinex`); SPEC §14.5 ("so a typo
  can't silently turn a block off").
- **Scenario:** a Markdown file with ```` ```vinex<U+200B> isolated ```` or
  ```` ```vinex<U+202E> ```` followed by `z = 1 + 1 # => 3` → `calc --check` → `ok`,
  exit 0 (same before the phase). The fence looks like a vinex block in source and rendered
  views; its wrong annotation is never checked. (` ```Vinex ` too — pre-existing.)
  An RLO in ```` ```vinex <RLO>isolated ```` is only a `fence-attribute` error, not the
  `parse` error §4.2 promises "wherever they are".
- **Expected:** a `fence-attribute` (or `parse`) error naming the character.
- **Fix:** when the first word with `Default_Ignorable`/classed characters removed (and
  perhaps ASCII-lowercased) is `vinex` but the word isn't, report `fence-attribute`; refuse
  reordering/line-structure/tag characters on a vinex fence line with the §4.2 error. State
  in §4.2/§14.5 that Markdown prose outside blocks isn't checked (today an RLO in prose is
  silently accepted; fine, but the spec says "wherever").

### S4 — should-fix: NFKC expansion echoed in messages beats the memory limit and multiplies output

- **Where:** `src/text.rs:257–269` (`ident` builds the whole NFKC form and puts both raw and
  normalised text in the message); `unknown name` messages echo the normalised name.
- **Scenario (release):** `x = ` + 16 M × U+FDFA (48 MB file; NFKC is 18 characters with
  spaces): `check --json` → 4.18 GB RSS, 576 MB of JSON, 9 s (before: 568 MB RSS, 48 MB
  output). With `--max-memory 300M` RSS still reaches 4.18 GB before `error[resource]`.
  `x = ` + 16 M × U+3316 `㌖` (a *valid* name, NFKC `キロメートル`): default limit → 2.07 GB
  RSS, completes with a 288 MB `unknown name` message, 12.9 s (before: `unexpected
  character`, 248 MB, 206 bytes). `--max-memory 500M` → 1.1 GB RSS.
- **Expected:** memory stays near the limit (§14.6 "reading and parsing included"); a
  message doesn't grow 12× from the input.
- **Fix:** cut names quoted in messages (as `XLOOKUP` cuts at ~1,000 characters); in
  `ident`, check `XID` while normalising and stop at the first failing character instead of
  collecting the whole form; call `limits::check()` (or bound the result length) for long
  runs.

### N1 — nit: `m²` now reports a unit the file doesn't contain

- `w = 2 m²` → "unknown unit `m2`", hint "did you mean `MB`, `MW`, `m`?" (before: `m²`).
  Show the name as written when it differs, and hint `m^2` for superscript exponents — likely
  the most common way this change surfaces to users.

### N2 — nit: a lone CR in a string gives two errors for one character

- `s = "a<CR>b"` → `9:5 unterminated string` and `9:7 U+000D CARRIAGE RETURN …`; the lexer
  skips CR in its refused check (`lexer.rs` `.filter(|c| !matches!(c, '\n' | '\r'))`), so
  `drop_repeated` can't merge them. Refuse a lone CR there as the line pass does.

### N3 — nit: smaller inconsistencies

- `set f.vx 'tb[1].ｐｒｉｃｅ=10'` echoes the target as typed while value targets print the
  NFKC name (deviation 7); `--rate "ＥＵＲ=1.20 USD"` is refused although `ＥＵＲ` is `EUR`
  in a file.
- `fn f(ｘ, x) = x` is accepted silently, `f(1, 2)` is `2` (duplicate parameters are
  pre-existing, NFKC makes them invisible).
- `set --write` on a file with refused characters edits those lines and exits 0 without
  mentioning the errors (they stay in the file, so nothing is hidden).
- `unicode_versions_match_the_spec` pins the crates, but the hand-written
  `Default_Ignorable` table has no check tied to 18.0; a comment naming the source file and
  version line by line would make an upgrade reviewable.
- Subdivision flag emoji (🏴 + tag characters) are now errors even in comments; worth one
  sentence in §4.2 (escape them).

### On the deviations

1. `calc` leaves refused lines — sensible, documented in §4.2; keep.
2. ZWJ/VS never escaped — reject as is: it is B2's bypass. Escape outside emoji context.
3. One hint everywhere — fine.
4. `invisible-text` once per declaration/column/grid — fine for noise; "once per grid" is
   coarse but each cell is displayed escaped.
5. More escaped JSON fields — right direction, incomplete (S1), and `value` isn't escaped at
   the JSON level at all (B1).
6. `set --write` refuses invisible characters — sensible (but lets ZWJ through, B2).
7. `get`/`set` print the NFKC name — sensible; table-cell targets don't yet (N3).
8. Column-name message — fine.
Internal: `table foo-bar` accepted unnormalised — fine to defer.

**CHANGES REQUESTED**

## Resolution

- **B1** fixed in `5af8ce1`: every JSON string (keys and values, every command) writes control, reordering, tag and invisible characters as `\uXXXX` (surrogate pairs above U+FFFF); `no_raw_controls` checks all those classes; `json_output_never_carries_dangerous_characters_raw` runs `get`/`eval`/`inputs`/`check`/`calc`/`set` (incl. `--rate`, resource) with an RLO file name. SPEC §14.3, §14.6.
- **B2** fixed in `1b83d04`: ZWJ exempt only between two `Extended_Pictographic` (Unicode 18.0 emoji-data; skin tone/VS16 allowed before it), VS15/VS16 only after one or a keycap base before U+20E3; otherwise `invisible-text`, shown `\u{200d}`, refused by `set --write`. Diagnostic source lines escape every joiner (caret alignment). Tests: `"admin"`+ZWJ/+VS16, 👨‍👩‍👧, ❤️, 🏳️‍🌈, 🧑🏽‍💻, 1️⃣. Deviation 2 withdrawn. SPEC §4.4, §14.6.
- **S1** fixed by B1's serializer-level escape (`5af8ce1`), covered by the same test (per-file `file`, resource `message`/`file`, `set` target and `--rate` errors).
- **S2** fixed in `5240436`: an invisible character after `\` warns (kept, not a parse error, to avoid breaking existing `\x` text). SPEC §4.4.
- **S3** fixed in `026a507`: a first word that is `vinex` once classed characters are removed is a vinex fence with an unknown attribute (`fence-attribute`); a reordering/line-structure/tag character on a vinex fence line is the §4.2 `parse` error; neither block is evaluated. SPEC §4.2, §14.5 (prose not checked).
- **S4** fixed in `b3ed743`: `ident` checks while normalising and stops at the first bad character, checks limits every 65,536 characters; names in messages cut at 200 characters (unknown name/unit/function, duplicates, not a name); no suggestions for names over 200 characters. 48 MB of U+FDFA: 246 MB RSS, 1.2 KB JSON, 0.7 s (any `--max-memory` down to 300M); 48 MB of U+3316: `--max-memory 300M` → 315 MB RSS, resource error; 500M → 515 MB.
- **N1** fixed in `2cbcc82`: unknown unit `m2` (from `m²`) hints "for a power, write `m^2`" (not for currencies, `0a34d84`).
- **N2** fixed in `ad186f0`: a lone CR in a string is one error.
- **N3** fixed in `4ebe5bc` (duplicate parameter `fn f(ｘ, x)` → `duplicate-name`; `set` cell targets shown normalised; `--rate ＥＵＲ` is `EUR`) and `5ff4c08` (Default_Ignorable table checked over every code point against unicode-security 0.1.3 = Unicode 18.0, dev-dependency; SPEC §4.2 note on subdivision flags). `set --write` on a file with refused characters: left as is (nothing hidden; the errors stay in the file).
- Re-check: differential on SPEC/README/examples (identical) and a 10% corpus sample (5,074 inputs): only refused-character inputs, already-invalid name messages, and the new unit hint differ; fuzz lexer/document/calc 76 s each, clean.

## Fix re-review (2026-12-09)

Scoped to `git diff 2e43db4..b0259c2`, by the same reviewer. Built at b0259c2 (debug and
release); `cargo test` passes and `calc --check SPEC.md README.md` is ok (clippy/fmt not
re-run). Cases re-run in `/tmp/vx-m2-p2/`.

| Finding | Status | Evidence |
|---|---|---|
| B1 | fixed | All earlier cases (`get --json` value and expression **keys**, `inputs --json`, `eval --json`, `check`/`calc --check --json` with an RLO file name, resource JSON, `set --json` target and `--rate` errors, ZWJ/VS16 values) scanned byte by byte: no raw C0/C1, bidi, U+2028/9, ZWSP, ZWJ, VS16 or tag characters. `value` of `"a\u{202e}b\u{1b}c\u{85}d\u{2028}e\u{e0041}"` decodes exactly (surrogate pair correct). |
| B2 | fixed | `"admin"`+ZWJ, `"admin"`+VS16, `"admin"`+ZWJ+😀, 😀+ZWJ+`"admin"`, ❤️+VS16+VS16, `"1"`+VS16 (no keycap), a bare cell `admin`+ZWJ: all warn and display `\u{…}`; `set --write 'role="admin‍"'` refused (exit 2). 👨‍👩‍👧, ❤️, 🏳️‍🌈, 1️⃣, ©️, 🧑🏽‍💻 stay raw with no warning; `set --write` accepts 👨‍👩. Back-scan over VS/skin tones is linear (stops at the previous ZWJ). |
| S1 | fixed (nit left, below) | Same scan as B1. |
| S2 | fixed | `"ad\<U+200B>min"` and `"admin\<U+200B>"` warn at the character. |
| S3 | fixed | ```` ```vinex<ZWSP> ````, ```` ```<ZWSP>vinex ````, `~~~vin<SHY>ex`, ```` ```vinex<ZWJ> isolated ````, ```` ```vinex<FEFF> ```` → `fence-attribute`; ```` ```vinex<RLO> ```` and ```` ```vinex <RLO>isolated ```` → §4.2 `parse`; `calc --check` exit 1. |
| S4 | fixed | 48 MB U+FDFA (release): 246 MB RSS, 1,218 bytes of JSON, 1.1 s; same with `--max-memory 300M` (0.7 s). 48 MB U+3316 (valid 6× name), default limit: 1.1 GB RSS, 847 bytes, 9.0 s (was 2.07 GB, 288 MB). |
| N1 | fixed | `2 m²` → hint "for a power, write `m^2`"; `2 USD2` keeps the currency suggestions. |
| N2 | fixed | Lone CR in a string: one error, 9:7. |
| N3 | fixed (one item left by decision) | `fn f(ｘ, x)` → `duplicate-name` at 3:9; `set 'tb[1].ｐｒｉｃｅ=10'` echoes `tb[1].price`; `--rate ＥＵＲ=…` works and duplicates `EUR`; ignorable table checked over all code points against unicode-security (18.0). `set --write` on files with refused characters left as is (accepted: nothing hidden). |

New nits (not blocking):

- **R1 — `file` is shown two ways in one report.** `check --json "g<RLO>e.vx"`: the
  per-file `"file"` is `g‮e.vx` (JSON escape, decodes to raw RLO), while each
  error's `"file"` and the `get` stale-annotation warning are `g\\u{202e}e.vx`. SPEC §14.3
  now leaves `file` out of the human-escaped fields, so the diagnostic one is the odd one
  out. Likewise `message` is listed as human-escaped, but `set`/`get` argument errors and the
  resource message are only JSON-escaped (`cannot parse target \`pr‮ice\``), so a
  consumer that decodes and prints them gets a raw RLO. Bytes on the terminal are safe; pick
  one form per field and make §14.3 say it.
- **R2 — an unsanctioned ZWJ between two emoji is still exempt.** `"👍‍👍"` (no RGI sequence)
  shows as two thumbs with no warning; it differs from `"👍👍"`. Only text made of emoji
  can hide this way; worth a sentence in §4.4, or a check against RGI sequences later.
- `` ```Vinex `` (capital) is still silently prose (pre-existing; S3 covered invisible and
  reordering characters).

**Verdict: APPROVE** — every blocker and should-fix item is resolved; R1 and R2 are nits.
