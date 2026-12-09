# Phase 5: Limits and performance

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** b58d0d9..998c73f (diff `b22dfaa..998c73f`)
- **Date:** 2026-12-09

## Changes
- src/limits.rs (new: thread-local budget, `Counting` allocator, size/duration parsing)
- src/main.rs (`--max-steps`, `--max-memory`, `--timeout`; `error[resource]`; buffered output; `get`'s forgiven stale check)
- src/eval.rs (steps, `stop`, row-invariant caching, `Spine`, faster lookups), src/functions.rs, src/ops.rs
- src/value.rs (`Rc<Num>`, display/JSON once per level, `afford`), src/ast.rs, src/parser.rs (shared large literals), src/doc.rs (row/list limits), src/util.rs, src/resolve.rs, src/report.rs
- fuzz/fuzz_targets/eval.rs (new), calc.rs, document.rs; scripts/perf.py (`--enforce`); .github/workflows/ci.yml
- SPEC.md §6.6, §12.1, §14, §14.3, §14.4, §14.6; tests/cli.rs, tests/evaluator.rs; plans

## Gates
- [x] test + clippy + fmt + `calc --check SPEC.md` re-run by the reviewer at 998c73f (see "What was tried")
- [x] `scripts/perf.py --enforce aarch64-apple-darwin` reproduced locally: share 0.50 s, balance 2.61 s, grid 0.31 s, decls 0.98 s, 1e10000 0.04 s, nested 2.25 s, 50 MB chain 18.9 s — all within limits

## Checklist
- [~] Delivers what the phase file asks for — all tasks present; but resource limits don't bound memory or time once hit, nor during parsing (B1, S1)
- [x] TDD compliance — each listed behaviour has a unit or CLI test; the timeout test is too lenient to catch B1 (`< 5 s` for `300ms`, 2,000 rows)
- [~] Matches SPEC.md — §14.6 "once the time is up, every file not yet done fails" is not what happens (S2); "Memory … reading and parsing included, checked at every step" is not checked during parsing (S1)
- [x] Edge cases: structural limits exact at 10,000,000 characters (`&`, `CONCAT`, `TEXTJOIN`, `SUBSTITUTE`, `UPPER` of `ﬃ`, `PROPER` of `ß`), `--max-memory 1K`, `--max-steps 0`, multi-file per-file budget, JSON shape
- [x] Errors: code `resource`, exit 2, file unwritten, JSON `line`/`col` null — verified
- [ ] No panics on user input — `--timeout` with a huge value panics (S4)

## What was tried

Base build of `b22dfaa` in `/tmp/vx-m1b-p5/base`; scratch files in `/tmp/vx-m1b-p5/`.

**Row-invariant caching, differential vs `b22dfaa` (no difference found).** A small
`examples/dump.rs` (in throwaway worktrees only) evaluates every value, every table cell,
every column and every grid cell of a file and hashes their JSON. Over 33,895 inputs (fuzz
corpora `eval`, `calc`, `document`, and every `.vx` in the repo), head and base agree on all
of them (99 base inputs hold `limit` values; head, under 50M steps, matches them too). Hand
files with row-dependent cycles through overrides (`v = t[1].c` with `c = SUM(t.v) + v`),
`IFERROR` around a cycle-tainted invariant part, `@`, correlated `where`, `COUNT(t where
c > 2)`, unknown names in an `IF` branch: identical. Function bodies can't see the row
(`fn f(x) = x + value` is `unknown-name`; `row()`/`prev()` in a body are `arg` errors), so
`f(1)` being treated as invariant is safe.

**Shared large numbers.** Keyed by text + `%` shift + units, shared only when unit-less; no
`Rc::get_mut`/`make_mut` path found that would mutate a shared `Num`. No issue found.

**Counting allocator.** `alloc`/`alloc_zeroed`/`dealloc`/`realloc` accounting is right
(null results not counted; realloc adds new then subtracts old). Process-global counter
with a per-thread budget: fine for the CLI (one evaluating thread) and the fuzz targets.

**Fuzzing.** `cargo +nightly fuzz run eval` (ASan, macOS arm64) from the checked-in corpus,
`-max_total_time=150 -max_len=4096 -rss_limit_mb=2048 -timeout=10`: 51,956 runs, no
findings. The order differential would also catch a wrongly cached row-dependent part
(forward caches row 1's value, backward row N's), so the target is a reasonable guard for
the caching; it can't see B1/S1 (it skips inputs that run out).

**Gates at 998c73f:** `cargo test` all green, clippy clean, fmt clean,
`calc --check SPEC.md` ok.

## Findings

### B1 (blocker) — after a resource limit is hit, the work on the file runs to the end, with the memory limit no longer enforced
**Where:** `src/eval.rs:626` (`drain` → `stop`), `src/report.rs:210-270` (`analyze` keeps
asking for every value and cell), `src/limits.rs:126-157` (`step`/`check` return early once
`exceeded` is set, so memory is never checked again), `src/main.rs:1225` (exceeded checked
only after the whole analysis).

**Scenario:** once a limit trips, every later `ev.value`/`ev.cell` builds a machine that
stops at once and stores a `resource` placeholder; `analyze` then reports and displays every
one of them. Release build, macOS arm64:

| Command | Time | Peak RSS |
|---|---:|---:|
| `check slow.vx` (1M-row `prev()` balance, no flags) | 2.7 s | 1.36 GB |
| `check --max-memory=500M slow.vx` | 4.2 s | **2.83 GB** |
| `check --max-steps=1000 slow.vx` | 4.2 s | 2.82 GB |
| `check --timeout=1ms slow.vx` | **4.1 s** | 2.8 GB |
| `check rows4m.vx` (32 MB, 4M rows `\| 1 \| \|`, column `c = v`), default 2G | 21.7 s | **5.95 GB** |
| `check --max-memory=8G rows4m.vx` (succeeds) | 8.7 s | 4.97 GB |

So a lower memory limit makes the process use *more* memory than no limit at all (2.8 GB
for `--max-memory=500M`), `--timeout=1ms` takes longer than no timeout, and the default 2G
limit lets a 32 MB file reach 6 GB (3x the limit; on an 8 GB machine a 50 MB file swaps or
is OOM-killed). This defeats the purpose of §14.6 resource limits ("bound every evaluation",
roadmap §2/§7).

**Fix:** once `limits::exceeded()` is set, stop the file's work: `analyze` (and `get`'s
stale check, `inputs`, `set`'s loops) should bail out at the first exceeded check rather
than visit every remaining value/cell; `Evaluator::value/cell/…` can return the placeholder
without building a machine or touching the memo. Add a CLI test: a 200k-row file under
`--max-steps 1000` finishes in well under the no-limit time, and one under `--max-memory`
peaks near the limit (measure via a counted-bytes debug hook rather than RSS if needed).

### S1 (should-fix) — time and memory are not checked while reading, parsing and resolving
**Where:** no `limits::check()` in `src/doc.rs` (`parse_doc`), `src/parser.rs`,
`src/resolve.rs`; SPEC §14.6 says memory is "reading and parsing included, checked at
every step" and the timeout is "for the whole command".

**Scenario:** `chain.vx` = the 50 MB `x = 1+1+…+1`:
- `get --timeout=1s chain.vx x` → `error[resource]: … took longer than 1s`, after **10.9 s**.
- `get --max-memory=300M chain.vx x` → `error[resource]` after 11.0 s, peak RSS **2.06 GB**
  (7x the limit).
- `get --max-steps=10 chain.vx x` → 11 s, 2.46 GB before the first step.
- Same for `rows4m.vx` above: the memory error is found only at the first evaluation step.

**Fix:** call `limits::check()` periodically in the document parser (per line/row) and the
resolver (per declaration/cell), and stop parsing once it fails; also check once right after
loading. Same tests as B1.

### S2 (should-fix) — after the deadline, a later file is still processed and written
**Where:** `src/limits.rs:107` (`start_file` clears `exceeded`), `src/limits.rs:166-175`
(the clock is read only every 1,024 checks, and `tick` isn't reset per file).

**Scenario:** `slow.vx` (1M rows, ~4 s) then `tiny.vx` (`y = 1 + 1  # => 5`):
`vinex calc --timeout 300ms slow.vx tiny.vx` → `error[resource]` for `slow.vx`, then
`tiny.vx: ok, updated 1 result(s)` and `tiny.vx` now holds `# => 2`. SPEC §14.6: "Once the
time is up, every file not yet done fails." Expected: `tiny.vx` fails with
`error[resource]` and is not written.

**Fix:** keep a sticky "time is up" flag that `start_file` doesn't clear (or have
`start_file`/`within` read the clock unconditionally when a deadline is set at file start,
before any write). Add a CLI test with two files.

### S3 (should-fix) — `get --json` of a modest table now fails under the default memory limit
**Where:** `src/value.rs` JSON building (a `serde_json::Value` tree, ~7 fields per number)
counted against the default 2G.

**Scenario:** `wide.vx`, a 16 MB data table of 500,000 rows × 4 numbers (no formulas):
`vinex get --json wide.vx t` → `error[resource]: … needs more than 2G of memory`, exit 2
(6.3 s, 2.5 GB RSS). It needs `--max-memory=4G` (4.24 GB RSS). Same for
`get --json slow.vx t` (the roadmap's own 1M-row balance table) and `get --json
exp22.vx v22` (4M numbers). `b22dfaa` printed all of these; text `get` still works. JSON is
the agent interface (§14.3), and the 1M-row table is a release-criteria workload.

**Fix:** stream the JSON (serialize directly to the writer instead of building a
`serde_json::Value`) or build a much leaner tree; at minimum add a perf/acceptance case
`get --json` on the 1M-row balance table within the default limits.

### S4 (should-fix) — `--timeout` with a huge value panics
**Where:** `src/limits.rs:101` (`Instant::now() + t`).

**Scenario:** `vinex eval --timeout=18446744073709551615s '1'` →
`thread '<unnamed>' panicked at src/limits.rs:101:47: overflow when adding duration to
instant`, exit 2. Policies: no panics on user input. (`parse_duration` already guards the
`m` multiplication, not the instant.)

**Fix:** `Instant::now().checked_add(t)`; `None` → no deadline (or a usage error). Unit
test in `limits.rs`.

### S5 (should-fix) — the perf gate accepts exit 1, and its baselines don't come from CI
**Where:** `scripts/perf.py:152` and `:39-46`; `.github/workflows/ci.yml` perf matrix.

**Scenarios:**
1. `run_case` counts exit 0, 1 and 3 as "finished normally". The generated cases are
   error-free (all exit 0 today), so a regression that turns cells into errors fast — e.g.
   `b22dfaa`'s step limit producing `error[limit]` (exit 1) on a 20k-row conditional share,
   or a spurious `cycle` — passes `--enforce` as "ok". Expected: each case declares its
   expected exit code (0 for all current cases) and anything else fails.
2. Roadmap §3: "each case at most 3× its recorded baseline … on a GitHub-hosted runner".
   The only baseline is from an M-series laptop, applied to CI's `macos-latest`, which the
   comment itself says is 1.3–2.1x slower: the effective margin there is 1.4–2.3x
   (share: 1.50 s limit vs ~0.65–1.05 s expected), a flake risk; Windows and musl+mimalloc
   have no baseline, so the 3x rule isn't enforced on 2 of 3 platforms. The phase
   acceptance item "perf job enforces the ceilings and passes on CI" is unticked.

**Fix:** per-case expected exit code; record baselines from a CI run per target (the
first green run of this branch) before the PR is merged, and note the source in
`BASELINES`.

### N1 (nit) — row-invariant caching misses parts with a `where` over the formula's own table
**Where:** `src/eval.rs:1965-1999` (`invariant_parts`: any `Name` that is a column of `t`
varies, even inside a `where`/`sort` over another view of `t`, where it names the tested
row's column).

**Scenario:** 20,000 rows, `share = value / SUM((t where value > 0).value)`:
`check` takes **23.6 s** (quadratic; 100k rows ≈ 10 min); `share = value / SUM(t.value)`
takes 0.06 s. Not a correctness bug (it is conservative), but "conditional share of total"
is common and the roadmap's M8 per-row `SUMIFS`/`COUNTIF` cases will hit the same wall.

**Fix:** classify names inside predicates with the resolver's static shapes (a bare name the
tested view has is the tested row's), or record as a known limitation for M8.

### N2 (nit) — per-row override formulas are never cached
**Where:** `invariant_parts` keyed per formula AST.
**Scenario:** 20,000 rows each with the data-cell formula `= value / SUM(t.value)`:
`check` 82 s (5,000 rows: 5.1 s, same as base's 5.6 s). Pre-existing quadratic; relevant
for Excel import (M9) where every row carries its own formula. Note it for M8/M9.

### N3 (nit) — `--max-steps 0` is accepted, unlike `--max-memory 0` and `--timeout 0s`
**Scenario:** `vinex eval --max-steps=0 '1'` → `error[resource]: … needs more than 0
evaluation steps`, exit 2; `--max-memory=0` and `--timeout=0s` are usage errors.
**Fix:** reject 0 for consistency (usage error), or accept 0 everywhere.

### N4 (nit) — no memory check at all for a file whose work takes no step
**Scenario:** `printf '# vinex 0.1\n\nNotes only.\n' | vinex check --max-memory=1K -` is
not a resource error (it reports its parse error, exit 1), while `eval --max-memory=1K '1'`
is. Harmless, but SPEC says reading and parsing are checked. Folded into S1's fix.

### N5 (nit) — the timeout CLI test can't catch B1/S2
**Where:** `tests/cli.rs:1471`.
**Scenario:** with 2,000 rows the post-limit work is milliseconds, and the bound is `< 5 s`
for a `300ms` timeout. Use a larger file and a bound relative to the no-limit time, and a
second file argument (S2).

## User-visible deviations (reviewer's view)
1. *`v{i} = [v{i-1}, v{i-1}]`, 40 levels → `error[resource]` for `check`/`calc`/`get`.*
   Sensible: `calc` must build every display; documented in §14.6. (`check` of a file with
   no annotations fails too, since `analyze` builds every display; acceptable.)
2. *`get` prints the values asked for when only the stale check runs out, with a warning.*
   Sensible and documented; but B1 means that stale check still visits the whole file after
   running out (time and memory).
3. *Messages cut a value's display after ~1,000 bytes with `…`.* Fine; documented.
4. *Table > 10M rows holds no rows; list/call > 10M items static `limit`.* Fine; consistent
   with "structural limits are part of what a file means".
5. *`UPPER`/`LOWER`/`PROPER` checked after building.* Verified bounded (≤ 3x, 30 M chars
   for 10 M `ﬃ`, then `limit`); fine.
6. *musl with musl's allocator is report-only.* Acceptable only while the release decision
   is "musl ships with mimalloc"; the roadmap gate is on shipped artifacts, so this must be
   revisited at packaging. See S5 for the baseline gap.
7. *Resource error text.* Clear; consistent across text and JSON.

**CHANGES REQUESTED**

## Resolution
- B1: fixed in `7ce8d9f` — once exceeded, evaluation returns a placeholder without a machine and analysis/stale check/read-back stop; `--max-memory=500M` on the 1M-row balance 4.2 s/2.83 GB → 0.42 s/557 MB (test: limited peak < half of unlimited, step-limited time < half).
- S1: fixed in `7ce8d9f` — lexer (every 4,096 tokens), document reader (per declaration, every 1,024 rows) and resolver check time and memory; 50 MB chain `--timeout=1s` 10.9 s → 1.2 s, `--max-memory=300M` 2.06 GB → 317 MB.
- S2: fixed in `f965afd` — time up is sticky across files and `start_file` reads the clock; CLI test with a second file that isn't written (`7ce8d9f`).
- S3: fixed in `6ccf0b7` — `get`/`eval --json` write JSON as text (byte-identical, tested) and print it without copies; 500k×4 table 2.5 GB (fail) → 1.18 GB ok, 1M-row balance table 2.52 GB (fail) → 1.79 GB ok; perf case added (`44075b8`).
- S4: fixed in `f965afd` — `checked_add`; a deadline beyond the clock is none (unit test).
- S5: fixed in `44075b8` — every case must exit 0; laptop baselines removed, all targets at the ceilings until CI baselines are recorded (step in the phase file, before merge).
- N1: recorded as later work in roadmap M8 and the phase file.
- N2: recorded as later work in roadmap M8 and the phase file.
- N3: fixed in `0dbb375` — `--max-steps 0` is a usage error (test with all three flags).
- N4: fixed in `7ce8d9f` — memory and time checked once more at each file's end.
- N5: fixed in `7ce8d9f` — 200,000-row file plus a second file; bound is half the unlimited time.

## Fix re-review (2026-12-09)

Scoped to `git diff 998c73f..23cdfb0`. I ran it against the release build at 23cdfb0 and
compared it with the release build of `b22dfaa`. Gates re-run: `cargo test` green, clippy
clean, fmt clean. `perf.py --enforce aarch64-apple-darwin`: every case ok, including the
new `get --json t` case at 7.93 s.

| Finding | Check | Before → after | Status |
|---|---|---|---|
| B1 | `check --max-memory=500M slow.vx` (1M-row balance) | 4.2 s / 2.83 GB → 0.42 s / 557 MB | fixed |
| B1 | `check --timeout=1ms slow.vx` | 4.1 s / 2.8 GB → 0.19 s / 251 MB | fixed |
| B1 | `check --max-steps=1000 slow.vx` | 4.2 s / 2.82 GB → 0.64 s / 865 MB | fixed |
| B1/S1 | `check rows4m.vx` (default 2G) | 21.7 s / 5.95 GB → 1.9 s / 2.21 GB | fixed (≈ limit + allocator overhead) |
| S1 | `get --timeout=1s chain.vx x` (50 MB) | 10.9 s → 1.22 s | fixed |
| S1 | `get --max-memory=300M chain.vx x` | 2.06 GB → 315 MB (2.9 s) | fixed |
| S2 | `calc --timeout 300ms slow.vx tiny.vx` | `tiny.vx` written → both `error[resource]`, exit 2, `tiny.vx` unchanged | fixed |
| S3 | `get --json wide.vx t` (16 MB, 500k×4), default limits | `error[resource]` → exit 0, 1.19 GB, **byte-identical to `b22dfaa`**; same for `get --json slow.vx t` | fixed |
| S3 | JSON text writer regressions | byte-identical to `b22dfaa` for tables shown inside rows (`b = t`, `c = t[1]`), errors with hints (`XLOOKUP` not found, `/0`), control/emoji/quote/backslash text, `1e10000`, `-3%`, `5 m/s`, nested lists, `examples/pricing.vx` (all names), the hand files; output parses as JSON | no regression found |
| S4 | `eval --timeout=18446744073709551615s '1'` | panic → `1`, exit 0 | fixed |
| S5 | `perf.py` | exit ≠ 0 now fails a case (`run_case` line 148); laptop baselines removed, so the ceilings apply until CI baselines are recorded | fixed; **open before merge:** record the CI baselines (the 3× rule is not enforced until then) |
| N3 | `eval --max-steps=0 '1'` | resource error → usage error, exit 2 | fixed |
| Regression | `get exp.vx v0` (stale check runs out) | still prints `1` with `warning: annotations not checked`, exit 0; JSON likewise | ok |
| Regression | `calc --json --max-steps=30 mid.vx tiny.vx` | `mid.vx` is a resource error, unwritten; `tiny.vx` is written (the step budget is per file) | ok |

Code read: `limits.rs` (time up stays up across files; `start_file` reads the clock;
`checked_add`), the `exceeded` guards in `eval.rs`, `analyze`'s early returns. I found no
path where a placeholder is shown or written once a limit is exceeded.

**Verdict: APPROVE.** No blockers or should-fix items remain. The one open item is
S5's CI baselines, which must be recorded before merge.
