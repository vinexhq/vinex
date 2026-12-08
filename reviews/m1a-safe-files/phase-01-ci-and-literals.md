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


## Re-review (2026-12-08)

- **Reviewer:** the same adversarial reviewer agent as the first review (not the author)
- **Commits:** 35793d5..fadab5e (diff `a185745..fadab5e`)

### What was run

All on a clean `git archive fadab5e`, toolchain 1.100.1 (pinned):

- **Gates:** `cargo test` (lib 19, cli 19, safety 1 in 12.0 s), `clippy --all-targets -D
  warnings` and `fmt --check` are all clean.
- **B1:** my 20,000-line release files again, plus scaled variants (`%`, `‰`, `bp`, a `%`
  column).
- **B2:** `set`, with and without `--write`: an input value, a data cell, a formula cell
  (`--force`), an expression containing a huge literal, `--json` and `--rate`.
- **S1:** injected `panic!` into `--rate` handling for `EUR=1.10`. The test reports "case 32b
  fails: vinex [...] crashed: exit Some(2)".
- **S3:** literal boundaries after `%`, `‰`, `bp` and `km/m`.
- **`scale10` correctness:** 250 randomised literals checked against Python `Fraction`, for
  exact value and for a reduced fraction (gcd(numer, denom) = 1). They cover mantissas
  with 0–6 integer and 0–6 fractional digits (fraction digits drawn from 0/2/5 to hit the
  2/5 cancellation), exponents 0, ±1, ±3, ±25, ±40, ±9990 and random ±60, and suffixes
  none, `%`, `‰` and `bp`. Result: 0 mismatches.
- Read through the reduction argument:
  - For `k < 0`, the factors of 2 and 5 are stripped until `n` is no longer divisible or
    `k` is used up. A denominator that still has a factor 2 therefore means `n` is odd,
    and the same holds for 5, so the fraction is reduced.
  - `k` is bounded by about 11,000, because `lead` lies in [-10000, 10000]. The strip loop
    is bounded by n's at most 1,000 digits.
  - `check_range`'s fast path is sound: |r| < 2^(log2+1) and > 2^(log2−1), and
    log2(10^10000) ≈ 33219.28. Values near a bound get an exact comparison.
- **N8:** case 7 (`PMT(5%, 1000000, 100)`) is now re-run for 10 s. Its RSS stays at about
  11 MB, so the re-run is safe.

### Status

| Finding | Status | Evidence |
|---------|--------|----------|
| B1 | **Partially resolved — still a blocker** | Bare literals are fixed: 20,000 × `1e10000` takes 1.26 s on release (was 26.9 s) and `1e-10000` 0.90 s (was 40 s). The same gcd-over-the-value cost remains whenever `%`, `‰` or a dimensionless unit scales a literal, because `parse_number`'s `v /= int(100)` and `reg.normalize`'s `v *= factor` are full `Ratio` operations. Release, 20,000 lines each (about 300 KB): `1e9999%` 24.3 s, `1e-9998%` 24.6 s, `3e9999‰` 24.3 s, `1e10000 bp` 24.6 s, `7e-9990 bp` 24.2 s. A table with a `r: %` column and 20,000 cells `1e9999` takes 24.2 s; 20,000 cells `1e9999%` 24.2 s. On debug, 3,000 lines of `1e9999%` (45 KB) take **113 s**, against the 10 s budget the author's own `max_range_literals_build_fast` sets for 3,000 lines. `sample` again shows `Integer::gcd` → `biguint_shr2`. |
| B2 | Resolved | `x=1e999999`, `t[1].price=1e999999`, `x=2 * 1e999999`, `t[1].n=1e-10000%`, a computed cell `t[1].b=1e999999 --force`, and `t[1].a= =1e999999` all give `error[limit]`, exit 2, file byte-identical, with and without `--write`. `--json` prints `{"errors":[{"code":"limit",…}],"ok":false}` with exit 2. A formula cell that doesn't parse (`1 +`) gives exit 2 with nothing written. SPEC §14.1 and §12.1 match. |
| B3 | Resolved | `rust-toolchain.toml` pins 1.100.1; gates pass from a clean archive. CI installs the pinned toolchain (`rustup toolchain install` with no argument reads the file), the perf job adds the target to it, and fuzz uses `cargo +nightly` throughout. |
| S1 | Resolved | Every command's crash (stderr markers, or an exit code outside 0–3 that wasn't a timeout) fails its case, including commands whose exit code a case doesn't check (e.g. case 38's `calc`). The exit-2 cases also need `error` on stderr. Verified by the injected panic above. See new nit R2. |
| S2 | Resolved | The prose paragraph's second line starts with `rate EUR = 1.05 USD`. The case fails today on that line, as the author reports. |
| S3 | Resolved | `1e-10000%`, `-1e-10000%`, `1e-10000 bp`, `1e-9998‰`, `2e-10000%`, `100e-10002%`, `1e10000 km/m` → `limit`; `1e-9998%`, `1e-9997‰` evaluate. See new nit R1. |
| S4 | Resolved (recorded) | Owner M1b, in `plans/prototype-audit.md`, with the numbers; `scripts/perf.py` measures the case. |
| N1 | Rejected, with a reason — accepted | Deviation 9 explains it from §9.3's order and §4.4. Quoting stores text. |
| N2 | Resolved | SPEC §8.1: literals are exact as written. A CLI test pins `1e5000` exact and `1e5000 + 0` inexact. |
| N3 | Resolved | §12.1 distinguishes static, runtime and usage errors; §4.4 says leading zeros count and bounds are included. `IFERROR(VALUE("1e999999"), 0)` → `0` is tested. |
| N4 | Resolved | `timeout-minutes` 30/30/45; `cancel-in-progress` only on `pull_request`. |
| N5 | Resolved | The loop collects failures and exits 1 after running every target; `cargo fuzz list` failing exits 1. |
| N6 | Resolved | `fuzz/KNOWN.md` has the "Why it needs that milestone" column. |
| N7 | Resolved | Design §1.7 snippet uses `\|`. |
| N8 | Resolved | A pending case that timed out at 2 s is re-run with 10 s; a pass is reported as "now passes (within the 10 s no-hang limit, not within 2 s)". This costs about 10 s of test time while case 7 hangs. |

### New findings

#### B1-r — blocker: the B1 cost remains on literals scaled by `%`, `‰` or a dimensionless unit
- **Where:** `src/parser.rs` `parse_number` (`v /= int(if per_mille { 1000 } else { 100 })`);
  `src/units.rs:441` and `:448` (`normalize`: `v *= d.factor.pow(e)`, `v *= self.factor(..)`);
  `src/doc.rs` `apply_spec` (`n.v /= int(100)` for `%` columns, then `reg.normalize`)
- **Scenario:** see the B1 row above. A 45 KB file of 3,000 `vN = 1e9999%` lines takes
  113 s for `check` on debug. 20,000 such lines (300 KB) take 24 s on release, the same
  order as the original B1.
- **Fix:**
  - Fold `%` and `‰` into the decimal exponent before building: `scale10(n, k - 2)` or
    `k - 3`. This needs `parse_decimal` to take the extra scale, or a variant that does.
  - For dimensionless unit factors (`bp` is 10^-4) and `%` columns, use the same gcd-free
    path when the factor is a power of ten. Otherwise reduce against the small factor with
    one Euclid step (`huge % small`) before any binary gcd, or multiply with
    `Ratio::new_raw` after cancelling against the small factor only.
  - Add `1e9999%`, `1e-9998‰` and `7e-9990 bp` lines and a `%`-column table to
    `max_range_literals_build_fast`.

#### R1 — nit: a written number out of range is refused even when scaling brings it back in range
- **Where:** `src/num.rs` `parse_decimal` (range check before scaling) together with the new
  SPEC §4.4 wording
- **Scenario:** `vinex eval "1e10002%"` → `error[limit]: … (beyond 10^10000)`, but its value
  is exactly 10^10000. SPEC §4.4 now says the magnitude must be within range "after `%`,
  `‰` or a dimensionless unit has scaled it", and the bounds are included. Likewise
  `1e10003‰`, and `1e10001 bp` (= 10^9997).
- **Fix:** say in §4.4 that both the written number and the scaled value must be in range
  (the simplest reading of today's code), or check only after scaling.

#### R2 — nit: the crash detector also matches a bare "stack overflow" in stderr
- **Where:** `tests/safety.rs` `Out::crashed`
- **Scenario:** a case whose file has an error on a line containing that text, e.g.
  `x = "stack overflow" * 2`. vinex echoes the source line in its error snippet, so
  stderr contains `stack overflow` and the case is reported as "crashed", though vinex
  behaved correctly. No current case does this.
- **Why the marker isn't needed:** Rust's runtime message is
  `thread '…' has overflowed its stack`, already matched. On Windows, a stack overflow
  prints nothing and exits `0xC00000FD`, which the exit-code rule already catches.
- **Fix:** drop the bare `"stack overflow"` marker. Optionally match `panicked at` only at
  the start of a `thread '` line.

### Verdict

**CHANGES REQUESTED.** One blocker remains: B1-r, the B1 cost on `%`, `‰` and
dimensionless-unit literals. Everything else is resolved or accepted. R1 and R2 are nits.
After B1-r is fixed, re-review only that change: re-run the timings above, the randomised
reduction check, and the scaled-literal boundaries.

### Resolution (re-review)

Fixes in 1710450..b6c10e6. Gates re-run from a clean `git archive` of b6c10e6 with the pinned
1.100.1 toolchain (see the author's report for the output).

| Finding | Resolution |
|---------|------------|
| B1-r | Fixed in 1710450. The parser reads the digits without building them (`parse_decimal_parts`), folds `%`/`‰` into the decimal exponent and passes the dimensionless-unit factor (from `normalize(1, unit)`) to `Decimal::build`, which bounds the final magnitude before building and multiplies by the factor with `mul_reduced` (cross-cancellation starting with one Euclid step, `new_raw`). `Registry::normalize` and `%` columns (`apply_spec`) use `mul_reduced` too. New test `scaled_max_range_literals_build_fast` (500 each of `1e9999%`, `1e-9997‰`, `7e-9990 bp`, plus 500 `%`-column cells `1e9999`, within 10 s on debug) timed out at 10 s before and passes in about 1.5 s; `mul_reduced_matches_ratio_multiplication` checks value and reduced parts against `Ratio`'s `*` (seen failing with a broken cancellation). Release, 20,000 lines: `1e9999%` 1.23 s (was 24.3), `1e10000 bp` 1.05 s (24.6), `1e-9998%` 0.90 s (24.6), `3e9999‰` 0.87 s (24.3), `7e-9990 bp` 0.99 s (24.2), `%` column of `1e9999` 1.00 s (24.2); plain `1e10000` 0.87 s, `1e-10000` 0.90 s. A `%` column now also re-checks the scaled cell's range (`1e-9999` in a `%` column → `!limit`; test `a_percent_column_can_scale_a_cell_out_of_range`, seen failing without the check). Boundaries re-checked: `1e-10000%`, `-1e-10000%`, `1e-10000 bp`, `1e-9998‰`, `2e-10000%`, `100e-10002%`, `1e10000 km/m`, `1.1e10002%`, `1e999999%` → `limit`; `1e-9998%`, `1e-9997‰`, `1e10000 bp`, `7e-9990 bp` evaluate. |
| R1 | Final value only (1710450): `1e10002%`, `1e10003‰` and `1e10001 bp` evaluate (test `only_the_scaled_value_has_to_be_in_range`, seen failing first). SPEC §4.4 says only the scaled value counts, with `1e10002%` as the example (aaf137e). |
| R2 | Fixed in b6c10e6: the bare "stack overflow" marker is gone, and only the runtime's own `thread '…'` lines reporting a panic or stack overflow count (with or without the thread id that recent Rust prints), besides exit codes outside 0–3. Test `an_error_quoting_crash_words_is_not_a_crash`. The injected panic in `set --rate` is still reported as "case 32b fails: … crashed". |

## Re-review 2 (2026-12-08)

- **Reviewer:** the same adversarial reviewer agent (not the author)
- **Commits:** 1710450, aaf137e, b6c10e6 (diff `fadab5e..6b495b7`)

### What was run

All on a clean `git archive 6b495b7`, toolchain 1.100.1:

- **Gates:** `cargo test` (lib 21, cli 21, safety 2), `clippy --all-targets -D warnings`,
  `fmt --check` and `calc --check SPEC.md` are all clean.
- **B1-r timings:** the earlier 20,000-line files on release, plus a `| r: bp |` column.
- **Scaled-literal boundaries:** checked with `eval`.
- **`mul_reduced` correctness:** a scratch crate linking the library compared
  `mul_reduced(x, y)` with `num-rational`'s `x * y` on 20,000 random pairs, comparing
  numerator and denominator, so reduction is checked too. The pairs cover zero,
  negatives, 0–300 × 64-bit words, factors 2/4/5/10/100/1000/3/7/2^20 for 2-and-5
  structure, and powers of ten up to 10^3000 as denominators. Result: 0 mismatches.
- **Literals end to end:** the randomised literal check (new seed: 250 literals with
  `%`/`‰`/`bp` suffixes against Python `Fraction`, exact value and reduced) gave
  0 mismatches.
- **R2:** re-injected `panic!` into `--rate`. The test reports "case 32b fails: … crashed:
  exit Some(2)", so detection still works with the line-anchored markers. The real panic
  line format (`thread '<unnamed>' (id) panicked at …`) starts with `thread '` as the
  check expects.
- **Reasoning checked by reading:**
  - `Decimal::build`'s pre-check: the value lies in [10^lo, 10^(lo+2)) with
    lo = lead + shift + ⌊log10 factor⌋. So `lo > 10000` and `lo + 2 ≤ -10000` are sound
    early refusals; everything else is built and then checked exactly.
  - Saturating `lead` and `k` can't be pulled back into range by a factor.
  - `gcd_by_remainder` is sign-safe, and the zero operands give `0/1`.

### Status

| Finding | Status | Evidence |
|---------|--------|----------|
| B1-r | **Resolved** | Release, 20,000 lines each: `1e9999%` 0.86 s (was 24.3 s), `1e-9998%` 0.90 s (was 24.6 s), `3e9999‰` 0.86 s (was 24.3 s), `1e10000 bp` 1.05 s (was 24.6 s), `7e-9990 bp` 0.99 s (was 24.2 s). A `%` column with 20,000 cells `1e9999` takes 1.02 s (was 24.2 s); cells `1e9999%` 0.84 s; a `bp` column with 20,000 cells `7e-9990` 0.96 s. Bare `1e10000` 1.20 s and `1e-10000` 0.90 s are unchanged. Debug, 3,000 lines of `1e9999%`: **2.49 s** (was 113 s). `scaled_max_range_literals_build_fast` pins it. |
| R1 | **Resolved for expressions; see R1-b for `%` columns** | `1e10002%`, `1e10003‰`, `1e10001 bp`, `-1e10002%` evaluate (value ≤ 10^10000). `1.1e10002%`, `1e10004‰`, `1e-9998‰`, `1e-10000%`, `1e-9997 bp`, `1e999999%`, `1e9999999999999999999999%` → `limit`. `0e999999%` → `0%`. SPEC §4.4 now says only the scaled value counts. |
| R2 | Resolved | `crashed()` matches only `thread '…'` lines containing ` panicked at ` or ` has overflowed its stack`, plus non-0–3 exits. The unit test covers an echoed `"stack overflow"` source line, both panic line formats, the overflow line, a timeout-less `None` exit and a Windows exception status. |

### New findings

#### R1-b — nit: a `%` (or dimensionless-unit) column refuses a cell whose value is in range
- **Where:** `src/doc.rs` `apply_spec`. The cell is parsed by `parse_data_literal`, which
  builds and range-checks the written number before the column scales it.
- **Scenario:** a table `| r: % | b: bp |` with the row `| 1e10002 | 1e10004 |`. Both
  `t[1].r` and `t[1].b` are `!limit`, but their values are 10^10000 and 10^10000.
  SPEC §4.4 (aaf137e) says: "Only the value counts, after `%`, `‰`, a dimensionless unit
  **or a `%` column** has scaled the written number". The same text written as an
  expression (`1e10002%`) or through `VALUE("1e10002%")` is accepted.
- **Fix:** an edge of an edge, so the SPEC route is fine. Either drop "or a `%` column"
  from §4.4 (a column's scaling then only adds the check that already exists, e.g.
  `| r: % |` with `1e-9999` → `!limit`, which is tested), or let `apply_spec` scale the
  unbuilt `Decimal`.

#### Observation (not a phase 1 finding)
`vinex eval "1 bp^20000"` takes 2.0 s on debug before reporting `limit`, because
`normalize` computes `factor.pow(20000)` and then `floor_log10` of it. Unit exponents
beyond ±100 are phase 2's (case 13, design §1.1), so this is recorded only so phase 2
checks the exponent before raising the factor.

### Verdict

**APPROVE.** No blockers or should-fix items remain. R1-b is a nit: SPEC wording versus
an edge case in `%` columns. The author may fix it or reject it with a reason.

### Resolution (re-review 2)

- R1-b: SPEC §4.4 now says the value rule applies to expressions; in a data cell the written
  number must be in range too (so `1e10002` in a `%` column stays `limit`), matching the code.
- `1 bp^20000` (2 s on debug before `limit`): moved to phase 2's plan, which owns unit exponents.

Phase 1 approved.

