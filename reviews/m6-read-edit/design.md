# M6 design review — Read and edit commands (draft 1)

- **Reviewer:** adversarial design reviewer (Claude Opus 5.5, fresh context)
- **Commit:** 7dd137b (`plans/m6-read-edit.md`, draft 1)
- **Date:** 2026-12-18

Material: `plans/m6-read-edit.md`; SPEC §2, §4.1–§4.5, §7.4, §9, §11.1, §12, §14, §15.3–§15.7;
roadmap §2, §3, §7, §8 (M6); `src/commands.rs`, `src/tools.rs`, `src/files.rs`,
`src/report.rs`, `src/lookalike.rs`, `tests/mcp.rs`. Scenarios were run on a debug build of
7dd137b (`target/debug/vinex`) in a scratch directory; outputs quoted below were printed by it.

**Verdict: CHANGES REQUESTED** (2 blockers, 11 should-fix).

## Findings

### Blockers

**B1. `fmt`'s padding rules make output size N × W: a valid file can format to one vinex
can no longer read (§3.6 rules 6 and 7, §5).**
Rule 6 pads every annotation in a block to the widest line; rule 7 pads every cell of a
column to its widest cell. Neither is capped, so one wide line or cell costs its width on
every other line. Scenarios:
- A 1,000,000-row table `| id | v |` with rows like `| 1234567 | x |` (≈15 MB) and one
  `v` cell 40 characters wide: each row grows by about 39 bytes, so the output is about
  54 MB, over the fixed 50 MB file limit (SPEC §14.6). Read back, it is `limit` at line 1.
  So either the meaning check fails and `fmt` reports `internal` ("a vinex bug") on a valid
  file, or the file is written and every later vinex command refuses it.
- `decls.vx` (100,000 annotated declarations in one block, the §5 shape) plus one
  annotated declaration with a 500-character list literal: every annotation moves to
  column ~502, adding about 40 MB.
- At the extreme, a 1 MB line in a block of 100,000 lines asks for about 100 GB of output,
  which ends in `resource`.

§5 times only shapes where widths are uniform. The N × M rule in policies.md asks for
exactly this shape (many lines × one wide value), and it is missing. This text is
contract (§14.7, frozen at M12).
*Fix:* put a bound in the rules. For example, a line or cell wider than a fixed limit
(such as 120 columns) doesn't take part in its block's or column's alignment, so it keeps
two spaces and is padded to nothing. Or `fmt` refuses with `limit` when the formatted
text would pass 50 MB. Add the N × W shape to §5 with a target time.

**B2. The "Meaning" check and fuzz assertion (2), as written, reject legitimate formats
(§3.6 "Meaning", §6).**
The meaning check requires "the same diagnostics apart from `pragma` and `short-row`".
Fuzz assertion (2) requires "every value and cell's exact JSON and every error's code and
message (not their columns)". Formatting moves lines (rule 1 inserts a version line, rule 7
inserts separator rows), and some messages contain line numbers:
- `conf.vx` = `price = 1` / `prіce = 2` (Cyrillic і). It has no pragma. `check` prints
  ``warning[confusable-name]: `prіce` looks like `price` (line 1)`` (observed), with a hint
  that also says "(line 1)". After rule 1 the message says "(line 2)", so the diagnostics
  differ, and `fmt` must answer `internal`, nothing written, on a valid file. The same
  holds for the `rate` refusals and duplicate-rate hints that embed lines
  (`src/doc.rs:1434`, `:1515`, `src/commands.rs:2433`).
- An error value's exact JSON carries `error.line` (SPEC §14.3). In any `.vx` file without
  a pragma that holds an error value (c.vx without its first line), the version line shifts
  every `line`, so assertion (2) fails on such a seed. "The meaning check never fails"
  (assertion 3) then makes the fuzz job red at once.

*Fix:* specify the comparison. Positions go through the line map that formatting makes,
and messages are compared with their line references mapped (or the diagnostic is
compared structurally). Say whether columns are compared at all. Put that text in §14.7
and §6.

### Should-fix

**S1. Rule 6 contradicts rule 9 for annotations on continuation lines.** SPEC §11.1:
"`calc` writes … at the end of its line (or the last line of a multi-line declaration)".
Rule 9 keeps continuation lines "as written". Rule 6 aligns "every annotation" in the
block. Scenario (`ml.vx`, `calc --check` exits 0 on it, observed):
```
a = 2 * 1  # => 2
b = (2 +
  3)  # => 5
longer_name = a + b  # => 7
```
Does `  3)  # => 5` move to the block's column, and does `  3)` count as "text before an
annotation"? The POC's model treated "continuation = its indented lines" and didn't cover
this case (§10 "Not covered"), so the claim "rules 1–9 are exactly what the POC
implemented" does not settle it. *Fix:* state the rule, for example "an annotation on a
declaration's last line is aligned; that line's text counts for width". Add a seed for it.

**S2. `explain`'s substitution rule shows untaken `IF` branches and contradicts its own
`reads` definition (§1.1, §3.1, U1).** The rule is "read by the explained value or by
anything it read", taken from the memo of a fresh evaluator. The proposed SPEC sentence
says a reference in a branch `IF` didn't take "stays as written". `reads` is "each
reference the formula wrote that evaluation read". Scenario: `b = 5`, `a = b - 10`,
`x = IF(a > 0, b, 0)`. `get x` is `0` (observed). `b` is in the memo because `a` read it,
so `explain x` prints `= IF(-5 > 0, 5, 0)` and lists `b` in `reads`, though `x` never read
`b`. An agent reads that as the value used. *Fix:* choose one definition. Either record
the reads made while evaluating the explained formula itself (a read set per frame,
which also settles U1), or reword the SPEC sentence and the `reads` definition to the memo
rule and drop the `IF` claim.

**S3. Stale-annotation reporting of `add`/`delete` is inconsistent between text, JSON and
`set` (§1.3, §1.4, cases 10, 13, 18).** The JSON examples carry the post-write
`stale-annotation` warnings. The text examples (`add pricing.vx …`, and `add team.vx …
--force`, which leaves `ana_cost` and `total` stale) show none, and case 10 asserts that
stderr is only the saved line. `set --write --json` on `examples/pricing.vx`
(`customers[1].seats=13`) gives `"warnings":[]` and no stale lines in text (observed),
although lines 23 and 27 are then stale. SPEC §11.1 says every reading command reports
stale annotations. *Fix:* decide whether `add`, `delete` and `set --write` report stale
annotations after the write, and make the text examples, the JSON examples and cases 10,
13, 16 and 18 agree.

**S4. D4's refusal output contradicts SPEC §12.1.** §12.1: request-level errors, "with
`--json` anywhere on the command line … are the JSON report's only error". D4's refusal is
`usage` (exit 2), and it also reports the would-be `ambiguous`/`not-found` errors (§1.3,
§1.4, §3.1). §3.5 updates §12.1's `usage` row but not this sentence. `set`'s read-back
refusal reports only the usage error. *Fix:* either amend §12.1 (a D4 refusal lists the
would-be errors, then the `usage` error) and specify their JSON order, or report the
would-be errors elsewhere (for example in the usage error's `cause`/`names`).

**S5. Case 29's `vinex_delete` expectation contradicts §15.6.** Deleting 1,500 rows under
`--max-output 1K` is expected to give `isError: false` with 1,000 `deleted` items. 1,000
row numbers are about 5 KB of JSON, and §15.6 says "Running out of one is `error[resource]`
and nothing is written: a call that writes builds its result before writing".
`tests/mcp.rs` `calc-result-first` shows a 200-row `vinex_calc` refused at 1K. The case
cannot pass. *Fix:* test the 1,000-item cap with a `--max-output` large enough for 1,000
numbers, and test separately that an oversized `vinex_delete` result is `resource` with the
file untouched. Also name the 1,000-row fixture used by the `vinex_query` half.

**S6. Case 15 contradicts "`add` takes `set --write`'s restrictions".** `set
'customers[1].plan=a<ESC>b' --write` exits 0 and writes `"a\u{1b}b"` (observed; U+200B the
same). `set`'s control-character refusal covers value assignments, formulas and rates,
not text cells (SPEC §14.1). Case 15 expects `add … 'plan=a<ESC>b'` to be refused. *Fix:*
either `add` refuses (and §3.1 says it is stricter than `set` for cells), or case 15
expects the escaped, quoted cell. The newline half (exit 2, "the value must be a single
line") matches `set`.

**S7. `delete` in a table without a separator can turn a data row into the separator,
which D4 cannot see.** SPEC §9.1: with no separator written, the first row after the
header that is only dashes and colons is the separator. `u.vx` = `table u` / `| a |` /
`| x |` / `| - |` / `n = ROWS(u)`: `n = 2`, `u[2].a = "-"` (observed). After
`delete u.vx 'u[1]'`, `| - |` follows the header, so `u` has 0 rows. No value became an
error, so D4 passes, and two rows are gone. `add` handles a missing separator (§1.3);
`delete` doesn't. *Fix:* `delete` writes the missing separator first too (as `add` does),
or refuses when the row that would follow the header reads as a separator.

**S8. Goal 2's "neither can silently break another value" isn't delivered.** D4 compares
errors only. Deleting `customers[1]` silently changes `first = customers[1].plan` and
anything reading `customers[-1]` to another customer, with no error. *Fix:* reword Goal 2
and the SPEC paragraph to "never makes a value an error without `--force`". Or report the
values and cells that read the edited table by index (the static graph knows them) as a
warning.

**S9. Errors in target rows: exit codes differ between `explain`, `delete` and `set` (§1.1,
§1.4, §3.1).** `explain` names targets "as `set` names targets". `set` turns no match,
several matches, an index out of range and an erroring condition into `usage`, exit 2
(observed: `customers[plan == "x"].seats: no row matches`, `t[since > d].k: comparison with
a blank value`). `delete` makes an index out of range `usage` (exit 2), but a condition that
errors for some row is "reported as `get` reports a requested value (exit 1)": `get
't[since > d]'` is `error[blank]`, exit 1 (observed). For `explain
'customers[plan == "x"].mrr'` or `'customers[seats > 20].mrr'` the design gives no output.
Exit codes are contract item 2. *Fix:* one rule for "which row does this target name" in
all three commands, stated in §14.1, with `explain`'s cases added to case 5.

**S10. Output streams for `fmt`, and for `add -`/`delete -`, are unspecified while the
cases assert exact streams.** Case 23c implies that `fmt --check -` writes its report to
stderr ("stdout empty"). Case 21 asserts "§1.5's outputs" without saying where the
`would change` lines and the summary go. `add` prints `added row …` on stdout (case 10),
but with `add -` stdout is the document (§3.1), and the design doesn't say where `added
row …` goes then. *Fix:* state the stream for each line, following `calc`'s convention
(report and summary on stderr).

**S11. New CI checks not made red (phases.md).** §9 lists one new check, the `fmt` fuzz
target, made red through idempotence only. Assertions (2) "meaning" and (3) "the check
never fails" are the safety net for "never changes meaning". They are never seen failing:
plant a meaning-changing rule, such as `<>` → `==`, as well. The four starred
`scripts/perf.py` cases (§5) are new checks in the `perf` job, and they are not in the
"made red" table. *Fix:* add both to the table, and record the red runs in the Handover.

### Nits

**N1. The separator `add` writes has two contradictory definitions.** §1.3 says "the
header's widths, as `fmt` would", but `fmt` uses the widest of header and cells, at least
3 (rule 7). For `| k |` over `| 12345 |`, which is it: `| - |`, `| --- |` or `| ----- |`?

**N2. D6's "widths of the separator row" is ambiguous for compact separators.** With
`|---|---:|` (no spaces, as in notes.md's prose table), is the width the dash count (3) or
the cell span (3, which leaves 1 for content between single spaces)?

**N3. §1.6's argument-error hints don't match the generic code.** `check_arguments`
(`src/tools.rs:283`) produces `its arguments are file (text), rows (text), all (true or
false) and force (true or false)`, with types. The table shows `its arguments are file,
rows, all and force`. The empty-object hint ("give at least one column") is new code: the
current one is "give at least one name or expression".

**N4. `explain` gaps.** The refusals for a row (`customers[2]`) and a column
(`customers.mrr`) are unlisted. `reads[].name` is undefined for `prev(balance)` in row 1
(there is no `cash[0]`) and for `row()`. The text when the explained value has a static
error (`b = !parse`) is undefined.

**N5. D9 and D12 conflict.** D9(a) says "SPEC's prose and examples follow" (`PREV`, `ROW`).
D12 says SPEC outside §3 and Appendix B "stays as written". Say which examples are
rewritten.

**N6. The README's first look is left non-canonical.** It is a `skip` block copying §3's
layout (`price   =` aligned across a blank line). Once §3 is formatted it no longer matches
SPEC; say whether it follows.

**N7. `explain`'s timing target depends on how its two evaluations share work.** The
design evaluates the value "in a fresh `Evaluator`" and also runs the stale check, which
evaluates the whole file. On the 1,000,000-row `prev()` chain, evaluating them separately
costs about 2 × `get`, not ≤ 1.2 ×. Say that the stale check continues in the same
evaluator after the read set is captured.

**N8. Rule 4 ("`<>` is written `!=`") isn't scoped to formulas, unlike rule 3.** A bare
text data cell `| <> |`, or a comment, would be rewritten, and the meaning check would then
fail as `internal`. Write "the operator `<>`, in formulas".

**N9. D5 claims "no flag with two meanings".** `--force` on `set` allows overriding
formulas; on `add`/`delete` it writes despite new errors. That is two meanings across
commands. At least say so in §14.1.

**N10. `add` drops `set`'s "the target holds what was typed" read-back.** D4 only compares
errors. Say whether `add` also checks that the new row's cells read back as the typed
values, as `set` does for its targets.

**N11. D11 misattributes its block rule.** D11 says "(a) blank lines, headings and other
declarations … as §14.6 states". Today's §14.6 says only "lines not separated by a blank
line". Headings and other declarations are new rules.

## Resolution

Draft 2 of `plans/m6-read-edit.md` addresses every finding; none is rejected. Outputs
changed in draft 2 were re-run on the `5b52405` debug build where a command exists today
(`set`, `get`, `inputs`, `check`, `calc`).

- **B1** Fixed by D15 (new): SPEC §14.7 rules 6–8 leave names over 40, annotation leads
  over 80 and data cells over 40 out of the alignment (headers always count), and a new
  "Size" rule makes formatted text over 50 MB a `limit` error, summed before the text is
  built (§3.6, §2). §5 gains three N × W shapes; §10 Q4 shows the limits change nothing
  in SPEC, `examples/` or `tests/builtins/`; threat model row, fuzz seed, case 23f.
- **B2** Fixed in §3.6 "Meaning" and §6 assertion (2): diagnostics and error values are
  compared by code, severity, names and line taken through `fmt`'s line map, never by
  column or message/hint text; other value JSON exactly. `conf.vx` and `c.vx` without a
  version line are fuzz seeds; `conf.vx` is case 23d.
- **S1** Fixed in rule 6: an annotation is on its declaration's last line, continuation
  or not, and that line's lead counts for the block; rule 9 says so too. `ml.vx` is a
  fixture, a seed and case 23e (`calc --check` on the result *observed* exit 0).
- **S2** Fixed by D14 (new): only the references evaluating this formula read are
  substituted and listed in `reads`, recorded by a re-evaluation of the one formula from
  the memo (§2); `cash[2]`'s `opening` is now left as written (§1.1); `if.vx` example and
  case 4; U1 reworded.
- **S3** Fixed: `add`/`delete` report stale annotations as `set --write` does today
  (*observed*): those of the file as read, not those the edit makes. §1.3/§1.4 JSON now
  `"warnings":[]`; §3.5's §11.1 text; cases 11, 11a, 18, 20 updated.
- **S4** Fixed: §12.1 is amended (§3.5): a refused `add`/`delete` has its `usage` error
  first in JSON, followed by the would-be errors; in text they come first and the
  refusal last (§1.3, D4).
- **S5** Fixed: case 29 now uses the generated `big.vx` (1,500 rows, §8.1): the 1,000-item
  cap under the default 4M `--max-output`, and a separate `--max-output 1K`
  `vinex_delete` that is `resource` with the file untouched.
- **S6** Fixed: `add` follows `set`: control and invisible characters are written as
  escapes in quoted text (`"a\u{1b}b"`, *observed* with `set`), a line break is refused.
  §1.3, §3.1, threat model and case 15 agree.
- **S7** Fixed: `delete` writes the missing separator row (`| --- |`) first, as `add`
  does (§1.4 with `u.vx`, result *observed* with `get`; §3.1; §7; case 18a).
- **S8** Fixed: Goal 2, §1.3, SPEC's D4 paragraph and D4 now promise "no new errors
  without `--force`"; positional reads that move to another row are a stated non-goal.
- **S9** Fixed: one "Target rows" paragraph in §14.1 (§3.1), `set`'s current behaviour
  (*observed*): out of range, no match, several matches, an erroring condition are all
  `usage`, exit 2, for `set`, `explain` and `delete` (with or without `--all`). §1.1
  lists `explain`'s; case 5 covers them.
- **S10** Fixed: streams stated for `add`/`delete` (as `set --write`, *observed*,
  including `-`) and `fmt` (as `calc`, report and summary on stderr) in §1.3, §1.5,
  §3.1; cases 11a, 21, 23c assert them.
- **S11** Fixed: §9's made-red table lists each fuzz assertion (idempotence, meaning with
  the check off, the check failing) and the four starred `perf.py` cases (one planted
  commit; `perf.py` names every case over its limit).
- **N1** Fixed: the separator `add`/`delete` write is `| --- |` per column (§1.3, §3.1).
- **N2** Fixed: a column's width for D6 is its separator cell's count of dashes and
  colons, compact or not (§1.3, D6).
- **N3** Fixed: §1.6's hints are `check_arguments`' exact text; the empty-`cells` hint
  is marked as new code (`minProperties`).
- **N4** Fixed: §1.1 adds the row and column refusals, `reads[].name` `null` for
  `prev(…)` in row 1 and `row()`, and the static-error layout (`b = 1 +* 2`, case 5a).
- **N5** Fixed: §3.8 and D12 say `PREV`/`ROW` apply to all of SPEC; only layout is
  limited to §3 and Appendix B.
- **N6** Fixed: the README's first look is changed to match and checked by
  `fmt --check` (§3.8, case 23b, D12).
- **N7** Fixed: one `Evaluator`; the stale check continues in it after the recorder
  (§2, §5's phase-1 row).
- **N8** Fixed: rule 4 is the operator in a formula; text, comments and text cells keep
  `<>`.
- **N9** Fixed: §3.1 states `--force`'s two meanings; D5's rationale reworded.
- **N10** Fixed: `add` uses `set`'s read-back and its refusal message (§1.3, §3.1).
- **N11** Fixed: D11 says which ends are today's §14.6 (blank lines) and which are new.

## Re-review (draft 2)

- **Reviewer:** the same adversarial reviewer (Claude Opus 5.5)
- **Commit:** 88387e1 (scoped to `git diff 1f65516..88387e1 -- plans/m6-read-edit.md`)
- **Date:** 2026-12-18

New examples were checked against a debug build of 7dd137b where a command exists today:
`get if.vx x a` printed `0` and `-5`. `get s.vx b` printed `s.vx:2:8: error[parse]:
expected a value, found` `` `*` `` with exit 1. `set tb.vx 't[since > d].k=1'` printed
`usage`, `comparison with a blank value`, with exit 2. `u.vx` with `| --- |` written gave
`n = 1` and `u[1].a = "-"`. `set --write` on a file with no version line adds none.

### Original findings

- **B1:** closed. D15 caps names, cells and annotation leads, adds the 50 MB `limit`, and
  adds the N × W shapes. Headers are left uncapped, which leaves a residual: R1.
- **B2:** closed. "Meaning" and fuzz assertion (2) now compare code, severity, names and
  mapped line; the `conf.vx` and `c.vx` seeds and case 23d test it.
- **S1:** closed. Rule 6 now uses the lead of the last line, and rule 9 has the matching
  exception. Case 23e's column 22 checks out by hand.
- **S2:** closed by D14. `cash[2]` and `if.vx` are consistent with it, and `reads` equals
  what is substituted. Two nits remain: R4 and R5.
- **S3:** closed. `add` and `delete` report the annotations that were stale in the file as
  read, as `set --write` does. One nit remains: R3.
- **S4:** closed. §12.1 is amended, and the order is given for text and for JSON.
- **S5:** closed. Case 29 is split, with `big.vx` defined.
- **S6:** closed in the design text, but case 15 now has the wrong expectation: R2.
- **S7:** closed. `delete` writes the missing separator. The §1.4 output and case 18a are
  consistent with `get`.
- **S8:** closed. The goal and D4 are reworded, and reading a table by position is listed
  as a non-goal.
- **S9:** closed. There is one "Target rows" rule, `set`'s; its messages match the
  binary.
- **S10:** closed. Streams are stated for `add`, `delete` (both with `-`) and `fmt`.
- **S11:** closed. All three fuzz assertions and the perf cases are in the "made red"
  table. The `perf` job runs on `pull_request`, so it can be made red.
- **N1–N11:** looked at quickly; all addressed.

### New findings

**R1. Should-fix: a wide header still makes valid files impossible to format (D15,
rule 7).** Headers "always count", so one long computed-column header pads every row. The
shape is SPEC §9.5's `orders` table, whose header
`customer_total = SUM((orders where customer == @customer).amount)` is 63 wide, with
800,000 rows like `| c123 | 42 | 3 |` (about 20 MB). Each row grows to about 90 bytes, so
the formatted text is about 70 MB, which is `limit`: nothing is written, and `fmt --check`
exits 1 on that file forever. D15 rejects option (b) for exactly this outcome ("a valid
file `fmt` can't format"). The §5 shape "a 40 MB table whose header is 1,000 characters
wide → `limit`" writes the failure into the targets instead of preventing it.
*Fix:* let a header over the cap set only the separator and header row, not the padding
of the cells (Q4's objection, `--:` under a wide header, doesn't arise if the separator
follows the header). Otherwise, state this in §14.7 as a known limit, with the size at
which it bites.

**R2. Should-fix: case 15's first half can't pass.** It expects `add pricing.vx customers
'plan=a<ESC>b' seats=1` to exit 0. With no `seat_price`, the new row's
`mrr = seats * seat_price` is a `blank` error, and `total_mrr` with it. I observed this
with `set pricing.vx 'customers[1].seat_price=' --get 'customers[1].mrr' --get total_mrr`:
both are `!blank`, exit 1. So D4 refuses with exit 2. *Fix:* add `seat_price=29` to the
case.

**R3. Nit: the line numbers of stale warnings after a `delete` are unspecified.** The
warnings are those of the file as read, while D4 locates errors in the file on disk when
the command ends. Scenario: a copy of `pricing.vx` whose line 27 is stale, then
`delete 'customers[plan == "team"]'` (which removes line 24). Is the warning at line 27
or line 26? Case 11a tests only a line before the edit.

**R4. Nit: D14 doesn't say what happens to a reference reached with several values.**
Take SPEC §9.6's `active = (customers where ROWS(orders where customer == id) > 0).id`.
In the inner condition, `id` is a column of the enclosing tested row, reached with 1, 2
and 3. The text exempts only "a column of the row being tested". Exempt references
resolved through any tested row (steps 1–2 of §9.5, and `@name` there).

**R5. Nit: D14's second evaluation costs the formula's own work, not its size.** For
`x = ROWS(t where amount > 5)` over 1,000,000 rows, the recorder tests 1,000,000 rows
again. The steps count twice toward `--max-steps` (and toward MCP's 30 s), so `explain`
can run out where `get` doesn't. Reword §2, and add a filter shape to §5's phase-1 rows.

**R6. Nit: rule 6 doesn't cover an annotation that isn't on its declaration's last
line.** Rule 6 says every annotation is on its declaration's last line, but a stale one on
another line exists until `calc` removes it (SPEC §11.1's `x = 1 +  # => 99` / `    2`).
The meaning check keeps it, so say whether it is aligned and whether its lead counts.

**Verdict:** no blockers. R1 and R2 are should-fix, R3–R6 are nits.

### Resolution (draft 3)

- **R1** Fixed, D15 updated: a header over 80 sets only its own cell and the separator
  (rule 7); at 80 the corpus is still byte-identical (§10 Q4, re-run), where a 40 limit
  squeezed §9.5's 63- and 41-wide headers. The residual can't be removed by any rule
  that pads at all (the minimum width 3 alone grows a 49 MB table of 1-wide cells past
  50 MB), so §14.7 "Size" now states it with your 800,000-row shape (about 20 MB → 70 MB,
  `limit`, file left valid), and §5 times that shape and a 1,000-wide header that now
  formats. D15 gains option (c), a no-padding fallback, rejected (layout depending on
  size, and still not bounded).
- **R2** Fixed: case 15 gives `seat_price=29`.
- **R3** Fixed: §1.3 says every diagnostic of `add`/`delete`, stale annotations of the
  file as read included, is at its line in the file when the command ends; a stale cell
  in a deleted row isn't reported. Case 11a adds your line-27 scenario (line 26).
- **R4** Fixed: §3.1's `explain` text keeps as written any reference resolving to a
  tested row (innermost or enclosing, §9.5 steps 1–2, `@name` reaching one), and any
  other reference reached with more than one value; case 4a is §9.6's `active`.
- **R5** Fixed by removing the cost rather than rewording: the recorder runs during the
  one evaluation of the explained value, keyed to its frame (§2), so `explain` takes
  `get`'s steps; §5 adds the `ROWS(t where amount > 5)` shape with the `--max-steps`
  check.
- **R6** Fixed: rule 6 keeps an annotation on a declaration's other line (stale) as
  written, unaligned, its lead not counted.
