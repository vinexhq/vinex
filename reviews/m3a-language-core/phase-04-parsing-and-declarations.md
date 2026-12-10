# Phase 4: Lexing, parsing and declarations

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** fa67d72..e72765a (`git diff 0834e35..e72765a`)
- **Date:** 2026-12-10

## Changes
- SPEC.md (§4.1, §4.3, §4.4, §4.5, §6.2, §6.3, §9.6, §12.1, §12.2, §14.1, Appendix A)
- plans/m3a-language-core/phase-04-parsing-and-declarations.md
- src/ast.rs, src/doc.rs, src/eval.rs, src/functions.rs, src/lexer.rs, src/main.rs,
  src/num.rs, src/parser.rs, src/report.rs, src/resolve.rs, src/units.rs, src/value.rs
- tests/cli.rs, tests/contract.rs

## Gates
- [x] test + clippy + fmt + `calc --check SPEC.md` passed at e72765a when the reviewer re-ran them.
  `calc_keeps_acls_and_extended_attributes` failed once while two fuzzers were running and
  passed on its own. It looks flaky under load, not caused by this phase.

## Checklist
- [x] Delivers what the phase file asks for (cases 16–30 reproduce as written)
- [ ] TDD compliance: not provable from the diff; the behaviours behind S2, S3 and S5 have
      no test
- [ ] Matches SPEC.md: S5 (quoted cells), deviation 11 / S7 (§6.3 "at the second name")
- [x] Edge cases tried: blank, CRLF, BOM, NBSP / U+3000 indentation, Markdown blocks with
      indented fences, unicode names, huge version numbers
- [ ] Errors: right code, location and hint: S1 (stray indented line), S6, N1, N2
- [ ] No panics, no quadratic paths: **B1 is quadratic** (no panics found)

## What was run
- Pre-phase build of `0834e35` in a temporary worktree, compared with the phase build.
- **Differential slice (by the reviewer):** 600 random `document`-corpus files (`.vx`) and
  400 random `markdown`-corpus files (`.md`), each with `check --json` and `calc --check`,
  old vs new. 47 + 34 differ. Each one has a new-rule message or, looked at by hand, falls
  in a documented class: unclosed brackets now stop at the next declaration, blank+indented
  lines join (see S1), indented comment lines (see N8), static `ref` wording and position.
  No result changed outside the documented classes **on the corpora**. But S4 changes results
  with `check` ok, and the differential table has no A12 row, so the corpora never exercised it.
- **Fuzz:** `document` 74,902 runs in 150 s and `markdown` (dictionary on) 57,112 runs in 150 s, each from a
  copy of the existing corpus, `-timeout=10`: no crash, no timeout. The fuzz input size cap
  (~2 KB) is too small to show B1.
- Timings: B1 below; the phase's timing table didn't include the shape that triggers it.

## Findings

### B1. Blocker: `unit`/`rate` continuation is quadratic in time and memory
- **Where:** `src/doc.rs` `Builder::units_and_rates`: every column-0 line starting with
  `unit ` or `rate ` whose second token isn't `=` calls `self.continuation(i)` and stores the
  joined text, **including lines that are already inside an earlier line's continuation**.
- **Scenario:** `# vinex 0.1` followed by N lines `rate (`. Each line opens a bracket, and
  `rate (` doesn't start a declaration (keyword followed by `(`, not a name). So every line's
  continuation runs to the end of the file, and every joined text is kept in `pending` and
  re-lexed by `unit_or_rate`.

  | N (file size) | phase release | pre-phase (debug!) |
  |---|---|---|
  | 5,000 (35 KB) | 5.9 s / 115 MB | |
  | 10,000 (70 KB) | 23.7 s / 430 MB | |
  | 20,000 (140 KB) | **95 s / 1.6 GB** | 0.33 s / 42 MB |

  `unit [` lines behave the same (10,000 lines: 23.8 s / 431 MB). A 140 KB file takes 95 s,
  which breaks policies.md ("no quadratic paths").
- **Fix:** read `unit`/`rate` declarations in one forward pass that skips the lines a
  continuation has already taken (as `declarations()` does with
  `continuation(i).last() + 1`). Better still, only count a line that `starts_declaration`
  accepts (keyword followed by a name), which also fixes N6. Add a timing test for the
  `rate (` × 20k shape.

### S1. Should-fix: one stray indented line after a blank line breaks the declaration above it, and the error lands on the wrong line
- **Where:** `src/doc.rs` `continuation` (D7); SPEC §4.5.
- **Scenario:**
  - `unit seat` / blank / `    x = 1` / `y = 2 seat` → `2:1 error[parse]: expected `=` after
    `unit seat``, pointing at the correct line, then `unknown-unit `seat`` at every use. Pre-phase:
    one `4:1 error[parse]: unexpected indentation`, hint "declarations start at column 0".
  - `x = 1` / blank / `    y = 2` → `4:5 error[unknown-unit]: unknown unit `y``, and `y`
    isn't declared. Pre-phase: "unexpected indentation".
  - `price = 10` / blank / `  discount = 2` → `unknown unit `discount``.
  - Corpus `4435bb…`: `cac = 180 USD` / blank / `   = 180 USD` → `cac` is now `!parse`, and
    `payback = cac / price  # => 6.2069 months` becomes a stale annotation (`→ !parse`). The
    correct declaration above is poisoned by the stray line below it.
- **Expected:** a line that is itself a declaration (`name =` not `==`, or a keyword
  followed by a name), indented after a blank line, is almost always a declaration indented
  by mistake. It shouldn't join, and should keep the old "unexpected indentation" error at
  that line.
- **Fix:** in `continuation`, stop at an indented line that comes after a blank line and
  `starts_declaration(trimmed)`. The top-level loop then reports "unexpected indentation".
  §4.5's "unless that line starts a declaration" already reads naturally this way: make the
  sentence say whether it covers indented lines.

### S2. Should-fix: `set --rate` on a file for another version reports success
- **Where:** `src/main.rs` `cmd_set`, the `refused` list. When `get` is empty it is built
  from `assignments` only.
- **Scenario:** `v2.vx` = `# vinex 0.2` / `x = 1`. Running `vinex set v2.vx --rate 'EUR=1 USD' --write`
  prints nothing and exits **0**. With `--json` it gives
  `{"ok":true,"errors":[],"values":{},"written":false}`. The file isn't touched.
- **Expected:** §4.1 says `set` exits 1 and every request is that error. The rate is a
  request too, so expect exit 1 with the `parse` error, as for `set v2.vx x=5`.
- **Fix:** when the file is refused, always report the refusal error, also when there are
  no assignment or `--get` names (for example with `--rate EUR` as the request's name). Add a CLI test.

### S3. Should-fix: a `set --force` formula override that makes a known shape doesn't get static `ref` errors
- **Where:** `src/eval.rs` `static_ref` / `resolve::static_refs`. Shapes are computed from the
  document's formulas, never from `value_overrides`.
- **Scenario:** `table items` (`name`, `qty`), `table other` (`qtty`), `v = other`,
  `r = IFERROR(SUM(v.qtty), 0)`. Running `vinex set g.vx --force 'v=items' --get r` prints
  `r = 0    (was 5)`, exit 0. The file it describes (`v = items`) gives `get r` → `!ref`
  (static, wins). With `--write`: `error[usage]: writing would also change `r` (0 → !ref);
  nothing was written`. So the what-if answer is a value the file can't produce, and the
  write is refused with an unclear message.
- **Fix:** when value overrides exist, resolve the static `ref` errors with the overridden
  formulas (a resolver that reads `value_overrides` in `value_shape`/`value_end`), or
  re-resolve the edited document. Add a test.

### S4. Should-fix (design follow-up for the human): `select`/`sort by` inside arguments silently change results
- **Where:** `src/parser.rs` `list_continues` (A12, signed off).
- **Scenario:** `table t` (`a`, `b`; one row `1 | 2`), `b = 10`.
  `x = SUM(t select a, b)` was `3` and is now `11`. `y = COUNT(t sort by a, b)` was `2` and is
  now `3`. `z = [t select a, b]` is now `[table (1 row), 10]`. `check` says `ok` in both
  builds, so nothing tells the author the formula now means something else. An agent or a
  person writing `SUM(t select a, b)` means both columns.
- **Fix:** keep the rule, but warn (static, like `shadowed-name`) when the name after the
  `,` that ends a `select`/`sort by` list in an argument is a column of the known shape being
  selected or sorted. Hint: "`b` is read as the next argument; write `(t select a, b)` to
  select it". Also add an A12 row to the phase differential (0 corpus hits is worth saying).

### S5. Should-fix: quoted data cells keep unknown escapes as raw text, against §9.3 + §4.4
- **Where:** `src/doc.rs` `literal_cell`. When the cell doesn't parse as a literal, a
  `"…"`-shaped cell falls back to its raw inner text.
- **Scenario:** `table t` / `| a | b |` / `| "x\qy" | C:\temp |`: `check` ok, and
  `t[1].a` → `"x\\qy"` (a backslash kept). §9.3 says "A quoted cell uses the text escapes of
  §4.4", and §4.4 (changed this phase) says any other escape is `parse` "unknown escape".
  (Before the phase this was also raw, so this is pre-existing, but the spec now says it is
  an error.) Meanwhile `set e2.vx 't[1].a="a\qb"'` stores the text *with* its quotes
  (`"\"a\\qb\""`), so the same typed text means a different thing in a file and in `set`.
- **Fix:** a quoted cell whose escapes don't parse is a `parse` error at the cell. Otherwise
  §9.3 needs a carve-out (and a decision on `"\u{zz}"`, which takes the same path).

### S6. Should-fix: the duplicate-rate message shows a rounded rate
- **Where:** `src/units.rs` `add_rate` (`fmt_num` display).
- **Scenario:** `rate EUR = 1.0800001 USD` / `rate EUR = 1.0800002 USD` gives "rate EUR is
  already declared as 1.08 USD". Someone who copies `1.08 USD` into the second line still
  has a differing duplicate.
- **Fix:** show the exact value (the source text of the first declaration, or the exact
  decimal), not the display form.

### S7. Should-fix: deviation 11 contradicts §6.3
- **Where:** `src/doc.rs` `units_and_rates` retry order; SPEC §6.3 ("a `duplicate-name`
  error at the second name, the hint naming the line of the first").
- **Scenario:** `unit a = 2 b` / `unit a = 3` / `unit b = 1` gives `2:6 error[duplicate-name]`
  with hint "first declared on line 3", a line *after* the error. The definition that
  applies is line 3's.
- **Fix:** when a retried declaration conflicts with a later line, report at the later line
  and name the earlier one (file order). Otherwise update §6.3; the deviation note alone
  doesn't change the spec.

### Nits
- **N1.** A repeated `# vinex 0.1` (`# vinex 0.1` / `# vinex 0.1` / `x = 1`) warns "the
  version line must come first" with hint "move `# vinex 0.1` to the first line", but the
  first line already is the version line. Say "a second version line" instead.
  (`# vinex 00.1` → "written for vinex 00.1" is in the spec's letter; also odd.)
- **N2.** `set st.vx 'x==5'` on a **value** gives the hint "to write an override, write
  `x= =5`". Doing that gives `cannot parse `=5``. Only give the hint when the target is a
  cell (`…].col`).
- **N3.** `fn F(a a) = a` / `r = f(1)` gives `r` F's parameter error. Declared functions
  are case-sensitive (§4.3), so `f` should be "unknown function `f`". `rejected_fns` is keyed
  by upper-case name: key it as written, except for built-in clashes.
- **N4.** The same static `ref` shows different text by context: in
  `s = items where qty > 1 and items.qtty > 0`, `check` reports "row 2: no column `qtty` in
  `items`" (the evaluated text, with a row that depends on the data). Prefer the static
  message.
- **N5.** A static `ref` doesn't win when the base fails first: `IFERROR(items[99].qtty, 0)`
  → `0` and `IFERROR(items[[1,2]].nme, "caught")` → `"caught"`, while `check` reports the
  static `ref` at the column. This follows "reading means evaluating", but §12.2 should say
  so, since `check` and `get` disagree here.
- **N6.** (Pre-existing; same code as B1.) A column-0 `rate (2)]` inside an open bracket is
  read both as part of the value and as a rate declaration: `fn rate(x) = x * 2` /
  `x = [1,` / `rate (2)]` gives `x = [1, 4]`, plus `4:1 error[parse]: expected a name after
  `rate``.
- **N7.** (Pre-existing; A36 area.) `unit seat` / `unit seats = 2 seat` is accepted and
  overrides the plural: `3 seats` shows as `3 seatss` and is 6 seat. This should be
  `duplicate-name` (the plural is taken).
- **N8.** Deviation 2 drops an indented `# =>` line from the declaration above (corpus
  `a7cfca…`: `summary = … select plan, mrr` / `       # => 3,276 …`). `calc` then writes a new
  annotation on the code line and leaves the old one as a comment. That's expected, but it
  belongs in the PR's user-visible changes.
- **N9.** A Markdown block refused for its version says "this file is written for vinex
  0.2". "this block" would be more accurate (deviation 5).

## Views on the user-visible deviations
1. Case 30 written `fn f(a, a)`: fine, test-only.
2. An indented comment line is a comment: accept. It is needed for D7's trailing-line rule;
   the remaining issues are S1 and N8.
3. `\` + an invisible character is "unknown escape": accept, it is the consistent rule.
4. `select` over an unknown shape is no longer known: accept, D13 is normative.
5. The Markdown refusal says "this file": acceptable, but say "this block" (N9).
6. Static `ref` wording: accept; make it the same in every context (N4).
7. Static `ref` wins in command-line expressions: accept, consistent with `unknown-name`.
8. `# vinex ....` is no longer a version line: accept.
9. `table 2026` is a block with a name error, and `grid:x` is not a block: accept.
10. `fn abs` still lets `abs(…)` call the built-in: accept, but fix the case leak (N3).
11. Duplicate unit reported at the earlier line: **reject as is**. It contradicts §6.3 (S7).
12. `fn g(x y)` message: accept.

## Verdict
**CHANGES REQUESTED**: 1 blocker (B1), 7 should-fix (S1–S7), 9 nits.

## Resolution
- **B1** fixed in `639a3e6`: `units_and_rates` walks the top-level declarations in one forward pass with the classifier `declarations` uses, and only `unit`/`rate` followed by a name starts one. 20,000 `rate (` lines: 0.41 s / 13 MB release (was 95 s / 1.6 GB); 20,000 `unit [`: 0.01 s. No other caller recomputes a continuation per line (`value`, `function` and `declarations` jump past it).
- **S1** fixed in `a2f1363`: an indented line that starts a declaration, or starts with `=`, ends the declaration above and is "unexpected indentation" at its own line. SPEC §4.5. Re-run corpus: see below.
- **S2** fixed in `c2cf9e1`: `set --rate` on a refused file exits 1, and requests `--rate EUR` (`ok: false`). Other writing commands (`calc`, `set x=… --write`) already exited 1.
- **S3** fixed in `97ee75c`: static `ref` shapes follow `set`'s overrides (`resolve::Overrides`), and the cache is cleared on `reset`. `set --force 'v=items' --get r` now gives `!ref`, exit 1.
- **S4** fixed in `61ca687`: warning `ambiguous-select` (parser notes lists that `,` cut; resolver checks the next bare name against the known shape). SPEC §9.6, §12.1; schema code. Noise: 0 in SPEC/README/examples; corpus count below.
- **S5** fixed in `0d93268`: a quoted data cell with an unknown or malformed escape is `parse` at the cell; an unquoted one keeps backslashes. SPEC §9.3. Corpus count below.
- **S6** fixed in `bbc315a`: the duplicate-rate message shows the first rate as written.
- **S7** fixed in `bbc315a`: later duplicate units are compared after every first declaration is resolved, so the error is at the later line and the first applies; deviation 11 withdrawn.
- **N1** fixed in `70d4bde`: "a second version line" (hint "delete it"). `00.1` left as the spec's letter.
- **N2** fixed in `f7bd4e3`: the `= =` hint only for a cell target.
- **N3** fixed in `f7bd4e3`: `rejected_fns` keyed by the declared name; looked up only where a call is otherwise unknown.
- **N4** fixed in `21e50ca`: a static `ref` isn't prefixed with a condition's row.
- **N5** fixed in `21e50ca`: SPEC §12.2 says a static `ref` is met when its column is read.
- **N6** fixed by B1 (`639a3e6`): `rate (2)]` inside a bracket is part of the value only.
- **N7** not fixed: plurals and names that clash with them are phase 6 (D11, C26/N10: "declaring a unit whose name is another unit's name or plural is `duplicate-name`"); noted in the phase file.
- **N8** accepted: listed in the phase file's user-visible changes for the PR.
- **N9** fixed in `70d4bde`: "this block is written for vinex 0.2".

### After the fixes (`639a3e6`..`21e50ca`)
- Gates: test + clippy (native and `x86_64-pc-windows-msvc`) + fmt + `calc --check SPEC.md` green at every fix commit.
- Differential, phase end before the review (`e72765a`) vs `21e50ca`, release, all 63,512 inputs (SPEC, README, examples, every fuzz corpus file), `check --json` + `calc -`: 1,036 differ, none in exit code, no `calc`-only change. Classes: "unexpected indentation" restored for indented declarations and `= …` lines, with the declaration above no longer broken (S1; 939 inputs, the stale-annotation and `=`-only-for-declarations changes follow); "this block" in Markdown (N9, 30); "a second version line" (N1, 12); rates shown as written (S6); duplicates at the later line (S7); `unit`/`rate` followed by something other than a name now read as a value declaration rather than skipped in silence (`rate% EUR = …`: "expected `name = expression`", B1/N6).
- Noise: `ambiguous-select` 0 in SPEC/README/examples and 0 corpus files; quoted-cell escape errors (S5) 0 in SPEC/README/examples and 0 corpus files.
- Fuzz (75 s each): lexer 1.63 M runs, document 31 k, markdown (dictionary) 26 k: clean.

## Fix re-review (2026-12-10)

Scoped to `git diff e72765a..610e9c4`: the fixes, plus regressions in the changed lines.
Run at `610e9c4`; `cargo test` green.

| Finding | Status | Checked |
|---|---|---|
| B1 | **Fixed** | 20,000 `rate (` lines: 0.41 s / 14 MB (release; was 95 s / 1.6 GB). Variants are linear too: `unit [` ×10k 0.01 s; `x = [` + `rate (` ×20k 0.02 s; `rate EUR = (` ×20k 0.09 s; `unit a = 1 (` + blank ×20k 0.10 s; `x = (` + indented `rate (` ×20k 0.07 s |
| S1 | **Fixed** | `unit seat`/blank/`    x = 1`, `x = 1`/blank/`    y = 2`, `cac = 180 USD`/blank/`   = 180 USD`: one "unexpected indentation" at the stray line, and the declaration above keeps its value (`payback` 6.2069, `y = 2 seats`). Corpus `4435bb…`: 8:1 "unexpected indentation", no `!parse`. Still continue as expected: `x = a` / `    == 1`; `IF(true,` / indented args; the §4.5 `gross_margin` example; `x = 1 +` / `    rate * 2` (with `rate` a value) |
| S2 | **Fixed** | `set v2.vx --rate 'EUR=1 USD' --write --json`: `ok:false`, names `["--rate EUR"]`, exit 1, file untouched |
| S3 | **Fixed** | `v = other`, `set --force 'v=items' --get r` gives `!ref`; the reverse (`v = items`, `--force 'v=other'`) gives `r = 5` |
| S4 | **Fixed** | `ambiguous-select` fires for `SUM(t select a, b)`, `[t select a, b]`, `sort by … desc, b`, after `where`, and over a value `v = t`. Silent for `$b`, `(b)`, `b * 2`, `(t select a), b`, names that aren't columns, and over unknown shapes (`fn f(u, b) = ROWS(u select a, b)`). Expected, still "true" warnings: a parameter `b` meant as the next argument (`fn f(b) = ROWS(t select a, b)`, `XLOOKUP(1, t sort by a, b)`) warns; it is silenced with `(t select a), b`, see N10 |
| S5 | **Fixed** | `"x\qy"` → `parse` "unknown escape `\q`" at the cell; `"\u{zz}"` → invalid escape at the cell; `"ok\n"` still fine |
| S6 | **Fixed** | "rate EUR is already declared as 1.0800001 USD" |
| S7 | **Fixed** | `unit a = 2 b` / `unit a = 3` / `unit b = 1`: error at 3:6, hint line 2, and `1 a to b` = `2 bs` (the first declaration applies); reversed order: `3 bs`, error at 3:6 |
| N1 | Fixed | "a second version line", hint "delete it" |
| N2 | Fixed (per resolution; not re-run) | |
| N3 | Fixed | `s = F(1)` gets the declaration's error and `r = f(1)` is `unknown-name`. But see N11: its message says `F` |
| N4, N5 | Fixed (per resolution; not re-run) | |
| N6 | Fixed | by B1 |
| N7 | Deferred to phase 6 | accepted, it's tracked |
| N8 | Accepted | listed for the PR |
| N9 | Fixed (per resolution; not re-run) | |

`rate% EUR = 1.08 USD` now gives `2:1 error[parse]: expected `name = expression``, hint
"declarations look like `name = expression`". Nothing is skipped silently any more, and
`rate = 5%` / `unit = 3` values still work.

### New nits (no blockers)
- **N10.** The `ambiguous-select` hint only offers "to select it too, parenthesise:
  `(t select a, b)`". When `b` really is the next argument (a parameter, or the `XLOOKUP`
  return list), say how to keep that meaning: "or write `(t select a), b`".
- **N11.** (The message is older than this phase; the N3 fix makes it show.) With
  `fn F(a a)` rejected, `r = f(1)` reports "unknown function `F`" with hint `FV`. The
  message upper-cases the name the user wrote (`f`), so it reads as if the declared `F` were
  unknown. Show the name as written.
- **N12.** Error message regression for `unit`/`rate` followed by something other than a name. `unit 5x = 1`,
  `rate 1.08`, `rate% EUR = …` and `unit "x"` were "expected a name after `unit`" (or
  `rate`). They are now "expected `name = expression`", hint "declarations look like
  `name = expression`", which points away from what the author meant. Keep the old
  message, at the token, when the line starts with `unit`/`rate` and a space.

### Verdict
**APPROVE**: no blockers or should-fix items left; N10–N12 are nits.

### Resolution of the fix re-review nits
- **N10** fixed in `12b454a`: the hint reads "to select it too, parenthesise: `(t select a, b)`; to keep it as the next argument: `(t select a), b`" (and the same for `sort by`). SPEC §12.1 row updated.
- **N11** fixed in `12b454a`: "unknown function `f`" names the function as written, both where `check` finds it and where it is evaluated. The refused-function message ("TODAY() is not available") keeps the upper-case name.
- **N12** fixed in `12b454a`: a line starting with `unit` or `rate` whose next token (on the same line) is not `=` is `parse` "expected a name after `unit`" (or `rate`) at that token: `unit 5x = 1` (1:6), `rate 1.08`, `rate% EUR = …` (1:5), `unit "x"`. `rate = 5%` and `unit = 3` are still values.
