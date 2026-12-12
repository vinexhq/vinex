# Phase 2: Every Unix target, mimalloc on musl, perf on the shipped archives

- **Reviewer:** fresh reviewer agent (Claude Opus 5.5), not the phase's author
- **Commits:** 6a3dacf..5f1cf5c (base 829ee38)
- **Date:** 2026-12-12

## Changes
- `.github/workflows/ci.yml` (modified: `perf` job deleted)
- `.github/workflows/install-check.yml` (modified: `cases`, `shell` inputs; `docker run` instead of a job container; `/sbin` on `PATH`)
- `.github/workflows/release.yml` (modified: three Unix `build` rows, `perf` job, container rows)
- `Cargo.toml` (modified: `mimalloc` by `target_env = "musl"`, feature removed)
- `dist-workspace.toml` (modified: four targets)
- `scripts/install-check.sh` (modified: `--cases`, `--shell`, cases 13 and 14)
- `scripts/perf.py` (modified: `OBSERVED` and `BENCH_REF` re-recorded)
- `src/main.rs` (modified: allocator by `target_env`)
- `plans/m4-installable-alpha/phase-02-unix-targets.md` (modified: ticks, Handover)

## Gates
- Author's Handover: `git rebase --exec` over every non-docs commit, 8 × `PASS`, 719 tests;
  `e687e82` committed before its gate run (disclosed). CI: release run 48925715444
  (`98b83ee`) green, 16 jobs; ci run 48925715363 green; the tip's release run 48927158887
  green. Not re-run by the reviewer.

## Checklist
- [x] Delivers what the phase file asks for (cases 11–14, perf on the archives, four
      targets, `PENDING` = Windows only)
- [x] TDD compliance: script cases seen failing first (Handover); the deliberately red perf
      run (48924275738) failed both perf jobs on balance.vx and nothing else
- [x] Matches the design (S7, D5, U6, U8, cases 12–14); no SPEC.md behaviour changes
- [ ] Edge cases: the container rows pass when the installer skips checksum verification (S1)
- [x] Errors: `--cases` / `--shell` misuse exits 2
- [x] No panics on user input; nothing new walks a collection

## What was tried

- **Perf measures the archive, not a rebuild.** The job downloads `local-<target>` from
  the same run (no run-id, so no other run's artifact), extracts into a fresh directory
  (`mkdir` fails if one exists), and `perf.py` runs `os.path.abspath(<arg>)` only; it never
  calls cargo or a `vinex` on `PATH`. Log of 150476034171: `binary:
  /home/runner/work/_temp/extracted/vinex-x86_64-unknown-linux-musl/vinex`, 5,940,096
  bytes. `global` merges the same `local-*` artifacts into `dist`, so the timed archive
  is the one whose digest the installer embeds. Triggers are the same as ci.yml's
  (`pull_request`, `push` to `main`); the H3 ruleset never required ci.yml's `perf`.
- **Whether the re-record hides a slower shipped binary.** Several macOS medians rose 20–49%
  (summany 6.85 → 9.15 s, sorttext 7.47 → 9.41 s, findneedle 1.35 → 2.01 s) even though the
  Python benchmark is faster on macos-15. The runner and the profile both changed, so I
  built `--release` and `--profile dist` (thin LTO) of the tip on this aarch64 Mac and
  timed each, best of 3, interleaved. dist / release: grid 0.98, holders 0.92,
  findneedle 1.00, summany 0.99, datecols 0.95, sorttext 0.98, excelmedian 1.15. So the
  shipped binary isn't slower: the shift is the runner image (macos-15 instead of
  macos-latest). The looser macOS limits come from that change of runner, not from a
  regression. The musl limits tightened everywhere except excelor.vx (8.14 → 8.38 s). The
  tightest is about 1.63× its median (datecols.vx), above the 1.35× spread the docstring
  records for Linux. Spot checks of the `(median, worst)` arithmetic matched: balance.vx
  musl is 3.39 × 4.85 / 3.97 = 4.14; `BENCH_REF` is the median of 0.634, 0.588 and
  0.652.
- **Perf coverage in the meantime.** Windows has no perf job between this phase and phase
  3, but only on the feature branch. `main` keeps ci.yml's job until the PR merges, and
  phase 3's task 3 and phase acceptance ("three roadmap perf runners green on the
  shipped archives") bring it back before the PR. By design S7, aarch64 musl and
  x86_64 macOS are never timed.
- **mimalloc by target.** `cfg(target_env = "musl")` is the same in Cargo.toml and
  main.rs, so a gnu, darwin or msvc target can't pick it up, and every musl target
  gets it. No stale `--features mimalloc` is left in workflows, dist config, fuzz,
  README or CLAUDE.md. The gates run on gnu, so the suite never runs with the shipped
  allocator. I ran the two RSS-sensitive memory tests
  (`running_out_of_a_resource_stops_the_work_at_once` and
  `the_memory_limit_holds_while_json_output_is_built`) and cli's `memory` filter in
  `rust:1-alpine` (aarch64-unknown-linux-musl, so mimalloc). All pass.
- **Case 14.** The archived x86_64 binary is `ELF 64-bit LSB pie executable … static-pie
  linked`. A dynamic musl binary reports `dynamically linked, interpreter
  /lib/ld-musl-…` and matches neither pattern. With no prior install, `installed` is
  empty and `file` prints `cannot open`, so the case fails (seen: `--cases 2,14` →
  `FAIL 2`, `FAIL 14`).
- **`--cases` / `--shell`.** `,`, `""`, `0`, `13,15`, `1;2`, `$(id)` and `--shell zsh`
  all exit 2; `1,,2` runs 1 and 2. In the workflow, `container`, `cases` and `shell`
  reach the scripts only through `env`, with no `${{ }}` in a `run:` body. The image name
  is quoted, and `setup` comes from a fixed `case`. No injection path.
- **Case 7 under busybox, the right reason.** Case 7 requires `ERROR: checksum mismatch` plus
  the `want:`/`got:` lines, so a tar error can't pass it. Replayed in `alpine:3` against
  this run's `dist` artifact (served by a second container): cases `13,2,7` print `ok 13`,
  `ok 2`, `ok 7`.
- **Workflow security vs phase 1.** `permissions: {}` at the top; `contents: read` on
  `perf`; `persist-credentials: false`; every action pinned by SHA; no secrets, no
  `secrets: inherit`; no tag trigger, no publish path. Containers get no token, only
  `URL`, `TARGET`, `VERSION`, `CASES` and `LOGIN_SHELL`.
- **Deviations.** All nine are internal (CI evidence, thresholds, workflow plumbing). None
  changes syntax, CLI, output or errors, so none needed to go to the human.

## Findings

### S1 (should-fix): the container rows pass when the installer skips the checksum

- **Where:** `.github/workflows/release.yml`, the container rows (`cases: "1,2"` and
  `"13,2"`); `scripts/install-check.sh` cases 1 and 13.
- **Scenario:** dist's installer checks the archive only if `sha256sum` is on `PATH`.
  Without it, the installer prints `skipping sha256 checksum verification (it requires the
  'sha256sum' command)` and installs. Only rows that run case 7 notice. The Debian and
  Alpine rows don't run it, and cases 1 and 13 don't look for the skip line. Reproduced
  with this run's `dist` artifact in `alpine:3` with the busybox `sha256sum` applet
  removed:
  ```text
  sh /w/scripts/install-check.sh run … --cases 13,2 --shell sh   (the CI row)
      stdout| skipping sha256 checksum verification (it requires the 'sha256sum' command)
  ok 13
  ok 2
  exit 0
  … --cases 13,2,7
  FAIL 7: expected exit 1 / got exit 0: downloading vinex 0.1.0 aarch64-unknown-linux-musl-static
  exit 1
  ```
  Design case 13 lists busybox `sha256sum` among the tools that row depends on. Yet an
  Alpine (or Debian) image whose checksum tool went missing would keep the row green while
  a corrupted archive installs. Expected: the row fails.
- **Fix:** add case 7 to the three container rows (`1,2,7` and `13,2,7`). `run` already
  builds `tampered/` in `/s`, and the Handover's local Alpine run passed 3–9. Also, or
  instead, make cases 1 and 13 fail on a `skipping … checksum verification` line. That
  covers every row.

### N1 (nit): the container images aren't pinned

- **Where:** `release.yml` container rows (`alpine:3`, `debian:bookworm-slim`);
  `install-check.yml` `docker pull -q "$CONTAINER"`.
- **Scenario:** Alpine publishes 3.(n+1), or Debian refreshes the slim image. The next run
  tests a different system with no commit to show it: the same SHA can pass on Monday and
  fail on Tuesday, and a mutable third-party image runs on the runner. Every action is
  pinned by SHA; the images aren't.
- **Fix:** `alpine:3@sha256:…` and `debian:bookworm-slim@sha256:…`. The `case "$CONTAINER"
  in alpine:*` patterns still match.

### N2 (nit): container rows log the host's `sha256sum`

- **Where:** `install-check.yml`, `echo "sha256sum: $(command -v sha256sum || echo none)"`.
- **Scenario:** the Debian and Alpine logs of run 48925715444 say `sha256sum:
  /usr/bin/sha256sum`, the Ubuntu host's. The installer runs inside the container, so the
  line says nothing about it. A reader of the Handover could take it as evidence for the
  container.
- **Fix:** for container rows, print `command -v sha256sum` inside the container (or drop
  the line there). With S1 fixed, case 7 is the real evidence.

### N3 (nit): `container` with `pending: true` fails silently

- **Where:** `install-check.yml`, `test "$MODE" = run`.
- **Scenario:** a row `{ …, pending: true, container: "alpine:3" }` fails with exit 1 and
  no message. Only the `server log` dump from the trap follows.
- **Fix:** `[ "$MODE" = run ] || { echo "container rows can't be pending"; exit 1; }`.

### N4 (nit): nothing makes `--cases` validation fail if it regresses

- **Where:** `scripts/install-check.sh` (`count -gt 0`, the `[1-9] | 13 | 14` check);
  `--self-test`.
- **Scenario:** if the empty-list guard were lost in an edit, `--cases ,` would run zero
  cases and exit 0, and a row with a mistyped list would pass having checked nothing. The
  guard works today (exit 2, above), but only the author's local check showed it failing;
  `--self-test` (case 25, run by the Rust suite) doesn't cover it.
- **Fix:** two `check_self`-style lines: `--cases ,` and `--cases 10` exit 2.

### N5 (nit): no later phase tracks refreshing the three-run baselines

- **Where:** `scripts/perf.py` `OBSERVED` (musl and macOS), `BENCH_REF`; Handover
  deviation 1.
- **Scenario:** the docstring asks for about 20 jobs, the Handover says the values "should
  be refreshed … as they accumulate", and no phase 3–6 task or checkbox mentions it
  (`grep -n 'OBSERVED\|refresh\|BENCH_REF' plans/m4-installable-alpha/phase-0[3-6]*.md`
  finds only Windows). Limits set from a single noisy sample (macOS convention.vx: worst
  1.53 s against a median of 0.71 s, limit 2.13 s) would then ship into 0.1 unrevisited.
- **Fix:** one checkbox in phase 6 (or before H5): re-record both targets from the release
  runs accumulated by then.

### N6 (nit): `e687e82` was committed before its gate ran

- **Where:** Handover, "`e687e82` was committed before its gate run".
- **Scenario:** phases.md asks for `<gates> && git commit`. The tree is identical to
  `a40e0ca`'s and the gate later passed on it, so nothing is broken. The order of steps
  still didn't follow the rule.
- **Fix:** none needed for this commit; disclosed. Noted for the retrospective.

## Verdict

**CHANGES REQUESTED**: one should-fix (S1). No blockers.

## Resolution

Fix commits on `0326450` (this review): `8960915`, `4500565`, `3827b8f` and `8788624`
(docs). Gate: `git rebase --exec '<gate>' 0326450` over the three non-docs commits,
3 × `PASS`, 719 tests each, HEAD unchanged; `8788624` touches only `plans/`.

- **S1, fixed in `8960915`.** Reproduced first, with this run's `dist` artifact
  (48925715444) in `alpine:3` with `/usr/bin/sha256sum` (the busybox applet) removed:
  `--cases 13,2` printed the `skipping sha256 checksum verification` line, `ok 13`,
  `ok 2`, exit 0. Both remedies are in:
  - cases 1 and 13 fail on that line, which covers every row. The same container then
    printed `FAIL 13: expected the archive's checksum checked / got skipping sha256
    checksum verification (it requires the 'sha256sum' command)`, and `--cases 1,2`
    printed `FAIL 1` with the same message. On the macOS host with `/sbin` (and Homebrew)
    off `PATH`, case 1 now fails too.
  - the three container rows run case 7: `1,2,7` (Debian) and `13,2,7` (Alpine).
  With the tool present, locally: Alpine `13,2,7` → `ok 13`, `ok 2`, `ok 7`; Debian
  `1,2,7` → `ok 1`, `ok 2`, `ok 7`; the macOS host 1–9 all `ok`.
- **N1, fixed in `4500565`.** Both images are pinned by the digest of their multi-platform
  index (`alpine:3@sha256:69447917…bc`, `debian:bookworm-slim@sha256:e67eeead…0e`). The
  pins live in `install-check.yml`, next to each image's setup, with how to refresh them
  (`docker buildx imagetools inspect <image>`, its "Digest:" line). The matrix keeps the
  readable `container` value, so check names don't change when a pin does. An image
  without a pin fails with `::error::no pinned image for <image>`.
- **N2, fixed in `4500565`.** Container rows print `sha256sum in the container: …` from
  inside the container; the host's line is printed only on host rows. Locally:
  `/usr/bin/sha256sum` in both images.
- **N3, fixed in `4500565`.** A container row marked pending fails before anything starts:
  `::error::a container row can't be pending (alpine:3)`, exit 1 (the step run locally
  with `MODE=pending`).
- **N4, fixed in `3827b8f`.** `--self-test` checks that `--cases ,` and `--cases 10` exit 2
  with the usage. In a copy without the empty-list guard: `FAIL self-test --cases ,:
  expected exit 2 and the usage / got exit 0`; in a copy without the unknown-number check:
  `FAIL self-test --cases 10: …got exit 0`; each self-test exited 1.
- **N5, fixed in `8788624`.** Phase 6 has a new task 7 (the later tasks renumbered 8–11):
  before H5, re-record `OBSERVED` for musl and macOS and `BENCH_REF` from the
  `release.yml` perf jobs accumulated by then (at least 10 runs per target), as
  `perf.py`'s docstring says.
- **N6, no change.** Already disclosed in the Handover; it goes into the retrospective.

CI on `8788624`: [release 48928742863](https://github.com/vinexhq/vinex/actions/runs/48928742863)
**success**, all 16 jobs; the container rows printed `sha256sum in the container:
/usr/bin/sha256sum`, then `ok 13`, `ok 2`, `ok 7` (Alpine, both architectures) and
`ok 1`, `ok 2`, `ok 7` (Debian). [CI 48928742840](https://github.com/vinexhq/vinex/actions/runs/48928742840)
**success** (gates ×3, fuzz). No blockers: phase 2 is closed.
