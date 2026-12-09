# Phase 5: Limits and performance

## Context

vinex (Rust CLI; `SPEC.md` source of truth). Milestone M1b (design `plans/m1b-evaluator.md`,
signed off). Phases 1–4 delivered the new evaluator. This last phase bounds resources and
makes the roadmap's performance ceilings (roadmap `plans/roadmap-0.1.md` §3) enforced in CI.
At its end, `PENDING` in `tests/evaluator.rs` must be empty.

Rules as before; gates incl. Windows clippy and `calc --check SPEC.md`; commit trailer; don't
push.

## Rules (design §3)

- **Structural limits (fixed, `limit` error values):** table rows 10,000,000; list length
  10,000,000; range cells 1,000,000; text length 10,000,000 characters, checked **before**
  building the text; file 50 MB and nesting 256 (already done).
- **Resource limits (exit 2, `error[resource]`, file not written; other files still processed;
  budget per file):** steps 10,000,000,000 per file (`--max-steps`), counting work inside
  aggregates, ranges and table operators; memory 2 GB (`--max-memory`), measured by a
  counting allocator including parsing, checked at every step; wall-clock none by default
  (`--timeout`).
- Large numbers shared, not copied: the 20,000-line `1e10000` file must peak under 100 MB.
- Row-invariant subexpression caching in computed columns (e.g. `SUM(t.value)` computed once).

## Tasks (≤ 5 files each)

1. [x] Structural limits. Files: `src/eval.rs`, `src/functions.rs`, `src/value.rs`, `SPEC.md`.
2. [x] Step accounting and `--max-steps`, per file. Files: `src/eval.rs`, `src/main.rs`,
   `SPEC.md`. Acceptance: cases 18, 19.
3. [x] Counting allocator and `--max-memory`; shared large numbers. Files: `src/main.rs`, new
   `src/alloc.rs`, `src/value.rs`, `src/num.rs`. Acceptance: case 20. POC: allocator overhead
   (with and without, and with `mimalloc` on musl) recorded in design §7.
4. [x] `--timeout`. Files: `src/main.rs`, `src/eval.rs`, `SPEC.md`.
5. [x] Row-invariant caching. Files: `src/eval.rs`. Acceptance: case 13 (release perf job).
6. [x] Evaluator fuzz target with small limits; perf job enforces the roadmap §3 ceilings
   (`scripts/perf.py` gains a `--enforce` mode with the ceilings and baselines). Files:
   `fuzz/fuzz_targets/eval.rs`, `fuzz/Cargo.toml`, `scripts/perf.py`, `.github/workflows/ci.yml`.

## Phase acceptance

- [x] every case in `tests/evaluator.rs` passes; `PENDING` empty
- [ ] perf job enforces the ceilings and passes on CI (enforced and passing locally on macOS; CI not run: nothing pushed)
- [x] a 50 MB one-declaration chain (`x = 1+1+…+1`, 25,000,000 terms) gives its value under
      the default `--max-memory` (2 GB), release build (phase 1 review S1: 10 MB peaks at
      577 MB after the S1 fixes, design §7)
- [x] running out of steps doesn't depend on the order: two values each needing more than half
      the budget give the same `error[resource]` for `get f.vx a b` and `get f.vx b a`; remove
      the "resource limits aside" caveat from SPEC §6.6 (phase 2 review N3)
- [x] a step or resource limit hit in a computed column is reported once per formula
      ("affects N cells"), not once per row: SPEC §9.5's `customer_total = SUM((orders where
      customer == @customer).amount)` over 2,000 rows (phase 3 review N5)
- [x] `tests/evaluator.rs`'s stack test (`deepest_files`) also covers a Markdown file, calc's
      write-back (`files::apply`), `set`, and nested `where` with `@`, `XLOOKUP`, `sort by`,
      `??`, `&` and `not` 256 deep (phase 3 review N6)
- [x] `to_json` of a 256-deep value doesn't rebuild the display at every level (quadratic
      in depth; slow for 50,000 such values in `set` and the calc fuzz target; phase 3)
- [x] `get` and `check` on `v0 = 1`, `v{i} = [v{i-1}, v{i-1}]` (40 levels) finish: display
      and JSON of shared nested values are exponential today (pre-existing; phase 3 fix
      re-review)
- [x] gates green; SPEC §14.1, §14.6, §12.1 updated
- [x] user-visible deviations listed for the human at the end of the phase

## Status

| Task | Commits |
|------|---------|
| 1. Structural limits | `b58d0d9` (text length, list items, table rows), `d0c018c` (SPEC §14.6) |
| 2. Steps, `--max-steps` | `00025b3` (cases 18, 19), `7ff19bb` (N3 order test, N5 one error per column; SPEC §6.6, §12.1, §14.1, §14.3, §14.4, §14.6) |
| 3. Memory, `--max-memory`, shared numbers | `83968ec` (case 20), `3ddff5e`, `3706198` (50 MB chain), `deb4ce6` (JSON per level once), `2ce6704` (output within memory; `v{i} = [v{i-1}, v{i-1}]`) |
| 4. `--timeout` | `14ef8e2` |
| 5. Row-invariant caching | `21d10da` |
| 6. Fuzz target, perf enforce | `c9aebbd` (eval target; small limits in calc and document), `857350e` (`perf.py --enforce`, CI) |
| Performance | `d347c7e`, `4664937` (1M-row balance 3.9 s → 2.4 s), `b9cc2bc` (evaluation's suggestions, phase 4) |
| Tests | `1156530` (N6 stack test), `d2da4ad` (ACL test flake) |

`tests/evaluator.rs`: `PENDING` is empty; every case passes. `tests/order.rs` passes.

## Implementation notes and deviations

**User-visible (for sign-off)**
1. **`get` and `check` on a value with more displays than memory** (`v{i} = [v{i-1},
   v{i-1}]`, 40 levels) finish in about a second with `error[resource]` (memory), exit 2,
   instead of running without bound. A file holding such a value can't be checked or
   calculated: its annotation can't be built. (Its display is 2^40 numbers; no rule cuts
   annotations short.)
2. **`get` still prints the values asked for when only its stale-annotation check runs
   out** of a resource, with `warning: annotations not checked: …` (the check evaluates the
   whole file). Without this, `get f.vx cheap` fails because of an unrelated huge value.
3. **Messages showing a value** (`XLOOKUP`'s "… not found") cut its display after about
   1,000 bytes with `…` (SPEC §14.6).
4. **A table of more than 10,000,000 rows** is a static `limit` error at the first row
   beyond, and the table holds no rows: reading it (or a column, row or cell) is a `limit`
   error. **A list or call of more than 10,000,000 items** is a static `limit` error.
5. **Text-length limit** applies to `UPPER`/`LOWER`/`PROPER` after building (at most three
   characters for one, so bounded) and to the others before.
6. **The perf job's musl build with musl's own allocator is report-only;** the musl build
   with `mimalloc` is enforced (CI measured the 1M-row balance at 17.1 s with musl's
   allocator and 3.2 s with mimalloc before this phase). This presumes musl ships with
   mimalloc (M1a recommendation; the packaging milestone decides).
7. Resource error text: `` error[resource]: `f.vx` needs more than 1,000 evaluation steps;
   raise the limit with --max-steps `` (also `… of memory; … --max-memory`, `took longer
   than 30s; … --timeout`); `the expression …` for `eval` without a file. JSON code
   `resource`, `line`/`col` null.

**Design / internal**
- Case 20 uses `--max-memory 10M`, not 50M: identical plain literals of more than 4,096
  bits are kept once per thread (a weak cache keyed by how they are written), so the
  20,000-line `1e10000` file needs about 21 MB counted, 24 MB resident. One copy per
  declaration (what the design assumed) can't get under 100 MB: 20,000 × 4.6 KB
  (malloc-rounded digits) is already 92 MB.
- Resource limits live in a new `src/limits.rs` (not `src/alloc.rs`): a thread-local
  budget (steps per file, memory, deadline) and the `Counting` global allocator, installed
  by the binary and the fuzz targets. Running out stops the machine (`Evaluator::stop`):
  keys being evaluated become `resource` placeholders; callers check
  `limits::exceeded()` and never print or write them.
- Steps: one per node started, per key a gather reads, per value given to a built-in
  (lists, table cells), per operator walked into a spine, per name compared for a
  suggestion. Memory is checked at every step, and while displays and JSON are built
  (`limits::afford` before a display's text grows).
- `Value::Num` holds `Rc<Num>`; expressions keep their literals as `Rc<Num>`.
- Nodes are 24 bytes (thin pointers for names, text, lists, units, sort/select keys);
  left-deep chains of 16+ operators wait in a `Spine` (4 bytes per operator).
- Row-invariant caching keeps the largest parts of a computed column's formula with no
  column of its table, `@name`, `row()` or `prev()`, evaluated in the formula's own frame
  (never inside a condition or function body), unless their evaluation saw a cycle or an
  unknown name. The cache is keyed by formula address and cleared by `reset`.
- Evaluation's unknown-name suggestions compare only top-level names within two
  characters of the name's length (phase 4 note).
- Files per task: task 3's commits touched 10 and 6 files (`Value::Num`'s and `Node`'s
  payload types changed everywhere they are built); task 1 took 5 source files plus SPEC
  in two commits.
- The ACL test flake (`calc_keeps_acls_and_extended_attributes`) wasn't reproduced: 900
  runs of the whole CLI suite, 12 at once, with the evaluator, safety and unit suites
  alongside, all passed. Its directory (named by pid, never emptied) is now emptied first,
  and every assertion prints the file's ACL and extended attributes.

## Measurements (release, macOS arm64, Apple M-series)

`scripts/perf.py --enforce aarch64-apple-darwin`; limit = min(roadmap ceiling, 3 × baseline).
After review S5 the laptop baselines were dropped: every target is held to the ceilings
until its baselines are recorded from a CI run (see Review fixes).

| Case | Before (`b22dfaa`) | After | Limit (ceiling) |
|------|-------------------:|------:|----------------:|
| 100,000-row balance + share of total | timeout (> 120 s) | 0.45 s | 1.50 s (2 s) |
| 1,000,000-row `prev()` balance | 3.73–4.07 s | 2.40 s | 7.35 s (10 s) |
| 100,000-cell grid chain | 0.39 s | 0.30 s | 0.99 s (2 s) |
| 10 MB, 100,000 declarations | 0.91 s | 0.92 s | 2.73 s (3 s) |
| 20,000 `1e10000` | 0.09–0.14 s | 0.04 s | – |
| 300,000 nested values | 2.04 s | 2.12 s | – |
| 50 MB chain, `get x` | `!limit` (10M steps) | 18.7 s, `25,000,000` | finishes |

Peak resident memory: share 100k 203 MB; balance 1M 2,200 → 1,424 MB (1.19 GB counted at
most); grid 272 → 158 MB; declarations 391 → 277 MB; `1e10000` 249 → 24 MB; nested 1,385 →
889 MB; 10 MB chain 616 → 356 MB; 50 MB chain 1,756 MB (was 2.5 GB to a step-limit error).

Counting allocator overhead (POC): three runs each with and without it, every case within
noise (≤ 2%: balance 2.37–2.41 s vs 2.33–2.36 s). musl and mimalloc on musl: measured by CI
only (not run locally).

Fuzzing (cargo-fuzz, ASan, macOS arm64, `-max_len=4096 -rss_limit_mb=2048`): `eval` 76 s
(30,196 runs), `document` 76 s (40,371), `calc` 76 s (25,673): no findings.

## Review fixes (`reviews/m1b-evaluator/phase-05-limits-and-performance.md`)

| Finding | Commits |
|---------|---------|
| S4, S2 | `f965afd` |
| B1, S1, N4, N5 | `7ce8d9f` |
| N3 | `0dbb375` |
| S3 | `6ccf0b7` |
| S5 | `44075b8` |

Release, macOS arm64, peak resident memory:

| Command | Before the fixes | After |
|---------|-----------------:|------:|
| `check` 1M-row balance, no limit | 2.8 s, 1.42 GB | 2.8 s, 1.42 GB |
| same, `--max-memory=500M` | 4.2 s, 2.83 GB | 0.42 s, 557 MB |
| same, `--max-steps=1000` | 4.2 s, 2.82 GB | 0.63 s, 865 MB (the step limit applies from the first step, after parsing) |
| same, `--timeout=1ms` | 4.1 s, 2.8 GB | 0.19 s, 251 MB (reading the file) |
| `get` 50 MB chain, `--timeout=1s` | 10.9 s | 1.2 s |
| same, `--max-memory=300M` | 11.0 s, 2.06 GB | 2.9 s, 317 MB |
| `get --json` 500,000 × 4 table (16 MB) | `error[resource]`, 2.5 GB | ok, 1.18 GB |
| `get --json` 1M-row balance table | `error[resource]`, 2.52 GB | ok, 1.79 GB |

**Still to do before the M1b PR is merged:** record each target's baselines in
`scripts/perf.py` `BASELINES` from the "baselines measured" line the perf job prints on its
first run of this branch (macOS, Windows, musl + mimalloc), then re-run the job.

**Later work (recorded, not fixed):**
- N1: row-invariant caching treats a name that is a column of the formula's own table as
  varying even inside a condition over another view of it (`share = value / SUM((t where
  value > 0).value)` is quadratic: 20,000 rows take 24 s). M8's per-table indexes for
  conditional aggregates are the place to fix it; noted in the roadmap's M8.
- N2: per-row override formulas (`= value / SUM(t.value)` in every data cell) are cached
  per formula, so never shared (20,000 rows: 82 s; pre-existing). Matters for imported
  Excel files (M9/0.2); noted in M8.
- `set --json` and `inputs --json` still build the serde tree (one value each).
