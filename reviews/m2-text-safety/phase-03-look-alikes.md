# Phase 3: Look-alike names

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 5a59c69..4c1d350 (`git diff 49f5be6..4c1d350`)
- **Date:** 2026-12-09

## Changes
- `src/lookalike.rs` (new): `confusable-name` (UTS #39 skeletons, union–find, built-ins), `case-name`
- `src/emoji.rs` (new): `RGI_Emoji_ZWJ_Sequence` table (261 entries)
- `src/doc.rs`: `doc.names` (every declared name and where it is written); `Source::loc` by binary search
- `src/text.rs`: ZWJ exempt only inside a recognised sequence; `unicode-security` version asserted
- `src/report.rs`: look-alike warnings added to `analyze`; ASCII fast path in `underline`; JSON `file` exact
- `src/main.rs`: JSON `file` and `get` error `name` exact; `set`/`resource` messages escaped
- `src/markdown.rs`: ```` ```Vinex ```` (any ASCII case) is a `fence-attribute` error
- `src/units.rs` (`Registry::names`), `src/files.rs`, `src/value.rs`, `src/lib.rs` (small)
- `Cargo.toml`: `unicode-security =0.1.3` moved to normal dependencies
- `SPEC.md` §4.3, §4.4 (text row), §12.1, §14.3, §14.5
- `tests/cli.rs` (`json_fields_have_one_form_each`), `tests/text.rs` (`PENDING` emptied)

## Gates
- [x] test + clippy + fmt passed at 4c1d350 (re-run by the reviewer; case 22 printed 3.62 against the bound 4.44)
- [x] `calc --check SPEC.md` ok; `check --json` over SPEC.md, README.md, `examples/*`: no `confusable-name` or `case-name`

## Checklist
- [ ] Delivers what the phase file asks for — cases 16–22 pass, but the comparison set misses keywords and declared units' plural aliases, and a decoy name silences a warning (B1–B3)
- [x] TDD compliance — every behaviour in the diff has a unit or E2E test; the commits put tests and code together
- [ ] Matches SPEC.md — §4.3's "a declared name (`fn abs`) takes its place" doesn't match evaluation, where `ABS(…)` still calls the built-in (S2)
- [ ] Edge cases — accented, Greek-prefixed and Japanese names put the warning on the wrong name with the wrong hint (S1); look-alike fence words (S3); cell references (S4)
- [x] Errors: codes and locations right, also in indented Markdown fences (8:10 under `   | b | Β |`)
- [x] No panics found; linear on every large input tried (below)

## Findings

### B1 — blocker: a decoy name silences `confusable-name` for a function
**Where:** `src/lookalike.rs`, `Member::id` and the `seen` set in `confusables` (the non-ASCII loop).
**Scenario:**
```
# vinex 0.1
price = 1
fn f(РRICE) = 1              # decoy: Cyrillic Р, a parameter (its own case-name scope)
fn рrice(x) = x * 1000       # Cyrillic р
y = рrice(price)
```
`vinex check` → `ok`, **no warning**. Without the decoy line → `warning[confusable-name]: `рrice` looks like `price``.
A declared function's id is its uppercase (`РRICE`), which equals the decoy parameter's id (as written, `РRICE`).
`seen.insert` fails, so `fn рrice` is never a member and its lowercase key `price` is never registered. If the decoy is a
top-level value, the only thing printed is a `case-name` between the decoy and the function, which never mentions `price`.
Related (nit-level): `ABS = 1`, `АВЅ = 2`, `аbs = 3` gives no warning for `аbs`, though `аbs = 3` alone warns against
the built-in `ABS`. The value `ABS` takes the built-in function's id `ABS`.
**Fix:** dedupe by (name as written, is-function), or by name, and merge keys rather than dropping a member. Better: see S2.
Declared functions are case-sensitive in evaluation, so only *built-in* functions should get the lower/upper keys and
the uppercase id. Add a test with a decoy of each kind (value, parameter, column) before the function.

### B2 — blocker: look-alikes of keywords are accepted silently
**Where:** `src/lookalike.rs`, `builtins()`. The comparison set has functions and units but no reserved words or contextual keywords.
**Scenario:**
```
# vinex 0.1
truе = false                 # Cyrillic е
blаnk = 0                    # Cyrillic а
x = IF(truе, 1, 2)
y = IF(ISBLANK(blаnk), 1, 2)
```
`vinex check` → `ok`, no diagnostic. `calc` writes `x = IF(truе, 1, 2)  # => 2` and `y = … # => 2`. The line reads as
`IF(true, 1, 2)` and gives 2. Phase 2 made `𝐭𝐫𝐮𝐞` (NFKC) a `parse` error. The Cyrillic spelling is the same attack and
gets through. (`nоt` warns only because `NOT` is also a function.)
**Fix:** add `and or not true false blank` and the contextual keywords (`to where sort by asc desc select limit`) to the
comparison set. For reserved words, make it the phase-2 `parse` error ("looks like the keyword `true`"). Contextual
keywords are legal names, so `confusable-name` "looks like the keyword `limit`" is enough there. SPEC §4.3 and the design
(§1.3 lists built-in functions and units only) need the same change.

### B3 — blocker: declared units' plural aliases are not compared
**Where:** `src/doc.rs` unit declaration (`self.site(&name, NameKind::Unit, …)`). `Registry::define` also registers
`{name}s`, but only `name` is recorded. Built-in units are compared with all their aliases.
**Scenario:**
```
# vinex 0.1
unit seat
unit ѕeats = 2 seat          # Cyrillic ѕ
x = 10 seats
y = 10 ѕeats
z = x == y
```
`vinex check` → `ok`, no warning. `calc` writes `z = x == y  # => false`. `10 ѕeats` reads as `10 seats` and is 20 seats.
This is SPEC's own `unit seat` pattern.
**Fix:** record the plural alias as a `Unit` site at the same place (or compare each unit by its name and its alias). Add this case to the unit test.

### S1 — should-fix: in non-English names the warning goes on the legitimate name, and the hint names its legitimate accent
**Where:** `src/lookalike.rs` `warning()`: anchored at the group's first non-ASCII name, hint on that name's first non-ASCII character.
**Scenario:**
```
größe = 1
größе = 2        # Cyrillic е
```
→ `2:1: `größe` looks like `größе` (line 3)`, hint ``größe` contains U+00F6 (Latin)`. The caret is on the honest name and
the hint points at `ö`, which is fine. The Cyrillic `е` is never named. Same for `preço`/`preçо` (hint U+00E7),
`ação`/`аção`, `Δprice`/`Δprіce` (hint U+0394 Greek). An agent following the warning would rename the honest name. These
are exactly the realistic Portuguese, German and maths models the design wants quiet and correct.
**Fix:** anchor at the group's second name in file order (as `case-name` does), or at each name after the first. Make the
hint name the first character where the anchor differs from the name it is compared with, e.g.
"`größе` has U+0435 (Cyrillic) where `größe` (line 2) has U+0065". Deviation 1 (script, not the character name) is fine
once the character is the right one.

### S2 — should-fix: "a declared name takes the place of the built-in one" is not what evaluation does; declared functions are case-sensitive
**Where:** SPEC §4.3 (new text, and the existing "Function names are case-insensitive (`SUM`, `sum` and `Sum` are the same)"), `src/lookalike.rs` rule 4, `Member::function` for declared functions.
**Scenario:**
```
fn abs(x) = 7
y = ABS(-1)      # => 1   (built-in)
z = abs(-1)      # => 7   (declared)
```
Also `fn Sum(x) = 7`, `y = SUM(1)` → 1, `z = Sum(1)` → 7, `w = sum(1)` → 1. No diagnostic in either file, and `fn foo` +
`FOO(2)` is `unknown function`. So declared functions are case-sensitive and do not replace the built-in. With `fn abs`
declared, `fn АВЅ(x)` is reported as "looks like `abs` (line 1)" only, while `ABS(…)` still calls the built-in it looks
like. Treating declared functions as case-insensitive in the look-alike code also causes B1.
**Fix:** decide the language rule first (SPEC §4.3), then align the code:
- either declaring a function whose name is a built-in in any case is an error ("`abs` is a built-in function"), or
- it replaces the built-in for every spelling, or
- at least a `case-name`-style warning: "`Sum` differs only by case from the built-in function `SUM`".

Then compare declared functions as written (one key, exact id) and keep lower and upper keys for built-ins only.
Deviation 4 should be dropped or rewritten to match.

### S3 — should-fix: a look-alike fence word silently turns a block off (item 6's own rationale)
**Where:** `src/markdown.rs` `disguised` (ASCII case and invisibles only).
**Scenario:** `f.md` = ```` ```vіnex ```` (Cyrillic `і`) / `x = 1 + 1  # => 3` / ```` ``` ````. `vinex calc --check f.md` → `f.md: ok`.
The block renders as a vinex block and its wrong annotation passes CI. The same happens with `vınex` (dotless ı), `vinеx`,
`ｖｉｎｅｘ`, `ⅴinex` and `VİNEX`. Only `Vinex` and `VINEX` are caught.
**Fix:** treat the first word as disguised when its skeleton (after removing invisibles, NFKC and case folding) equals the
skeleton of `vinex`. Test each spelling above.

### S4 — should-fix (grids are unstable in 0.1; may be deferred with a note): a look-alike of a cell reference
**Where:** comparison set; grids resolve cell-shaped names to cells (SPEC §10.1).
**Scenario:**
```
А1 = 100                    # Cyrillic А
grid g
  A1: 1
  B1: = А1 * 2              # => 200 (reads as A1 * 2)
  B2: = A1 * 2              # => 2
```
`check` → ok, no warning.
**Fix:** when a file has grids, warn a non-ASCII name whose skeleton is cell-shaped (`[A-Z]+[0-9]+`, after the uppercase
key) with "looks like the cell reference `A1`". Or note the gap in the roadmap's grid work.

### S5 — should-fix (needs a human decision; the rule predates M2): `case-name` noise in physics and engineering models
**Where:** SPEC §4.3 `case-name`; `src/lookalike.rs` `case_names`.
**Scenario:** `T = 300`, `t = 5`, `m = 2`, `M = 0.018`, `n = m / M`, `V = 0.0224`, `v = 3`, `P = 101325`, `p = 0.05` →
4 `case-name` warnings (`t`/`T`, `M`/`m`, `v`/`V`, `p`/`P`). Upper and lower case single letters are standard
notation (temperature/time, molar mass/mass, pressure/probability). None of the noise corpus (SPEC, README, examples,
fuzz seeds) is a physics model, so the noise check couldn't see this.
**Fix:** exempt names of one character from `case-name` (their case difference is visible and usually deliberate), or
accept the noise explicitly in SPEC. User-visible, so it needs sign-off either way.

### N1 — nit: the ZWJ exemption ignores modifiers that break the sequence
**Where:** `src/text.rs` `in_zwj_sequence` skips every VS15, VS16 and skin tone.
**Scenario:** `t = "🏳︎‍🌈"` (VS15, text presentation) and `t = "🏳🏻‍🌈"` (skin tone on a non-modifier base): no
`invisible-text`. Both render as separate glyphs, the same as without the joiner, so `"🏳︎‍🌈" != "🏳︎🌈"` though they
look identical. `👍🏻‍👍` correctly warns.
**Fix:** skip a skin tone only after an `Emoji_Modifier_Base`. Skip VS16 only, never VS15, inside a ZWJ sequence. Then
SPEC's "whatever the skin tones and variation selectors" becomes "with skin tones on the emoji that take them and VS16".

### N2 — nit: `case-name` uses the std library's Unicode tables, which no test pins
**Where:** `src/lookalike.rs` `fold` (`char::to_lowercase`/`to_uppercase`); `text::tests::unicode_versions_match_the_spec`.
**Scenario:** the pinned toolchain 1.100.1 has `char::UNICODE_VERSION == (18, 0, 0)` today. A toolchain bump to
Unicode 19 would change `case-name` silently while the test stays green. (I checked `fold` against Python's
`casefold` + NFC over every assigned code point after NFKC: same equivalence classes, 0 differences.)
**Fix:** `assert_eq!(char::UNICODE_VERSION, (18, 0, 0))` in that test.

### N3 — nit: Greek letters that warn on their own or beside a common Latin name
**Scenario:** `p = 0.05`, `ρ = 0.8` → `ρ` looks like `p`. The same for `ν`/`v`, `γ`/`y`, `υ`/`u` and `ο`/`o`. `Β = 1`
alone → "looks like the built-in unit `B`"; `Ι = 1` → unit `l`. These are true confusables under UTS #39. Still,
`p`/`ρ` share a statistics model and `v`/`ν` a physics one. Case 21 doesn't include them. (`α β δ μ σ τ φ ω Δ Σ Ω μs kΩ`
and Russian/Japanese/Portuguese names are quiet, apart from katakana/kanji pairs like `カ`/`力`, which are true positives.)
**Fix:** a sentence in SPEC §4.3 naming them, and a hint such as "rename one (`rho`)".

### N4 — nit: look-alike warnings have `"name": null` in JSON
**Where:** `src/lookalike.rs` (`name: None`); SPEC §14.3 says `name` lists the declarations involved.
**Scenario:** `check --json` on `price`/`prіce` → `"name": null`. An agent has to parse the message to find which declaration to rename.
**Fix:** set `name` to the anchor (and the others, comma-separated, as §14.3 does).

### N5 — nit: other fence near-misses
**Scenario:** ```` ```vinex,isolated ````, ```` ```vinex-isolated ````, ```` ```vinex.isolated ````, ```` ```{vinex} ````
with a wrong `# =>` → `calc --check` ok (prose).
**Fix:** a first word that starts with `vinex` followed by punctuation could be `fence-attribute`. Optional: these are typos, not disguises.

### N6 — nit: the SPEC console example is not the output of its file
**Where:** SPEC §4.3 console block.
**Scenario:** `conf.vx` = `price = 1` / `prіce = 2`, with no version line, also prints `warning[pragma]`, and line
numbers shift by one with a pragma. Fine as a fragment, but readers copy it.
**Fix:** show the pragma line in the file, or say the output is abridged.

### N7 — nit: fuzzing skipped the targets that run the new code
**Scenario:** the phase ran `lexer` and `document`. `lookalike::check` runs only in `analyze` (the `calc` target), and the
fence change is in `markdown`. I ran `calc` and `markdown` (CI flags, 100 s each, corpus copies plus look-alike
seeds): `calc` 32,878 runs, `markdown` 39,075 runs, no finding. Record both in the phase file's fuzz notes, and run them
after the fixes.

### Performance (no finding; recorded)
Debug, M1 Pro, `check`, phase-2 end `49f5be6` → `4c1d350`:

| Input | Before | After |
|-------|--------|-------|
| case 22 (100,000 names, `v`/`α`) | 1.87 s | 2.14 s |
| 100,000 names `x̱N` (a combining mark: no per-character cache) | 1.87 s | 2.40 s |
| 100,000 names of two distinct CJK characters each | 2.15 s | 2.61 s |
| 20,000 names of 100 × `α` | 2.18 s | 3.67 s |
| 20,000 names of 60 × `x̱` | 2.09 s | 4.56 s |
| 40,000 names of 60 × `x̱` | 4.20 s | 9.14 s |
| 2,000 names of 2,000 × `x̱` (12 MB) | 5.48 s | 12.99 s |
| one name of `x` + 100,000 × (U+0331 U+0301) | 0.19 s | 0.40 s |

The slowdown is linear (twice the names, twice the time) but reaches 2.2–2.4× on long names with combining marks,
past case 22's 1.5× bound for that shape of input. Not a blocker, because case 22 defines the bound. The full-skeleton
fallback is the cost; a per-name cache of skeleton segments split at characters with combining class 0 would remove most of it.
The skeleton cache matched the full `unicode_security::skeleton` on 3,000,000 random names of 1–4 characters, drawn from
73,198 NFKC-stable letters and marks: 0 differences.

### Verified, no finding
- Cross-scope cases from the design: value/column, column/column (same and different tables), parameter/value,
  parameter/parameter, table/grid, unit/value, unit/unit, `excel` tables, typed and computed columns, multi-line declarations,
  Markdown shared blocks (file line numbers right), indented fences (columns right).
- Built-ins: `АВЅ`, `аbs`, `ЅUM`, `ѕum`, `ꓢUM` (Lisu), `ꮪum` (Cherokee), `mіn` (both function and unit), `ѕ`, `һ`, `һr`,
  `һours`, `kɡ`, `ЕUR`, `UЅD`, `В`. NFKC spellings of built-in units (`ⅿ`, `ｍ`, `mⅰn`) are the existing `define` error.
- `case-name`: `ß`/`ẞ`/`SS`, `σ`/`ς`/`Σ` (also in one function's parameters), `İ` vs `i` (no warning, as in Unicode
  default folding), `ı` vs `I`/`i` (no `case-name`; `ı`/`i` is `confusable-name`). Scopes match SPEC.
- Determinism: built-ins sorted, groups and members sorted by place, hash maps used only for lookups.
- JSON: every output goes through `print_json`, which escapes dangerous characters as JSON escapes, so exact `file` and
  `name` stay terminal-safe. Checked with a file `f​‮.vx` and a `get`/`set` argument with U+202E.
- Emoji: RGI sequences from Emoji 13–17 (handshake with tones, kiss with tones, `🐦‍🔥`, `🍋‍🟩`, `🙂‍↔️`, `🧑‍🧑‍🧒‍🧒`, `🏃‍➡️`)
  don't warn. `👨‍👨`, `👍🏻‍👍`, `x‍y` and a family of five do.

## Verdict
**CHANGES REQUESTED** — 3 blockers (B1 decoy suppression, B2 keyword look-alikes, B3 unit plural aliases), 5 should-fix.

### User-visible deviations — reviewer's view
1. Script instead of character name in the hint: fine, but the character must be the differing one (S1).
2. Functions compared in lower and upper case: right for built-ins, wrong for declared functions, which are case-sensitive in evaluation (S2; root of B1).
3. Messages; `case-name` at the second name: fine. Consider anchoring `confusable-name` the same way (S1).
4. A declared name replaces the built-in: reject as written. Evaluation doesn't replace it (`ABS(-1)` still calls the built-in) (S2).
5. JSON `file` and `name` exact: fine. The bytes stay safe through `print_json` (verified).
6. Joiner exempt only in RGI ZWJ sequences: fine. Tighten which modifiers are skipped (N1).
7. ```` ```Vinex ```` in any case is `fence-attribute`: fine. Extend it to look-alike spellings (S3).

## Resolution
"Rule" marks a change to a user-visible rule (S2, S5 on the coordinator's recommended option; the human confirms them with the PR).

- **B1** — fixed in `9970384`: declared names, functions included, are compared as written (exact id); only built-in functions get lower- and uppercase keys; a value `ABS` no longer hides the built-in. Test: decoy as value, parameter and column.
- **B2** — fixed in `9e2d1bf` (**rule**): a name whose UTS #39 skeleton is a keyword's (reserved or contextual) is `error[parse]` "looks like the keyword `true`; keywords are ASCII", wherever a name is read. Case 22 stays at 3.74–3.86 (cheap prefilter).
- **B3** — fixed in `acda2b3` (**rule**): a declared unit is compared by its name and its registered plural, as one member; message "looks like `seats` (plural of `seat`, line 1)".
- **S1** — fixed in `0396866` (**rule**): the warning is on the declared name that mixes scripts most (later on a tie); the hint names the first character where it differs from the name that mixes them least: "`größе` has U+0435 (Cyrillic) where `größe` (line 2) has U+0065".
- **S2** — fixed in `e8ff211` (**rule**): `fn abs`, `fn Sum` are `error[duplicate-name]` "`abs` conflicts with the built-in function `ABS`" (SPEC §4.3, §6.2); the "declared name takes the built-in's place" rule is removed; phase deviation 4 withdrawn.
- **S3** — fixed in `02cc86e` (**rule**): a fence word that reads as `vinex` after removing invisibles and marks, NFKC and case, or whose skeleton is `vinex`'s (`vіnex`, `vınex`, `vinеx`, `ｖｉｎｅｘ`, `ⅴinex`, `VİNEX`) is `fence-attribute`.
- **S4** — deferred in `19c6802`: grids are unstable in 0.1; SPEC §4.3 says a name that only looks like a cell reference isn't reported in 0.1, and the roadmap's "not covered" grid item carries it.
- **S5** — fixed in `e92cf76` (**rule**): `case-name` only when both names are at least three characters (`T`/`t`, `m`/`M` are quiet); SPEC §4.3.
- **N1** — fixed in `0735463` (**rule**): inside a ZWJ sequence only VS16 and a skin tone on an `Emoji_Modifier_Base` are kept; VS15 or a misplaced tone breaks it. All 1,614 RGI ZWJ sequences checked quiet.
- **N2** — fixed in `2e4e56d`: `char::UNICODE_VERSION == (18, 0, 0)` asserted; SPEC §4.1 lists case folding, skeletons and emoji data under Unicode 18.0.
- **N3** — accepted, documented in `22c6ce7`: SPEC §4.3 names the Greek letters that warn (`ρ`/`p`, `ν`/`v`, `γ`/`y`, `υ`/`u`, `ο`/`o`; `Β`, `Ι` alone) and says to spell one out.
- **N4** — fixed in `4cdbd16` (**rule**, JSON): `name` is the warned name, then the group's other declared names (at most 20); text output doesn't add an "affects" line for them.
- **N5** — fixed in `0a8cb05` (**rule**): `vinex` followed by punctuation (`vinex,isolated`, `vinex-isolated`, `vinex.isolated`) or braced (`{vinex}`, `{.vinex}`) is `fence-attribute`.
- **N6** — fixed in `0396866`: the SPEC example shows the file with its version line and the full output (checked against the binary).
- **N7** — done: `calc` 66 s (22,347 runs), `markdown` 66 s (25,979), `lexer` 66 s (1,604,166), `document` 66 s (31,736), CI flags, after all fixes: no finding.
- Performance (combining-mark-heavy names): recorded, not changed (linear; case 22 defines the bound).

Noise re-run after the fixes (58,858 files): `confusable-name` 0, `case-name` the same 11 corpus true positives; no keyword look-alike error in SPEC, README or examples.

## Fix re-review (2026-12-09)

Scoped to `git diff 4c1d350..133a8c3`, debug build at 133a8c3. I re-ran the original scenario files and probed the changed rules for regressions.

| Finding | Status | What was run → seen |
|---------|--------|---------------------|
| B1 decoy | **verified** | `price`, `fn f(РRICE)`, `fn рrice` → `confusable-name` on `рrice` (hint U+0440 vs U+0070). With the decoy as a value: confusable and case-name. A column `ТОТАL` decoy before `fn tоtal`: warns. `ABS`/`АВЅ`/`аbs`: `аbs` warns and lists the built-in. |
| B2 keywords | **verified** | `truе = false` and its use → `error[parse]` "looks like the keyword `true`" at both places. The same for `blаnk`, `lіmit`, `tо`, `аsс`, a column `truе`, a parameter `fаlse`, `unit оr`. No noise: Greek `το`, `ος`, `η` and Russian `то`, `по`, `на` stay names. |
| B3 plural | **verified** | `unit seat` + `unit ѕeats` → "looks like `seats` (plural of `seat`, line 2)"; `unit ѕeat` after a use of `seats` also warns. |
| S1 anchor/hint | **verified** | `größе`, `preçо`, `Δprіce` are now warned, and the hint names the Cyrillic character and the Latin one it replaces. With the impostor first (`ѕеа`/`sea`, `рrice`/`price`), the warning is still on the impostor. |
| S2 built-in names | **verified; rule sound** | `fn abs`, `fn Sum` → `duplicate-name` "conflicts with the built-in function". Values, columns and parameters named `count`, `day`, `text`, `min`, `first`, `len`, `sum` stay legal and quiet. Making the conflict an error removes the evaluation split, which is the right fix. |
| S3 fence look-alikes | **verified** | `vınex`, `vіnex`, `vinеx`, `ｖｉｎｅｘ`, `ⅴinex`, `VİNEX`, `vínex`, `vinеx isolated` → `fence-attribute`. `vinexlog`, `vine`, `text`, `console`, `rust` stay prose. `vlnex` (ASCII typo) stays prose; acceptable. |
| S4 cell refs | **deferred, accepted** | Grids are unstable in 0.1; SPEC §4.3 and the roadmap record it. |
| S5 short names | **verified; rule sound** | `T`/`t`, `m`/`M` are quiet (`phys.vx` ok); `abc`/`ABC` and `Total`/`total` still warn. A three-character threshold keeps maths notation quiet and still catches word names. |
| N1 emoji | **verified** | `🏳︎‍🌈`, `🏳🏻‍🌈`, `👨︎‍💻`, `👨🏻‍👩` warn. `🏳️‍🌈`, `👨🏿‍🦰`, `🫱🏻‍🫲🏿`, `🧑🏻‍❤️‍💋‍🧑🏼`, `🏃🏽‍♀️‍➡️`, `🧔🏻‍♂️`, `⛹🏻‍♀️`, `👁️‍🗨️` are quiet. |
| N2 | verified | `char::UNICODE_VERSION` asserted. |
| N3 | accepted | Documented in SPEC §4.3. |
| N4 JSON name | **verified** | `"name": "prіce, price"` and `"Price, price"`. |
| N5 punctuation | **verified** | `vinex,isolated`, `vinex-isolated`, `vinex.isolated`, `vinex_isolated`, `vinex;`, `{vinex}`, `{.vinex}` → `fence-attribute`. |
| N6, N7 | accepted | SPEC example updated; the author's fuzz runs are recorded. |

Noise: `check --json` over SPEC.md, README.md and `examples/*` gives `ok`, no errors or warnings, and `calc --check SPEC.md` is ok.
Realistic non-English names were checked: Greek letters, Portuguese, German, Russian words and units, katakana, CJK, `kΩ`, `μs`. The only
hit is the documented `В` vs unit `B`. Timing: case-22 input 2.23–2.33 s (2.14 s before the fixes), within the bound.

**Verdict: APPROVE.** No blockers or should-fix items remain. S2 and S5 are rule changes awaiting the human's confirmation; both are sound.
