# Phase 2: Every Unix target, mimalloc on musl, perf on the shipped archives

## Context

Milestone M4, "Installable alpha" (roadmap `plans/roadmap-0.1.md`), makes vinex
installable with one command on six targets from a GitHub Release. The signed-off design
is `plans/m4-installable-alpha.md` (2026-12-11). Phase 1 delivered, on
`feat/installable-alpha`, with a draft pull request open:
- `x86_64-unknown-linux-musl` built by cargo-dist 0.34.0;
- the sh installer;
- `.github/workflows/release.yml` (`build`, `global`, `install-check`);
- the reusable `.github/workflows/install-check.yml`;
- `scripts/install-check.sh` (cases 1–9, `pending` mode, `--self-test`).

The five other targets are `PENDING`.

Phase 2 adds the other three Unix targets, and ships Linux with `mimalloc`. It moves the
performance check onto the archives the release builds, and proves the installer in two
minimal containers (Debian slim with `curl` only, Alpine with busybox only).

**Depends on:** phase 1 (and its review resolved).

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD, one test or script case at a time,
  each seen failing before it passes.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, configured
  identity, trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never bare
  `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`. It
  is a script with `set -euo pipefail`, output to a log file, with the steps chained by
  `&&`:

  ```bash
  cargo nextest run && cargo clippy --all-targets -- -D warnings \
    && cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings
  ```

  Check the phase with `git rebase --exec '<gate>' <phase base>` before review.
- CI owns the workflow cases. Push, then read each run (`gh run view <id>`), and record
  the run URL and per-job results in the Handover.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release, or hold a publishing credential.
- `release.yml` rules stay as in phase 1:
  - `permissions: {}` at the top, and `contents: read` per job;
  - no secrets, and no `secrets: inherit`;
  - `persist-credentials: false`;
  - actions pinned by SHA;
  - 7-day retention on PR artifacts;
  - dist downloaded and checked against `.github/dist-sha256.txt`.
- **Performance rule** (`policies.md`): the perf ceilings are roadmap §3's, measured on
  the shipped release artifacts.

## Reference material (inline)

### Targets and runners

| Target | Runner | dist asset to download on that runner |
|--------|--------|---------------------------------------|
| `x86_64-unknown-linux-musl` (phase 1) | `ubuntu-22.04` | `cargo-dist-x86_64-unknown-linux-gnu.tar.xz` |
| `aarch64-unknown-linux-musl` | `ubuntu-22.04-arm` (+ `apt-get install musl-tools`) | `cargo-dist-aarch64-unknown-linux-gnu.tar.xz` |
| `aarch64-apple-darwin` | `macos-15` | `cargo-dist-aarch64-apple-darwin.tar.xz` |
| `x86_64-apple-darwin` | `macos-15-intel` | `cargo-dist-x86_64-apple-darwin.tar.xz` |

After this phase, `PENDING` = the two Windows targets.

### The allocator today

`src/main.rs`:

```rust
// Memory in use is counted for --max-memory (§14.6). musl's allocator is
// slow under heavy allocation; the `mimalloc` feature lets CI measure the
// alternative (M1a allocator POC).
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<mimalloc::MiMalloc> =
    vinex::limits::Counting(mimalloc::MiMalloc);
#[cfg(not(feature = "mimalloc"))]
#[global_allocator]
static GLOBAL: vinex::limits::Counting<std::alloc::System> =
    vinex::limits::Counting(std::alloc::System);
```

`Cargo.toml` has `mimalloc = { version = "0.1.52", optional = true }` and the feature
`mimalloc = ["dep:mimalloc"]`. In the M1a POC, mimalloc was about 25% faster on the
allocation-heavy cases on musl. M1b's sign-off said "musl ships with `mimalloc`, to be
confirmed in M4".

### Perf today (`ci.yml` job `perf`)

`ci.yml` builds `cargo build --release --target <t>` on four matrix entries:
- musl without mimalloc (report-only);
- musl with mimalloc;
- `aarch64-apple-darwin` on `macos-latest`;
- `x86_64-pc-windows-msvc` on `windows-latest`.

It then runs `scripts/perf.py <binary> [--enforce <target>]`, and appends the table to
`$GITHUB_STEP_SUMMARY`. `scripts/perf.py` usage: `python3 scripts/perf.py
<path-to-vinex> [--enforce TARGET]`. With `--enforce`, it exits 1 unless every case is
correct, within roadmap §3's ceiling, and within 3x TARGET's recorded baseline. It also
prints the measured times, to record as baselines.

### E2E cases added in this phase

`scripts/install-check.sh` must stay POSIX `sh` and run under busybox: no `bash`, no
GNU-only flags (`find -printf`, `sed -i`, `readlink -f`).

| # | Where | Input | Expected |
|---|-------|-------|----------|
| 11 | `macos-15`, `macos-15-intel`, `ubuntu-22.04-arm` | `install-check.sh run`, cases 1–9 (case 9 with that runner's triple in the message) | as cases 1–9; each leaves `PENDING` |
| 12 | `ubuntu-22.04`, `docker run --network host debian:bookworm-slim`, with only `curl` and `ca-certificates` installed (`apt-get install -y --no-install-recommends curl ca-certificates`) | cases 1–2 inside the container (`install-check.sh run --cases 1,2`). Control: on the host, `tar cJf ctl.tar.xz <a file>`; in a fresh container of the same image, `tar xf ctl.tar.xz` | as cases 1–2. The control's exit status and stderr are recorded in the Handover. They settle design D5's premise: `.tar.xz` needs `xz`, which the slim image may lack |
| 13 | `ubuntu-22.04` and `ubuntu-22.04-arm`, `docker run --network host alpine:3` with nothing added | `wget -O vinex-installer.sh <base-url>/vinex-installer.sh && sh vinex-installer.sh` (`VINEX_DOWNLOAD_URL` set), then case 2 with `sh -lc` instead of `bash -lc` | installs the `*-unknown-linux-musl-static` archive; prints `vinex <version>` and `2` |
| 14 | both Linux runners, on the host | `file <HOME>/.local/bin/vinex` after case 1 | contains `statically linked` or `static-pie linked` |

macOS keeps `sha256sum` in `/sbin`. If the runner's `PATH` lacks it, case 7's checksum
check is skipped and the case fails. Keep `/sbin` on `PATH` for the cases, and record
the runner's `command -v sha256sum`.

## Tasks

### Task 1: mimalloc on musl, chosen by target

**Files:**
- `Cargo.toml` (modified)
- `Cargo.lock` (modified)
- `src/main.rs` (modified)
- `.github/workflows/ci.yml` (modified)

**What to implement:**
- Move `mimalloc` to `[target.'cfg(target_env = "musl")'.dependencies]`, no longer
  optional, and delete the `mimalloc` feature.
- Choose the allocator with `#[cfg(target_env = "musl")]` /
  `#[cfg(not(target_env = "musl"))]`, keeping the `Counting` wrapper. Update the comment.
- In `ci.yml`'s perf matrix:
  - delete the report-only musl entry and the `features` column;
  - the musl entry now builds without `--features` and is enforced.

There is no observable behaviour to test in Rust; the allocator's effect is measured.
The evidence is the musl perf run.

**Acceptance criteria:**
- [x] `cargo tree --target x86_64-unknown-linux-musl -i mimalloc` lists it, and
      `cargo tree --target aarch64-apple-darwin -i mimalloc` reports no match.
- [x] `grep -n 'mimalloc' Cargo.toml` shows only the target dependency.
- [x] CI `perf (x86_64-unknown-linux-musl)` green with `--enforce`; times in the Handover
      next to the last report-only run's.
- [x] The gate passes.

### Task 2: The three Unix targets

**Files:**
- `dist-workspace.toml` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
- Add `aarch64-unknown-linux-musl`, `aarch64-apple-darwin` and `x86_64-apple-darwin` to
  `targets`.
- In `release.yml`, add them to the `build` matrix, with their runners and dist assets
  from the table above.
- In the `install-check` matrix, set `pending: false` for the three runners.
- Run the local host-target check first: `dist build` in a scratch clone, plus
  `install-check.sh run` against a local server.

**Acceptance criteria:**
- [x] The PR run: four `build` jobs green; `install-check` on `macos-15`, `macos-15-intel`
      and `ubuntu-22.04-arm` prints `ok 1` … `ok 9` (case 11); the two Windows rows still
      pass as pending.
- [x] The artifact `dist` holds the four archives, their `.sha256` files and an installer
      whose embedded checksums cover all four
      (`grep -c 'sha256' vinex-installer.sh` is non-zero, and case 7 fails as expected
      on every runner).
- [x] The gate passes.

### Task 3: Perf on the shipped archives

**Files:**
- `.github/workflows/release.yml` (modified)
- `.github/workflows/ci.yml` (modified)
- `scripts/perf.py` (modified)

**What to implement:**
- A `perf` job in `release.yml`, `needs: build`, matrix:
  - `ubuntu-latest` running `x86_64-unknown-linux-musl`;
  - `macos-15` running `aarch64-apple-darwin`.

  (Windows `x86_64-pc-windows-msvc` on `windows-latest` comes in phase 3.)
- Each entry:
  1. downloads that target's `local-<target>` artifact;
  2. extracts the archive into a scratch directory;
  3. runs `scripts/perf.py <extracted>/vinex-<target>/vinex --enforce <target>`, piping
     the table to `$GITHUB_STEP_SUMMARY` with `set -o pipefail`.
- Delete `ci.yml`'s `perf` job.
- Re-record the two targets' baselines in `scripts/perf.py` from this job's printed
  times. Thin LTO and the dist profile change them.

**Acceptance criteria:**
- [x] `ci.yml` has no `perf` job. `release.yml`'s `perf` jobs read the binary from the
      archive: the step log shows the extracted path.
- [x] Both perf jobs green with `--enforce`, after the baselines are re-recorded. The old
      and new baselines are in the Handover.
- [x] One deliberately red run: a temporary commit lowers one ceiling below the measured
      time, and the job fails. It is reverted in the next commit.
- [x] The gate passes.

### Task 4: Minimal containers (cases 12–14)

**Files:**
- `scripts/install-check.sh` (modified)
- `.github/workflows/install-check.yml` (modified)
- `.github/workflows/release.yml` (modified)

**What to implement:**
- `install-check.sh run` gains `--cases <list>` and `--shell sh|bash` (for case 2).
- `install-check.yml` gains a `container` input. When it is set, the job:
  1. starts the server on the host;
  2. runs the script inside `docker run --rm --network host -v <repo>:/w -v <served>:/s
     <image> sh -c '<setup>; sh /w/scripts/install-check.sh run …'`.

  Debian's setup installs `curl` and `ca-certificates`; Alpine's installs nothing.
- Case 14 runs on the host Linux runners after case 1, using the runner's `file`.
- Add the matrix rows: Debian on `ubuntu-22.04`; Alpine on `ubuntu-22.04` and
  `ubuntu-22.04-arm`.

**Acceptance criteria:**
- [x] The PR run:
  - Debian row: `ok 1`, `ok 2`, plus the control's result;
  - Alpine rows: `ok 13` and `ok 2` on both architectures;
  - `ok 14` on both Linux runners.
- [x] The control's output is in the Handover. It shows whether design D5's premise
      holds.
- [x] `--self-test` still exits 0.
- [x] The gate passes.

## Phase acceptance

- [x] Cases 11–14 pass in CI; `PENDING` holds only the Windows targets.
- [x] Perf ceilings hold on the archived binaries for musl x86_64 and aarch64 macOS.
- [x] Gate green on every commit; every commit signed off.
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-02-unix-targets.md`, all
      blockers and should-fix items resolved.

## Handover

**Status: tasks 1–4 done; the adversarial review is next.** Task 3 waited for
`fix/ci-timing-flakes` (PR #9: per-target observed limits, macOS scaled by a Python
benchmark, `SCALED_CEILINGS`), which merged into `main` as `a6812dc` on 2026-12-12. The
branch was then rebased with `git rebase --signoff origin/main` (35 commits, no conflict;
each still has exactly one `Signed-off-by`), the gate re-run over its 18 non-docs commits
with `git rebase --exec` (18 × `PASS`: 718 tests on the two commits before case 25, 719 on
the rest; the docs-only commits skipped; HEAD unchanged), and force-pushed with
`--force-with-lease`. Task 3 was built on top.

**Commits** (base `829ee38`, the phase 1 close after the rebase; each signed off once, as
`git log --format='%(trailers:key=Signed-off-by)' 829ee38..HEAD` shows). Tasks 1, 2 and 4
were first committed as `b94dac4`, `de23553` and `2a658cf` on the old base; the CI runs
of tasks 1, 2 and 4 below name those.

| Commit | What | Gate |
|--------|------|------|
| `6a3dacf` | task 1: `mimalloc` by `target_env = "musl"`, feature removed, `ci.yml` perf matrix | PASS, 719 tests |
| `babe91a` | task 2: the three Unix targets in `dist-workspace.toml` and `release.yml` | PASS, 719 tests |
| `b58183d` | task 4: `--cases`, `--shell`, cases 13 and 14, container rows | PASS, 719 tests |
| `efe78dd` | docs: the handover of tasks 1, 2 and 4 | (docs only) |
| `a40e0ca` | task 3: `perf` job in `release.yml` on the archives; `ci.yml`'s `perf` job deleted | PASS, 719 tests |
| `fae44f9` | task 3: balance.vx's ceiling lowered to 1 s (temporary, deliberately red) | PASS, 719 tests |
| `e687e82` | task 3: reverts it | PASS, 719 tests |
| `98b83ee` | task 3: `OBSERVED` and `BENCH_REF` re-recorded from the archives | PASS, 719 tests |

Gate: `/private/tmp/m4-gate.sh` (phase 1's, seen failing then): `set -euo pipefail`, steps
chained with `&&`, ending in `&& echo PASS`, output to a log file: `cargo nextest run`,
clippy, fmt, `calc --check SPEC.md`, `python3 -I scripts/oracle.py --check
tests/builtins/`, Windows clippy. Before the rebase, `git rebase --exec '<gate>' bafb13c` ran
it on tasks 1, 2 and 4: 3 × `PASS`, 719 tests each; after it, over the branch's non-docs
commits as above; and `git rebase --exec '<gate>' efe78dd` over task 3's four commits:
4 × `PASS`, 719 tests each, HEAD unchanged. `e687e82` was committed before its gate run
(the gate passed on that exact tree, identical to `a40e0ca`'s), not with
`<gate> && git commit`. Test count at the tip:
**719** (no Rust test added: the allocator has no observable behaviour, and the new
cases are script cases run by CI; case 25's self-test still passes). `shellcheck -s sh`
and `actionlint` are clean.

**Task 1 (mimalloc).** Before: `cargo tree --target x86_64-unknown-linux-musl -i mimalloc`
→ `did not match any packages`. After: it lists `mimalloc v0.1.52 └── vinex`;
`--target aarch64-apple-darwin` → `nothing to print`. `grep -n mimalloc Cargo.toml` →
`45:mimalloc = "0.1.52"` only (under `[target.'cfg(target_env = "musl")'.dependencies]`).
`Cargo.lock` didn't change (mimalloc was already locked). In run 48897002616's archives,
`strings -a vinex | grep -ci mimalloc` is 6 for both musl binaries and 0 for
aarch64-apple-darwin. U6 settled: mimalloc builds natively on `ubuntu-22.04-arm` for
`aarch64-unknown-linux-musl` with `musl-tools`; no fallback needed.

CI `perf (x86_64-unknown-linux-musl)`, now built without `--features` and enforced:
green in [48897002518](https://github.com/vinexhq/vinex/actions/runs/48897002518)
(`de23553`) and [48898081936](https://github.com/vinexhq/vinex/actions/runs/48898081936)
(`2a658cf`), "every case within its limit". Times next to the last report-only run's
(run 48894205663 on `bafb13c`, which had both musl entries). The two new runs agree
(125.6 s and 125.4 s in all). The `--features mimalloc` entry's total on `bafb13c`,
94.9 s, was the fastest of its recent samples: in runs 48882244839, 48885226677,
48886167771, 48888565626 and 48891204344 it took 117.3, 124.8, 113.5, 115.4 and 112.1 s.
musl's own allocator took 164.6–249.3 s over the same runs and broke three ceilings on
`bafb13c`.

<details><summary>The 40 cases, seconds (Limit: the enforced limit, ceiling or 3× baseline; "-": no limit)</summary>

| Case | Limit | musl allocator, report-only (bafb13c) | `--features mimalloc` (bafb13c) | by target (de23553) | by target (2a658cf) |
|------|------:|------:|------:|------:|------:|
| 100,000-row table, prev() balance + share of total | 1.71 s | 0.85 | 0.51 | 0.64 | 0.63 |
| 1,000,000-row prev() running balance | 8.22 s | 5.58 | 3.10 | 3.68 | 3.60 |
| 100,000-cell grid chain | 1.14 s | 0.61 | 0.36 | 0.45 | 0.44 |
| 10 MB file of 100,000 value declarations | 3.00 s | 1.81 | 1.06 | 1.35 | 1.34 |
| 20,000 max-range literals (1e10000) | - | 0.08 | 0.05 | 0.07 | 0.07 |
| 300,000 values nested in each other | - | 3.36 | 2.31 | 2.54 | 2.53 |
| 100,000 distinct names, half non-ASCII | 0.93 s | 0.57 | 0.36 | 0.42 | 0.41 |
| 50 MB operator chain, `get x` | - | 26.91 | 21.44 | 29.83 | 29.80 |
| 1,000,000-row balance, `get --json t` | - | 9.60 | 6.43 | 8.15 | 8.09 |
| 100,000 erroring inputs, `inputs --json` | - | 2.28 | 1.36 | 1.63 | 1.61 |
| 1,000,000-row prev() chain of an error, `get --json 't[-1].run'` | - | 4.05 | 2.67 | 2.56 | 2.51 |
| 100,000-row prev() chain of an error, `get t` (text) | - | 0.49 | 0.26 | 0.37 | 0.36 |
| 1,000,000-cell grid column, `get total` of `SUM(A:A)` | - | 2.35 | 1.28 | 1.63 | 1.60 |
| 100,000-row grid share of total, `= Ai / SUM(A:A)` | 2.00 s | 1.07 | 0.64 | 0.80 | 0.80 |
| 1,000 `SUM(A:A)` over a sparse million-row column | 2.00 s | 0.04 | 0.03 | 0.03 | 0.03 |
| 100,000 per-row overrides, `check --overrides --json` | - | 2.03 | 1.28 | 1.47 | 1.47 |
| 50,000 values reading one error, `get --json` of 3,000 | - | 0.36 | 0.21 | 0.26 | 0.25 |
| 10,000 rates between the 176 ISO 4217 currencies | 2.00 s | 0.09 | 0.06 | 0.08 | 0.09 |
| 100,000-row column converting months to days | 2.00 s | 0.88 | 0.50 | 0.63 | 0.63 |
| 50,000 values near 10^±9900, `get t` (text) | 5.00 s | 5.95 **over** | 0.79 | 1.06 | 1.06 |
| 50,000 values near 10^±9900, `get --json t` | 6.00 s | 11.22 **over** | 1.41 | 1.89 | 1.89 |
| 10,000 rows each joining a 1,000,000-item list to text | 3.00 s | 0.93 | 0.59 | 0.91 | 0.91 |
| 300 values each holding a 100,000-error list, `check --json` | 3.00 s | 1.65 | 0.96 | 1.65 | 1.64 |
| 10,000 cells each FIND in one 1,000,000-character text | 30.00 s | 14.79 | 4.03 | 5.72 | 5.69 |
| 10,000 cells each FIND a 1,000,000-character needle in a short text | 10.00 s | 11.81 **over** | 0.66 | 2.15 | 2.16 |
| 10,000 cells each XLOOKUP with lists of different lengths (1,000,000 rows) | 15.00 s | 3.05 | 1.27 | 1.81 | 1.79 |
| 10,000 cells each XLOOKUP near the start of a 1,000,000-row column | 15.00 s | 3.86 | 1.99 | 2.78 | 2.76 |
| 1,000 cells each COUNT a 1,000,000-row column and their own number | 10.00 s | 4.28 | 2.66 | 4.33 | 4.35 |
| 100 cells each SUM a 1,000,000-row column and their own number | 15.00 s | 5.53 | 2.52 | 4.20 | 4.20 |
| 1,000 cells each XLOOKUP near the end of a 100,000-row column | 15.00 s | 2.55 | 1.74 | 1.93 | 1.92 |
| CONCAT of 600,000 rows of 10 two-byte characters | 10.00 s | 2.08 | 1.26 | 1.55 | 1.55 |
| WEEKDAY, EDATE and EOMONTH columns over 1,000,000 dates | 10.00 s | 5.03 | 3.68 | 3.45 | 3.49 |
| 1,000,000 texts sorted by code point, both ways | 10.00 s | 5.22 | 3.17 | 3.05 | 3.08 |
| 100,000-cell Excel-mode text chain, `= A{n-1} & ""` | 3.00 s | 0.30 | 0.21 | 0.23 | 0.23 |
| SUM over 1,000,000 date cells (serials) | 6.00 s | 2.38 | 1.42 | 1.70 | 1.70 |
| 10,000 cells each MAX a 100,000-cell column of text and booleans | 7.00 s | 2.30 | 2.35 | 2.99 | 3.11 |
| 10,000 cells each MAX a 100,000-cell column of numbers | 30.00 s | 13.04 | 13.75 | 19.40 | 19.40 |
| 10,000 cells each OR a 100,000-cell column of booleans | 12.00 s | 2.68 | 2.58 | 3.49 | 3.42 |
| 1,000 cells each MEDIAN a 100,000-cell column of numbers | 8.00 s | 2.89 | 3.88 | 4.67 | 4.77 |
| 10,000 rows of an excel table each AND(a) | 2.00 s | 0.03 | 0.02 | 0.02 | 0.02 |
| **total** | | 164.58 | 94.85 | 125.57 | 125.40 |

</details>

**Task 3 (perf on the shipped archives).** Locally first: the step's commands, run by
hand with `RUNNER_TEMP` a scratch directory, extracted CI's
`vinex-aarch64-apple-darwin.tar.gz` and ran `perf.py --enforce aarch64-apple-darwin` on
the binary inside: "every case within its limit". In CI, `release.yml`'s new `perf` job
(`needs: build`, `contents: read`, ubuntu-latest for x86_64-unknown-linux-musl, macos-15
for aarch64-apple-darwin) downloads `local-<target>`, extracts the archive and prints the
path it times: `binary: /home/runner/work/_temp/extracted/vinex-x86_64-unknown-linux-musl/vinex`
and `binary: /Users/runner/work/_temp/extracted/vinex-aarch64-apple-darwin/vinex`. `ci.yml`
has no `perf` job: its jobs are gates ×3 and fuzz.

| Run | Commit | perf (x86_64-unknown-linux-musl) | perf (aarch64-apple-darwin) |
|-----|--------|-----------------------------------|-----------------------------|
| [48923614809](https://github.com/vinexhq/vinex/actions/runs/48923614809) | `a40e0ca` (old limits) | green; benchmark 0.367 s, cases at 0.65× the old medians | green; benchmark 0.507 s, 0.82× |
| [48924275738](https://github.com/vinexhq/vinex/actions/runs/48924275738) | `fae44f9` (red) | **failed, as intended**: `1,000,000-row prev() running balance … 3.81 s (best of 3) \| 1.00 s \| FAIL`; 0.452 s, 1.00× | **failed, as intended**: 5.94 s (best of 3) against 1.00 s; 0.611 s, 1.17× |
| [48924921023](https://github.com/vinexhq/vinex/actions/runs/48924921023) | `e687e82` (revert) | green; 0.513 s, 0.84× | green; 0.652 s, 1.09× |
| [48925715444](https://github.com/vinexhq/vinex/actions/runs/48925715444) | `98b83ee` (re-recorded) | **green**, no retry; 0.521 s, cases at 1.03× the new medians | **green**, no retry; 0.472 s, 0.90× |

In the red run only the two perf jobs failed; every other job was green. Each perf job
takes 2–3 minutes.

How the baselines were re-recorded (`98b83ee`), in perf.py's own terms (per-target
`OBSERVED` (median, worst), `BENCH_REF`, `SCALED_CEILINGS` unchanged):
- The **median** is that of the three jobs above on `a40e0ca`, `fae44f9` and `e687e82`
  (the red run's times are valid: only balance.vx's limit changed, and its time is the
  best of three).
- Three jobs show too little of the runners' noise (the musl cases ran at 0.65×, 1.00×
  and 0.84× the old medians on the same code). So the **worst** is the larger of the
  three jobs' worst and the new median × the case's worst / median over the 24 earlier
  `ci.yml` runs: the binary sets the level, the runner the spread. On macOS the samples'
  worst is of time / the speed applied, which was 1.00 in all three.
- **`BENCH_REF[aarch64-apple-darwin]`**: 0.71 → **0.63**, the median of benchmark /
  cases' speed (against the new medians) over the three macos-15 jobs (0.631, 0.585,
  0.652). The old value came from one macos-latest job, now a `macos-26-arm64` image; the
  release job runs on `macos-15-arm64`, and the benchmark times its Python too.
- Windows keeps its `ci.yml` entry until phase 3 moves it to the archive.
- The dist binaries are faster on Linux (new medians at 0.84× the old, the median over
  cases ≥ 0.5 s); on macOS (macos-15 against macos-latest) they are level (0.99×), with
  some cases slower (sorttext.vx 7.47 → 9.41 s, summany.vx 6.85 → 9.15 s) and some faster
  (excelmedian.vx 5.93 → 4.86 s). macOS balance.vx's samples were 6.76, 5.94 and 8.96 s
  against its 10 s roadmap ceiling (scaled by the runner's speed, the only scaled one).

<details><summary>Old and new (median, worst) → limit, seconds, by case</summary>

| Case file | musl old (median, worst) → limit | musl new → limit | macOS old → limit | macOS new → limit |
|---|---|---|---|---|
| `balance.vx` | (3.97, 4.85) → 7.27 | (3.39, 4.14) → 6.21 | (6.04, 7.62) → 10.00 | (6.76, 8.96) → 10.00 |
| `concatmany.vx` | (1.57, 2.16) → 3.24 | (1.47, 2.02) → 3.03 | (2.79, 2.98) → 4.47 | (2.85, 3.33) → 5.00 |
| `convention.vx` | (0.69, 0.84) → 1.26 | (0.58, 0.71) → 1.06 | (0.82, 1.11) → 1.67 | (0.71, 1.53) → 2.13 |
| `countmany.vx` | (3.9, 5.44) → 8.16 | (3.28, 4.58) → 6.87 | (5.38, 7.1) → 10.65 | (6.08, 8.02) → 12.03 |
| `datecols.vx` | (4.75, 5.17) → 7.75 | (4.06, 4.42) → 6.63 | (6.97, 8.97) → 13.46 | (8.35, 10.75) → 16.12 |
| `decls.vx` | (1.44, 1.81) → 2.71 | (1.16, 1.46) → 2.19 | (1.51, 2.28) → 3.00 | (1.64, 2.48) → 3.00 |
| `exceland.vx` | (0.03, 0.04) → 1.00 | (0.02, 0.03) → 1.00 | (0.04, 0.05) → 1.00 | (0.03, 0.04) → 1.00 |
| `excelmax.vx` | (3.79, 5.44) → 8.16 | (3.01, 4.32) → 6.48 | (3.97, 4.35) → 6.52 | (4.69, 5.14) → 7.71 |
| `excelmaxnum.vx` | (19.44, 25.23) → 37.84 | (17.15, 22.26) → 33.39 | (20.14, 20.6) → 30.90 | (18.94, 23.9) → 35.85 |
| `excelmedian.vx` | (4.73, 5.96) → 8.94 | (4.03, 5.08) → 7.62 | (5.93, 6.9) → 10.35 | (4.86, 5.65) → 8.48 |
| `excelor.vx` | (3.75, 5.43) → 8.14 | (3.86, 5.59) → 8.38 | (4.11, 8.08) → 12.12 | (3.97, 7.8) → 11.70 |
| `excelserials.vx` | (1.69, 2.16) → 3.24 | (1.48, 1.89) → 2.83 | (3.04, 3.56) → 5.34 | (3.72, 4.36) → 6.54 |
| `exceltext.vx` | (0.25, 0.31) → 1.00 | (0.22, 0.27) → 1.00 | (0.41, 0.45) → 1.00 | (0.32, 0.35) → 1.00 |
| `findmany.vx` | (5.72, 7.75) → 11.62 | (4.84, 6.56) → 9.84 | (8.02, 8.95) → 13.42 | (9.09, 10.14) → 15.21 |
| `findneedle.vx` | (0.97, 2.53) → 2.91 | (0.86, 2.24) → 2.58 | (1.35, 1.64) → 2.46 | (2.01, 2.44) → 3.66 |
| `grid.vx` | (0.46, 0.59) → 1.00 | (0.38, 0.49) → 1.00 | (0.53, 0.73) → 1.09 | (0.7, 0.96) → 1.44 |
| `gridshare.vx` | (0.85, 1.07) → 1.60 | (0.71, 0.89) → 1.33 | (1.13, 1.52) → 2.28 | (0.99, 1.33) → 2.00 |
| `gridsparse.vx` | (0.04, 0.05) → 1.00 | (0.03, 0.04) → 1.00 | (0.05, 0.09) → 1.00 | (0.07, 0.13) → 1.00 |
| `holders.vx` | (1.22, 2.33) → 3.50 | (1.02, 1.95) → 2.92 | (1.31, 1.73) → 2.59 | (1.19, 1.57) → 2.35 |
| `magnitudes.vx` | (1.15, 1.36) → 2.04 | (0.93, 1.1) → 1.65 | (2.01, 2.5) → 3.75 | (1.9, 2.36) → 3.54 |
| `magnitudes_json.vx` | (2.07, 2.45) → 3.68 | (1.66, 1.96) → 2.94 | (3.46, 4.06) → 6.09 | (3.19, 3.74) → 5.61 |
| `names.vx` | (0.45, 0.61) → 1.00 | (0.37, 0.5) → 1.00 | (0.55, 0.88) → 1.32 | (0.61, 0.98) → 1.47 |
| `rates.vx` | (0.08, 0.11) → 1.00 | (0.06, 0.09) → 1.00 | (0.1, 0.18) → 1.00 | (0.07, 0.17) → 1.00 |
| `share.vx` | (0.7, 0.9) → 1.35 | (0.57, 0.73) → 1.09 | (0.92, 1.09) → 1.64 | (0.87, 1.03) → 1.54 |
| `sorttext.vx` | (3.16, 3.96) → 5.94 | (2.84, 3.56) → 5.34 | (7.47, 9.34) → 14.01 | (9.41, 11.77) → 17.66 |
| `summany.vx` | (3.46, 5.17) → 7.75 | (2.96, 4.42) → 6.63 | (6.85, 9.25) → 13.88 | (9.15, 12.36) → 18.54 |
| `textlist.vx` | (0.79, 1.22) → 1.83 | (0.58, 0.98) → 1.47 | (0.92, 1.13) → 1.69 | (0.78, 0.96) → 1.44 |
| `xlookupearly.vx` | (3.25, 4.94) → 7.41 | (2.57, 3.91) → 5.87 | (4.28, 6.44) → 9.66 | (4.07, 6.12) → 9.18 |
| `xlookuplengths.vx` | (1.94, 2.44) → 3.66 | (1.64, 2.06) → 3.09 | (3.1, 4.7) → 7.05 | (2.87, 4.35) → 6.52 |
| `xlookupmany.vx` | (2.48, 5.8) → 7.44 | (1.89, 4.42) → 5.67 | (4.27, 5.36) → 8.04 | (3.67, 5.11) → 7.67 |

</details>

**Task 2 (the three Unix targets).** Locally first, in a scratch clone
`/private/tmp/m4p2-scratch` with the real four-target config and dist 0.34.0 from the
checked download: `dist plan` lists the four archives, the installer, `sha256.sum` and
`source.tar.gz`; `dist build --artifacts=local --target aarch64-apple-darwin`, then the
global build, then `install-check.sh run` against `python3 -I -m http.server` printed
`ok 1` … `ok 9`, exit 0. With `/opt/homebrew/bin` off `PATH`, only `/sbin/sha256sum` is
found and the cases still pass; with `/sbin` off as well, case 7 prints
`FAIL 7: expected exit 1 / got exit 0` (the installer skips the checksum), which is why
`install-check.yml` keeps `/sbin` on `PATH`.

[48897002616](https://github.com/vinexhq/vinex/actions/runs/48897002616) (`de23553`):
**success**, every job. Four `build` jobs green (aarch64-apple-darwin 45 s,
x86_64-unknown-linux-musl 66 s, aarch64-unknown-linux-musl 93 s, x86_64-apple-darwin
2 min 52 s), `global` 18 s; `install-check` on `macos-15`, `macos-15-intel` and
`ubuntu-22.04-arm` printed `ok 1` … `ok 9` (case 11; they left `PENDING`); the
`ubuntu-22.04` row too; the two Windows rows passed as pending. The `downloading` line
per row: `aarch64-unknown-linux-musl-static`, `aarch64-apple-darwin`,
`x86_64-apple-darwin`. `command -v sha256sum`: `/sbin/sha256sum` on both macOS runners
(after the step keeps `/sbin` on `PATH`), `/usr/bin/sha256sum` on Linux.

The `dist` artifact of 48897002616: `dist-manifest.json`, `sha256.sum`, `source.tar.gz`
(+ `.sha256`), `vinex-installer.sh`, and the four archives with their `.sha256` files
(aarch64-apple-darwin 1.89 MB, aarch64-unknown-linux-musl 2.17 MB, x86_64-apple-darwin
1.99 MB, x86_64-unknown-linux-musl 2.28 MB). `grep -c sha256 vinex-installer.sh` = 8;
each archive's digest from its `.sha256` occurs once in the installer. Case 7 printed
`ok 7` (the tampered archive refused) on all four run rows.

**Task 4 (cases 12–14).** Each new piece was seen failing first, locally: `--cases` and
`--shell` were usage errors before they existed; `--cases ""`, `","`, `"1,*"` and `"1,10"`
exit 2; case 14 on the macOS host printed `FAIL 14: … got …: Mach-O 64-bit executable
arm64`; case 13 on the macOS host printed `FAIL 13: expected stderr line 'downloading
vinex 0.1.0 aarch64-apple-darwin-static'`, and in Alpine with `--version 0.0.9` it printed
`FAIL 13` and `FAIL 2`. Then, in Docker on this Mac (linux/arm64), against an installer
built from the CI aarch64 musl archive: `alpine:3` `--cases 13,2 --shell sh` → `ok 13`,
`ok 2`; `alpine:3` cases 13, 2, 3–9 and `--self-test` → all `ok` (the script runs under
busybox); `debian:bookworm-slim` with curl, ca-certificates and `file` → `ok 1`, `ok 2`,
`ok 14`.

[48898082474](https://github.com/vinexhq/vinex/actions/runs/48898082474) (`2a658cf`):
**success**, every job:

| Row | Result |
|-----|--------|
| `ubuntu-22.04`, x86_64-unknown-linux-musl | `ok 1` … `ok 9`, `ok 14` |
| `ubuntu-22.04-arm`, aarch64-unknown-linux-musl | `ok 1` … `ok 9`, `ok 14` |
| `macos-15`, aarch64-apple-darwin | `ok 1` … `ok 9` |
| `macos-15-intel`, x86_64-apple-darwin | `ok 1` … `ok 9` |
| `ubuntu-22.04`, `debian:bookworm-slim` (case 12) | `ok 1`, `ok 2` |
| `ubuntu-22.04`, `alpine:3` (case 13) | `ok 13`, `ok 2` (`sh -lc`); `downloading vinex 0.1.0 x86_64-unknown-linux-musl-static` |
| `ubuntu-22.04-arm`, `alpine:3` (case 13) | `ok 13`, `ok 2` (`sh -lc`); `downloading vinex 0.1.0 aarch64-unknown-linux-musl-static` |
| `windows-2022`, `windows-11-arm` | pending, refused (`… your platform x86_64-pc-windows-gnu`) |

**The `.tar.xz` control** (`tar cJf` on the host, `tar xf ctl.tar.xz` in a fresh
container of the image, nothing installed):

```text
control: tar xf ctl.tar.xz in a fresh debian:bookworm-slim: exit 2
    control| tar (child): xz: Cannot exec: No such file or directory
    control| tar (child): Error is not recoverable: exiting now
    control| tar: Child returned status 2
    control| tar: Error is not recoverable: exiting now
control: tar xf ctl.tar.xz in a fresh alpine:3: exit 0
```

D5's premise holds: `debian:bookworm-slim` has no `xz`, so a `.tar.xz` archive would not
extract there; busybox `tar` in Alpine handles it.

**`ci.yml` runs.** [48925715363](https://github.com/vinexhq/vinex/actions/runs/48925715363)
(`98b83ee`, the code tip): **success**, gates ×3 and fuzz. Before task 3: 48898081936 (`2a658cf`): **success**, every job (gates ×3, fuzz, perf
×3). 48897002518 (`de23553`): gates on Linux and macOS, musl and macOS perf green;
`gates (windows-latest)` failed on `m1b_acceptance` ("case 9b fails: took 10.42s") and
`perf (x86_64-pc-windows-msvc)` on two ceilings (FIND needle 10.69 s / 10, MAX numbers
36.66 s / 30); fuzz cancelled by the next push. These are the Windows timing flakes PR #9
fixes; the Windows build is untouched by this phase (`target_env = "msvc"` keeps the system
allocator), and both passed on `2a658cf`.

**Wall-clock CI time** (U12): with the perf jobs, `release.yml` took 5 min 20 s
(`a40e0ca`), 6 min 22 s (`e687e82`) and 4 min 41 s (`98b83ee`); perf runs alongside the
install checks, and macOS perf (2.5–3 min after `build`) is its long pole. `ci.yml` without
perf took 13 min 51 s on `98b83ee` (fuzz). Before task 3: `release.yml` 5 min 1 s on
`de23553`, 7 min 34 s on
`2a658cf` (of which about 5 min waiting for a `macos-15` runner: that install row started
at 23:35:36, the others at 23:30:34); `ci.yml` 7 min 56 s (cancelled at the push) and
14 min 8 s (fuzz, 13 min 47 s, is the long pole). Both workflows run in parallel, so a
pull request's CI takes about 14 minutes, under U12's 15.

**Deviations from this plan** (all internal; none is user-visible):
1. Task 3's baselines come from three jobs, not the ~20 perf.py's docstring asks for, with
   the worst widened by the earlier runs' spread (above). Both `OBSERVED` entries and
   `BENCH_REF` should be refreshed from more release runs as they accumulate.
2. The arm64 Linux `build` runs dist's `aarch64-unknown-linux-musl` build, not the
   `-gnu` one the table names: as phase 1's deviation 9, dist runs from its static musl
   build on both Linux runners.
3. `release.yml`'s "Install dist" step checks the digest with `shasum -a 256 -c` where
   `sha256sum` isn't on `PATH` (macOS keeps it in `/sbin`, which the step doesn't add).
4. Task 2 also touched `install-check.yml` (not in its file list): it keeps `/sbin` on
   `PATH` and prints `command -v sha256sum`, as the reference section asks.
5. `install-check.yml` gains `cases` and `shell` inputs besides `container`: each row of
   `release.yml` names its cases (`1,…,9,14` on the Linux hosts, `1,2` for Debian, `13,2`
   with `sh` for Alpine). Phase 1's job-level `container: ${{ inputs.container }}` is
   removed: the image runs through `docker run`, as the plan says (a job container would
   run the actions themselves inside Alpine).
6. The `.tar.xz` control runs on every container row (Alpine too), and is recorded, not
   enforced.
7. Cases 2 and 14 check the `HOME` of the last install (case 1 or 13), not of the case
   before them. `--cases` rejects an empty list and unknown numbers (exit 2).
8. Task 3 also re-recorded `BENCH_REF` (the release perf job runs on macos-15, not
   macos-latest), and the deliberately red run came before the re-record, so that its
   times are a third sample.
9. Until phase 3, no job times Windows: `ci.yml`'s perf job, Windows included, is
   deleted as the task says, and `release.yml`'s Windows perf entry arrives with phase 3.
