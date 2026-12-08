# Phase 1: CI and numbers that can't hang

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 7e38431..a185745 (diff base e9f41a3)
- **Date:** 2026-12-08

## Changes
- .github/workflows/ci.yml (new)
- .gitattributes (new)
- tests/safety.rs (new)
- src/num.rs, src/parser.rs, src/doc.rs, src/functions.rs, src/ops.rs, src/main.rs (modified)
- SPEC.md (modified: §4.4, §12.1)
- tests/cli.rs (modified)
- fuzz/Cargo.toml, fuzz/Cargo.lock, fuzz/.gitignore, fuzz/KNOWN.md, fuzz/fuzz_targets/lexer.rs (new)
- scripts/perf.py (new)
- Cargo.toml, Cargo.lock (optional `mimalloc` feature)
- plans/m1a-safe-files.md (§5 POC results), plans/m1a-safe-files/phase-01-ci-and-literals.md

## Gates
- [ ] test + clippy + fmt passed at a185745: **no.** `cargo test` and `cargo fmt --check`
      pass; `cargo clippy --all-targets -- -D warnings` fails on a clean `git archive` of
      a185745 with the installed stable (rustc/clippy 1.100.1). See B3.

What was run to check the phase (besides the gates):
- `cargo test --test safety` (2.0 s locally); `VINEX_SAFETY_VERBOSE=1` to read why each
  pending case fails: every one fails for the reason its case targets, not a fixture error.
- PENDING mechanism, in a scratch copy: adding the passing case 4 to `PENDING` gives
  "case 4 now passes — remove it from PENDING"; widening `MAX_EXP10` to 10^7 gives "case 1
  fails: … (timed out)" after 10 s. Both directions work. Unsafe pending cases aren't run.
- `cargo clippy --target x86_64-pc-windows-msvc --all-targets`: `tests/safety.rs` is clean on
  Windows (the `cfg(unix)` / `NotApplicable` split compiles without dead code).
- `cargo clippy --features mimalloc --all-targets`: clean.
- `cargo +nightly fuzz run lexer -- -max_total_time=60 -timeout=10 -rss_limit_mb=2048
  -max_len=4096`: 1,064,305 runs, no findings. `cargo +nightly fuzz list` works from the
  repository root (as the CI loop runs it).
- All four action SHAs checked against their tags with `gh api`: checkout v7.0.1, cache
  v6.1.0, upload-artifact v7.0.2 match; rust-cache v2.9.3 is an annotated tag whose commit
  is the pinned `d1527c8…`. All correct and current.
- `scripts/perf.py` generators produce files that `check` cleanly (exit 0) at small sizes.
- ~40 literal edge cases through `eval`, data cells, grid cells, `VALUE()`, `set` and
  `--rate` (results below where they matter).

## Checklist
- [ ] Delivers what the phase file asks for — mostly; B3 (gates) and B1 (literals still cost
      seconds per thousand) block it
- [ ] TDD compliance — can't be confirmed from history (each test lands in the same commit
      as its code); the tests do fail when the fix is reverted (checked for case 1)
- [ ] Matches SPEC.md — S3 contradicts the new §4.4 text; B2's `set` behaviour isn't in SPEC
- [x] Edge cases: boundaries 10^±10000 (inclusive, `1.0000000001e10000` rejected,
      `0.1e10001` accepted), 1,000/1,001 digits, `_`, `,` grouping, `+`/`-` exponents,
      exponents beyond i64 (saturate, no panic), zero with any exponent, `%`, units,
      `(1e999999)`, `-1e999999 USD`, text containing a huge number. Exceptions: S3, N1
- [x] Errors: `limit` code, span = the literal, messages as in the design
- [ ] No panics on user input; no unbounded recursion or quadratic paths — no panic found,
      but B1 is a quadratic path in the new code

## Findings

### B1 — blocker: building a max-range literal is quadratic (gcd against a 10,000-digit number)
- **Where:** `src/num.rs:84` — `Ok(R::from_integer(n) * pow10r(exp - fp.len() as i64))`
- **Scenario:** a 329 KB file of 20,000 lines `vN = 1e10000`:
  `vinex check` takes **26.9 s** on the release build (about 38 ms per literal on the debug
  build, so about 12 minutes). The same file with `1e-10000` takes **40 s** on release. At
  the 50 MB file limit this is more than an hour. The same 20,000 lines with `1e100` take
  0.10 s. `sample` shows the time in `num_bigint … biguint_shr2` under `Integer::gcd`:
  `Ratio`'s `Mul` reduces with a binary gcd of the 10^10000 numerator, which shifts the
  33,000-bit value once per step. In a scratch copy, building non-negative exponents as
  `R::from_integer(n * 10^k)` (no gcd) brings the 1e10000 file to **1.18 s**.
- **Expected:** this phase exists so that literals can't hang; a literal's cost should be
  bounded by its written size, not by a gcd over its magnitude.
- **Fix:** build the value without a full gcd: for `k >= 0`, `R::from_integer(n * 10^k)`;
  for `k < 0`, strip the factors of 2 and 5 that `n` shares with `10^-k` (bounded by n's
  ≤ 1,000 digits) and use `Ratio::new_raw`. Add a test that pins it, e.g. a CLI test
  checking 20,000 `1e10000` / `1e-10000` declarations within the 10 s no-hang bound, and a
  perf.py case.

### B2 — blocker: `set NAME=<huge number> --write` now writes a declaration that doesn't parse
- **Where:** `src/main.rs:393-400` (deviation 6)
- **Scenario:**
  ```console
  $ printf '# vinex 0.1\nx = 1\ny = x * 2\n' > s.vx
  $ vinex set s.vx 'x=1e999999' --write; echo $?
  x = !limit    (was 1)
  error[limit]: number is out of range (beyond 10^10000)
  saved s.vx; run `vinex calc s.vx` to update annotations
  1
  $ vinex check s.vx
  s.vx:2:5: error[limit]: number is out of range (beyond 10^10000)
  ```
  The file now holds `x = 1e999999`, a static error. Before this phase the same command
  exited 2 ("cannot parse") and wrote nothing. `set s.vx 't[1].price=1e999999' --write`
  likewise writes `1e999999` into the cell. Meanwhile `--rate "EUR=1e999999 USD"` exits 2
  with nothing written, so the same bad number gets two different exit codes depending on
  where it's typed.
- **Expected:** design §1.8: "the declaration line after the edit must parse back to the
  same expression … Otherwise: exit 2, nothing written", and §1.7: "`set` re-parses it and
  exits 2 if it doesn't give the same value". This phase moves the behaviour away from the
  signed-off design and away from the previous behaviour. The phase file says no deviation
  "changes user-visible behaviour the design specifies", but exit codes and file contents
  are contract (design §1 preamble). SPEC §14.1/§14.4 don't mention the new behaviour.
- **Fix:** treat a `limit` in a CLI value like `--rate` does: `error[limit]`, exit 2,
  nothing written, at least with `--write` (and preferably always, for one rule). If an
  in-memory `!limit` what-if is wanted, get sign-off and document it in SPEC §14.1. Update
  `set_with_a_huge_number_gives_a_limit_error` in `tests/cli.rs` either way.

### B3 — blocker: the quality gates fail at a185745 with the current stable toolchain, and CI installs unpinned `stable`
- **Where:** `.github/workflows/ci.yml:31-32` (`rustup toolchain install stable`);
  lints in `src/files.rs:152`, `src/files.rs:160`, `src/report.rs:92`
- **Scenario:** `git archive a185745` into a clean directory, then
  `cargo +stable clippy --all-targets -- -D warnings` (clippy 0.1.100, rustc 1.100.1):
  `error: consider using sort_by_key` ×2 (files.rs) and
  `error: redundant reference in format! argument` (report.rs). The `gates` job would fail
  on all three OSes on its first run, and any future stable release can break `main` with
  no code change.
- **Note:** while this review ran, the author committed 35793d5 ("ci: pin the Rust
  toolchain and fix lints from newer clippy"): `rust-toolchain.toml` pinning 1.100.1, the
  three lint fixes, and `ci.yml` installing the pinned toolchain and using `cargo +nightly`
  for fuzz. That looks like the right fix, but it is outside the reviewed range and hasn't
  been reviewed; the reviewed phase didn't pass its own gates.
- **Fix:** re-run the gates from a clean checkout of 35793d5 and include that commit in the
  re-review. In the fuzz
  job, `cargo +nightly` (or `RUSTUP_TOOLCHAIN=nightly`) is needed because
  `rust-toolchain.toml` at the root overrides `rustup default nightly`.

### S1 — should-fix: the acceptance test treats a panic as a pass wherever it expects exit 2
- **Where:** `tests/safety.rs` (`Out::exit`, cases 17, 30, 31, 32b and other exit-2-only
  checks); the cause is `src/main.rs:116` (`worker.join().unwrap_or(2)`: a panic exits 2)
- **Scenario:** in a scratch copy, add `if assignments.iter().any(|a| a.contains('\n')) {
  panic!("boom") }` to `cmd_set`. `cargo test --test safety` then reports "case 30 now
  passes". The binary printed `thread '<unnamed>' panicked at src/main.rs…` and exited 2,
  with the file unchanged. Case 32b is already delivered: a later phase that makes the
  reverse-rate check panic keeps it green. The milestone's goal is "no crash", and its own
  acceptance test can't tell a crash from a refusal.
- **Fix:** in `Cx::vinex_stdin` (or `Out::exit`), fail any command whose stderr contains
  `panicked at` or `has overflowed its stack`, or whose exit code is 101 or a signal. Also
  give the exit-2-only cases an error marker (`error:` / `error[...]`).

### S2 — should-fix: case 32's prose can't catch a prose edit
- **Where:** `tests/safety.rs` case 32
- **Scenario:** the prose line is `We once wrote rate EUR = 1.05 USD in prose.`, which
  doesn't start with `rate`. Any line-matching implementation (today's
  `trim_start().starts_with("rate ")`, or a regression to it) skips it, so the "prose"
  half of §6 #32 is never exercised. Only the `skip` block makes the case fail today
  (verbose output: "line 6 is wrong").
- **Fix:** make the prose a paragraph line that starts with `rate EUR = 1.05 USD` (e.g. the
  second line of a wrapped paragraph), placed before the blocks, so a "first line that
  starts with `rate EUR`" implementation edits prose and fails.

### S3 — should-fix: `%`, `‰` and dimensionless units scale a literal past the range after the check
- **Where:** `src/parser.rs:619-653` (`parse_number`: `parse_decimal` checks the range,
  then `v /= 100` and `reg.normalize` scale it)
- **Scenario:** `vinex eval "1e-10000%" --json` → `ok: true`, `exact: true`, fraction
  `1/10^10002`. `vinex eval "1e-10000 bp" --json` → `ok: true`, `1/10^10004`. SPEC §4.4
  (written in this phase): "a non-zero number's magnitude must be within 10⁻¹⁰⁰⁰⁰ …
  10¹⁰⁰⁰⁰; otherwise a `limit` error", and §4.4 defines `7%` ≡ `0.07`. Expected: `limit`.
- **Fix:** check the range again after `%`/`‰`/dimensionless normalisation in
  `parse_number` (cheap: at most a few orders of magnitude). Or word SPEC §4.4 as "the
  written number" and name phase 2's result check as the owner in its phase file.

### S4 — should-fix: max-range literals amplify memory about 720×, with no owner recorded
- **Where:** literal range (design §1.1 rule 3) × today's per-value storage
- **Scenario:** the 329 KB file from B1 (20,000 × `1e10000`) peaks at **237 MB RSS** for
  `check` and for `get … v1`, with or without B1's fix. A file at the 50 MB limit
  extrapolates to tens of GB, so the process gets OOM-killed instead of reporting a
  `limit`. SPEC §14.6's 256 MB memory limit isn't implemented.
- **Fix:** not necessarily code in this phase. Record it as a known gap with an owner
  (M1b's memory/step limits) in design §3 or §6, and add it to perf.py so it's measured.
  If it should be fixed in M1a, say which phase does it.

### N1 — nit: a `text` column now turns a huge-number cell into `!limit`
- **Where:** `src/doc.rs:332` (`(_, e @ Value::Error(_)) => e` before the `text` arm)
- **Scenario:** `| sku: text |` with a cell `1e999999` → `t[1].sku` is `!limit`, exit 1.
  A `text` column never produced an error before ("Anything typed into a text column is
  text"). An ID like `3e10001` in a text column is now an error the user can only avoid by
  quoting.
- **Fix:** in a `text` column, fall back to the raw cell text when the literal is a
  `limit` error, or state in SPEC §9.2/§9.3 that it's an error.

### N2 — nit: max-range literals are `exact: true` beyond §8.1's 1,000-digit bound
- **Scenario:** `eval "1e5000" --json` → `exact: true`, 5,001-digit fraction.
  `eval "1e5000 + 0" --json` → `exact: false`. Same value, different exactness. SPEC §8.1
  says a value whose numerator or denominator would exceed 1,000 digits is inexact.
- **Fix:** settle it in phase 2 (number model): either literals are exact regardless
  (say so in §8.1) or they follow rule 1.

### N3 — nit: SPEC wording
- §12.1 says `limit` is "Static for a number literal …", but in data and grid cells,
  `VALUE()` and `set` it is a runtime error value (`IFERROR(VALUE("1e999999"), 0)` → `0`).
  Say which is which.
- §4.4 "At most 1,000 digits" doesn't say leading zeros count (deviation 6:
  `0.` + 1,000 zeros + `1` is a `limit` error). State it.

### N4 — nit: CI robustness
- No `timeout-minutes` on any job. `tests/cli.rs`'s `vinex()` uses `Command::output()`
  with no timeout, so a hang regression there holds three runners for the 6-hour default.
- `concurrency: cancel-in-progress: true` keyed on `github.ref` also cancels runs on pushes
  to `main`, so a commit to `main` can end up with no complete CI result. Use
  `cancel-in-progress: ${{ github.event_name == 'pull_request' }}`.

### N5 — nit: the fuzz loop stops at the first failing target
- **Where:** `ci.yml` fuzz step (`set -euo pipefail` around the `for` loop)
- **Scenario:** with two targets, a crash in the first means the second never runs that
  day. Harmless with only `lexer`; it matters from phase 2 on. Collect failures and exit
  non-zero after the loop.

### N6 — nit: `fuzz/KNOWN.md` has no "reason" column
- Design §1.10 asks for "the input, the cause and the reason" (why the fix needs M1b). The
  table has finding/cause/input/owner/predicate. Add "Why it needs <milestone>".

### N7 — nit: the design's §1.7 snippet still has the bug deviation 2 worked around
- `plans/m1a-safe-files.md` §1.7 shows `s = k & "\n|x"` in a header, which splits the
  header cell. The test fixture uses `\|`, but the design (the phase 4 implementer's
  source) still shows the broken form. DoD: "Design doc updated if the implementation
  deviated".

### N8 — nit: a slow case left in `PENDING` after it's fixed goes unnoticed
- A pending case is only "still failing" if it fails within 2 s. A case that a phase fixes
  but that takes longer than 2 s in debug on a slow runner (16b reads 51 MB twice) still
  "fails" by timeout. Forgetting to move it out of `PENDING` then passes silently until
  M1a's "PENDING is empty" check. Consider reporting pending cases that failed only by
  timing out (e.g. under `VINEX_SAFETY_VERBOSE`).

## Verdict

**CHANGES REQUESTED.** Blockers: B1, B2, B3. Should-fix: S1–S4.

## Resolution

Fixes in 37bc625..f5cb0ed (on top of 35793d5). Gates re-run from a clean `git archive` of
f5cb0ed with the pinned 1.100.1 toolchain: `cargo test` (19 lib, 19 cli, 1 safety), clippy
`-D warnings` (also with `--target x86_64-pc-windows-msvc` and `--features mimalloc`),
`fmt --check` and `calc --check SPEC.md` all pass.

| Finding | Resolution |
|---------|------------|
| B1 | Fixed in 37bc625: `scale10` builds `n·10^k` with no gcd (`k ≥ 0`: integer multiply; `k < 0`: cancel shared 2s/5s, `new_raw`). Test `max_range_literals_build_fast` (3,000 `1e10000`/`1e-10000`/`25e-10000` lines must `check` within 10 s on debug) failed at 10 s before, passes in about 2 s; `scaled_literals_are_reduced_fractions` pins reduction (seen failing with the strip disabled). 20,000 `1e10000` lines: 26.9 s → 1.04 s release; `1e-10000`: 40 s → 0.87 s. |
| B2 | Fixed in 5021f51: any `set` value that is a `limit` or parse failure (input, data cell, formula cell, `--rate`) exits 2, `error[limit]` for the limits, nothing written, with or without `--write`. Tests `set_with_a_huge_number_is_refused` and `set_refuses_a_formula_cell_that_does_not_parse` (both seen failing). SPEC §14.1 says so; deviation 6 revised. |
| B3 | Resolved by 35793d5 (coordinator): `rust-toolchain.toml` pins 1.100.1, lints fixed, fuzz uses `cargo +nightly`. `rustup show` confirms 1.100.1 is active; gates re-run from a clean archive (above). |
| S1 | Fixed in 9a692b5: a command whose stderr has `panicked at` / `has overflowed its stack` / `stack overflow`, or whose exit code isn't 0–3 (signal, 101, Windows exception status), fails its case; exit-2 checks also need an error on stderr. Proven by injecting `panic!` into `set --rate` (not committed): before, the test passed; after, "case 32b fails: … crashed". |
| S2 | Fixed in 9a692b5: case 32's prose paragraph has a line starting with `rate EUR = 1.05 USD`; the case now fails today on that prose line ("line 4 is wrong"). |
| S3 | Fixed in 8603f08: the parser re-checks the range after `%`, `‰` and dimensionless-unit normalisation (`check_range`, bit-length fast path, exact comparison against a cached 10^10000 only near a bound). `1e-10000%`, `1e-9999‰`, `1e-10000 bp`, `1e10000 km/m` → `limit`; `1e-9998%`, `1e10000 km` fine. SPEC §4.4 updated. |
| S4 | Measured after B1: the 329 KB file of 20,000 `1e10000` lines still peaks at 237 MB RSS (release, macOS), not well under 100 MB. Recorded in 8aa7fad under M1b's limits in `plans/prototype-audit.md` (owner M1b, SPEC §14.6's 256 MB limit); `scripts/perf.py` times the case. |
| N1 | Kept, as intended per SPEC: §9.3 parses a cell as a number before text and §4.4 applies the literal limits to data cells, so a `text` column cell `1e999999` is `!limit`; quoting stores text. Recorded as deviation 9 in the phase file. |
| N2 | Fixed in 72a86f0 by SPEC wording: §8.1 says literals are exact as written (`1e5000`) and only an operation's result past 1,000 digits becomes inexact (`1e5000 + 0`); a CLI test pins both. Phase 2 may revisit with the number model. |
| N3 | Fixed in 72a86f0 (§12.1: static in expressions, runtime value from data/grid cells and `VALUE()`, usage error in CLI values) and 8603f08 (§4.4: leading zeros count, bounds included). |
| N4 | Fixed in 42341b3: `timeout-minutes` on every job (30/30/45); `cancel-in-progress` only for pull requests. |
| N5 | Fixed in 42341b3: the fuzz loop runs every target, collects failures and exits 1 at the end. |
| N6 | Fixed in f5cb0ed: `fuzz/KNOWN.md` has a "Why it needs that milestone" column. |
| N7 | Fixed in f5cb0ed: design §1.7 snippet writes `s = k & "\n\|x"`. |
| N8 | Fixed in 9a692b5: a pending case that fails only by timing out at 2 s is re-run with the 10 s limit and reported as "now passes (within the 10 s no-hang limit, not within 2 s)" if it passes. While case 7 hangs, the safety test takes about 12 s. |

