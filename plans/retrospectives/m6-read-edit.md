# Retrospective — M6: read and edit commands

- **Date:** 2026-12-19
- **Design:** `plans/m6-read-edit.md`, signed off 2026-12-18 (draft 3; D1–D15). The
  deviations are in its §16.
- **Phases:**
  1. `explain`: what a value is made of
  2. `query`: a table as Markdown or JSON, with its source rows
  3. `add` and `delete`
  4. `fmt`, the `fmt` fuzz target and version `0.1.0-alpha.3`
- **Pull request:** #13, "feat: read and edit commands, M6".
- **Outcome:**
  - Five commands: `vinex explain`, `query`, `add`, `delete` and `fmt`. Each has an MCP
    tool, so `vinex mcp` now serves eleven.
  - `add` and `delete` refuse an edit that would turn a value into an error or add an
    error to the file (D4). `fmt` refuses a layout that would change what the file
    means.
  - SPEC §14.7 defines the canonical layout. `examples/pricing.vx`, SPEC §3 and the
    README's first look are in it.
  - `get`, `query` and `calc` pad table cells by display width.
  - A write that would make a file larger than 50 MB is refused, and so is printing
    such a document.
  - **1033 tests** pass (938 before M6). `PENDING` in `tests/read_edit.rs` is empty.
  - The release, alpha.3, is the human's task 18.

## Numbers

- **Tests:** 938 at the start. At the end of each phase, review fixes included:

  | Phase | Tests |
  |---|---|
  | 1 | 961 (952 before its review) |
  | 2 | 968 (965 before its review) |
  | 3 | 997 (984 before its review) |
  | 4 | 1033 (1029 before its review) |

- **E2E acceptance test:** `tests/read_edit.rs`, written red in phase 1 with every case
  in `PENDING`. That was 52 ids after phase 1, 45 after phase 2, 16 after phase 3 and
  none after phase 4. Each case was seen failing while pending.
- **Fuzz, `fmt` target:**
  - 14 committed seeds, 21–833 bytes each (2.1 KB in all), and a dictionary
    (`fuzz/fmt.dict`).
  - Locally, 600 s with every seed: 281,334 runs, cov 20,608, a corpus of 5,672 inputs
    (2,030 KB), 468 exec/s, no finding. 150 s after the review's N1 fix: 59,408 runs,
    no finding.
  - In CI's `fuzz` job (120 s): 24,541 runs on its first run (`7b1c503`).
  - It found nothing the review didn't. The review's B1 (a `|#|` cell) wasn't in the
    dictionary; `|#|`, `|#` and `| #` are now, with two seeds.
- **`tools/list`:** 11,807 bytes in the 2026-07-28 era (`_meta` on the request) and
  11,655 bytes in the 2025-11-25 era, one JSON line each. The five new tools take 5,529
  bytes of it (`vinex_explain` 948, `vinex_query` 987, `vinex_add` 1,322,
  `vinex_delete` 1,284, `vinex_fmt` 988); the six M5 tools take 6,069.
- **N × M shapes** (release builds, MacBook Pro M1 Pro, shared machine; loads in each
  phase's Handover):

  | Phase | Shape | Time | Target |
  |---|---|---|---|
  | 1 | the read recorder's check at every reference: `get share.vx t` (100,000 rows) / `get balance.vx 't[-1].balance'` (1,000,000) | +1.9% / +1.8% | ≤ 2% |
  | 1 | `x = SUM(t.v)` over a 1,000,000-row column with 10,000 annotated readers: `get` / `explain` / `explain --json` | 1.09 / 1.10 / 1.11 s; JSON 530 B | ≤ 1.2 × `get`; JSON < 2 KB |
  | 1 | end of a 1,000,000-row `PREV` chain: `get` / `explain` | 2.16 / 2.16 s | ≤ 1.2 × `get` |
  | 1 | `ROWS(t where amount > 5)`, 1,000,000 rows: `get` / `explain` | 1.23 / 1.25 s; equal step counts | ≤ 1.2 × `get` |
  | 2 | `query` where, sort, limit, select over 1,000,000 rows × 4 columns | 3.40 s (`get` 3.41 s) | ≤ 10 s |
  | 2 | `query --json` / `get --json` of a 1,000,000-row table | 4.78 / 4.72 s (1.01×) | ≤ 1.5 × `get` |
  | 2 | `get balance.vx t`, padding by display width | +1.0% | ≤ 5% |
  | 3 | `add` to the 100,000-row `PREV` + share table | 0.80 s | ≤ 6 s |
  | 3 | `delete --all` of 50,000 of those rows | 0.46 s | ≤ 6 s |
  | 3 | `delete` of one row of 1,000,000 × 4 (24 MB) | 3.75–4.27 s, 1.46 GB (1.13–1.25 × `get`) | ≤ 2 × `get` |
  | 4 | `fmt --check` of 100,000 declarations (10 MB) / with one 500-character lead | 1.86 / 1.84 s | ≤ 3 s |
  | 4 | `fmt --check` of 1,000,000 rows: plain / widest cell last / one 45-wide cell / a 1,000-wide header | 4.29 / 4.51 / 4.28 / 2.89 s | ≤ 6 s |
  | 4 | `fmt` writing the widest-last table (45 MB) | 4.09 s | ≤ 6 s |
  | 4 | `fmt` of 800,000 rows that would exceed 50 MB (`limit`) | 1.64 s (`check` 6.03 s) | ≤ `check` + 10% |
  | 4 | `fmt --check` of 10 rows × 32,000 formula cells | 2.96 s (15.2 s before review S1; `check` 1.73 s) | close to `check` |
  | 4 | `calc` of `share.vx`, padding computed cells by display width | +1.3% | ≤ 5% |

- **`perf.py` cases added** (ceilings for CI's runners): `query4.vx` 10 s, `add.vx` and
  `delete.vx` 6 s, `fmt_decls.vx` 6 s, `fmt_wide.vx` 15 s, `fmt_cols.vx` 10 s. Each was
  seen red once in CI's `perf` job. The closest to its ceiling is `fmt_decls.vx` on
  Windows: 3.77 s and 4.67 s against 6 s.
- **Reviews:**

  | Review | Blockers | Should-fix | Nits |
  |---|---|---|---|
  | Design | 2 | 11 | 11 |
  | Design re-review | 0 | 2 | 4 |
  | Phase 1 | 0 | 4 | 6 |
  | Phase 2 | 0 | 2 | 7 |
  | Phase 3 | 1 | 4 | 3 |
  | Phase 3 fix re-review | 0 | 1 | 1 |
  | Phase 4 | 1 | 2 | 3 |
  | Phase 4 fix re-review | 0 | 1 | 0 |

## What went well

- **The red E2E test with a `PENDING` list carried the feature.**
  - Every case of the design's §8 table was written in phase 1, and each left
    `PENDING` only when its code made it pass. The test failed until it did.
  - Each phase's scope was a list of ids. Nothing in the design was forgotten.
- **`fmt`'s safety held because three independent checks guard it.**
  - The meaning check runs before every write and refuses with `internal`.
  - The fuzz target asserts idempotence, unchanged meaning, and that the meaning check
    never fires.
  - Each assertion was seen red in CI, each for its own planted bug.
  - Review B1 was caught by the meaning check: `fmt` refused the file rather than
    corrupting it.
- **Reviews found what the tests and fuzzing didn't.**
  - Phase 3's B1: D4 missed an error held inside a list, so `add` exited 0 and `check`
    then failed.
  - Phase 4's B1: a data cell `#` was padded to `| #   |`, which reads as a row comment.
  - Phase 4's S1: `fmt` was quadratic in a row's cells, and `--timeout` didn't reach
    the table phase.
  - Phase 3's S4 halved the 1,000,000-row `delete`'s memory (2.83 GB → 1.46 GB). It
    evaluates the document it read without the rows instead of parsing the edit.
- **Release timings settled the targets.** Phase 1's review (F2) sent debug timings
  back to be redone on release builds. From then on, every Handover gives medians on
  release builds with the machine's load.
- **Every new CI check was seen red once.** Six `perf` cases and three fuzz assertions,
  each on a pushed, then dropped commit, with the run linked.

## What went wrong

- **The gate doesn't build the fuzz crate.** Phase 3 renamed `Edit::insert` to `kind`.
  `fuzz_targets/calc.rs` still read it, and CI's `fuzz` job was the first to compile
  it, on the first push. Fixed in `9b57150`. Phase 4 ran `cargo check --manifest-path
  fuzz/Cargo.toml --bins` before every commit touching `src/` or `fuzz/`, by
  instruction, not by rule.
- **Windows was seen only in CI.** Phase 2's first push failed twice on Windows:
  - a test assumed a temporary path is a plain word;
  - the Unix-only pending cases "passed" vacuously off Unix, so `PENDING` failed.
  - The gate runs Windows clippy, not Windows tests.
- **A perf ceiling taken from the laptop failed on CI.** Phase 4's `fmt` ceilings (3 s,
  6 s) were the design's laptop targets. Windows' runner took 3.77 s and 8.81 s. They
  became 6 s and 15 s, about three times the laptop, as M3b's are.
- **N × M covered rows, not cells per row.** Phase 4 timed 1,000,000 rows of a few
  cells. The review's 10 rows × 32,000 cells showed `fmt` re-scanning each row's
  respellings per cell. The policy's shape (readers × items) doesn't name a row's
  width.
- **The fuzz dictionary missed a lexical rule.** §9.1's row comment (`#` after a pipe)
  had no token in `fmt.dict`, so 281,334 runs never built `|#|`. The review found it
  by reading SPEC.
- **A known cost outside M6 surfaced and stays.** One row of 128,000 cells takes about
  20 s to parse, whatever `--timeout` says. It is older than M6 and recorded in
  `fuzz/KNOWN.md` and roadmap §13, to be fixed before the 0.1 freeze.
- **Timing tests flaked under load.** The gates ran at load averages of 10 to 150 (other
  work on the machine). Failures came from:
  - `running_out_of_a_resource_stops_the_work_at_once`;
  - `npm_launcher_exits_at_once_after_sigusr1`;
  - `npm_publish_gives_up_without_publishing_vinex`;
  - `m5_acceptance` case 17a.
  Each cost a re-run and a Handover note.
- **Commits over five files.** Phase 3's `add` and `delete` commits touched seven each
  (review N3). The helpers and the validated-commands list could have been their own
  commits.
- **The design's deviations section lagged its reviews.** §16 said phases 2 and 3 were
  "not reviewed yet" until this retrospective.

## How to avoid it

- **Build every crate the change can break before committing.** A change to a type the
  fuzz targets use is checked with `cargo check --manifest-path fuzz/Cargo.toml --bins`
  Proposed for the gate below.
- **A test that names a path or depends on the OS is run on Windows before review.**
  Push the branch early (a draft PR), and read the Windows `gates` job before the
  Handover. Phase 2's Unix-only cases are now listed in `UNIX_ONLY`.
- **A new perf ceiling comes from a CI run, not the laptop.** Push the case with a
  generous ceiling first, read the three runners' times, then set the ceiling at about
  twice the slowest. Record the times for `OBSERVED`.
- **N × M names every dimension a loop walks.** For a table that is rows and cells per
  row (and characters per cell). A phase file's timing list for a table-walking task
  includes a wide row (tens of thousands of cells), not only many rows.
- **A fuzz dictionary has a token for each lexical rule the target's code depends on.**
  For `fmt`: every way SPEC §9.1 makes a comment (`#` after a pipe, after spaces, at
  the end of a line). Write the list from SPEC when the target is written.
- **Close each phase's review in the design's §16 when its Resolution is written**, not
  at the end.

## Process changes proposed

These are for the human to accept: agents don't edit the rule files on their own here.

- **The fuzz crate in the gate.** *Proposed, not adopted.* Phase 3 broke CI's `fuzz`
  job without the gate seeing it, because the gate builds only the main crate. Add
  `cargo check --manifest-path fuzz/Cargo.toml --bins` to the gate:
  - in `CLAUDE.md`, "Quality gates" and "Commands";
  - in `.claude/rules/phases.md`, step 2 ("Quality gates");
  - in `.claude/rules/workflow.md` and `.claude/rules/tdd.md`, where they list the gate
    (`tdd.md`'s "Green means ALL of").
  It runs on the stable toolchain (no `cargo fuzz`, no nightly), as phase 4 ran it
  before every commit touching `src/` or `fuzz/`.
- **N × M names a row's width.** *Proposed, not adopted.* `.claude/rules/policies.md`,
  "Rust": after "many readers of one large value", add "and, for a table, rows of many
  cells as well as many rows".

Everything else (one owner per check, red-once, release timings, the `PENDING` list)
worked as written.
