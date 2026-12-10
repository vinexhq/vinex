# Phase 2: Error text and request errors

- **Reviewer:** fresh adversarial agent (Claude Opus 5.5), not the author
- **Commits:** c8d67ec..ba2138f (`git diff ae2134c..ba2138f`)
- **Date:** 2026-12-10

## Changes
- SPEC.md (§11.1, §12.1, §12.3, §14, §14.1, §14.4, §14.6)
- schema/v1.json
- src/main.rs, src/report.rs
- tests/cli.rs, tests/common/mod.rs, tests/contract.rs, tests/evaluator.rs, tests/safety.rs
- plans/m3a-language-core/phase-02-error-text.md

## Gates
- [x] `cargo test`, `clippy --all-targets -D warnings`, `fmt --check`, `calc --check SPEC.md`
      re-run by the reviewer at ba2138f: all pass (Windows clippy not re-run)

## Checklist
- [x] Delivers what the phase file asks for: every acceptance criterion checked by hand
      (cases 6–12, `set nosuch=1`, `check --bogus --json`, `x=1e999999`, `get --help --json`)
- [ ] TDD compliance: the `… and N more cells with errors` line and its 20-place cap have no
      test (S5)
- [ ] Matches SPEC.md: S1 (stderr under `set --json`), S3, N1, N2 and N6 contradict or blur the
      new text
- [ ] Edge cases: wide and combining characters (S4); CRLF Markdown (P1, pre-existing)
- [ ] Errors: right code, location and hint. S2 and S3 leave the agent unable to tell which
      value or argument is wrong
- [x] No panics, no quadratic paths: nothing found. Timings are below

## What was tried
Debug and release builds of ba2138f, plus a pre-phase build of ae2134c in a temporary
worktree under /tmp (since removed). Scratch files are in /tmp/vx-m3a-p2/.
- `get`/`eval`/`eval -f`/`set`/`inputs`/`check` on: tabs before the span; CJK, combining
  and emoji text and U+200B before the span; CRLF `.vx`; CRLF and `\r` in command-line
  expressions; multi-line declarations; multi-line expressions (in the label and in
  `affects`); table cells with column formulas and with per-row overrides (25 overrides +
  5 column cells, so more than 20 places); grids; cycles; `ref`/`ambiguous`/`unknown-name`
  in `<expr N>` at different positions among plain names; `set` on inputs and on cells by
  index and by predicate; `--get` with expressions and unknown names.
- Markdown: shared plus `isolated` blocks with stale annotations, an indented fence,
  stdin with `--markdown`, a file name with a space.
- Request errors: every clap failure I could think of (unknown option, missing arguments,
  `--json` before the subcommand, `--json` twice, `--` before `--json`, `help get --json`,
  bare `vinex`, `get --version`). Literal limits in `set` values, cells and `--rate`.
  `--rate` refusals (`0`, `-1`, `0.0`, `1/0`, `nosuch`, unknown currency).
- Stderr under `--json` for every command.
- `--max-steps` / `--timeout` on files where the whole-file stale check runs out
  (`annotations-unchecked`) in `get`, `eval -f`, `set` and `inputs`.

## Timings (release, Apple M-series; ae2134c → ba2138f)

| Shape | before | after |
|---|---|---|
| `check` on 100,000 stale annotations | 0.47 s / 198 MB / 6.0 MB stderr | 0.75 s / 202 MB / 15.9 MB stderr |
| same, `--json` | 0.76 s / 393 MB | 0.73 s / 387 MB (same bytes) |
| `get s100k.vx a` | 0.54 s / 284 MB / 689 KB stderr | 0.54 s / 286 MB / 246 B |
| `inputs` / `set a=2` / `eval a -f` on that file | 0.25–0.28 s / 134–139 MB | 0.54–0.64 s / 286 MB |
| `get many.md a`, 20,000 two-line `isolated` blocks (1.3 MB) | 0.02 s / 30 MB | 2.50 s / 50 MB |
| same, 5k / 10k / 20k / 40k blocks | — | 0.63 / 1.33 / 2.51 / 5.02 s (linear) |

These agree with the author's table. Nothing is quadratic. The Markdown case is 125 times
slower for `get`/`inputs`/`eval -f`/`set`: each `isolated` block now gets its own
`parse_doc` + `Evaluator::new` + `analyze`, at about 125 µs per block even for a 2-line
block. `check` on the old build costs the same 2.5 s, so the fixed cost per block is old.
Only these four commands now pay it. See N7.

## Findings

### S1 — should-fix: `set --json` prints the text stale warning to stderr as well
- **Where:** `src/main.rs` `cmd_set`: `printed.push((false, warning))` runs whether or not
  `--json` is given, and `printed` is flushed whatever `json` is.
- **Scenario:** `s.vx` = `# vinex 0.1` / `a = 1` / `b = a + 1  # => 3`.
  `vinex set s.vx a=2 --json 2>&1 >/dev/null` prints
  `s.vx:3:12: warning[stale-annotation]: 1 stale annotation (line 3)` plus the source line,
  caret and hint. `get`, `eval -f`, `inputs` and `check` print nothing to stderr under
  `--json`. An agent that runs `… --json 2>&1` and parses the result gets invalid JSON,
  but only from `set` and only when the file has a stale annotation. The text is also
  rendered for nothing, which is the cost `6ec10d8` removed from `check --json`.
- **Fix:** with `json`, don't build or push `warning`. Add a test: `set --json` on a file
  with a stale annotation has empty stderr. Better, make `tests/common` assert empty
  stderr for every `--json` run that exits 0 or 1.

### S2 — should-fix: a `limit` error in `set` doesn't say which value it is in
- **Where:** `src/main.rs`, `set`'s CLI-value limit path; §12.1 request-level `limit`.
- **Scenario:** `vinex set p.vx churn=1 'price=1 + 1e999999'` gives the text
  `error[limit]: number is out of range (beyond 10^10000)`. With `--json`: `file` null,
  `line` 1, `col` 5, `names` []. Neither form says the error is in `price`. The JSON
  position is relative to a value it doesn't name. The same applies to
  `--rate 'EUR=1e999999 USD'`, which gives `col` 1 (the amount's column, not the
  `--rate` string's) with nothing pointing at the `--rate`. §12.1 says "its line and column
  within the value", but the agent can't tell which value.
- **Fix:** put the target in the place and the names: text
  `<value of price>:1:5: error[limit]: …` with the source line and caret (the label §12.3
  already defines), and JSON `names: ["price"]`. For `--rate`, name the rate in the
  message (`` in --rate `EUR=…` ``). The plan's note "text keeps `error[limit]: …` without
  a place" is the gap. It also disagrees with JSON, which has a place.

### S3 — should-fix: clap errors under `--json` lose the part that says what's wrong
- **Where:** `src/main.rs` `clap_error`: `text.lines().next()`.
- **Scenario:** `vinex get --json` and `vinex check --json` give
  `"message": "the following required arguments were not provided:"`. The sentence ends
  in a colon and never names `<FILE>`/`<NAMES>`. `vinex --json check c.vx` (the flag
  before the subcommand) prints a JSON envelope whose message is
  `unexpected argument '--json' found`, and clap's tip (`'check --json' exists`) is
  dropped. The agent gets JSON telling it `--json` is wrong. `hint` is always null, so the
  usage line, which text output keeps, is gone too.
- **Fix:** build the message from the first paragraph with its lines joined
  (`the following required arguments were not provided: <FILE>, <NAMES>...`). Put the
  `tip:` text, or the `Usage:` line, in `hint`. Either accept `--json` before the
  subcommand (make it a global arg) or say in §14 that it goes after the command. A test
  asserting the JSON message names the missing argument.

### S4 — should-fix (pre-existing in `check`, now in every command): the caret is off under wide and combining characters
- **Where:** `src/report.rs` `underline`/`underline_short`. The caret column counts
  characters, not display columns.
- **Scenario:** `x = "café" & (1/0)` written with `e` + U+0301: the caret sits one column
  right of `1/0`. `名前 = "日本" & (1/0)`: four columns left of it in any terminal (each
  CJK character takes two columns). Since this phase `get`/`eval`/`set`/`inputs` use the
  same renderer, so a value or `<expr>` with CJK text puts the caret under the wrong
  characters. §12.3: "a caret under the span".
- **Fix:** count East Asian Wide/Fullwidth characters as 2 and combining marks
  (Mn/Me/ZWJ-joined) as 0 when padding and drawing carets. A small table in `text.rs` is
  enough if the dependency policy rules out `unicode-width`. If this is deliberately left
  for later, write the limitation into §12.3 and add a pinning test.

### S5 — should-fix (TDD): `… and N more cells with errors` is untested and undocumented
- **Where:** `src/main.rs` `errors_text` (the `more` line); §12.3 and §14.4.
- **Scenario:** a table with `y = 1 / x`, 25 rows with their own `= i / 0` override and 5
  plain rows, `x = 0`. `vinex get places.vx t` prints 20 diagnostics (lines 5–24), then
  `… and 10 more cells with errors`. That line is outside the §12.3 layout, has no code,
  and isn't in the spec (§12.3 says only "at most 20 places"). No test in `tests/` or
  `main.rs` asserts it: `grep "more cells" tests/ src/` finds only the `format!`. The
  column formula's own place (5 cells) is never shown, though it is the most common cause
  here. That follows from showing the first 20 places, but it isn't stated anywhere.
- **Fix:** a CLI test for the 21st place and the count. Document the line in §12.3 (or fold
  it into the layout, e.g. a final `affects`-style `and 10 more cells`). Consider listing
  places by how many cells they affect, or at least saying "first 20 places in row order".

### S6 — should-fix: `set --get <expr>` prints a diagnostic with no position, which §12.3 reserves for request-level errors
- **Where:** `src/main.rs` `cmd_set`, the `lookup` closure: `Value::err("unknown-name", …)`
  with no origin.
- **Scenario:** `vinex set c.vx churn=2 --get 'ltv/0'` gives `ltv/0 = !unknown-name` /
  `error[unknown-name]: unknown name \`ltv/0\`` / `affects: ltv/0`, exit 1, and JSON
  `line`/`col` null. `set p.vx churn=1 --get nosuch` behaves the same way, while
  `get c.vx nosuch` gives `<expr>:1:1: error[unknown-name]: …` with the source line and
  caret. By §12.3 a line without a position is a
  request-level error, but exit 1 and `unknown-name` say otherwise.
- **Fix:** either evaluate `--get` names as `get` does (labels `<expr N>`), or refuse a
  `--get` that isn't a value or cell as `usage` (§14.1 says `--get name…`). Add a test.

### N1 — nit: the stale hint differs between text and JSON, and is wrong for Markdown stdin and names with spaces
- `get st.md a` text: `` hint: run `vinex calc st.md` ``. JSON: `` "hint": "run `vinex calc`" ``.
  `check` text: `` run `vinex calc` ``. That's three forms.
- `cat st.md | vinex get --markdown - a`: `` run `vinex calc -` ``. Run as written, it reads the
  Markdown as `.vx`, so it should be `vinex calc --markdown -`.
- `get "my model.vx" a`: `` run `vinex calc my model.vx` ``. Pasted, that names two files.
- Fix: one helper for the hint, used in text and JSON, that shell-quotes the path when it
  needs it and adds `--markdown` for Markdown stdin.

### N2 — nit: §12.1's `annotations-unchecked` row still says "`get` couldn't check…"
§14.6 was updated to "`get`, `eval -f`, `set` or `inputs`", but the warnings table wasn't.
`set r.vx a=2 --max-steps 2000` prints the warning.

### N3 — nit: a `check` stale warning doesn't name the value or cell in text
§12.1 says `stale-annotation` is "naming the value or cell". `check cell.vx` prints
`` warning[stale-annotation]: `5 USD` → `2` `` for a cell, with no `affects` and no cell
name. Only the caret, under a row of several columns, says which cell it is. JSON has
`names`. Fix: `` `t[1].y`: `5 USD` → `2` `` or an `affects:` line.

### N4 — nit: an expression in `affects` is ambiguous
`get c.vx 'MAX(ltv, 1)'` prints `affects: MAX(ltv, 1)`, which reads as the two names
`MAX(ltv` and `1)`. A multi-line expression shows as `affects: ltv\u{a}+ 0`. Using the
label (`affects: <expr>`, `<expr 2>`) would be unambiguous and match how the place is
named.

### N5 — nit: `set`'s `affects` repeats its label, contrary to §12.3's wording
`set p.vx churn=1/0` gives `<value of churn>:1:1: …` then `affects: churn`. §12.3 says an
error that started in the request's own command-line expression names nothing more.
`errors_text(…, None)` in `set` never passes `own`. Either pass the value's source when it
is the requested target, or reword §12.3 so the rule covers `get`/`eval` only. Also,
without `--get`, `affects` and JSON `names` use the target as typed (`t[ a==1 ].a`); with
`--get t` they use the canonical cell (`t[3].a`).

### N6 — nit: §12.1's `limit` row calls a CLI value's limit "a usage error"
The static `limit` row ends "…and a usage error in a CLI value", but the code is `limit`
(the request-level table separates `usage` and `limit`). Say "a request-level `limit`
error in a CLI value (exit 2)".

### N7 — nit: whole-file checks make `inputs`/`set`/`eval -f` about 2× slower and Markdown `get` about 125× slower
This follows from §11.1 and is in the author's table, so it isn't a defect. But
`Evaluator::new` per `isolated` block costs about 125 µs whatever the block's size (see
Timings), and `get` on a document with many examples now pays it every time. An
expensive `isolated` example (up to the default 10^10 steps and no timeout) now delays
`get` of an unrelated shared value. Worth a perf case in `scripts/perf.py` and a look at
`Evaluator::new`'s fixed cost.

### N8 — nit: duplicate diagnostics across requests
`get t.vx 't[1].b' 't[1]' t --json` gives four errors, three of them the same
(`t[1].b`, line 6). In text the same place is printed once per request. This predates the
phase, but the phase made "once per place" a rule within a request. Consider deduping by
(place, name) across the requests in JSON.

### N9 — nit: `vinex` with no arguments prints `error[usage]: Plain-text reactive calculations for humans and LLMs` followed by the full help
clap's "display help on missing subcommand" error is rendered as a usage error whose
"message" is the about line. Use `error[usage]: a command is required` followed by the
usage lines, or print the help and exit 2 without the `error[usage]:` prefix.

### P1 — pre-existing, outside this phase (report separately; likely blocker for Windows users): a CRLF Markdown file is never evaluated
`printf '```vinex\r\na = 1\r\n```\r\n' > crlf2.md; vinex check crlf2.md` gives
`error[fence-attribute]: a lone carriage return on a vinex fence line …`, exit 1. Every
`get`/`inputs` on a CRLF `.md` then fails with `error[path]: … has no shared ```vinex
blocks`. The same happens at ae2134c. `src/files.rs` checks `b.attr.contains('\r')`, and
for `\r\n` the attribute keeps the `\r`. The `markdown.rs` unit test for CRLF only covers
finding the blocks. Needs a bug-fix branch with a CLI test.

## Deviations (reviewer's view)
- **`set --rate` with a rate that isn't positive is `usage` (was `domain`):** sensible.
  `domain` isn't a request-level code, and the refusal stops the request before any file
  content is evaluated. It's documented in §12.1's `usage` row and tested
  (`tests/safety.rs` case 15). The message could name the offending `--rate` when there
  are several.
- **Cell errors grouped by place, at most 20 places (text only; JSON keeps one per
  cell):** sensible, and it's in §12.3/§14.4. But the trailing `… and N more cells with
  errors` line is undocumented and untested (S5).
- **`<value of churn>` / `<value of t[1].b>` label for `set` values:** good, and in §12.3.
  It should also be used for `limit` errors (S2), and it makes the `affects` repeat (N5).
- **`affects` now lists cell names instead of counting them (`affects 20 cells` →
  `affects: t[1].b, …, t[20].b and 99,980 more`):** better for agents. It follows the
  design.
- **`eval -f`, `set` and `inputs` evaluate the whole file (and every `isolated` block):**
  this is what §11.1 requires, but it is a visible cost (N7). `set` should keep it out of
  stderr under `--json` (S1).

**CHANGES REQUESTED.** No blockers. Six should-fix items (S1–S6). S1–S3 are what an agent
would trip over first.

## Resolution
- **S1** — fixed in `403c990`: `set` doesn't build or print the stale text under `--json`; `tests/common` now fails every `--json` run that writes to stderr (all commands, all exit codes).
- **S2** — fixed in `faffad2`: a CLI value beyond the literal limits is `<value of price>:1:5: error[limit]: …` with the value and a caret, and JSON `names: ["price"]` (`t[2].b`, `--rate EUR`); the request-error schema allows that one name.
- **S3** — fixed in `4e8073a`: the JSON message is clap's first paragraph whole (`…not provided: <FILE>, <NAMES>...`), the hint its tip and usage line; `--json` (with the limits) is a global option, so `vinex --json check c.vx` works.
- **S4** — fixed in `181e2fb`: `text::display_width` (East Asian wide/fullwidth 2 from a UAX #11 range table, combining marks/ZWJ/variation selectors 0) lines up carets in the shared renderer; no new dependency. Unit test with CJK, `e` + U+0301 and a long CJK line.
- **S5** — fixed in `355d5b7`: CLI test for 26 places (20 shown, then `… and 10 more cells with errors`); §12.3 documents "the first 20 places in row order" and that line.
- **S6** — fixed in `82c44ff`: `set --get` evaluates names that aren't values or targets as expressions, labelled `<expr>`/`<expr N>` as in `get`.
- **N1** — fixed in `794c15c`: one hint, text and JSON: ``run `vinex calc <file>` ``, the path shell-quoted when needed, `--markdown -` for Markdown stdin.
- **N2** — fixed in `794c15c`: §12.1's `annotations-unchecked` row names `get`, `eval -f`, `set` and `inputs`.
- **N3** — fixed in `794c15c`: `check`'s stale warnings end with `affects: <value or cell>`.
- **N4** — fixed in `82c44ff`: an expression is named by its label in `affects` (`affects: x, <expr 2>`).
- **N5** — fixed in `82c44ff`: an error in a value given to `set` for the shown target prints no `affects` (its label names it). The target as typed vs canonical (`t[ a==1 ].a` vs `t[3].a`) is left as is: names are shown as requested, as in `get`.
- **N6** — fixed in `faffad2`: §12.1's static `limit` row says "a request-level `limit` error (exit 2) in a CLI value".
- **N7** — accepted: linear (~125 µs per `isolated` block), required by §11.1/C32; `check` already paid it. Not added to `scripts/perf.py` in this phase; `Evaluator::new`'s fixed cost is a follow-up.
- **N8** — fixed in `82c44ff`: `get` prints an error several requests reach once per place, naming each; JSON lists it once per place and name.
- **N9** — fixed in `4e8073a`: `vinex` alone prints clap's help to stderr, exit 2, no `error[usage]:`; `vinex --json` is a JSON `usage` error ("requires a subcommand").
- **P1** — fixed in `be30e50` (separate commit, CLI reproducing test): the CR of a CRLF fence line is its line ending; a lone CR is still `fence-attribute`.

