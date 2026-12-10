# Design review: M3a — Correct language core and JSON contract

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Date:** 2026-12-10
- **Design reviewed:** `plans/m3a-language-core.md` draft 1 (commit `689ca48`)
- **Method:** read the design against SPEC.md, roadmap §2/§6/§8/§11, the audit (M3a section and
  area reports), the signed-off M1a/M1b/M2 designs and retrospectives; built `689ca48` (debug)
  and ran the scenarios below under `/tmp/vx-m3a-review/`. "Today" means that build.

## Findings

### Blockers

**B1 — Path and resource errors lose their `file`, right when D9 moves diagnostics out of the
per-file entries.** §1.1: "For request-level errors and file-level problems with no position
(`path`, `resource`, `internal`, `usage`): all three are `null`." D9 moves every diagnostic
to the top-level `errors` array.
- Scenario: `vinex check c.vx nosuch.vx --json`. Today the `path` error sits in
  `files[1].errors` and also has `"file":"nosuch.vx"` (checked). Under the design, it is a
  top-level `{"code":"path","file":null,"line":null,"col":null,"names":[]}`. A client (or the
  M5 MCP `vinex_check` with several files) can't tell which file failed. It would have to
  infer it from which `files[]` entry has `ok: false`, and that breaks when two files fail.
  The same goes for `resource` with several files, and for `limit` on a >50 MB file (§12.1:
  "static, at line 1", so it does have a position).
- Fix: `file` is the path whenever the problem is about a file (`path`, `resource`, the
  50 MB `limit`); only `line`/`col` are null. `file` is null only for `usage`, `internal`
  and command-line expressions. Add a test: two failing paths in one `check --json`.

**B2 — D12 ("additive stays schema 1 in a later 0.1.x") contradicts the signed-off contract,
and the closed schema breaks the clients it is meant to protect.**
- Roadmap §2: "Items 2–4 … change only in a new minor release (0.2.0) … Within 0.1.x, all four
  change only to fix bugs". `policies.md` says the same. D12 says "a later 0.1.x may add
  fields and new `code` values". Either D12 is restated as "until the freeze, anything
  goes; after it, additive changes ship in 0.2 and stay `schema: 1`", or the roadmap is
  amended explicitly with a human sign-off. As written it silently overrides a signed-off
  decision.
- "Consumers must ignore fields they don't know" doesn't fit the published schema being
  **closed** (`unevaluatedProperties: false`). Scenario: M5 publishes `schema/v1.json` (or
  something derived from it) as an MCP tool `outputSchema`. MCP clients validate
  `structuredContent` against it. A 0.1.x (or 0.2) that adds one field then fails validation
  in every strict client. Fix: ship an **open** schema for consumers, and make it closed
  only in the test helper (for example, a test-only overlay that adds
  `unevaluatedProperties: false`).
- "Additive" is undefined for enums. A new Value `type` (say `duration`), a new `severity`,
  a new `display_hint`, or splitting an existing condition into a new `code` (`arg` →
  `arity`) changes what an existing input produces. Fix: D12 must say which enum
  extensions are allowed. Suggested: new `code` values only for conditions that weren't
  errors before; never a new `type`/`severity` within schema 1.

### Should-fix

**S1 — The D5 small-value rule is ambiguous for amounts ≥ 1, and display text is frozen file
semantics (roadmap §2 item 1).** The rule says that "when rounding leaves fewer than 2
significant digits of a non-zero value whose exact value has more, show 3".
- `5.001 USD` rounds to `5.00`, shown `5` (`.00` dropped). If "significant digits" counts
  what is shown, that is 1 digit while the exact value has 4, so the rule fires and the
  result is `5.00 USD` (or `5 USD` again after trimming). `20.004 USD` and `1,000.004 USD`
  read the same way. `1.0004 USD/kWh` → today `1 USD/kWh` (checked). The same applies to
  percent (`100.001%`).
- Fix: state the trigger precisely, e.g. "when the value is non-zero and its magnitude is
  below one unit of the last shown decimal (it would display as 0 or with only its first
  significant digit)". Add `5.001 USD` → `5 USD` and `0.015 USD` → `0.015 USD` to case 54.
  Also state the rounding mode of display: today `0.125 USD` → `0.13` (half-up), while M1a
  made arithmetic half-even. Case 54's `12.345 USD` → `12.35` depends on it.

**S2 — `cause` and `names` for nested error values are unspecified, and the output can
double.** A `get t --json` with errors in cells reports every cell twice: in `errors`
(§14.4: "all of them") and inside `values.t.rows[i][j].error`. That second copy is a full
Diagnostic with up to 20 frames.
- Unspecified: what the nested diagnostic's `names`/`cause` are relative to (the cell
  `t[2].b`, or the request `t`?), and whether `set`'s `was` value carries one.
- Size: phase 1's shape "100,000-row table with an error in every cell" yields 200,000
  diagnostics. Each can carry `cause` frames (for example, cells that read a `prev()` chain).
  Fix: decide that a nested error's diagnostic is `{code, message, hint, file, line, col}`
  with no `cause` (the envelope `errors` has the full one). Or keep it complete, but then
  measure output **size** as well as time in phase 1, and say what the memory limit does
  to it.

**S3 — Errors that start in a function body lose the call site.** `fn f(x) = 1 / x`,
`y = f(0)`, `z = f(a)`: the error is located in the body ("where it started", D1). `cause`
only lists "values and cells", so with 50 callers nothing says which call passed 0. `cause`
is `[]` when the error started in `names[0]`'s own formula, and here it started in neither.
Fix: function calls are frames too (`{"function": "f", "file", "line", "col"}` at the call
site), or the frame for `y` is located at the call. Define this before the schema freezes.

**S4 — `get`'s `errors` scope and duplicates are undefined.** "`errors`: every file's" plus
"`ok` true exactly when `errors` is empty" conflict with §14.4. For `get`, exit 1 happens
only for requested values.
- Scenario (checked today): `g =` / `    a` / *(blank)* / `    + b` makes `check` report
  `parse` "unexpected indentation" at 7:1. Yet `vinex get cont.vx g` prints `g = 1` and
  exits 0. If `errors` includes every static error in the file, the JSON says `ok: false`
  while the exit code is 0. If it doesn't, "every file's" is wrong.
- `get c.vx ltv total` (both erroring from one origin): is that one diagnostic with `names`
  `["ltv","total"]`, or two (one with `cause: []`, one with `cause: [ltv]`)? Today it is two
  blocks. Fix: specify per command which errors appear (suggested: `get`/`eval`/`set`
  report the errors of requested values, one diagnostic per requested value; `check`/`calc`
  one per origin), and make `ok` match the exit code.

**S5 — Static `ref` for known columns is catchable, unlike `unknown-name` (conflicts with
M1b's rationale).** M1b made `unknown-name` uncatchable so typos can't hide behind
`IFERROR`. Under §1.4 (column names), `x = IFERROR(SUM(items.qtty), 0)` makes `check` exit 1,
but `get x` → `0`, exit 0: the typo is silently masked in every command except `check`.
Fix: a statically known missing column "wins at the point of reading" like `unknown-name`
(§12.2), or record explicitly why it shouldn't.

**S6 — D2 rate loops: which conversions fail is unspecified, the result may depend on the
spanning tree, and nothing checked how noisy it is.**
- "A static `rate-conflict` on the rate that closes the loop" names the culprit through
  spanning-tree order. Case 42 says `get r4.vx a` (`1 EUR to BRL`) is `!rate-conflict`. What
  about `b = 1 EUR to USD`, which only uses a direct, tree rate, or a conversion between
  currencies in another component? If the answer is "conversions whose path uses the
  closing rate", the result depends on which rate closes the loop, i.e. on declaration
  order. That goes against M1b goal 1. Fix: every conversion between two currencies of a
  component that contains a conflict is `rate-conflict` (independent of the tree), and
  conversions in other components work.
- 10⁻⁹ tolerance: three market quotes written to 4 decimals (`EUR=1.0800 USD`,
  `GBP=1.2700 USD`, `EUR=0.8504 GBP`) are inconsistent at ~10⁻⁴, so a hand-written rate
  triangle is effectively always an error. `set --rate` on any rate in a loop then always
  fails the read-back. That may be the intended rule ("rates form a tree"), but then say
  so and give a hint naming the rate to delete. Run the noise check (the M1b lesson) over
  the corpus for D2, as was done for `convention`.

**S7 — `convention`: real conversions are missing from the list, and per-request attribution
is an unlisted cost.**
- Missing from "every conversion counts": data cells converted into a typed column (`1 month`
  in a `days` column, the new "converts into the column's unit" rule), and computed-column
  results converted into the header's unit (M1a "column units for plain-number formulas").
  Also `where`/`sort by`/`XLOOKUP` comparisons. These are false negatives unless listed.
  "Once per formula" also has no meaning for a data cell. Fix: list them; data-cell
  conversions are once per column.
- §1.3 says `get`/`eval`/`set` report `convention` "for what they evaluated to answer …, not
  for the whole-file stale check". But `get` runs the stale check over the whole file first
  and memoises, so when the requested value reads a cached dependency, no warning is raised
  at request time. Attributing warnings to requests needs per-value warning sets
  propagated through the dependency graph: a union along every edge, which is quadratic in
  the worst case. Not in §5 Unknowns, and no shape is timed. Fix: add it to Unknowns with a
  POC and a timed shape (50,000 values reading one converting value, `get` of the last).

**S8 — D7 drops the gentler alternative the audit proposed, breaks working files, and leaves
the silent-wrong-value variant open.**
- The audit's A17 fix stops the declaration "at a blank line **followed by** a column-0
  declaration or a heading". D7 instead ends it at **any** blank line inside brackets.
  Today `l = [` / `  1,` / *(blank)* / `  2` / `]` gives `[1, 2]` (checked); under D7 it is an
  error. The column-0 stop alone already fixes A17's scenario (`b = 10` is at column 0).
  Present both options in D7 and run the noise check for it (SPEC/README/examples/corpus:
  how many files have a blank line inside an open bracket).
- The indented-continuation variant stays a silent wrong value: `g =` / `    a` / *(blank)* /
  `    + b` → `get g` → `1`, exit 0 (checked). Case 15's orphan `    2)` behaves the same. Fix:
  an orphaned continuation line right after a blank line makes the **preceding**
  declaration a `parse` error too (or, at minimum, `get`/`eval -f` report static errors
  elsewhere in the file). Case 15 should state the second error it expects.
- Also unspecified: a `# comment` line at column 0 inside an open bracket (continue or
  end?); `name ==` at column 0 (`a == b` starts with `a =`); `)` alone at column 0 (only
  `]` is mentioned).

**S9 — D6 (`blank == blank` is an error) is decided without the case that hurts: predicates
over sparse columns.** Today `eu = t where r == "EU"`, with one blank `r`, is a `blank` error
for the whole table (checked: "row 2: comparison with a blank value"). D6 removes the last
comparison form that worked (`x == blank` is `true` today), so `where`, `t[pred]` and
`XLOOKUP` over any column with a gap now need `not ISBLANK(r) and r == "EU"`. LLM-written
files will hit this constantly. Fix: decide predicates explicitly in §9.7 (keep the error and
add a hint for `where`; or treat a comparison with a blank as `false` inside conditions), and
add a case to §7.

**S10 — Breaking changes missing from §3's list.**
- Annotations on literal inputs become stale and `calc` removes them, so `calc --check`
  exits 3 on existing files that have `x = 5  # => 5`.
- Identical duplicate `rate`/`unit` declarations become `duplicate-name`. Case 22 declares
  `rate EUR = 1.08 USD` twice, which today is `ok` (checked; §12.1 says "with **different**
  definitions"), so §12.1's wording must change too. It also hits Markdown files that
  repeat a rate across shared blocks.
- New built-in aliases and ISO codes make previously valid user units `duplicate-name`
  (`unit hr`, `unit sec`, `unit yr`, and any user unit spelled like a newly added code).
  C14 doesn't say whether its built-in clash check is case-sensitive.
- Withdrawn codes (`ZWL`, `ANG`) become `unknown-unit`.
- The warning code `stale-annotations` → `stale-annotation` (SPEC text).
- `set --get a b` no longer accepts several names after one flag; this is listed, but the
  §14.1 synopsis `[--get name…]` must change.

**S11 — `usage` vs `limit` for CLI values.** §12.1 says a CLI value beyond the literal limits
is "a usage error … (`error[limit]`)", while §1.1 says every usage error is code `usage`. For
`set p.vx x=1e999999 --json`, which code? Also unspecified: `set`'s read-back refusals,
"assigned more than once", the `--rate` refusals, and `--markdown` misuse. Fix: list every
request-level refusal with its code. Also exclude `--help`/`--version` from "clap errors
become JSON": `vinex get --help --json` must not be a `usage` error with exit 2.

**S12 — A misplaced pragma with another version is evaluated as 0.1.** "The pragma is the
first non-blank line." Then `# My model` / `# vinex 0.2` / `x = 1` has no pragma and is
evaluated with 0.1 semantics. That contradicts roadmap §2 ("evaluate each file by its pragma
or refuse it"). Fix: a version line anywhere in the leading comment block is honoured for
refusal: any version other than 0.1 is a `parse` error. Also say what a Markdown file's
version is, and what `# vinex 0.2` as the first line of a `vinex` block means.

**S13 — Phase 1 is the largest phase, not the thinnest.** `design-and-planning.md`: "Phase 1
is the thinnest possible end-to-end path". Phase 1 holds the envelope, diagnostics, `cause`,
nested error values, number notation, unit strings with `s^-1` display, `truncated`, the
schema file, a test harness that wraps every test file, §12.3 text for every command,
`usage`, clap JSON, `inputs`, stale warnings in every Markdown block, two POCs and 13
acceptance cases. Putting the contract first is right: later phases then write tests
against the final shape. But split it: 1a envelope + Diagnostic + Value + schema + harness
(cases 1, 2, 4); 1b text layout, `usage`, `inputs`, stale annotations, `affects` (3, 5–10);
1c `cause` POC and cost (12), `s^-1` (11).

**S14 — Case 12 asserts a timing ratio in a test, which M2 already had to undo.** "time and
memory ≤ 1.1× pre-phase" inside `tests/contract.rs` needs the pre-phase binary and is
OS-dependent. M2's deviation moved exactly this kind of check to `scripts/perf.py`. Fix:
the test asserts the frames and `cause_omitted`; the ratio goes to the perf job or the
phase report.

**S15 — Acceptance cases that can't fail for the right reason, or that are missing.**
- Case 41: `  A1:B1: 7` is **indented**, so it can fail with "unexpected indentation"
  instead of the grid-line rule. Remove the indentation (the audit's leading spaces were
  incidental).
- The roadmap M3a acceptance criterion "`x = 2026-02-29` → `parse` error at its column" is
  not in §7 (A11 says "regression case kept", but no case keeps it).
- B-S4's `t sort by b` with an error cell is still open today (`!type` "cannot compare number
  with error", checked) and has no case. B-S5's `XLOOKUP(x, t.a, t.b)` with a blank key and
  `YEAR(blank)` have no case either.
- Case 37: removing `# => 99` from `x = 1 +  # => 99` must also drop the trailing spaces
  for the expected `x = 1 +`; state that rule.

**S16 — A19 isn't fully resolved.** "The last `# =>` … that starts the comment or follows a
space or tab": `x = 1  # tip: write # => to see results` → `calc` →
`x = 1  # tip: write # => 1`. User text is still deleted, which is what A19 is about. Fix: a
stricter marker (for example, `# =>` must start its own comment, i.e. be the first `#` of a
comment, or be preceded by two spaces after the code), plus this case in §7.

**S17 — An empty cell in a `: text` column: blank or `""`?** "A `: text` column's cells are
text as written". The B-S5 rule makes a blank argument an error (`LEN(y)` → `blank`).
Whether an empty `: text` cell is `""` or blank decides whether `LEN(t[1].name)` is `0` or
`!blank`. Specify it and add it to case 29.

**S18 — `fraction` is unbounded.** `eval 1e5000 --json` → `fraction` 5,003 characters
(checked); `1e-10000` → ~10,000 characters. Phase 5 times "no 10,000-digit formatting" for
display, but the JSON still formats them. For an MCP client, that is thousands of tokens
for one number. Fix: either specify the bound (fraction only when numerator and denominator
are within the M8 1,000-digit exactness bound, else `null` with `exact` unchanged), or
document the size explicitly before the freeze.

**S19 — Noise checks only for `convention` and C9.** The M1b retrospective says any new
warning gets a design-time noise check. This design adds new warning triggers (`pragma`
misplaced, `stale-annotation` on literals and on non-last lines) and several new errors with
the same risk (D7, D6, D2, identical duplicates, C14 aliases, A35 reserved column names,
unknown escapes such as `\r`). Run them over SPEC/README/examples/corpus and show the hit
counts before sign-off.

### Nits

- **N1 — Unit strings aren't canonical.** `3 km * 2 h` → `"km*h"`, `2 h * 3 km` → `"h*km"`
  (checked): equal quantities, different strings. Say in §14.3 that `unit` is not
  canonical, or define an order. "`value + " " + unit` reads back as the same quantity" is
  false for inexact or rounded values (`fraction` is authoritative); reword.
- **N2 — The number `value` regex doesn't pin a canonical form.** It allows `12.50`,
  `15e3`, `-0`. Specify: no trailing fractional zeros, a mantissa in [1, 10) in scientific
  form.
- **N3 — `warning[resource]` reuses the request-level error code** `resource` for "annotations
  not checked". A client treating `code == "resource"` as failure misfires. Use a distinct
  code (`annotations-unchecked`).
- **N4 — The one-line stale summary** "3 stale annotations (lines 5, 9, 12)" has no bound.
  With 100,000 stale annotations it is a 600 KB line. Cap it like `affects` (20, then "and N
  more").
- **N5 — `set 't[1].b==5'`** (meaning "override with `=5`") is refused today and stays refused
  under the C31 rule. The only spelling that works is `t[1].b= =5` (checked). Give that as a
  hint.
- **N6 — C22 nesting:** is `l = [1, [2, 1/0]]` (checked: `ok`, exit 0 today) an error, and is
  its name `l[2][2]`? Say "at any depth" or "direct items only".
- **N7 — `inputs` entries** have `line` but no `col`; every other located object has both.
- **N8 — D-number collision:** §1.3 "(D5 keeps it)" means roadmap D5, while §1.4/§1.5 "(D5)"
  means this design's D5 (small amounts). Prefix one set (RD5).
- **N9 — D4's 10¹⁵ / 6-significant-digit threshold** is frozen display text. National budgets
  in IDR/VND (≈3e15) annotate as `3.3e15 IDR`, and `1,234,567,890,123,456 USD` →
  `1.23457e15 USD` drops ten digits at once. JS uses 10²¹ / 10⁻⁷. Consider a higher upper
  threshold or 15 significant digits, and record why.
- **N10 — D11 plural rule:** "`city` → `cities`" must be consonant + `y` only (`unit key` →
  `keys`, not `keies`). Declaring a unit equal to another unit's derived plural
  (`unit box`, `unit boxes`) must be `duplicate-name`.
- **N11 — `cause` frames for cells** are "located where its formula starts" (the column
  header), while A24 moves cell errors to the cell. Pick one.
- **N12 — `<expr>`** is ambiguous with several expressions (`get f.vx 'a/0' 'b/0'` gives two
  `<expr>:1:1`); JSON `line` is "1" even for a multi-line `eval` argument.

## Verdict

**Not ready for sign-off: 2 blockers, 19 should-fix.** The direction is right: one envelope
and one diagnostic shape, the error located at its origin with `cause`, the contract built
first, and noise checks for `convention` and C9. The finding status table matches the binary
on every sample I re-ran:
- open: A30 `$5`, A31 `\q`, A32 `1__2` → 12, C9 `100 USD/users` → 2 USD,
  C15 `5/s`, C21, C22, C34, A22 "unknown function `F`", B-N5,
  B-S4 `sort by`
- done: A11, A29, C29

Before freezing a contract, fix these:
- B1: `file` must be present on file-level errors.
- B2: reconcile D12 with roadmap §2, and ship an open schema for consumers.
- The rules that are ambiguous as written: S1 small amounts, S2 nested errors, S3 function
  frames, S4 `get` scope, S6 rate-conflict scope, S11 codes.

## Resolution

(Pending author response)

### Author response (2026-12-10) — draft 2

All 33 findings addressed in `plans/m3a-language-core.md` draft 2: 32 fixed as suggested or
with a stated variant, 1 partly rejected (S10's identical duplicates). Section numbers refer
to draft 2.

| Finding | Resolution |
|---------|------------|
| B1 | Fixed. `file` is the path for every file-level problem (`path`, `resource`, the 50 MB `limit`); only `line`/`col` are null. `file` is null only for `usage`, `internal` and command-line expressions (§1.1). Case 4: `check c.vx nosuch.vx missing.vx --json` → two `path` errors, each with its `file`. |
| B2 | Fixed. D12 rewritten: within 0.1.x the contract changes only for bug fixes (roadmap §2, `policies.md`); "additive in 0.1.x" withdrawn. The published `schema/v1.json` is **open** (unknown properties allowed; `code`, `type`, `display_hint`, frame `kind` documented as open sets for 0.2; clients ignore unknown fields, treat an unknown `type` by `display` and an unknown `code` by `severity`); `severity` stays closed. Tests validate against a **closed overlay** built in `tests/common` (§1.1). Case 1 checks the published schema accepts an extra field. |
| S1 | Fixed. Precise trigger: non-zero value below `10^(1-d)` (10 units of its last decimal) whose rounding to `d` decimals changes it → 3 significant digits (§1.5). `5.001 USD` → `5 USD`, `0.015 USD` → `0.015 USD`, `0.4 JPY`. Display rounding stated: half away from zero (as today). Case 58 extended. |
| S2 | Fixed as suggested: an error value's `error` is `{code, message, hint, file, line, col}`, no `severity`/`names`/`cause`; the full diagnostic is in the envelope once per reported value. `set`'s `was` uses the same. Output size of the 100,000-error-cell table is measured in phases 1 and 3 (§5). |
| S3 | Fixed. Frames have a `kind`: `value`, `cell`, `call`; a `call` frame is located at the call site (§1.1). Case 14. |
| S4 | Fixed. "Which errors" per command (§1.1): `check`/`calc` one per origin; `get`/`eval`/`set` one per requested value (or erroring cell/item of one), exactly §14.4's set; `inputs` its errors plus every static error. `ok` is true exactly when the exit code is 0 or 3. `get c.vx ltv total` → two diagnostics. The orphan-continuation scenario is resolved by D7's new rule (it continues), so `get` and `check` agree. |
| S5 | Fixed (new D13): a statically known missing column wins at the point of reading like `unknown-name`; a missing column found only at runtime stays catchable `ref`. Case 28 adds `IFERROR(SUM(items.qtty), 0)` → `!ref`. |
| S6 | Fixed. A component with a non-agreeing loop refuses **every** conversion in it; other components work; one error per component at the last rate in file order on a loop (independent of the spanning tree); hint to delete a rate; stated that rates effectively form a tree. Case 46 checks reverse declaration order gives the same result. Noise check run: 0 loops (and 0 reverse pairs) in 2,013 corpus files with rates and in SPEC/README/examples; recorded in §6 with the caveat that the corpus can't show hand-written triangles. |
| S7 | Fixed. Triggers listed: comparisons inside `where`/`sort by`/`t[pred]`/`XLOOKUP`/`MATCH`/conditional aggregates, data cells converted into a column's unit (once per column), computed results converted into the header's unit (once per column) (§1.3). Attribution: `get`/`eval`/`set`/`inputs` evaluate the request before the whole-file stale check, so warnings raised during the request are reported with no per-value sets; added to §5 as a POC with a timed shape (50,000 values reading one converting value). Case 57 extended. |
| S8 | Fixed, differently from both options: D7 is now one rule for both kinds of continuation — blank lines never end a declaration; a column-0 declaration (`name =` but not `==`, or a declaration keyword + name) or `##` heading does; column-0 `)`, `]` and `#` comments inside brackets continue (§1.4). This fixes A17, keeps `l = [ … blank … ]` working (noise check: 808 corpus files have blank lines inside brackets, all broken by draft 1's rule), and turns the silent `g = a` / blank / `    + b` split into `a + b`. Case 19. |
| S9 | Fixed by keeping §9.6's rule (rows are never dropped silently) and making the condition error name the row and column with both ways out in the hint (`not ISBLANK(r) and …`, `(r ?? "") == …`). Case 62. Treating blank comparisons as `false` in conditions is listed as a non-goal. |
| S10 | Fixed, except identical duplicates: listed literal-input annotations (`calc --check` exits 3), new aliases and ISO codes clashing with user units, withdrawn codes, `stale-annotation` rename, §14.1 synopsis, display-driven stale annotations (§3). C14 clash is case-sensitive (`unit Hour` ok, case 49). **Rejected:** identical duplicate `rate`/`unit` declarations stay allowed, as §6.5 and §12.1 already say (imports and repeated Markdown blocks need it; noise check: 472 corpus files repeat an identical rate); case 26 now uses differing declarations and checks identical ones are ok. |
| S11 | Fixed. Table of request-level codes (§1.1): `usage` for clap errors, `--markdown` misuse and every `set` refusal (parse, not a value, `--force`, assigned twice, `--rate` refusals, multi-line/control values, read-back); `limit` for CLI values beyond the literal limits; `path`/`resource`/`internal` as today. `--help`/`--version` print text, exit 0. Case 8. |
| S12 | Fixed. Any version line in the leading comment block is honoured for refusal; Markdown: no pragma needed, a `# vinex X.Y` first line of a `vinex` block is that namespace's pragma, refused for other versions (§1.4). Cases 23–24. |
| S13 | Fixed. Draft 1's phase 1 split into phase 1 (envelope, values, diagnostics, schema, harness — cases 1–5), phase 2 (text, request errors, `inputs`, stale — 6–12), phase 3 (`cause`, `s^-1` — 13–15). Seven phases in total, each a vertical slice. |
| S14 | Fixed. No timing assertions in tests; case 13 asserts frames and `cause_omitted` only; timings go to `scripts/perf.py` and the phase reports (§7, §8). |
| S15 | Fixed. Case 45's `A1:B1: 7` is a non-indented line; case 16 is the roadmap's `x = 2026-02-29`; case 60 adds `t sort by b` with an error cell; case 61 adds `XLOOKUP(x, …)` and `YEAR(x)` with a blank; case 41 states that removing an annotation removes the spaces before it (rule in §1.4). |
| S16 | Fixed. Marker rule: a comment that starts with `# =>` is the annotation; otherwise the last `# =>` preceded by two or more spaces or a tab (§1.4). Case 42 includes `# tip: write # => to see results` and `# main KPI  # => 9`. |
| S17 | Fixed. An empty cell in a `: text` column is `blank` (§9.3 rule 1); `""` is the empty text. Case 33. |
| S18 | Fixed. `fraction` is present only when numerator and denominator each have at most 1,000 digits; otherwise `null`, `exact` unchanged (§1.1). Case 5. |
| S19 | Fixed. Noise checks run for every new trigger (instrumented build plus a text scan) over SPEC, README, examples and 53,817 corpus files; table in §6. SPEC/README/examples: 0 hits for every rule. Corpus hits (all mutated input): unknown escapes 458, early annotations 1,045, literal annotations 30, other pragma versions 904, parameters without commas 100, `unit` keyword names 3, built-in unit redeclared 3, `blank == blank` 1, user units vs new aliases/codes 0, reserved columns/params 0, misplaced pragma 0. |
| N1 | Fixed: `unit` factor order is the build order, not canonical (non-goal); the read-back claim is reworded to `fraction` + `unit` when exact (§1.1). |
| N2 | Fixed: canonical `value` (no trailing zeros, no `-0`, mantissa in [1, 10)), regexes in §1.1. |
| N3 | Fixed: new warning code `annotations-unchecked`. |
| N4 | Fixed: the stale summary lists at most 20 lines, then "and N more". |
| N5 | Fixed: `t[1].b==5` refused with the hint `t[1].b= =5` (case 29). |
| N6 | Fixed: at any depth up to the shown depth; `names` `["l[2][2]"]` (case 63). |
| N7 | Fixed: `inputs` entries gain `file` and `col`. |
| N8 | Fixed: roadmap decisions written "roadmap D5"; this design's are D1–D13. |
| N9 | Fixed: thresholds raised to 10²¹ / 10⁻⁷ (JavaScript's), so `3.3e15 IDR` and 64-bit integers print in full; 6 significant digits kept for the scientific form; reasons in §1.5 (case 59). |
| N10 | Fixed: consonant + `y` only (`key` → `keys`, case 52); a unit named like another's name or plural is `duplicate-name` (case 49). |
| N11 | Fixed: a `cell` frame is located at the cell, as A24 locates cell errors. |
| N12 | Fixed: `<expr N>` when a command has several expressions; `line`/`col` count within a multi-line argument. |

## Re-review (2026-12-10)

- **Reviewer:** the same reviewer agent as round 1 (Claude Opus 5.5), not the author
- **Reviewed:** `plans/m3a-language-core.md` draft 2 (`ab9d821`), checked against the author
  response above; scenarios re-run on the `689ca48` debug build under `/tmp/vx-m3a-review/`

### Status of round-1 findings

| Finding | Status | Note |
|---------|--------|------|
| B1 | Resolved | `file` kept for `path`/`resource`/50 MB `limit`; case 4 asserts two paths. Today's output already has `"file":"nosuch.vx"`, so this keeps it |
| B2 | Resolved | D12 now matches roadmap §2; open published schema plus a closed overlay for tests; case 1 checks the extra field. See R4 for one gap in how the open set is written |
| S1 | Resolved | trigger `|x| < 10^(1-d)` and rounding changes it: `5.001 USD` → `5 USD`, `0.015 USD` → `0.015 USD`, `0.4 JPY`; rounding mode stated (half away from zero, matches today's `0.125` → `0.13`) |
| S2 | Resolved | nested `error` is a short ref; output size measured in phases 1/3; memory limit → `resource` |
| S3 | Resolved | `call` frames at the call site; case 14 locations check out (2:11 body, 3:5 call) |
| S4 | Resolved | which errors each command reports is written down; `ok` ⇔ exit 0 or 3 (see R6) |
| S5 | Resolved | D13; see R7 (nit) |
| S6 | Resolved | whole component refused, order-independent location (last rate on a loop), hint, noise check; case 46 includes the reverse order |
| S7 | Resolved | triggers listed incl. data cells/headers/conditions; request evaluated before the stale check, so no per-value sets; POC and shape in phase 6 |
| S8 | Resolved, differently | D7 is now "blank lines never end a declaration; a column-0 declaration/heading does". It fixes A17 and A40 and keeps the 808 corpus files with blank lines in brackets working. The silent split `g = a` becomes `a + b`. New issue in R2 |
| S9 | Resolved (decision) | rule kept, with a better error and hint; non-goal recorded |
| S10 | Resolved / rejection accepted | identical duplicates stay allowed (§6.5 imports, repeated Markdown blocks): a sound reason. Breaking list still misses table items (R3) |
| S11 | Resolved | code table; `--help`/`--version` exit 0; case 8 |
| S12 | Resolved | leading-comment version lines honoured; Markdown block pragma. See R5 |
| S13 | Resolved | 7 phases; phase 1 is now a real thin slice |
| S14 | Resolved | no timing assertions |
| S15 | **Partly — my own finding was wrong** | Grid lines **are** indented (SPEC §10.1: "the block ends at the first non-indented line"). My round-1 claim that case 41's indentation was a confound was mistaken, and the "fix" broke case 45 (R1). The other S15 items are resolved (cases 16, 60, 61, 41) |
| S16 | Resolved | marker: comment starting with `# =>`, else the last `# =>` after ≥ 2 spaces or a tab; case 42 covers both of my scenarios |
| S17 | Resolved | empty `: text` cell is blank; case 33 |
| S18 | Resolved | `fraction` null beyond 1,000 digits |
| S19 | Resolved | noise table in §6; SPEC/README/examples 0 for every rule |
| N1–N12 | Resolved | except N9's stated threshold (R1b) and N1's reworded read-back claim (R8) |

### New findings in draft 2

**R1 — should-fix: case 45 now tests the wrong thing (caused by my S15 error).** A
non-indented `A1:B1: 7` after `grid g` isn't a grid line. It ends the grid, and today it
gives `parse` "expected `name = expression`" (checked: `grid g` / `A1:B1: 7`). So the
expected "a grid line is `REF: value`" can't come from the grid rule, and a code-only
assertion would pass for the wrong reason. Fix: put the line back inside the grid,
indented (`grid g` / `  A1:B1: 7`), and the same for `  XFE1: 5`. That is the audit's
original A41 scenario.

**R1b — should-fix: the "JavaScript thresholds" are misquoted, and §1.5 contradicts case 59.**
§1.5 and D4 say scientific form "non-zero and below 10⁻⁷". Case 59 expects `1e-7` →
`1e-7` and `1e-6` → `0.000001`, which is JavaScript's actual rule:
- `(1e-7).toString()` is `"1e-7"`, `(1e-6).toString()` is `"0.000001"`;
- JavaScript switches to scientific for magnitudes **below 10⁻⁶**.

Under the text as written, `1e-7` is not below 10⁻⁷ and prints `0.0000001`, so the case
fails. Fix: "below 10⁻⁶" in §1.5, D4 and §3, or change case 59. Decide whether the JSON
`value` plain range (exponent −7…33) should then be −6…33 to match; it doesn't have to.

**R2 — should-fix: D7's scope over tables and grids is undefined.** "A declaration continues
onto each following line that is blank, indented, or (inside brackets) at column 0." If a
`table` is a declaration, then `table t` / rows / *(blank)* / `  | 2 |` continues the table.
That contradicts A38's rule (indented row → "unexpected indentation"; case 39). Today that
input is "unexpected indentation" (checked). Grid blocks already survive blank lines today
(`grid g` / `  A1: 1` / *(blank)* / `  A2: 2` → `g.A2` = 2, checked). Fix: state that D7
applies to value, `fn`, `unit` and `rate` declarations. Tables end at the first line that
doesn't start with `|` at column 0; grids end at the first non-blank, non-indented line.
Answer to the coordinator's question: one missing `)` can swallow only blank lines,
indented lines and column-0 `#`/`)`/`]` lines until the next column-0 declaration or `##`
heading. Every top-level construct starts with one (`name =`, `table`, `grid`, `fn`,
`unit`, `rate`, `import`), so the damage stays local. The error is at the bracket (cases
18/19). I found no way to swallow a following declaration; the phase 4 10 MB shape covers
cost.

**R3 — should-fix: table changes missing from the breaking list.** §6 measures them, but
§3 "Breaking changes" doesn't list:
- indented table rows become `parse` errors (542 corpus files);
- a header without a trailing pipe **gains** its last column (4,588 corpus files; existing
  values change: `\| a \| b` / `\| 1 \| 2` now has `b`);
- a first data row of dashes with no separator is taken as the separator;
- header and separator rows accept row comments.

These are fixes. SPEC/README/examples have 0 hits, and §9.1 already said rows start with
`|`. But they change what existing files evaluate to, so the PR's user-visible list needs
them.

**R4 — nit: the open `type` set can mask malformed known values.** If the published
`Value` is `oneOf` the known branches plus a catch-all `{type: string, display: string}`,
then a malformed `number` (say, missing `fraction`) matches the catch-all. A client
validating with the published schema then accepts it. Fix: the catch-all requires
`type` ∉ the known names (`not: {enum: [...]}`). Same pattern for `kind`.

**R5 — nit: honouring any `# vinex …` line in the leading comment block can refuse a file
over prose.** `# Pricing model` / `# vinex 2 seats per user, see notes` matches "`# vinex`
followed by text starting with a digit that isn't `N.N`". That is a malformed pragma, so
`parse` and the file is not evaluated. `# vinex 0.1 pricing model` (trailing text) is
unspecified. Fix: the strict malformed check applies only to the first non-blank line.
Lines later in the leading block count only when they are exactly `# vinex N.N`
(optionally with trailing spaces).

**R6 — nit: `ok: true` with exit 3.** `calc --check` with stale annotations exits 3 and
prints `"ok": true`; an agent reading `ok` as "the check passed" is misled. Acceptable as
defined ("no errors"), but say it in §14.3: staleness shows in `warnings`
(`stale-annotation`) and non-empty `files[].changes`. Also define what `get`/`eval -f` print
for a file refused by its pragma: are the requested values the `parse` error, with exit 1?

**R7 — nit: D13 makes the "known shapes" list part of file semantics.** Whether
`IFERROR(r.qtty, 0)` is `0` or `!ref` now depends on how far the static pass infers shapes.
A later, smarter pass would change values. §12.1's known-shape list must be normative and
exhaustive, frozen at M12: declared table, value, `where`/`sort by`/`limit`/`select` of
one. Rows such as `items[1]` are in or out explicitly.

**R8 — should-fix: the reworded read-back claim is still false.** §1.1: "When `exact` is
true and `fraction` is present, `"<fraction as a division> <unit>"` reads back as the same
value". A unit binds to the literal just before it:
- `1/3 s^-1` → `0.333333 s` (checked: it is `1 / (3 s^-1)`);
- `1/4 USD` → `0.25/USD` (checked).

Fix: "`(n/d) * 1 <unit>`", or drop the claim.

**R9 — nit: case 3 changes expectation mid-milestone.** "(`cause` `[]` until phase 3)": the
E2E test isn't written in full in phase 1, so phase 3 edits an already-passing case. Either
case 3 asserts only the phase 1 fields and case 14 owns `cause`, or record the edit in the
phase 3 file.

### Verdict (re-review)

**No blockers. Should-fix: R1, R1b, R2, R3, R8.** All are small text or case corrections
that can land in draft 3 without another full round: a scoped check of those five is
enough. Both round-1 blockers and all 19 should-fix items are resolved, except S15, where
my own suggestion was wrong and is corrected by R1. The 7-phase split is sound: phase 1 is
a thin contract slice, and each later phase has its cases and shapes. D2, D7 and D13 are
coherent as recommended. Nits R4–R7 and R9 can be handled during the phases.

### Author response to the re-review — draft 3

All re-review findings applied in `plans/m3a-language-core.md` draft 3 (status: awaiting
human sign-off).

| Finding | Resolution |
|---------|------------|
| R1 | Fixed. Case 45's grid lines are indented again, each bad line in its own grid: `grid h` / `  A1:B1: 7`, `grid k` / `  XFE1: 5` (the audit's A41 scenario). |
| R1b | Fixed. Scientific display below 10⁻⁶ (JavaScript's actual rule) in §1.5, §3 and D4; case 59 (`1e-7` → `1e-7`, `1e-6` → `0.000001`) now agrees. The JSON `value` plain range moves to exponents −6…33 to match. |
| R2 | Fixed. D7's rule applies to value, `fn`, `unit` and `rate` declarations only; tables end at the first line not starting with `\|` at column 0 (A38), grids at the first non-blank, non-indented line (as today). The bounded-damage argument is recorded in §1.4. |
| R3 | Fixed. §3 breaking changes list the table changes with corpus counts: indented rows (542), headers gaining their last column (4,588), dash-row separator, row comments on header and separator. |
| R4 | Fixed. The published schema's catch-all for unknown `type` and frame `kind` requires a value outside the known set (`not: {enum: [...]}`). |
| R5 | Fixed. The strict malformed-pragma check applies to the first non-blank line only (`# vinex 0.1 pricing model` is malformed there); later lines of the leading block count only when exactly `# vinex N.N`. |
| R6 | Fixed. §1.1 says `ok` means "no errors", not "up to date" (exit 3 keeps `ok` true; staleness is in `warnings` and `files[].changes`); `get`/`eval -f`/`set` on a refused file exit 1 with each requested value being the `parse` error. |
| R7 | Fixed. §12.1's known shapes become normative and exhaustive, frozen at M12: declared table, a name whose formula is a known shape, `where`/`sort by`/`limit`/`select` of one, and its rows `t[i]`/`t[pred]`; nothing else. |
| R8 | Fixed. The read-back claim is now `(n/d) * 1 <unit>`. |
| R9 | Fixed. Cases 3 and 6 assert only phase 1/2 fields; case 14 owns `cause`, `cause_omitted` and the `affects (through …)` text, so no case changes expectation mid-milestone. |
