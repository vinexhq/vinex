# Phase 1: CI and numbers that can't hang

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Milestone M1a ("Safe files and no crashes", design: `plans/m1a-safe-files.md`,
signed off) makes vinex safe on any input. This phase is the thinnest end-to-end slice: CI on
three OSes, the milestone's full acceptance test with a `PENDING` list, and the first fix —
number literals that used to hang the parser.

Read before starting: `CLAUDE.md`, `.claude/rules/tdd.md`, `.claude/rules/workflow.md`,
`.claude/rules/policies.md`. Strict TDD: one failing test, minimal code, gates green
(`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`).
Commit as the repository's configured git identity, message format
`<type>(<scope>): <description>`, body ending with
`Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push; don't open PRs.

## Tasks

### Task 1: CI workflow and line endings
**Files:**
- `.github/workflows/ci.yml` (new)
- `.gitattributes` (new)

**What to implement:** a workflow on `pull_request` and `push` to `main` with:
- `gates`: matrix `ubuntu-latest`, `macos-latest`, `windows-latest`; stable toolchain with
  clippy and rustfmt; runs `cargo test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --all -- --check`. Cache cargo with `Swatinem/rust-cache`.
- `fuzz`: `ubuntu-latest`, nightly toolchain, `cargo install cargo-fuzz`, runs each target in
  `fuzz/` for 120 s with `-timeout=10 -rss_limit_mb=2048 -max_len=4096`; corpora cached with
  `actions/cache`; on failure uploads `fuzz/artifacts/` with `actions/upload-artifact`.
- `perf`: matrix of `x86_64-unknown-linux-musl` on ubuntu, `aarch64-apple-darwin` on
  `macos-latest`, `x86_64-pc-windows-msvc` on windows; builds `--release --target …`; runs
  `scripts/perf.py` (Task 4) against the built binary; **report-only**: the job never fails
  because of timings; timings go to the job summary (`$GITHUB_STEP_SUMMARY`).
- Pin every third-party action by full commit SHA with a comment naming the version.

`.gitattributes`: `* text=auto eol=lf`.

**Acceptance criteria:**
- [ ] `actionlint` (if available locally) or a careful read finds no syntax errors
- [ ] all actions pinned by SHA
- [ ] the gates job runs the three commands on all three OSes

### Task 2: the M1a acceptance test with a PENDING list
**Files:**
- `tests/safety.rs` (new)

**What to implement:** an end-to-end test driving the real binary
(`env!("CARGO_BIN_EXE_vinex")`) with **every** case from `plans/m1a-safe-files.md` §6
(cases 1–40 including 7b, 11b, 16b, 28b, 28c, 28d, 32b). Structure:
- a table of cases, each with an id, a closure that runs it and returns `Ok(())` when the
  expected outcome holds, and a flag `unsafe_while_pending` (true for cases 1, 3, 6 and 18);
- a `PENDING` list of case ids not yet delivered;
- one `#[test]` that runs every non-pending case and asserts it passes, and runs every
  pending case that isn't `unsafe_while_pending` with a 2 s timeout and asserts it **still
  fails** (a pending case that passes fails the test with "case N now passes — remove it from
  PENDING");
- helpers: a temp directory per case (unique per process and case), a runner with a timeout
  (spawn, poll `try_wait`, kill after the limit) returning exit code, stdout, stderr and
  whether it timed out. "No hang" means within 10 s.
- Unix-only cases (`chmod`, symlinks to `/dev/zero`, hard links where noted) use
  `#[cfg(unix)]` inside the case; Windows-specific behaviour as described in §6.
- Exact expected outputs come from §6 and the surface sections §1.1–§1.9 of the design.

At the end of this phase only case 1 is delivered; everything else is in `PENDING`.

**Acceptance criteria:**
- [ ] `cargo test --test safety` passes with `PENDING` = every case except 1
- [ ] temporarily removing a delivered case's fix makes the test fail (checked once, by hand)
- [ ] no `#[ignore]`

### Task 3: number literal range and digit limit
**Files:**
- `src/num.rs` (modified)
- `src/parser.rs` (modified)
- `SPEC.md` (modified: §4.4, §12.1)

**What to implement:** SPEC changes first, then code, test-first.
- A number literal has at most 1,000 digits (exponent digits not counted). More → `limit`.
- Its magnitude must be within 10⁻¹⁰⁰⁰⁰ … 10¹⁰⁰⁰⁰ (zero allowed). Outside → `limit`.
- Both checks happen **before** building the value: compute the decimal exponent of the
  leading digit from the digit count and the written exponent using checked/saturating
  `i64` arithmetic (an exponent like `-9223372036854775808` must not overflow or panic;
  parse the exponent as a big integer or saturate).
- `parse_decimal` returns a `Result` with a reason (`TooManyDigits`, `OutOfRange`,
  `Invalid`) instead of `Option`; every caller (parser, data cells in `src/doc.rs` via
  `parse_data_literal`, `VALUE` in `src/functions.rs`, CLI values) maps `TooManyDigits` and
  `OutOfRange` to a `limit` error. Keep the number of files ≤ 5: if `doc.rs`/`functions.rs`
  only need the signature change, they count — split into a Task 3b if needed.
- `ParseError.code` `"limit"` with messages like
  `number is out of range (beyond 10^10000)` / `(below 10^-10000)` /
  `number has more than 1,000 digits`, span = the literal.
- SPEC §12.1: `limit` can be static (literals) as well as runtime.

**Acceptance criteria:**
- [ ] `vinex eval "1e999999"` → exit 1, `error[limit]`, within 10 s (case 1)
- [ ] `vinex eval "1.5e-9223372036854775808"` → exit 1, `error[limit]`, no panic (unit test now; case 2 is delivered in phase 2 with `10^4294967296`)
- [ ] `vinex eval "1e9999"` and `"1e-9999"` still evaluate
- [ ] a 1,001-digit literal → `error[limit]`; a 1,000-digit literal evaluates
- [ ] `cargo run -q -- calc --check SPEC.md` passes

### Task 4: fuzzing and performance scaffolding
**Files:**
- `fuzz/Cargo.toml` (new)
- `fuzz/fuzz_targets/lexer.rs` (new)
- `fuzz/KNOWN.md` (new)
- `scripts/perf.py` (new)

**What to implement:**
- A `cargo fuzz` crate (`fuzz/`, not a workspace member of the main crate's build, with
  `[workspace] members = ["."]` so it builds standalone) depending on `libfuzzer-sys` and the
  `vinex` library by path. Target `lexer`: feeds arbitrary UTF-8 (`std::str::from_utf8`,
  skip invalid) to `vinex::lexer::lex`. Every target runs its work on a spawned thread with a
  1 GB stack (same as the CLI) and joins it, re-raising the panic with
  `std::panic::resume_unwind` so crashes are reported.
- `fuzz/KNOWN.md`: a table (finding, cause, input, owner milestone, skip predicate) — empty.
- `scripts/perf.py <path-to-vinex>`: generates the roadmap §3 cases that exist in M1a into a
  temp dir — 100,000-row table with a `prev()` running balance plus per-row share of total,
  1,000,000-row `prev()` running balance, 100,000-cell grid chain `B{n} = B{n-1} + 1`, a 10 MB
  file of 100,000 value declarations — runs `vinex check` on each with a 120 s timeout,
  records seconds, or "timeout", or "abort (exit code N)", and prints a Markdown table.
  Exits 0 regardless. Standard library only.

**Acceptance criteria:**
- [ ] `cargo +nightly fuzz run lexer -- -max_total_time=30` runs locally without findings (if
      nightly/cargo-fuzz are installed; otherwise say so in the phase report)
- [ ] `python3 scripts/perf.py target/release/vinex` prints the table (locally)
- [ ] the main crate's `cargo test` / clippy / fmt are unaffected by `fuzz/`

### Task 5: POCs and results
**Files:**
- `plans/m1a-safe-files.md` (modified: §5 POC results)

**What to implement:** record what was learned:
- **Fuzzing in CI:** whether the fuzz job design works (from a local run; CI itself runs once
  the branch is pushed by the human-approved PR — note that).
- **musl allocator:** if a musl target and `cross`/`musl-gcc` are available locally, time the
  perf cases with the default allocator and with `mimalloc` and recommend; otherwise record
  "measured in CI on the first push: compare the `perf` job's musl timings with a
  `mimalloc` build" and add a second musl matrix entry built with a `mimalloc` feature flag
  (feature `mimalloc`, optional dependency) so CI produces both numbers. Don't make
  `mimalloc` a default dependency in this phase.

**Acceptance criteria:**
- [ ] §5 of the design records both POCs with what was tried and what was learned
- [ ] any new dependency is optional and justified in the commit message
