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
- [x] `actionlint` (if available locally) or a careful read finds no syntax errors
- [x] all actions pinned by SHA
- [x] the gates job runs the three commands on all three OSes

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
- [x] `cargo test --test safety` passes with `PENDING` = every case except 1 (and the nine
      cases that already pass; see Deviations 1)
- [x] temporarily removing a delivered case's fix makes the test fail (checked once, by hand)
- [x] no `#[ignore]`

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
- [x] `vinex eval "1e999999"` → exit 1, `error[limit]`, within 10 s (case 1)
- [x] `vinex eval "1.5e-9223372036854775808"` → exit 1, `error[limit]`, no panic (unit test now; case 2 is delivered in phase 2 with `10^4294967296`)
- [x] `vinex eval "1e9999"` and `"1e-9999"` still evaluate
- [x] a 1,001-digit literal → `error[limit]`; a 1,000-digit literal evaluates
- [x] `cargo run -q -- calc --check SPEC.md` passes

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
- [x] `cargo +nightly fuzz run lexer -- -max_total_time=30` runs locally without findings (if
      nightly/cargo-fuzz are installed; otherwise say so in the phase report)
- [x] `python3 scripts/perf.py target/release/vinex` prints the table (locally)
- [x] the main crate's `cargo test` / clippy / fmt are unaffected by `fuzz/`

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
- [x] §5 of the design records both POCs with what was tried and what was learned
- [x] any new dependency is optional and justified in the commit message

## Deviations

Recorded during implementation (none changes user-visible behaviour the design specifies).

1. **Cases that already pass are delivered, not pending.** The PENDING rule requires every
   pending case to still fail, but cases 4, 5, 11b, 19, 23, 24, 25, 28d and 32b already pass
   with the prototype. They are guarded as delivered from Task 2 on, so at the end of this
   phase `PENDING` holds every case except 1 and those nine (Task 2's first criterion is met
   in that adjusted form).
2. **Case fixtures sharpened where the §6 wording passes by accident today:** case 35 uses
   audit A8's scenario 1 (a bare ```` ``` ```` line before ```` ```vinex ```` inside the
   four-backtick block) and case 36 starts a prose line with ```` ```vinex``` ```` (A8
   scenario 2). Case 27's header writes the string's pipe as `\|` (`s = k & "\n\|x"`): the
   §1.7 snippet's raw `|` would split the header cell; the value is the same either way.
   The design's §1.7 snippet now uses `\|` too (review N7).
3. **Loose spots left for the owning phase to pin:** case 39 accepts the parse error on the
   first block's last content line (2) or its closing fence (3) — §1.9 says "the block's
   last line"; case 32 checks that the vinex block's line starts with `rate EUR = 1.1 USD`
   (the exact rewritten form isn't specified).
4. **Case closures return `Result<Done, String>`** (`Done::Passed`, and on Windows
   `Done::NotApplicable` for Unix-only cases) instead of `Result<(), String>`, so a case that
   doesn't apply on a platform is neither "passing" nor "still failing" there.
   `VINEX_SAFETY_VERBOSE=1` prints why each pending case fails. After review: a crash in
   any command (panic, stack overflow, or an exit code other than 0–3) fails every case
   (S1), and a pending case that fails only by timing out at 2 s is re-run with the 10 s
   limit, so a fixed-but-slow case reports "now passes" (N8). While case 7 hangs, that
   re-run makes `cargo test --test safety` take about 12 s.
5. **Task splits for the 5-file budget:** Task 3 is three commits (num/parser/SPEC/tests;
   `doc.rs` + `functions.rs`; `main.rs` + `ops.rs`), Task 4 two (fuzz crate, perf script).
   The fuzz crate also commits `fuzz/Cargo.lock` and `fuzz/.gitignore`.
6. **Literal limits, choices made:** the range is inclusive (`1e10000` and `1e-10000` are
   valid; `1.0000000001e10000` isn't), and only the value after `%`, `‰`, a dimensionless
   unit or a `%` column counts (`1e10002%` is valid, `1e-10000%` isn't; re-review R1). Leading zeros count towards the 1,000 digits;
   `_` and `,` don't. A data cell is a `limit` error only when it would be a literal but for
   the number's size (`pay 1e999999 now` stays text). Column specs now pass error values
   through instead of turning them into `type` errors. Excel-mode text coercion passes the
   `limit` error through. On the command line, `set` refuses a value beyond the limits with
   `error[limit]`, exit 2 and nothing written — for an input, a data cell, a formula cell
   and `--rate` alike (design §1.8; SPEC §14.1). *(Revised after review B2: the first
   version let `set name=1e999999` evaluate to `!limit` and write it, which the design
   doesn't allow.)* A formula cell that doesn't parse is refused the same way.
7. **CI:** toolchains are installed with `rustup` in `run` steps rather than a third-party
   toolchain action (fewer actions to pin). The perf job installs `musl-tools` for the musl
   builds and has a second musl entry built with `--features mimalloc` (Task 5).
8. **Task 5 touches more files than listed:** the `mimalloc` feature needs `Cargo.toml`,
   `Cargo.lock` and `src/main.rs` (`#[global_allocator]` behind the feature).
9. **A `text` column doesn't shield a huge number (review N1, kept):** SPEC §9.3 parses a
   cell as a number before text and §4.4 applies the limits to data cells, so
   `| sku: text |` with `1e999999` is `!limit`; quote it (`"1e999999"`) to store text.
10. **Perf expectations:** locally (macOS arm64 release) the 1,000,000-row `prev()` chain
   finished (5.8 s) instead of aborting; the design expected an abort until M1b. The CI
   numbers per OS are what count.
