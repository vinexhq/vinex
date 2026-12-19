# Phase 2: `query`: a table as Markdown or JSON, with its source rows

- **Reviewer:** a fresh adversarial reviewer agent (Claude Opus 5.5); it did not write the phase
- **Commits:** c5d7ab0..616cf44 (diff `703d51d..616cf44`; a5dfa45 fills the Handover)
- **Date:** 2026-12-19

## Changes
- src/commands.rs (modified: `query`, `shell_word`)
- src/main.rs (modified: the `query` subcommand)
- src/tools.rs (modified: `vinex_query`, the `--max-output` hint, INSTRUCTIONS, one unit test)
- src/value.rs (modified: `table_markdown` pads by display width)
- schema/v1.json (modified: `$defs/query`, the descriptions)
- SPEC.md (modified: §12.1 `usage`, §14.1, §14.3, §14.4, §15.3, §15.4, §15.7)
- CHANGELOG.md, README.md, scripts/perf.py (modified)
- plans/m6-read-edit.md (modified: §16 deviations)
- tests/cli.rs, tests/common/mod.rs, tests/mcp.rs, tests/read_edit.rs (modified)

## Gates
- Author's Handover: every code commit gated before it was committed (PASS). `rebase --exec` over
  c5d7ab0..8aea3c2 and af4d2b9..616cf44 gave PASS at every commit. Two of those commits
  passed only on a re-run after a load-sensitive timing test failed. 965 tests (961 before).
  The reviewer did not re-run the gates or perf.
- The re-runs under load are acceptable. The tests that failed were
  `running_out_of_a_resource_stops_the_work_at_once` (`tests/evaluator.rs`: it times
  `check` with and without `--max-steps`), the npm launcher's timing tests and M5's case 17a.
  None of them exercises code this phase changed. Each commit got a full PASS at its own
  sha. The one commit left without a PASS, `7660994`, touches only `plans/`, so it needs no gate.
- The Windows failures before `616cf44` are acceptable with a nit (F7). They are test-harness
  defects that only Windows CI could show: a test assumed a temporary path is a plain word, and
  phase 1's Unix-only cases passed vacuously, so pending ones "passed". The product code is not
  at fault. The gate as defined (macOS plus Windows clippy) passed at every commit, and CI is
  green at `616cf44`. The rule is still that every commit is green on its own, and on Windows
  `c5d7ab0`..`fcddb96^` are not, nor are phase 1's commits.

## Checklist
- [x] Delivers what the phase file asks for: cases 7, 8, 9, 29-query, 30-query, 32-query and
      33-query, the tool, SPEC, schema, CHANGELOG, README, the perf case and the draft PR
- [ ] TDD compliance: every behaviour has a test that was seen failing. **No**: two
      behaviours have no test that can fail (F1, F2)
- [x] Matches SPEC.md (two small omissions, F5 and F6)
- [x] Edge cases: blank, empty, zero, negative, huge, malformed, unicode (see below)
- [x] Errors: right code, location and hint (hint nits F3, F4)
- [x] No panics on user input; no unbounded recursion or quadratic paths

What was tried, through `target/debug/vinex` and `vinex mcp --root`:
- **Differential against `get`.** 20 expressions were run with `get` and `query`, text and
  `--json`. Stdout, stderr, exit code, `errors`, `warnings` and `value` were byte-equal every time.
  The expressions covered `where`, `sort by` over ties, blanks, text against numbers and mixed
  units, `limit 0`, `limit -1`, `limit 99999999999999999999`, `select`, `select` naming a missing
  column or one column twice, nested `where`, `IF(true, customers, big)`, a padded name, an NFKC
  name, `nosuch where …`, and a `PREV` column with blank errors.
- **D3 mapping.** `source.rows` follows the result's order after `sort by`, `where` and
  `limit`: `customers sort by plan` gives `[3,1,2]`, `big sort by seats desc` gives `[3,2]`,
  `t sort by k desc limit 3` gives `[6,5,4]`, and `notes.md`'s `timesheet` gives 1-based rows.
  An error expression gives `source: null`, exit 1.
- **Display width.** Tried CJK in headers and cells, combining `é`, halfwidth kana, a Hangul
  L+V pair, a flag, quoted text with `\u{200b}`/`\u{202e}`, and `\|`. All line up except an
  emoji ZWJ sequence (F8).
- **Limits.** `--max-steps=1000`, `--timeout=50ms` and `--max-memory=20M` on a 200,000-row
  query each give `error[resource]`, exit 2, in text and JSON. `--max-steps 1` on a non-table
  gives `resource`, not the refusal.
- **MCP.** Checked the sorted query, `ltv` and `customers[2]` (the `vinex_get` hint), `""`
  (`parse`, `source` null), `query: 3`, a missing `query`, an extra argument,
  `../outside.vx`, and `nosuch …`. Under `--max-output 1K`, `t` over 1,500 rows gives `resource`
  with the hint while `vinex_get` keeps `hint: null`. Small queries of a table with error cells
  fit. In `tools/list`, `vinex_query` is last, `readOnlyHint: true`, `openWorldHint: false`.
- **Other inputs.** A Markdown file, `--markdown -`, stdin `-`, a Markdown file with no shared
  block (`path`, exit 2), and a stale file: the warning is on stderr and in JSON `warnings`,
  as `get` gives it.
- **Mutations.** Each was run on the focused tests
  (`cargo nextest run query m6_acceptance read_tools explain mcp`), then the file was restored
  and the binary rebuilt: F1 and F2.

## Findings

### F1 (should-fix): nothing tests that `source.rows` follow the order `sort by` gives

D3's purpose is that an agent edits the rows a query names (`set customers[3].seats=…`, and
`delete` in phase 3), so the mapping after a sort is the property that matters. Every
assertion on `source` uses a `where` that keeps declared order: case 8 has `[2,3]`, and
`query_reports_errors_as_get_does` has `[2]`.

Mutation: in `commands::query`, write the row numbers sorted ascending instead of in the
result's order (`s.sort(); rows.push_str(&(s[i] + 1)…)`). The 24 tests matching
`query m6_acceptance read_tools explain` all pass. With the mutation,
`vinex query pricing.vx "customers sort by mrr desc select plan" --json` would give
`"rows":[1,2,3]` against values `ent, team, pro`. An agent would then edit `pro` believing
it is `ent`.

Fix: a test (CLI or a case-8-style assertion) on a query whose sort reorders rows, e.g.
`customers sort by mrr desc limit 2` with `source.rows == [3,2]`.

### F2 (should-fix): `query`'s stale warnings are not tested

Task 1 says "errors and stale warnings as `get`". The behaviour works: a copy of `pricing.vx`
with line 14 `# => 700 USD` makes `query stale.vx big` print `warning[stale-annotation]` on
stderr, and `--json` gives it in `warnings`. But no test can fail on it.

Mutation: replace `warnings.extend(stale)` with `let _ = stale` and drop `{warning}` from
the stderr text. Every test matching `query m6_acceptance read_tools explain mcp` passes
(34 run). Case 32-query uses the up-to-date fixture, so it compares `[]` with `[]`.

Fix: one CLI test on a stale copy, covering text and JSON. Under MCP the hint is
`call vinex_calc …`.

### F3 (nit): the refusal's CLI hint doesn't run when the expression or file starts with `-`

`vinex query pricing.vx -- -ltv` prints `` hint: read it with `vinex get pricing.vx -ltv` ``.
Running that gives `error[usage]: unexpected argument '-l' found`, exit 2. The same happens with
a file named `-p.vx` (`` `vinex get -p.vx ltv` ``). `shell_word` counts `-` as plain anywhere,
but quoting wouldn't help either, since clap still sees a leading `-`. Fix: put `--` before
the arguments when either starts with `-`, or always.

### F4 (nit): the stdin hint drops `--markdown`

`vinex query --markdown - hourly < notes.md` hints `` `vinex get - hourly` ``, which would
read the Markdown as `.vx`. Add `--markdown` when it was given, or leave it as is and note it.

### F5 (nit): the CHANGELOG's display-width entry names only `get` and `query`

`table_markdown` is reached through `show_value`, so `eval -f` tables and `set --get` tables
change too. `vinex eval -f w2.vx 't select 名前'` pads `ab` to the CJK header's width.
Say "tables printed by `get`, `query`, `eval` and `set --get`", or "every table vinex prints".

### F6 (nit): SPEC §12.1's `path` row doesn't name `query` (or `explain`)

The row lists "for `get`, `set`, `inputs` and `eval -f`, a Markdown file with no shared
`vinex` block". `vinex query noshare.md t` gives that `path` error, exit 2, and so does
`explain`. §14.1's "Errors … as `get`" covers it only implicitly. Add both to the list.

### F7 (nit): on Windows, the phase's first commits are red

The Handover records that `c5d7ab0`..`af4d2b9` fail
`query_refuses_what_is_not_a_table_naming_its_type`, and that every commit before `616cf44`,
phase 1's included, fails `m6_acceptance`. The fixes `fcddb96` and `616cf44` are correct:
`judge` now skips `UNIX_ONLY` ids off Unix, pending or not, and `m6_acceptance` checks that
those ids exist. Folding `fcddb96` into `c5d7ab0` is cheap while the PR is a draft, and would
make the phase's own commits green everywhere. Folding `616cf44` into phase 1's harness commit
rewrites reviewed SHAs, so that one is the human's call. If neither is done, the Handover's
record is enough.

### F8 (nit): an emoji ZWJ sequence is measured as its parts

`👨‍👩‍👧` counts 6 columns (three wide emoji plus two zero-width joiners), and terminals draw
it as 2. Its row's border is 4 columns off in `vinex query w2.vx t`. This follows SPEC §14.1's
rule ("as §12.3 lines up carets"), so it is not a bug against the spec. Accept it, or measure
grapheme clusters later for both carets and tables. No change is needed for this phase.

### F9 (nit): `source` is built for text output too

`commands::query` builds the `source` JSON string (about 8 MB for 1,000,000 rows) before
knowing whether `--json` was given, and text output never uses it. The cost is linear and
small next to evaluation (the Handover's timings include it), but it could move inside
`json.then(...)`.

## Deviations (verdict)

1. **"is a {type}" for every type, and the CLI hint quoted for a POSIX shell: accept.** The
   JSON `type` names are the contract the phase file asked for. "is a text" reads a little
   oddly, but "a"/"an" can't go wrong: no type but `error` starts with a vowel, and errors
   never reach the refusal. Quoting makes the hint copy-pasteable for `t[1]`, `ltv * 2`,
   `"it's"` (`'"it'\''s"'`) and a file name with a space. F3 and F4 are its remaining gaps.
2. **The message every tool gives, plus the hint
   `` the table is never cut; narrow the query with `select` and `limit` ``: accept.**
   It keeps the shared message, and it adds the way out that design §1.6 asked for. The hint
   is attached to any overflow of `vinex_query`, including one where 1,000 error diagnostics
   rather than the table fill the space. Narrowing still helps there, so this is fine.
3. **`query --json` of an error expression: `source: null`, `value` the error, exit 1:
   accept.** This is `get`'s behaviour for the same expression. An error has no rows to name,
   and refusing with `usage` would hide the diagnostic. The type of an errored expression is
   unknown, so it can't be refused as "not a table". The schema's `oneOf` object/null and the
   `$defs/query` description match it.
4. **SPEC §12.1's `usage` row naming `explain`'s and `query`'s refusals: accept.** This was a
   gap phase 1 left. The `path` row has the same gap (F6).

## Resolution

- **F1** — fixed, `d129ce5`: `query_source_rows_follow_the_results_order` (`customers sort by mrr desc select plan --json`: `source.rows` `[3, 2, 1]` with values `ent, team, pro`); seen failing with the review's mutation (rows written sorted: `[1, 2, 3]`).
- **F2** — fixed, `d129ce5`: `query_reports_stale_annotations_as_get_does` on a copy with line 14 `# => 700 USD` (text: the warning on stderr; `--json`: one `stale-annotation` at line 14); seen failing with the review's mutation, and with only the JSON half dropped (`warnings` empty).
- **F3** — fixed, `13b498d`: when the file or the expression starts with `-` (stdin's `-` aside), the hint puts `--` before them (`` vinex get -- p.vx -ltv ``); the test also runs the hinted commands. SPEC §14.1 says so.
- **F4** — fixed, `13b498d`: stdin read with `--markdown` is hinted `` vinex get --markdown - hourly ``; seen failing with that branch disabled.
- **F5** — fixed, `41a7b84`: the CHANGELOG names `get`, `query`, `eval` and `set --get`.
- **F6** — fixed, `41a7b84`: SPEC §12.1's `path` row names `explain` and `query` (both checked by hand on a Markdown file with no shared block: `path`, exit 2).
- **F7** — not changed, as the coordinator decided: pushed history isn't rewritten. The PR is squash-merged, so the intermediate Windows failures (`c5d7ab0`..`af4d2b9` for the refusal test, everything before `616cf44` for `m6_acceptance`) never reach `main`; the Handover records them.
- **F8** — no change (accepted by the review: it follows SPEC's display-width rule, the one carets use; grapheme clusters for both are later work).
- **F9** — fixed, `1758c03`: `source` is built inside the JSON branch only; covered by case 8, F1's test and the errors test.

Fix commits `d129ce5..41a7b84`, each made after `/tmp/vinex-gate.sh` passed; then `git rebase --exec '<gate>' d129ce5^`: PASS at every commit (967, 968, 968, 968 tests), no re-runs, SHAs unchanged. No blockers, so no fix re-review.
