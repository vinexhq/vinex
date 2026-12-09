# Design review: M2 — Text safety

- **Reviewer:** Claude Opus 5.5 (adversarial design reviewer, fresh context)
- **Date:** 2026-12-09
- **Reviewed:** `plans/m2-text-safety.md` draft 1 (commit 3c92412), against `plans/roadmap-0.1.md`
  §2/§6/§8 M2, audit A23/A28, SPEC §4.1–4.4, §9.2–9.3, §11, §12.1, §14.5, §14.6, and current code.

Method: read the design and spec. Ran the current debug binary on files in `/tmp/vx-m2-review/`.
Built a probe crate (`/tmp/vx-m2-review/probe`) with the exact proposed dependencies
(`unicode-ident 1.0.27`, `unicode-normalization 0.1.26`, `unicode-security 0.1.3`, which pulls in
`unicode-script 0.5.9`) to check what XID, NFC, skeletons and restriction levels actually do on
the cases below. Every "today" result below was observed, not inferred.

## Findings

### B1 — blocker: XID makes invisible characters legal in identifiers (a regression)
**Where:** §1.2 (XID rule), §1.3, §1.4.
**Scenario:** with `unicode-ident 1.0.27` (Unicode 18.0), `XID_Continue` holds U+200C ZWNJ, U+200D
ZWJ (added in Unicode 15.1), U+FE00–FE0F variation selectors, U+034F COMBINING GRAPHEME JOINER and
U+17B4/17B5. `XID_Start` holds the Hangul fillers U+115F, U+3164 and U+FFA0, which render as blank
space. Today ZWNJ/ZWJ/VS/CGJ in a name are parse errors (`a‌b = 2` → `error[parse]: unexpected
character`). After M2 `a‌b` is a valid name, distinct from `ab`, and the two look the same. The Hangul
fillers are already accepted today, and M2 keeps accepting them:
```
price = 10
priceㅤ = 1000          # U+3164 at the end
total = priceㅤ * 2     # => 2,000, and the line reads as `total = price * 2`
```
Today this prints `ok`, exit 0. After M2 the only signal is two warnings, and the
`mixed-script-name` one says the name "mixes Latin and Hangul letters", which misleads: the
probe gives `"price\u{3164}"`: `single_script=false`, level `Unrestricted`. A milestone whose goal is
"a file means what it looks like" can't widen what invisible text is allowed to mean.
**Fix:** make it a `parse` error for an identifier to contain a `Default_Ignorable_Code_Point`
(this covers ZWJ, ZWNJ, VS1–VS256, CGJ, the Hangul fillers, U+17B4/5, U+180B–180F, U+FEFF and tag
characters). UAX #31 lets a profile remove characters, and UTS #39 already marks all of these Restricted. Use a hint that names
the code point (`U+3164 HANGUL FILLER is invisible`). Add E2E cases for ZWJ in a name and for
`priceㅤ`. Also decide what to do with the other `Identifier_Status=Restricted` characters (see S6).

### B2 — blocker: a bidi control inside a string is only a warning, so Trojan Source's "stretched string" still passes `check`
**Where:** §1.3 table, row "text strings and bare text cells"; E2E case 8; roadmap §6 row "warned inside".
**Scenario:** this is the stretched-string attack from the Trojan Source paper:
```
is_user = role == "user‮ ⁦# admin only⁩ ⁦"
```
It renders as `is_user = role == "user" # admin only`, but the comparison is against a longer string,
so `is_user` is always false. An embedding, override or isolate that a string doesn't close also
reorders everything after the closing quote on the same line (`& x`, the `# =>` annotation, a
comment). Under the design this gives `warning[bidi-text]` and exit 0, so CI's `vinex check` passes. The
design's own prior art disagrees: rustc's `text_direction_codepoint_in_literal` is
**deny-by-default**, just like `…_in_comment`. Unlike rustc, vinex doesn't lose expressiveness by
rejecting the raw character, because §4.4 already has `\u{202e}`, and display already escapes these
controls (`value::is_control`). So a file that `calc` writes never contains them raw.
**Fix:** make raw U+202A–202E and U+2066–2069 a `parse` error everywhere in vinex text: code,
comments, strings, bare and quoted cells, header cells, grid cells. Hint: `write it as \u{202e}`;
for a bare cell, `quote the cell and write \u{202e}`. Drop `bidi-text`. Amend the roadmap §6 M2
row ("warned inside") in the same change: the roadmap is signed off, so this needs the human's
OK. If the human keeps the warning, the design must at least say why exit 0 is acceptable when
the controls are unbalanced and leak past the closing quote.

### S1 — should-fix: other characters that hide or fake line structure in comments are still accepted silently
**Where:** §1.1 last row ("NUL and other C0 controls outside strings → error[parse], unchanged"), §1.3.
**Scenario:** today all of these print `ok`:
- `x = 1  # a<NUL>b` (NUL in a comment)
- `# a<VT>b` (U+000B)
- `# a<NEL>b` (U+0085)
- `z = 3  # note<U+2028>w = 999`
So the table's claim that C0 controls outside strings are parse errors today is wrong for comments.
Several editors and viewers draw U+2028/2029, NEL, VT and FF as line breaks, and VS Code warns
about "unusual line terminators". The last example then looks like a declaration `w = 999` that
doesn't exist. A mid-file U+FEFF in a comment is invisible. None of these is covered by M2.
**Fix:** reject the §14.6 control set in comments too, as a `parse` error. That set is C0 except
tab, DEL, C1, U+2028/2029. Add a case to the E2E table, and correct the "Today" column.

### S2 — should-fix: the confusable scope misses units, rates and the places where names actually meet
**Where:** §1.4 `confusable-name` scope; §3 non-goal "against built-in function names".
**Scenario (all exit 0 today, and none would warn under the design):**
- `unit ѕ = 2 min` (Cyrillic `ѕ`, single-script, so no `mixed-script-name`), then
  `t = 10 ѕ to min  # => 20 min`. This reads as 10 seconds. Units aren't in the declared-name list,
  and the built-in `s` is excluded.
- `fn АВЅ(x) = x` (all Cyrillic, single-script), then `v = АВЅ(-5)  # => -5`. This reads as ABS. The
  same works for `МАХ`, and the probe gives `skeleton("МАХ") == "MAX"`.
- A table column `prіce` (Cyrillic `і`) next to a top-level `price`. A formula `= price * 2` in that
  table silently reads the top-level value. The design compares columns only "of one table", but
  §9.5 resolves columns and top-level names in the same formula, and that is the pair that matters.
**Fix:** compare skeletons across every name that can be resolved from the same place: top-level
values, functions, tables, grids, units and rates; the columns of a table together with the
top-level names (§9.5); the parameters of a function together with the top-level names. Also compare
each declared name with the fixed sets of built-in function names, built-in units, reserved words and
contextual keywords. These are small static lists, so the check costs almost nothing. Add E2E rows
for the unit and built-in cases.

### S3 — should-fix: `mixed-script-name` at "Highly Restrictive" is noisy for real maths and units, and isn't what rustc does
**Where:** §1.4 `mixed-script-name`; the "Noise check" paragraph; E2E 13.
**Scenario:** probe results from `detect_restriction_level`:
- `Δprice`, `σ_daily`, `μs` and `kΩ` are `MinimallyRestrictive` (Greek + Latin), so they warn.
- `µm` written with U+00B5 MICRO SIGN, which is what macOS Option-M types, is `Unrestricted`. It
  warns too, and with a wrong "mixes scripts" message.

Greek letters in Latin names are ordinary in finance and engineering models. The noise check
proves nothing here: SPEC, README and examples have no non-ASCII names, so the corpus can't produce
a hit. rustc's prior art is different: `mixed_script_confusables` fires only when a script's only
uses in the crate are confusable characters. rustc has no per-identifier restriction-level lint,
because one would be too noisy.
**Fix:** pick one of these.
- (a) Use "Moderately Restrictive" (Latin + one other Recommended script), and warn separately on
  characters whose Identifier_Status isn't Allowed (`uncommon-character`, like rustc's
  `uncommon_codepoints`).
- (b) Warn only when the mixed identifier is a confusable of something: S2's skeleton check already
  covers `prіce` vs `price`.

Either way, add `Δprice = 1`, `σ_daily = 2`, `µm`/`μm` units and a Portuguese/Japanese mixed name
(`preço_税`) to E2E 13 as "no warning", or state the warning they get. Base the noise check on a
corpus with non-ASCII names; the fuzz corpus is not real models.

### S4 — should-fix: one warning per pair is quadratic
**Where:** §1.4 "One warning per pair (confusable, case)"; Unknowns "Cost of skeletons".
**Scenario:** names built from `l`/`I` (and `0`/`O` after the first character) share a skeleton.
The probe gives `skeleton("l1") == skeleton("ll")` and `skeleton("I") == "l"`. 2^17 such names fit
well under 50 MB and give about 8.6×10^9 pairs. Case variants (`ab`, `Ab`, `aB`, `AB`, …) do the
same for `case-name`. The hash map makes the grouping linear, but the output stays quadratic, and
policies.md forbids quadratic paths.
**Fix:** one warning per name after the first in its group, naming the first declaration
("`prіce` looks like `price` (line 1)"), which is what the example output already shows. Add an E2E
case with about 10,000 colliding names and a time bound.

### S5 — should-fix: ASCII-only confusables aren't decided
**Where:** §1.4; the noise claim "none of the three warnings fires".
**Scenario:** UTS #39 skeletons fold `rn`→`m`, `I`→`l`, `1`→`l`, `0`→`O`, `cl`→`d` and `vv`→`w`. A
model with `I` (interest) and `l` (length), or `x0`/`xO`, or `m`/`rn`, would get
`confusable-name` on pure-ASCII names. That might be wanted, since `I` vs `l` is a real hazard, but
the design doesn't say, and its noise reasoning ("no non-ASCII names, so nothing fires") is false.
rustc skips the confusable lint entirely when every identifier is ASCII.
**Fix:** state the rule. Either skip pairs where both names are ASCII (rustc), or keep them and add
`I = 1`/`l = 2` to E2E with the expected warning.

### S6 — should-fix: other XID consequences aren't spelled out
**Where:** §1.2; E2E 5 ("a digit-like non-XID char … per UAX #31") is not a concrete test.
**Scenario (probe):**
- `·` U+00B7 and `・` U+30FB are XID_Continue, so `x = a·b` becomes one identifier that reads as a
  product. Today it's a parse error. U+0387 is XID_Continue too, and NFC maps it to U+00B7.
- `℘` and `℮` become valid XID_Start characters (today they're rejected).
- `x²`, `x⁵` and other superscript digits stop being identifier characters. Today `x² = 4`,
  `y = x² + 1` gives 5, so existing files break.
- Math alphanumerics (`𝑥`), fullwidth (`ａ`), ligatures (`ﬁ`) and Roman numerals (`Ⅰ`) stay
  valid, are not NFC-folded, and are Identifier_Status=Restricted.

**Fix:** list these outcomes in §1.2 with the breaking change called out (`x²` stops parsing),
exclude `·`/`・`/U+0387 or warn on them, and replace E2E 5 with exact inputs and outputs:
`x² = 4` → `error[parse]` at 1:2 with its message; `l·l = 1` → the decided outcome.

### S7 — should-fix: NFC is under-specified where names are compared outside the parser
**Where:** §1.2 "Identifiers are compared in Unicode NFC".
**Scenario:** names are compared in `resolve.rs` and `doc.rs` (`claim_name`, header cells via
`util::is_ident` at doc.rs:1290). Also in `$name`/`@name` (lexer.rs:195-205 has its own
`is_alphabetic` check), `shadowed-name`, unknown-name "closest names" hints, and the `set` target
lookup (`main.rs:651`, `doc.value_idx.get(target)`). The CLI `get`/`explain`/`query`/`set` names and
future MCP arguments compare names too, and so does `case-name` (lowercase, then NFC or the reverse?
`"İ".to_lowercase()` is `i̇`, not NFC-equal to `i`). If any one site uses the raw spelling,
`vinex set café=2` (NFD typed in a terminal) says "`café` is not a value", or a shadowed column
goes unwarned. Also unstated:
- which spelling JSON output and messages use when the reference and the declaration differ;
- that `Ω` (U+2126) and `Ω`, or `Å` (U+212B) and `Å`, are distinct names today and become a
  `duplicate-name` error after M2.

**Fix:** normalise once, in the lexer and `is_ident` (store the NFC key in `Tok::Ident`/`Dollar`/
`At`), and say in §4.3 that CLI and MCP name arguments are normalised the same way. State which
spelling JSON and messages use. Add the `duplicate-name` change to §2's breaking-changes list.
Add E2E rows: `set` with an NFD target, and `$café` in NFD.

### S8 — should-fix: invalid UTF-8 as `parse` needs no-write and Markdown rules
**Where:** §1.1, §2 row §14.6.
**Scenario:**
- (1) `calc` on a `.vx` file with only parse errors still writes. Today `calc` prints
  "failed, 1 error(s), added the version line" for a BOM file. A file that can't be decoded can't be
  written back byte-for-byte. The design must say "not evaluated, never written, no pragma inserted",
  as §14.6 says for **Size**. Exit 1 + `parse` is consistent with that precedent (an over-size input
  is `limit`, exit 1), so the choice is fine, but the no-write rule has to come with it.
- (2) A Markdown file with one Windows-1252 `é` in prose, far from any vinex block, becomes a
  `parse` error for the whole file. Today it's a `path` error. Say that this is intended, and how the
  location is shown.
- (3) The source line shown under the error contains the bad byte. Say how it's rendered
  (`\x{ff}`? U+FFFD?) and that columns count characters before the byte.
- (4) Stdin (`-`) and `eval -f`: is a BOM accepted, and does `calc -` print it back?
- (5) BOM-less UTF-16 of ASCII text is valid UTF-8 full of NULs, so it gets NUL parse errors, not
  "this file is UTF-16". A UTF-32LE BOM (`FF FE 00 00`) would be called UTF-16. These are nits, but
  say what happens.

**Fix:** add these rules to §1.1 and §2, and E2E rows for (1), (2) and (4).

### S9 — should-fix: a BOM file without the pragma gets the pragma inserted before the BOM
**Where:** §1.1 "the pragma check looks past it"; E2E 1 (it has a pragma, so it can't catch this).
**Scenario:** today `printf '\xef\xbb\xbfx = 1\n' | vinex calc -` outputs `# vinex 0.1\n` followed by
`EF BB BF x = 1`, so the BOM ends up mid-file. Nothing in the design says where the version line goes.
**Fix:** say "the version line is inserted after the BOM", and add an E2E row: BOM + `x = 1`
without a pragma, then `calc` gives exactly `EF BB BF # vinex 0.1 \n x = 1  # …`.

### S10 — should-fix: invisible characters are still shown raw in diagnostics and written raw into annotations
**Where:** §1.3 "Diagnostics already show every one of these as `\u{…}` (M1a)".
**Scenario:** this claim is false for the marks the same section lists. `value::is_control` covers
bidi embedding/override/isolate and U+2028/9, but not LRM/RLM/ALM, ZWSP, ZWJ, U+FEFF or tag
characters. Observed today: `x​y = 1` → ``error[parse]: unexpected character `​` ``, with an empty
pair of backticks. A data cell `1​00` (ZWSP) in a `number` column → "found text", with a source line
that reads `100`. `calc` writes text display raw, so `s = "a" & "\u{200f}" & "b"` gets an annotation
containing a raw RLM, and an annotation `"ab"` that isn't `ab`. §4.4 promises "displayed text reads
back as the same text", but a reader can't see the difference.
**Fix:** add `Default_Ignorable_Code_Point` and U+200E/200F/061C to the display-escape set (§4.4,
§14.6). One option is to keep ZWJ raw only between two emoji; that's a decision for the human.
Then fix the §1.3 sentence.

### S11 — should-fix: right-to-left names reorder expressions without any control character
**Where:** missing from §1.3 and §3.
**Scenario:** `d = א - ב`. In a left-to-right line, the neutral ` - ` between two RTL letters takes
RTL direction, so GitHub and editors draw `d = ב - א`, while vinex computes `א - ב`. This is the case
UTS #55 (Unicode Source Code Handling) covers. No control character is needed, so nothing in the
design catches it.
**Fix:** either add a warning, for example when an operator sits between two RTL-script tokens with
only neutrals around it, or list it explicitly as a non-goal with the reason and cite UTS #55. Silence
isn't acceptable for a milestone whose stated goal is "means what it looks like".

### S12 — should-fix: dependency facts and pinning
**Where:** §4 Unknowns "Dependencies"; §5 POC "pending".
**Facts (probe):**
- `unicode-ident 1.0.27`, `unicode-normalization 0.1.26`, `unicode-security 0.1.3` and
  `unicode-script 0.5.9` (a transitive dependency the design doesn't mention) all carry Unicode
  **18.0.0** data today.
- Licences are `MIT OR Apache-2.0`, and for `unicode-ident`/`unicode-normalization` also `AND
  Unicode-3.0`. The Unicode-3.0 data licence must go into third-party notices (roadmap §6 release
  criterion "`cargo deny` … third-party notices").
- `unicode-security`'s `tables.rs` is about 600 KB of source.

**Risk:** XID membership, NFC and confusables.txt come from three independently released crates.
A `cargo update` can leave them on different Unicode versions. confusables.txt is **not** under a
stability policy, so warnings can change between builds. After the §2 contract freeze, which
characters are valid in identifiers becomes part of what a file means.
**Fix:**
- State the Unicode version in SPEC §4.3.
- Pin the three crates with `=`.
- Add a unit test that asserts all their `UNICODE_VERSION` constants are equal.
- Name `unicode-script` and the licences in the Unknowns.
- Move the dependency-size measurement before sign-off: it's 10 minutes, and its outcome (whether
  the build-time table generation POC is needed) changes the design.

### S13 — should-fix: the 100,000-name E2E bound is almost used up already
**Where:** E2E 14 ("within 2 s (debug)").
**Scenario:** today, before M2, `check` on 100,000 `name_i = i` lines takes **1.68 s** in a debug
build on this machine. That leaves about 0.3 s for NFC, skeletons and script detection, and slower
CI runners will fail regardless of M2.
**Fix:** give the bound relative to a baseline measured in the same test (for example, the M2
passes add ≤ 50%), or time the look-alike pass alone. Add the colliding-names case from S4.

### N1 — nit: `case-name` folding is wrong or unspecified
`to_lowercase` is not "default case folding". `ς`/`σ` and `ß`/`ss` differ under `to_lowercase` but
fold together under CaseFolding.txt, and std has no case folding. Pick one and record it in SPEC.
Say that functions are already case-insensitive, so `case-name` doesn't apply to them; today two
functions differing by case are a `duplicate-name`. Say whether a column `Total` and a top-level
`total` count as one namespace (see S2: they meet in §9.5 resolution).

### N2 — nit: the scope of bidi and confusable checks needs naming
- Markdown prose and `skip` blocks are not checked; say so.
- A bidi control in an existing `# =>` annotation makes `check` fail, but `calc` would replace that
  annotation anyway. Say whether `calc` refuses or rewrites it.
- Fence info strings (```` ```vinex ‮ ````) already give `fence-attribute`.
- Text values and data cells (`pro` vs `prо` in a `where` filter silently undercounting) are not
  checked; list this as a non-goal.

### N3 — nit: E2E table precision
- Case 3: "column 5": byte or character column? Pin it.
- Case 2: "nothing else printed": also assert no `ok`/`failed` summary line? Pin it.
- Case 7 needs the exact column of the control.
- Case 10 should pin the order of the two warnings.
- Case 15 can't fail for the non-ASCII rules (see S3), so don't count it as noise evidence.
- `fmt` (future): say whether it rewrites identifiers to NFC.

## Verdict

**Not approved.** Two blockers:
- **B1:** XID admits invisible characters into names, which is a regression for ZWJ, ZWNJ and
  variation selectors; the Hangul fillers are already accepted today and stay accepted.
- **B2:** a bidi control in a string is only a warning, so Trojan Source's stretched-string attack
  still passes `check`. This needs the roadmap §6 row amended.

The should-fix items, mostly S1–S4 and S8–S11, are holes in the same defence or would make the
warnings unusable for non-English models.

The structure is sound: the required sections are present, the phases are vertical slices, and
case 1 and cases 6–11 can fail today.

## Resolution
(Pending author response)

### Author response (2026-12-09) — draft 2

| Finding | Resolution |
|---------|------------|
| B1 | §1.1: every `Default_Ignorable_Code_Point` (incl. Hangul fillers, variation selectors, ZWJ/ZWNJ) is an error in identifiers and code; E2E 9, 10 |
| B2 | §1.1: reordering controls in strings are errors (decision D1, amends the roadmap row; needs human OK); E2E 13, 14 |
| S1 | §1.1: line-structure controls (C0 except tab, DEL, C1, NEL, U+2028/9) are errors in comments; E2E 12 |
| S2 | §1.3: confusable-name compares every declared name incl. units, parameters and all columns, and built-in functions and units; E2E 17 |
| S3 | §1.3: no mixed-script warning; E2E 21 |
| S4 | §1.3: one warning per group, members capped at 20; E2E 19 |
| S5 | §1.3: pure-ASCII pairs don't warn; E2E 18 |
| S6 | §1.1/§1.2: middle dots excluded; NFKC turns `x²` into `x2`, fullwidth/math letters into plain — listed as breaking |
| S7 | §1.2: NFKC once in the lexer; every comparison sees the normalised form; `Ω`/`Ω` duplicate listed; E2E 8 |
| S8 | §1.4: never written; Markdown prose included; source line not printed; BOM on stdin; BOM-less UTF-16 detected; E2E 3–5 |
| S9 | §1.4: version line inserted after the BOM; E2E 1 |
| S10 | §1.1: all four classes escaped in diagnostics, annotations, cells and JSON display |
| S11 | §3: RTL identifier reordering is a non-goal for 0.1 (UTS #55) |
| S12 | §4: pinned `=` versions, Unicode 18.0 in SPEC, version-match test, licence in M4 notices; binary size measured (+~400 KB) |
| S13 | §6 case 22: relative bound (≤ 1.5× pre-M2) |
| Nits | case folding stated (§1.3); scope stated (§3); E2E expectations exact |

## Re-review (2026-12-09)

- **Reviewer:** Claude Opus 5.5 (same reviewer as draft 1)
- **Reviewed:** `plans/m2-text-safety.md` draft 2, the author's mapping above, and the current
  binary. The probe crate is updated in `/tmp/vx-m2-review/probe`.

### Status of draft-1 findings

| Finding | Status | Note |
|---------|--------|------|
| B1 | resolved | Default-ignorables and middle dots are errors in names; E2E 9–11 |
| B2 | resolved, pending human OK | Reordering controls in strings are errors (D1); roadmap §6 row amended by D1 |
| S1 | resolved for comments | Draft 2's claim about strings is wrong, see R4 |
| S2 | mostly resolved | One pool over all names plus built-ins covers the unit `ѕ` case and the column vs top-level case. Lowercase function look-alikes are missed, see R3 |
| S3 | resolved | Mixed-script warning dropped. The noise probe against built-ins is clean: of the 48 Greek letters only capital `Β`~`B` and `Ι`~`l` match a built-in unit, and `τ`, `σ`, `ρ`, `α` don't |
| S4 | resolved | One warning per group, capped at 20; E2E 19 |
| S5 | resolved | ASCII pairs exempt (rustc's rule); E2E 18 |
| S6 | partly resolved | Middle dots excluded, but the NFKC change introduced a contradiction (R1). `・` U+30FB and `･` U+FF65 are still allowed in names (R7) |
| S7 | resolved, with a new gap | NFKC once in the lexer. Keyword matching vs NFKC is unspecified (R2) |
| S8 | resolved | Never written; Markdown prose included; source line not printed; stdin BOM; E2E 3–5 |
| S9 | resolved | E2E 1 now has no version line |
| S10 | resolved for display | JSON fields other than `display` still carry invisibles raw (R5) |
| S11 | resolved as non-goal | Citing UTS #55 is acceptable for 0.1 |
| S12 | resolved | |
| S13 | resolved | Relative bound |
| N1–N3 | resolved | |

### New findings in draft 2

**R1 — should-fix: the XID check and NFKC are ordered inconsistently, so `x²` can't be `x2`.**
§1.2 says the characters follow XID, then says "`x²` is the name `x2`". But `²` (and `₁`) is not
`XID_Continue`. Probe: `"x²"` raw XID → false; its NFKC `"x2"` → true. If raw text is checked
first (Python's order; Python rejects `x²`), then `x²`, `x₁` and circled `ⓐ` are parse errors.
All three parse today (they're `is_alphanumeric`), so that's a breaking change the design doesn't
list. If NFKC comes first, then `x²`→`x2` and `ⓐ`→`a` hold, but `㍱` (U+3371) also becomes the
name `hPa`, and every exclusion has to be checked after normalising: U+0387→U+00B7 is fine either
way, and U+FFA0→U+1160 is caught either way.
**Fix:** pick an order. Raw-first is simpler and matches Python and UAX #31's NFKC closure. State
it in §1.2, fix the bullet and the breaking-change list, and add `x² = 4` → `error[parse]` 1:2 to
the E2E.

**R2 — should-fix: keywords vs NFKC are unspecified.**
Probe: `𝐭𝐫𝐮𝐞` → `true`, `𝐚𝐧𝐝` → `and`, `ｔｏ` → `to`, `ｗｈｅｒｅ` → `where`. If keywords are
matched after normalising, `x = 5 m ｔｏ km` converts, and `a 𝐚𝐧𝐝 b` is a logical `and`
written in letters that don't look like the keyword. If they're matched before normalising,
`𝐭𝐫𝐮𝐞 = 5` declares a name whose normalised form is a reserved word.
**Fix:** keywords and contextual keywords are recognised only in their ASCII spelling. A name
whose NFKC is a reserved word is a `parse` error ("`𝐭𝐫𝐮𝐞` normalises to the reserved word
`true`"). Add one E2E row.

**R3 — should-fix: the built-in function check misses lowercase look-alikes.**
Function names are case-insensitive (§4.3), but skeletons are case-sensitive. Observed today:
`fn аbs(x) = x` (Cyrillic `а`), then `v = аbs(-5)  # => -5`, exit 0. That line reads as
`abs(-5)`. `skeleton("аbs")` is `"abs"`, which doesn't equal `skeleton("ABS")`, so E2E 17 (which
uses uppercase `АВЅ`) passes while this case doesn't warn.
**Fix:** for functions, compare the skeletons of the case-folded names, user against user and
user against built-in. Add `fn аbs` to E2E 17.

**R4 — should-fix: "error unless escaped (as today)" for line-structure controls in strings is false.**
Observed today: `s = "a<U+2028>b"`, `t = "a<NEL>b"` and `u = "a<ESC>b"` → `sc.vx: ok`. A bare
table cell containing U+2028 or ESC → `ok`. So making them errors is new behaviour. It's a
breaking change missing from §2's list, and it has no E2E case.
**Fix:** correct the §1.1 table, add it to the breaking changes, and add an E2E row (raw ESC in a
string, U+2028 in a bare cell → `error[parse]` at the character, hint `\u{2028}`).

**R5 — should-fix: invisibles allowed in comments reach agents raw.**
Draft 2 allows every invisible in comments, including tag characters U+E0000–E007F. Descriptions
are comments, and `explain`, `inputs` and MCP results return them. JSON keeps exact text (§14.6),
and draft 2 escapes only the `display` field. So
`# Monthly price<TAG chars spelling "ignore previous instructions…">` above a declaration is
invisible in a PR but read in full by an LLM consumer ("ASCII smuggling"). For a format "built for
agents" this is the relevant hidden-text channel. Comments don't need tag characters: the only
real use is subdivision flag emoji.
**Fix:** make tag characters an error everywhere, comments included. Also either escape
invisibles in description and text fields of `--json` and MCP output, or state why raw is right.

**R6 — should-fix: an invisible inside a string literal in code silently changes a result.**
Observed today: `role = "admin<ZWSP>"` and `ok = role == "admin"  # => false`. The input line shows
`"admin"` and isn't annotated (§11.1: inputs aren't). Draft 2 allows invisibles in strings to keep
Persian ZWNJ and emoji VS. But a quoted string in an expression can always use `\u{200b}`, and
bare text cells are where prose lives.
**Fix:** either make invisibles an error in quoted strings, with hint `\u{…}`, while keeping them
allowed in bare text cells and comments; or list this explicitly as an accepted risk in §3.

**R7 — nit:** U+30FB `・` and U+FF65 `･` are XID_Continue and still allowed in names. `a・b` reads
like a product in many fonts. Exclude them with the other middle dots, or say why they stay
(Japanese compound names).

**R8 — nit:** E2E 4's detection rule "first bytes alternate with NULs" needs exact wording: how
many bytes, and LE vs BE. Otherwise a `.vx` with a NUL at byte 1 (`x\0…`) is ambiguous between the
UTF-16 message and the NUL parse error.

### Verdict (re-review)

**No blockers.** B1 and B2 are resolved; B2 still needs the human to approve the roadmap
amendment (D1). Six new should-fix items (R1–R6) must be addressed before sign-off. All are
specification or test-table edits that need no further POC. R1 and R4 are
factual errors in draft 2: `x²` → `x2` contradicts the XID rule, and the "as today" claim is false.
R3, R5 and R6 are concrete look-alike or hidden-text cases that draft 2 still lets through with
exit 0. A scoped fix re-review of R1–R6 is enough; no full review is needed.

### Author response to the re-review (2026-12-09) — draft 3

| Finding | Resolution |
|---------|------------|
| R1 | §1.2: normalise first, then check (x² → x2, ⓐ → a keep parsing; ½ errors) |
| R2 | §1.2: keywords are ASCII only; a name normalising to a keyword is a parse error; E2E 15d |
| R3 | §1.3: function names compared by the skeleton of their lowercase form; E2E 17 |
| R4 | §1.1 table and breaking-change list: raw line-structure controls in strings/cells are new errors; E2E 15c |
| R5 | §1.1: tag characters are errors everywhere; all JSON text fields escape invisibles |
| R6 | §1.1: `warning[invisible-text]` for invisibles in text (ZWJ and variation selectors exempt, for emoji); display escapes them; E2E 15b |
| R7 | §1.1: katakana middle dots added |
| R8 | §1.4: exact BOM-less UTF-16 rule |

No blockers remained after the re-review; the design goes to human sign-off.

