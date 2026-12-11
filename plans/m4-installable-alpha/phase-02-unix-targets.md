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
- [ ] `cargo tree --target x86_64-unknown-linux-musl -i mimalloc` lists it, and
      `cargo tree --target aarch64-apple-darwin -i mimalloc` reports no match.
- [ ] `grep -n 'mimalloc' Cargo.toml` shows only the target dependency.
- [ ] CI `perf (x86_64-unknown-linux-musl)` green with `--enforce`; times in the Handover
      next to the last report-only run's.
- [ ] The gate passes.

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
- [ ] The PR run: four `build` jobs green; `install-check` on `macos-15`, `macos-15-intel`
      and `ubuntu-22.04-arm` prints `ok 1` … `ok 9` (case 11); the two Windows rows still
      pass as pending.
- [ ] The artifact `dist` holds the four archives, their `.sha256` files and an installer
      whose embedded checksums cover all four
      (`grep -c 'sha256' vinex-installer.sh` is non-zero, and case 7 fails as expected
      on every runner).
- [ ] The gate passes.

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
- [ ] `ci.yml` has no `perf` job. `release.yml`'s `perf` jobs read the binary from the
      archive: the step log shows the extracted path.
- [ ] Both perf jobs green with `--enforce`, after the baselines are re-recorded. The old
      and new baselines are in the Handover.
- [ ] One deliberately red run: a temporary commit lowers one ceiling below the measured
      time, and the job fails. It is reverted in the next commit.
- [ ] The gate passes.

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
- [ ] The PR run:
  - Debian row: `ok 1`, `ok 2`, plus the control's result;
  - Alpine rows: `ok 13` and `ok 2` on both architectures;
  - `ok 14` on both Linux runners.
- [ ] The control's output is in the Handover. It shows whether design D5's premise
      holds.
- [ ] `--self-test` still exits 0.
- [ ] The gate passes.

## Phase acceptance

- [ ] Cases 11–14 pass in CI; `PENDING` holds only the Windows targets.
- [ ] Perf ceilings hold on the archived binaries for musl x86_64 and aarch64 macOS.
- [ ] Gate green on every commit; every commit signed off.
- [ ] Adversarial review in `reviews/m4-installable-alpha/phase-02-unix-targets.md`, all
      blockers and should-fix items resolved.

## Handover

_Filled in by the author: the commit range, the gate result per commit, the test count,
the CI run URLs and per-job results, the perf times (old and new baselines, the
deliberately red run), the `.tar.xz` control, `command -v sha256sum` on each macOS runner,
the PR's wall-clock CI time (design U12: above ~15 minutes, tell the human), and
deviations._
