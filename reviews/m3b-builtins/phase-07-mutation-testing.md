# Phase 7: Mutation testing (cut short) and the M3b close-out

- **Reviewer:** adversarial reviewer agent (Claude Opus 5.5), fresh context
- **Commits:** 967a437..b544168 (15 commits; base ab6a39e)
- **Date:** 2026-12-11

## Changes
- src/eval.rs (modified: XLOOKUP's early length check removed; 2 unit tests on XLOOKUP's
  step accounting)
- src/functions.rs (modified: `xlookup_lengths` removed; AND/OR/XOR's date arm removed
  in favour of `ops::as_bool`; `LOG10` through `LOG`'s base-10 path;
  `may_case_map_past_limit` extracted; 8 unit tests)
- tests/builtins/excel.vx, logic.vx, maths.vx, tables.vx (12 characterisation cases)
- tests/builtins.rs (cases 46 and 47 removed, `PENDING` empty)
- SPEC.md (§10.2 wording: a date or its text keeps its parts, a bool is serial 1/0, a
  number with a unit is no serial, only a plain fraction is truncated, `TEXT` of a plain
  number with a date format)
- removed in ab08319: .cargo/mutants.toml, .github/workflows/mutants.yml,
  mutants/KNOWN.md, scripts/mutants.py, tests/mutants/, two .gitignore entries
- plans/m3b-builtins.md (§1.7, §7, §8, new §11), plans/m3b-builtins/phase-01…07,
  plans/roadmap-0.1.md (criterion, M3b/M8/M12, D12), README.md,
  plans/retrospectives/m3b-builtins.md (new)
- .claude/rules/phases.md, workflow.md, design-and-planning.md

## Gates
- [x] `cargo nextest run` (716 passed) + `cargo clippy --all-targets -- -D warnings` +
      `cargo fmt --all -- --check` passed at b544168, run as a `set -euo pipefail` script
      with output to log files.
- [x] Every commit in the range, one by one in a separate worktree (967a437, 2c0f262,
      e555049, c841678, e59a393, d099173, 59e1960, 57999f1, 690c374, 5166647, d8128cf,
      ab08319, 06fd7fa, e7311ff, b544168): the same three gates pass on each.
- [x] `python3 -I scripts/oracle.py --check tests/builtins/` exits 0 at b544168.
- Not re-run: the retro's "138 of 138" re-check of the whole branch (only this range was
  checked), the Windows-target clippy, the timings in the phase file.

## Checklist
- [x] Delivers what the phase file asks for: the design's acceptance for the cut-short
      phase 7 is "`PENDING` empty, the E2E test passes in full". It does, and 46 cases
      remain (1–45 and 4a).
- [x] TDD compliance (spot-checked): with XLOOKUP's text cost mutated to `1`, both new
      `an_xlookup_counts_…` tests fail. With `rounded_quotient`'s `(true, true) => 1` set
      to `0`, `characterisation` fails at maths.vx:136 (`ceiling_tiny_quotient`). The
      step-count comment "4,204 in all" is exact: `eval -f` with `--max-steps 4204`
      passes and 4203 runs out.
- [ ] Matches SPEC.md: the §10.2 edits match the behaviour, but `ceiling_tiny_quotient`
      cites a §13.4 rule that §13.4 doesn't state (S1)
- [x] Refactors change no behaviour. 63 edge inputs (AND/OR/XOR of dates at serial 0,
      1, 61 and 0001-01-01, in ranges, lists and mixed with text; LOG10 of 0, negatives,
      1e-9999, bools, numeric text, percents, units, and with 2 arguments; XLOOKUP with
      mismatched lengths, error keys, non-list arguments, list keys and fallbacks; the
      12 new cases) were run through `get` on ab6a39e's build and b544168's build. The
      output is byte-identical. `excel_serial` is strictly increasing, so
      `d != SERIAL_0` equals the old `serial(d) != 0`.
- [ ] Edge cases: the serial-0 date as a condition is unpinned (S2)
- [x] Errors: codes and messages unchanged (same output as above)
- [x] No panics; no new collection walks (the AND refactor removes a per-date `BigInt`
      serial; the XLOOKUP path does the same work)
- [x] Removal: no dangling reference to `.cargo/mutants.toml`, `mutants.yml`,
      `mutants/KNOWN.md`, `scripts/mutants.py` or `tests/mutants` in CI, CLAUDE.md,
      README, scripts, tests, fuzz or .gitignore. One leftover in a plan (N3).
      Case 47's coverage is not lost: `tests/contract.rs` case 64 runs `calc --check`
      and `check --json` on SPEC.md, README.md and every file in `examples/`, and
      `tests/text.rs` case 23 runs `check --json` on them.
- [x] README claims run: `FV(6%/year, 10 years, -100 USD/month)` → `15,816.95 USD`,
      `LEN(1234567)` → `7`, `FLOOR(-2.5, 2)` → `-4`. `BUILTINS` has 73 entries. Both
      test commands pass.
- [x] Roadmap: no criterion, milestone or risk still mentions mutation testing apart
      from D12
- [x] "citou": no occurrence in the working tree (tracked or untracked, any case), the
      range's patches, any commit message or any branch name.

## Findings

### S1 — should-fix: `ceiling_tiny_quotient` cites a rule §13.4 doesn't state, and §8.1 reads against it
- **Where:** tests/builtins/maths.vx:135–136; SPEC §13.4 (FLOOR/CEILING bullet), §8.1
  rule 3
- **Scenario:** the case says `# vinex-rule §13.4: CEILING is s·⌈x/s⌉ however small x/s,
  here 10^-19998` and expects `CEILING(1e-9999, 1e9999) == 1e9999` → `true`. The
  FLOOR/CEILING bullet of §13.4 gives only the formula and "Units as `MOD`". It says
  nothing about a quotient out of range. The range sentence exists only for `MOD`
  ("a quotient above 10^10000 in size is `limit`"), and nothing anywhere says that a
  quotient *below* the range is fine. §8.1 rule 3 says "A result outside it is a
  `limit` error … below 10^-10000", and vinex applies it to the same division written
  out: `1e-9999 / 1e9999` → `error[limit]: result is out of range (below 10^-10000)`.
  So a reader of the spec has two readings: §8.1 gives `!limit` for the case, and only
  the code (`rounded_quotient`'s doc comment) gives `1e9999`. Likewise
  `FLOOR(1e9999, 1e-9999)` is `limit` ("beyond 10^10000") with no §13.4 sentence saying
  so for FLOOR. The reference doesn't support the expected value on its own.
- **Fix:** in §13.4's FLOOR/CEILING bullet, write "Units and range as `MOD`: a quotient
  above 10^10000 in size is `limit`; one below 10^-10000 is taken exactly
  (`CEILING(1e-9999, 1e9999)` is `1e9999`)". Say the same for `MOD` too, since
  `mod_tiny_quotient`'s "a quotient below the range is exact" has no sentence behind it
  either. Optionally add a checked example.

### S2 — should-fix: the refactored date path of AND/OR/XOR is pinned by no test
- **Where:** src/functions.rs (59e1960, AND/OR/XOR now read a date through
  `ops::as_bool`); src/ops.rs:735 `Value::Date(d) if excel => Ok(*d != SERIAL_0)`
- **Scenario:** 59e1960 moved Excel mode's date-as-condition logic from AND/OR/XOR's own
  arm to `as_bool`'s date arm. The phase file claims "behaviour unchanged", and that is
  true (identical outputs above). But no test can detect a change to that arm. To show
  it, I replaced the arm with `Value::Date(_) if excel => Ok(true)` at b544168 and ran
  `cargo nextest run`: **716 passed, 0 failed**. With that change, the grid
  `A1: 1899-12-31`, `B1: = AND(A1)`, `B2: = IF(A1, "t", "f")` would give `true` and
  `"t"` instead of `false` and `"f"`, which are Excel's results, since serial 0 is false.
  No test in `tests/` or `src/` uses a serial-0 date as a condition (`1899-12-31`
  appears only in `EDATE(A9, 0)` and the new `YEAR` cases). This is the one behaviour
  the refactor relies on. The phase's stated aim is "tests that can fail" for the code
  it touched.
- **Fix:** two cases in `tests/builtins/excel.vx` grid `c`, reusing `A6: 1899-12-31`:
  `= AND(A6)  # => false` and `= OR(A6, A5)  # => true`. Cite §10.2's condition row
  ("its serial: non-zero is `true`") and see them fail with the change above.

### N1 — nit: the new gate rule's reason contradicts its own `pipefail`
- **Where:** .claude/rules/phases.md (new paragraph under step 2)
- **Scenario:** "its output goes to a log file, never through `tail` or `head` (a pipe
  reports the last command's status, so a failing test passes)". In a script that
  follows the rule's first clause (`set -euo pipefail`), `cargo nextest run | tail -5`
  with a failing test exits non-zero, so the reason given is false for compliant
  scripts. The ban is still sensible (a truncated log hides which test failed; with
  `head`, SIGPIPE can kill the producer).
- **Fix:** "(without `pipefail` a pipe reports the last command's status; with it the
  log is still cut)", or drop the parenthesis.

### N2 — nit: the retrospective overstates what the run found
- **Where:** plans/retrospectives/m3b-builtins.md, "Mutation testing cost far more…"
- **Scenario:** it says "43 untested paths in `src/functions.rs`", but the phase file
  says 7 of the 43 survivors were equivalent and 4 were in redundant code. The run
  found 32 untested paths.
- **Fix:** "43 survivors in `src/functions.rs`, 32 of them untested paths".

### N3 — nit: a cargo-mutants leftover in a plan
- **Where:** plans/m3b-builtins/phase-02-finance-units.md:292
- **Scenario:** "The finance helpers are named for their group so `--re 'finance'`
  selects them". `--re` is cargo-mutants' filter. The edit removed every other mention,
  so this one now explains a naming choice by a tool that no longer exists.
- **Fix:** "are named for their group (`finance_rate`, …)", or delete the reason.

### N4 — nit: stale lines once this review lands
- **Where:** plans/m3b-builtins/phase-07-mutation-testing.md, "Not done" ("…and this
  phase's review"); plans/m3b-builtins.md §11 says "three refactors", while the phase
  file lists four (including the `may_case_map_past_limit` rename).
- **Fix:** drop "and this phase's review"; call the rename a rename in one place.

### N5 — nit: §10.2's coercion table and an example lag the sharpened prose
- **Where:** SPEC §10.2
- **Scenario:** the prose now says only a *plain* number is a serial (`YEAR(5 USD)` is
  `type`). The table row "a date | … | number: the date with that serial" still says
  "number". The new example "`YEAR(1899-12-31)` is `1899`" sits in the same paragraph
  as "`YEAR(45000.5)` is `2,023`", but vinex shows `1,899`, as `excel.vx` B24 expects.
- **Fix:** "a plain number: the date with that serial" in the table; write `1,899`.

### N6 — nit: one retrospective action has no mechanism
- **Where:** plans/retrospectives/m3b-builtins.md, "How to avoid it", last row
- **Scenario:** "Phase files list the many-readers shape … as an acceptance criterion
  the implementer times". The other actions became rules in `phases.md`, `workflow.md`
  and `design-and-planning.md`. This one isn't in "Process changes adopted" or in any
  rule, and `policies.md` already had the N × M rule that didn't stop these findings.
  As written, it changes nothing next time.
- **Fix:** add it to `phases.md`'s phase-file rules (the task's acceptance criteria name
  the N × M shape and its target time), or drop it from the table.

No blockers. No finding in the rule changes contradicts another rule; the
`design-and-planning.md` addition and `workflow.md`'s pointer to `phases.md` agree with
CLAUDE.md's gate command.

**Verdict: CHANGES REQUESTED** (S1, S2).

## Resolution

All findings fixed. Commits 0f9c710..a99e36d. Every one passes the full gate (nextest 716
passed, clippy for the host and `x86_64-pc-windows-msvc`, fmt, `calc --check SPEC.md`,
`oracle.py --check tests/builtins/`), checked with `git rebase --exec` from 9c5bf35. The
gate script uses `set -euo pipefail` and ends its `&&` chain with `&& echo PASS`.

- [x] **S1** (6691095): behaviour kept and specified. The below-range arm of
  `rounded_quotient` is deliberate. §8.1 bounds results, and `CEILING(1e-9999, 1e9999)`'s
  result `1e9999` is in range and exact, so making the intermediate quotient `limit` would
  refuse a representable answer. §13.4 now says, for `MOD`: a quotient `a/b` above
  10^10000 is `limit`; one below 10^-10000 is no error (`MOD(1e-9999, 1e9999)` is
  `1e-9999`). For FLOOR/CEILING it says "Units and range as `MOD`", with
  `FLOOR(1e9999, 1e-9999)` → `limit` and `CEILING(1e-9999, 1e9999)` → `1e9999`. §8.1
  rule 3 adds that the bound is on results, not the quotient inside these three. A
  checked example in §13.4 (`tiny = CEILING(1e-9999, 1e9999)  # => 1e9999`) fails
  `calc --check` when the arm's `(true, true) => 1` is set to `0`. Both `maths.vx` cases
  now cite the new sentence. No user-visible change.
- [x] **S2** (0f9c710): `excel.vx` grid `c`, with `A6: 1899-12-31`: `AND(A6)` →
  `false`, `OR(A6)` → `false`, `XOR(A6, A5)` → `true`, `IF(A6, "t", "f")` → `"f"`,
  citing §10.2's condition row. With `as_bool`'s arm set to `Value::Date(_) if excel =>
  Ok(true)`, `characterisation` fails on all four. `OR(A6)` is used instead of the
  suggested `OR(A6, A5)`, because that one is `true` either way.
- [x] **N1** (a99e36d): the reason now reads "without `pipefail` a pipe reports the last
  command's status, so a failing test passes; with it, the cut output still hides which
  test failed".
- [x] **N2** (a99e36d): "43 survivors in `src/functions.rs`, 32 of them untested paths".
- [x] **N3** (a99e36d): "The finance helpers are named for their group:", with the
  `--re` reason dropped.
- [x] **N4** (a99e36d): "Not done" no longer lists this review. The phase file says
  "three refactors and a rename"; design §8 phase 7 and §11 name the rename too.
- [x] **N5** (a99e36d): the §10.2 table's date row reads "a plain number: the date with
  that serial", and the example is `YEAR(1899-12-31)` is `1,899`.
- [x] **N6** (a99e36d): `policies.md`'s N × M rule was the existing one that didn't stop
  these findings. It now adds that each phase task whose code walks a collection names
  its N × M shape and target time as an acceptance criterion, timed by the implementer
  before review. The retrospective's row and "Process changes adopted" point to it.
