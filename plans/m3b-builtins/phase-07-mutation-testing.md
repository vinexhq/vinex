# Phase 7: Mutation testing

## Context

Milestone M3b ("built-in semantics", roadmap `plans/roadmap-0.1.md`) gives every vinex
built-in one written meaning and characterises each against an independent reference
(signed-off design `plans/m3b-builtins.md`, draft 3; this file is self-contained).

Phases 1–6 delivered the E2E test `tests/builtins.rs` (with its `PENDING` list), the
characterisation files `tests/builtins/{finance,text,maths,lookup,logic,dates,excel}.vx`
with references checked by the harness and recomputed by `scripts/oracle.py`, the
coverage guard, and every built-in's rules in SPEC §13.2–§13.6. Phase 2 split
`Evaluator::builtin_inner` into per-group methods and added `.cargo/mutants.toml`:

```toml
examine_globs = ["src/functions.rs", "src/ops.rs", "src/units.rs", "src/num.rs"]
test_tool = "nextest"
exclude_re = []
```

The roadmap's release criterion (§3): "Mutation testing (`cargo-mutants`) on
`src/functions.rs`, `src/ops.rs`, `src/units.rs`, `src/num.rs` … survivors recorded,
all resolved at M12". This phase adds the scheduled job, a recorded baseline, and clears
`src/functions.rs`: **at the end of M3b no survivor in `src/functions.rs` is left
unrecorded or unexplained; every one is killed by a test or excluded as equivalent with a
reason**. Survivors in the other three files are recorded with their owner (M8 or M12).

Design POC (`cargo-mutants` 27.1.0, 10-core laptop, `cargo test`, `-j 3`): 1,335 mutants
(`functions.rs` 254, `ops.rs` 167, `units.rs` 230, `num.rs` 684); caught mutants 13–30 s,
missed ones 65–107 s (the whole suite); about 5.6 hours for a full run locally. nextest
should cut missed-mutant time (the full suite runs in 23 s instead of 55 s). The POC
found 5 survivors in one 13-mutant shard: deleting `arity_of` entries (phase 4's case 36
kills these).

**Depends on:** phases 1–6 (all characterisation in place, so survivors are real gaps).

## Rules

- `CLAUDE.md` and `.claude/rules/` apply: strict TDD, one test at a time.
- **Each TDD cycle**: `cargo nextest run <filter>`.
- **Before every commit**, the full gate:

  ```bash
  cargo nextest run && cargo clippy --all-targets -- -D warnings \
    && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings \
    && python3 scripts/oracle.py --check tests/builtins/
  ```

  Before review: `git rebase --exec '<the gate>' <phase base>`.
- Commits `<type>(<scope>): …`, configured identity, trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push (the milestone's
  PR is opened after this phase, per `workflow.md`). No bare `git stash`.
- A test that kills a survivor must be seen failing with the mutant applied
  (`cargo mutants -f <file> --re '<function>'` before and after, or apply the mutation by
  hand and run the test).
- **N × M timing rule** (`policies.md`) applies to any collection-walking code changed
  while killing survivors (unlikely: this phase changes tests, not behaviour).
- List user-visible deviations at the end of the phase (expected: none).

## Rules this phase implements

- **`mutants/KNOWN.md`** records survivors that aren't equivalent, keyed **without line or
  column numbers** so edits elsewhere don't invalidate it. A header gives the run's date,
  commit, cargo-mutants version, shard count and per-shard durations. Then one table:

  | File | Function | Mutation | Source line | Occurrence | Owner | Note |
  |------|----------|----------|-------------|-----------:|-------|------|
  | `src/num.rs` | `pow_int` | `replace > with >= ` | `if e > LIMIT {` | 1 | M8 | precision contract |

  *Mutation* is cargo-mutants' description without its `file:line:col:` prefix and with
  the function name kept; *Source line* is the mutated line's text, trimmed;
  *Occurrence* is the 1-based index of that line among identical trimmed lines of the
  same function. No row may have `src/functions.rs` at the end of M3b.
- **Equivalent mutants** (no test can tell them apart: e.g. `>=` vs `>` on a bound both
  sides of which give the same value) go in `.cargo/mutants.toml` `exclude_re`, each with
  a comment giving the reason, so they aren't run.
- **`scripts/mutants.py`** (Python 3, standard library only):
  `python3 scripts/mutants.py --known mutants/KNOWN.md <mutants.out dir>…` reads each
  run's results (the pinned cargo-mutants version's `outcomes.json`; fall back to
  `missed.txt` plus `mutants.json` if that is what it writes), keeps the `missed`
  outcomes, normalises each to the key above (reading the source line from the checkout),
  and compares with `KNOWN.md`. It prints a Markdown summary (counts per file, durations,
  new survivors, recorded survivors now caught) for the job summary, and **exits 1 when a
  survivor is neither excluded nor recorded**, naming each. Recorded survivors now caught
  are reported, not failed (delete their rows).
- **`.github/workflows/mutants.yml`**: `on: schedule` (weekly, e.g. `cron: '0 3 * * 1'`)
  and `workflow_dispatch`; not on pushes or PRs (a full run is hours). A matrix of `N`
  shard jobs on `ubuntu-latest`, each installing the pinned toolchain,
  `cargo-mutants` `27.1.0` (`--locked`) and `cargo-nextest`, running
  `cargo mutants --shard ${{ matrix.shard }}/N --no-shuffle` (config from
  `.cargo/mutants.toml`) and uploading `mutants.out`; then a `compare` job that downloads
  every shard's output, runs `scripts/mutants.py`, writes its summary to
  `$GITHUB_STEP_SUMMARY`, and fails per the script's exit code. `N` is chosen so each
  shard stays under 60 minutes.

## E2E cases this phase delivers (`tests/builtins.rs`)

| # | Input | Expected |
|---|-------|----------|
| 46 | `.cargo/mutants.toml`, `.github/workflows/mutants.yml`, `mutants/KNOWN.md`, and `scripts/mutants.py --known <fixture KNOWN.md> <fixture dir>` where the fixture run has one survivor recorded in the fixture `KNOWN.md` but reported at a line 7 lines lower than when recorded, and one survivor not recorded | the config names the four files and `test_tool = "nextest"`; the workflow has a `schedule` trigger and runs `cargo mutants` with `--shard`; no row of `mutants/KNOWN.md` has `src/functions.rs`; the script exits 1 and its output names the unrecorded survivor and not the shifted one |
| 47 | `calc --check` on SPEC.md, README.md and every file in `examples/` | exit 0; no diagnostic other than those the phases listed |

At the end of this phase `PENDING` is empty.

## Tasks

### Task 1: `scripts/mutants.py` and the `KNOWN.md` format
**Files:**
- `scripts/mutants.py` (new)
- `tests/mutants/` fixture (new: a small `outcomes.json`/`missed.txt` with two missed
  mutants, a fixture `KNOWN.md`, and a fixture source file the keys read lines from)
- `mutants/KNOWN.md` (new: header and empty table)
- `tests/builtins.rs` (modified: case 46's script part)

**Acceptance criteria:**
- [x] on the fixture, `python3 scripts/mutants.py --known tests/mutants/KNOWN.md
      tests/mutants/run` exits 1 naming only the unrecorded survivor; with that survivor
      added to the fixture `KNOWN.md` it exits 0
- [x] a recorded survivor absent from the run is listed under "now caught" and doesn't
      fail

### Task 2: The scheduled workflow
**Files:**
- `.github/workflows/mutants.yml` (new)
- `tests/builtins.rs` (modified: case 46's config and workflow checks)

**What to implement:** the workflow above. Choose `N` from a local measurement: run
`cargo mutants --shard 0/20 --test-tool nextest` (release-free, debug as CI) and record
per-mutant time; `N = ceil(total time × 2 / 60 min)` (2× margin for the runner). The first
real run can only happen after the workflow is on `main` (`workflow_dispatch` needs it
there); the PR description says so and the human triggers it after merging.

**Acceptance criteria:**
- [x] `actionlint` (if installed) or a YAML parse is clean; case 46 passes and leaves
      `PENDING`
- [x] Notes record the local per-mutant timing and the chosen `N`

### Task 3: Kill or exclude every survivor in `src/functions.rs` (finance, text, Excel mode)
**Files:**
- `tests/builtins/finance.vx` (modified)
- `tests/builtins/text.vx` (modified)
- `tests/builtins/excel.vx` (modified)
- `.cargo/mutants.toml` (modified: equivalents, each with its reason)
- `tests/builtins.rs` (modified, if a survivor needs a CLI-level case)

**What to implement:** `cargo mutants -f src/functions.rs --re 'finance|text'`, and
`--in-diff` of phase 6's diff for the Excel-mode paths; for each
survivor write a characterisation case that fails with the mutant (with a reference:
`closed-form`, `excel-doc` or `vinex-rule`), or exclude it as equivalent with a comment.

**Acceptance criteria:**
- [ ] a re-run of `cargo mutants -f src/functions.rs --re 'finance|text'` reports no
      missed mutant

### Task 4: Kill or exclude every other survivor in `src/functions.rs`
**Files:**
- `tests/builtins/maths.vx` (modified)
- `tests/builtins/lookup.vx` (modified)
- `tests/builtins/logic.vx` (modified)
- `tests/builtins/dates.vx` (modified)
- `.cargo/mutants.toml` (modified: equivalents, each with its reason)

**Acceptance criteria:**
- [ ] `cargo mutants -f src/functions.rs` (the whole file) reports no missed mutant
      other than those excluded in `.cargo/mutants.toml`

### Task 5: Full run, the recorded baseline, README and wrap-up
**Files:**
- `.cargo/mutants.toml` (modified: remaining equivalents)
- `mutants/KNOWN.md` (modified: every survivor in `src/ops.rs`, `src/units.rs`,
  `src/num.rs` with owner M8 or M12, and the run header)
- `README.md` (modified: milestone status, `FLOOR`/`CEILING`, characterisation files and
  the oracle, mutation testing)
- `plans/m3b-builtins.md` (modified: deviations recorded, if any)
- `tests/builtins.rs` (modified: `PENDING` empty)

**What to implement:** a full local run (sharded, `-j` as the machine allows; it takes
hours: run it in the background and record durations), then `scripts/mutants.py` against
the new `KNOWN.md` exits 0. The retrospective (`plans/retrospectives/m3b-builtins.md`)
is written with the PR, per `design-and-planning.md`.

**Acceptance criteria:**
- [ ] `python3 scripts/mutants.py --known mutants/KNOWN.md mutants.out` exits 0 on the
      full run; no `KNOWN.md` row is in `src/functions.rs`
- [ ] case 47 passes; `PENDING` is empty; `cargo nextest run builtins` passes
- [ ] Notes record the full run's total and per-file counts (caught, missed, excluded,
      timeouts, unviable) and duration

## Timings (Notes, not assertions)

- The full run's duration per shard and in total, locally; per-mutant mean for caught and
  missed mutants with nextest (compare with the POC's 13–30 s and 65–107 s).
- Whether skipping the timing-heavy safety cases in mutant runs loses kills (measure on
  one shard; keep any skip only if it loses none, and document it in
  `.cargo/mutants.toml`).

## Differential check

None expected: tests, CI and documentation only. Confirm `vinex` output is identical to
the pre-phase build on SPEC.md, README.md (before the README edit), `examples/` and
`tests/builtins/`.

## Phase acceptance
- [ ] cases 46 and 47 delivered; `PENDING` empty: the M3b E2E test passes in full
- [ ] full gate green on every commit (`git rebase --exec`)
- [ ] no survivor in `src/functions.rs` outside `exclude_re`; others recorded
- [ ] README updated
- [ ] review in `reviews/m3b-builtins/phase-07-mutation-testing.md`, blockers and
      should-fix resolved; timings reported

## Notes (implementation)

**Decision (human, at the start of phase 7):** mutation testing is a weekly scheduled CI
job (`.github/workflows/mutants.yml`), plus the full local run in this phase and again at
M12. The per-phase mutation steps that phases 2–6 deferred are dropped, not made up:
this phase's run over the four files covers that code.

**Task 1.**
- `scripts/mutants.py` reads `outcomes.json`, which cargo-mutants 27.1.0 writes (with
  every mutant's name, file, span, function and the duration of each phase); the
  `missed.txt` + `mutants.json` fallback the phase file allowed for is not needed and not
  written. A run argument is a `mutants.out` directory or a directory holding one (the
  CI job's downloaded artifacts are the former).
- `--root DIR` (default: the current directory) names the checkout whose lines the keys
  read; the fixture `tests/mutants/` is its own root. Exit codes: 0 every survivor
  recorded, 1 a survivor neither excluded nor recorded, 2 a run or `KNOWN.md` it can't
  read (never a traceback, whose exit 1 would read as a survivor).
- Beyond the phase file: the summary also lists **recorded rows no mutant matches**
  (rows of a file the runs examined whose key no mutant has: the line was edited, or the
  mutant is now excluded), reported, not failed; new survivors are printed as rows ready
  to paste into `KNOWN.md` (a `|` escaped as `\|`, the code-span fence longer than any
  backtick run inside). Rows of files the runs didn't examine are left alone, so a run of
  one file can be compared with the whole `KNOWN.md`.
- Two mutants with the same key (the same mutation twice on one line) share one row.
- `.gitignore` gains `/mutants.out/` and `/mutants.out.old/` (a sixth file in the task).

**Task 2.**
- Local measurement (10-core laptop, debug, nextest, `-j 1`):
  `cargo mutants --shard 0/20 --test-tool nextest --no-shuffle -j 1` at `ab6a39e`:
  94 mutants (all in `src/functions.rs`; slice sharding, the 27.1.0 default) in 22m 36s:
  76 caught, 6 missed, 12 unviable; baseline 21 s build + 28 s test. Means: caught 13 s,
  missed 35 s (POC with `cargo test`: 13–30 s and 65–107 s), 13.9 s per mutant over all
  outcomes.
- 1,863 mutants in the four files × 13.9 s ≈ 7.2 h serial; the phase formula
  `ceil(7.2 h × 2 / 60 min)` gives 15. That leaves no room for a shard's fixed cost
  (installing cargo-mutants and cargo-nextest from source on a cold cache, the baseline
  build and test: about 10 minutes), so **N = 18**: `ceil(7.2 h × 2 / 50 min)`, about 104
  mutants and 48 minutes of mutants per shard. Revisited with the full run below.
- The workflow can't run here: `actionlint` 1.x (with shellcheck) is clean and the YAML
  parses. Its first real run needs it on `main` (`workflow_dispatch` only lists workflows
  on the default branch); the PR says so and the human triggers it after merging.
- The shard step treats cargo-mutants' exit 2 (missed) and 3 (timeouts) as results for
  the `compare` job; any other non-zero exit (a failing baseline) fails the shard. The
  `compare` job runs unless the workflow was cancelled, so a failed shard still gets a
  summary of the others.
- cargo-nextest is pinned too (`0.9.152`, the local version), like cargo-mutants.
- **Found while measuring:** a command-line `-f` is *added* to `.cargo/mutants.toml`'s
  `examine_globs`, so `cargo mutants -f src/functions.rs` runs all four files. One file
  is run with the others excluded: `cargo mutants -e src/num.rs -e src/ops.rs -e
  src/units.rs`. Tasks 3 and 4 use that form.
