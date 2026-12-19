# Phase 1: `explain`

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** e70eb7b..fba5948 (a434d15 fills the Handover only)
- **Date:** 2026-12-18

## Changes
- CHANGELOG.md, CLAUDE.md, README.md, SPEC.md (§14.1, §14.2, §14.3, §14.4, §15.3, §15.4, §15.7) (modified)
- schema/v1.json (modified: `$defs/explain`, `Explanation`, `ExplainRead`)
- src/explain.rs (new), src/eval.rs, src/commands.rs, src/tools.rs, src/main.rs, src/lib.rs, src/value.rs, src/doc.rs (modified)
- tests/read_edit.rs (new), tests/fixtures/*.vx, tests/fixtures/notes.md (new)
- tests/mcp.rs, tests/cli.rs, tests/common/mod.rs (modified)

## Gates
- Author's Handover: every commit gated (`rebase --exec`), PASS at each commit after a
  re-run of two load-sensitive timing tests (`df08060`, `d8a3617`); 952 tests at
  `fba5948` (938 at the base). Not re-run by the reviewer.
- The reviewer built once (`cargo build`, debug) and ran only targeted things: the
  scenarios below through `target/debug/vinex` and `vinex mcp --root`, `cargo nextest run
  --lib explain`, and three mutations (restored afterwards; `git status` clean).

## Checklist
- [x] Delivers what the phase file asks for (cases 1–6, 30-explain, 32-explain out of `PENDING`; `PENDING` holds the phase 2–4 ids)
- [ ] TDD compliance: several specified behaviours have no test (F4)
- [x] Matches SPEC.md (with F1 and the nits below); SPEC, CHANGELOG, README, CLAUDE.md updated
- [x] Edge cases tried: blank, empty name, zero, negatives, cycles, unicode/4-byte characters, CRLF, BOM, stdin, Markdown (indented fence), grids, overrides, errors in lists and tables, short-circuits (`??`, `IF`, `and`, `or`, `IFERROR`), `@name`, nested `where`, `prev`/`row()` inside conditions
- [x] Errors: codes, locations and hints as `get`/`set` for what the design specifies
- [x] No panics found on user input; deep chain (100,000 values) fine; `--max-steps` and `--timeout` give `resource`, exit 2

## Findings

### F1 — should-fix: a target condition that reads the explained column empties the explanation

`explain_target` resolves `t[<condition>]` with `select_row` in the **same** `Evaluator`
before the recorder is installed (`src/commands.rs` `explain` → `explain_target` →
`target_row`). When the condition evaluates the explained cell, the cell is memoised
first; `crate::explain::explain` then reads it from the memo and records nothing.

```console
$ vinex explain pricing.vx 'customers[mrr == 928 USD/month].mrr'
## Customers
customers[2].mrr = seats * seat_price
                 = 928 USD/month
$ vinex explain pricing.vx 'customers[mrr == 928 USD/month].mrr' --json
… "reads":[], … "substituted":null, …
$ vinex explain pricing.vx 'customers[2].mrr'
## Customers
customers[2].mrr = seats * seat_price
                 = 40 * 23.20 USD/month
                 = 928 USD/month
```

Expected: the same explanation for the same cell however it is named (SPEC §14.1:
replaced "when evaluating this formula read it"; it did read `seats` and `seat_price`).
Any condition or index that reaches the explained cell does it
(`customers[ROWS(customers where mrr > 0 USD/month)].mrr`). Fix direction: resolve the
target row in a throwaway evaluator (or before any value is memoised in the one that
explains), and add the case above as a test.

### F2 — should-fix: timings were taken on a debug build under heavy load, but tasks 4 and 5 require the release build, and are ticked

Phase file task 4 ("release build, median of 5: no more than 2% slower") and task 5
("Timing (Design §5, phase-1 rows, release build)") are ticked, but the Handover's
Timings say "**debug build** … while the machine was shared (load average around 20)".
A 2% threshold measured on a debug build at load 20 doesn't show what the criterion
asks. The task 4 row also measures `check share.vx` where the criterion names `get` on
`share.vx`. Re-measure on the release build (on a quiet machine), or untick the
criteria and say why.

### F3 — should-fix: the user-visible deviations are not recorded in the design doc

The phase rules (phase file "Rules", last bullet) and design-and-planning.md ("Design
deviation during implementation: stop and record it in the design doc") require the
deviations in `plans/m6-read-edit.md`'s "Deviations" section. The design doc is
unchanged since `64d01a8` (`git log -- plans/m6-read-edit.md`); deviation 1 even leaves
§1.1's "A table is listed … but never substituted" contradicting E2E case 4a in the
signed-off doc.

### F4 — should-fix: specified behaviours with no test (TDD)

Nothing in `tests/` or the unit tests checks:
- `kind` other than `formula` (`input`, `data`, `cell-formula`, `computed`, `override`);
- an override's `column_formula`, `column_value` and its `col` at the `=`;
- the refusals of a function, a grid, a grid cell, an unparseable name, `no table`,
  `no column` through `explain`;
- the CLI hint's single quotes for an expression with `"`, `$`, `` ` ``, `\` or `!`;
- deviation 3 (a blank data cell's `blank`) and deviation 4 (a `# vinex 0.9` file).

Scenario (mutation, restored): in `src/commands.rs` swap `(_, true) => "computed"` and
`(_, false) => "data"`, and write `"x"` for `column_formula`;
`cargo nextest run explain read_edit m6` → `13 tests run: 13 passed`. (The recorder's
own tests do bite: dropping the explained-key check in `Evaluator::recording` fails 3
tests, dropping the invariant-cache bypass fails 1.) Add one test per behaviour, seen
failing.

### F5 — nit: `reads` is not capped, so one moderate formula can't be explained over MCP

`reads` and `substituted` grow with the displays, up to 200 characters per reference:
"bounded by the formula's length" (design §1.1) holds only up to a factor of about 200.
`amp.vx` (378 KB: `s` a 300-character text, `a0 … a19999 = s`,
`x = LEN(a0 & a1 & … & a19999)`): `get amp.vx x` 0.49 s, `explain amp.vx x --json`
10 MB of JSON. Through `vinex mcp --max-output 64K` (and so, with a larger file, at the
default 4M) `vinex_explain` is `resource` with "ask for less (one value, a filtered
table)", which can't help: one value was asked for. Not M5 D15's capped lists by design,
so a nit; for the human: cap `reads` at 1,000 with `reads_omitted` in MCP results, or
say in SPEC §15.4 that `reads` is never cut.

### F6 — nit: a chain indexed by a tested row's column is substituted when its values happen to agree

`hk.vx`: `h = [5, 6]`, table `t` with `k` = 1, 1, `x = ROWS(t where h[k] > 0 and k > 0)`
→ `= ROWS(t where 5 > 0 and k > 0)`, `reads` `h[k]` = 5. The condition now reads as
constant; with `k` = 1, 2 the same formula shows `h[k]` as written. The recorder treats
bare tested columns as tested even with one value ("One row, so one value each: still a
tested row's column"), but not a chain whose index reads one. It matches SPEC's words
("evaluated with more than one value"), so a nit: consider treating a reference whose
subtree holds a tested-row name as tested.

### F7 — nit: list items in `reads` have no name or place, so they don't say what to explain next (D1)

`li.vx`: `h = [1, 2]`, `y = h[1] + 1` → `reads` `[{"text":"h[1]","name":null,"file":null,
"line":null,"col":null,…}]`; the same for `$h[2]`. `h` is declared at line 2 and is what
to explain next. Suggest `file`/`line`/`col` of `h` (and `name` `h[1]` as `get` names
it, or `h`), or say in SPEC §14.3 that a list item has none.

### F8 — nit: whitespace and empty names

- `vinex explain pricing.vx 'ltv '` → `explain takes a value or a table cell, not an
  expression` with an `eval` hint; `vinex get pricing.vx 'ltv '` reads `ltv`, and `set`
  trims its targets (`set s1.vx ' m=4'` works). Expected: the name trimmed, as `set`.
- `vinex explain pricing.vx ''` → ``error[usage]: `` is not a value or a table cell in
  pricing.vx`` (empty backticks). Expected a message for an empty name (MCP: `name` is
  `""`).

### F9 — nit: a version-refused file names the request, which SPEC says request errors don't

`printf '# vinex 0.9\nx = 1\n' > v9.vx; vinex explain v9.vx 'ltv * 2' --json` →
`errors[0].names` `["ltv * 2"]` (something `explain` would refuse as an expression), no
`explain` field. SPEC §14.3's "When an error stops … `explain` before it produces its
result … Such errors name nothing" doesn't list the version refusal, and the schema's
`request-error` description says the same. Either name nothing, or add the case to
§14.3 and the schema description (see deviation 4).

### F10 — nit: `big[1].mrr` says "no table `big`"

`big = customers where seats > 20` is a value holding a table:
`vinex explain pricing.vx 'big[1].mrr'` → `error[usage]: no table \`big\`` (as `set`
says it). True of tables but misleading here; a hint (`` `big` is a value; explain it,
or a cell of `customers` ``) would help. `customers.mrr[1]`, the same cell as
`customers[1].mrr`, is refused as an expression.

## Deviations (the author's list)

1. **Tables not in `reads`: accept.** `reads` names what to explain next (D1), and
   `explain` refuses a table, so listing one would point an agent at a refusal; case 4a
   was written that way. Amend design §1.1's bullet (F3), and make SPEC §14.3 say it:
   "one per reference text evaluating the formula read" doesn't exclude tables and
   grids in so many words.
2. **Messages the design didn't specify: accept**, with F8 (empty and padded names)
   and F4 (none of them is tested). The function, grid and grid-cell wordings fit the
   specified ones; the unparseable-name message is fine; the single-quoting is correct
   POSIX quoting (`'…'\''…'` when the text holds `'`) and only affects the CLI hint.
3. **A blank data cell shows `blank`: accept.** It matches the value's display, and the
   value line is then omitted as D2 says. SPEC §14.1 says only "a data cell's text":
   add "`blank` for an empty cell", and test it (F4).
4. **A version-refused file reported as `get` reports it: accept** the errors-only
   report with no `explain` field (there is nothing to explain), but it is not quite
   `get`'s (whose report keeps a `values` entry), and SPEC §14.3/the schema should
   describe it (F9).

## Verdict

**CHANGES REQUESTED**: no blockers; four should-fix items (F1–F4).

## Resolution

