# Phase 4: Licences, third-party notices, dependency policy

- **Reviewer:** fresh reviewer agent (Claude Opus 5.5), not the phase's author
- **Commits:** c2d3b87..f1f6844 (base 55df132)
- **Date:** 2026-12-12

## Changes
- `LICENSE-MIT`, `LICENSE-APACHE` (new)
- `Cargo.toml` (modified: `license`, `rust-version`), `Cargo.lock` (serde 1.0.229 → 1.0.230)
- `SPEC.md` (modified: the CC BY 4.0 line)
- `deny.toml`, `about.toml`, `about.hbs`, `THIRD-PARTY-NOTICES.txt` (new)
- `.github/workflows/deny.yml` (new: `deny`, `advisories`, `notices`)
- `.github/workflows/release.yml` (modified: the archive check in `build`)
- `scripts/archive-check.sh` (new), `tests/scripts.rs` (modified)
- `dist-workspace.toml` (modified: `include`), `.gitattributes` (modified)
- `plans/m4-installable-alpha/phase-04-licences-notices.md` (ticks, Handover)

## Gates
- Author's Handover: `git rebase --exec` over 55df132..f1ec43e, 5 × `PASS`, 720 tests;
  Windows clippy, `calc --check SPEC.md` and the oracle in the gate; actionlint clean. CI
  on the tip green (read with `gh pr view 8`: all 27 checks SUCCESS at f1f6844). Not
  re-run by the reviewer.

## Checklist
- [x] Delivers what the phase file asks for (licences, metadata, SPEC line, deny, notices,
      the archive check, cases 18–20 seen failing in CI)
- [x] TDD compliance: `archive_check_reports_missing_and_unexpected_files` seen failing
      (exit 127); the CI checks each seen red on purpose (runs 48972004840, 48972004836,
      48972395587, 48972395613)
- [ ] Notices complete for what the binaries contain: the Rust standard library's own
      crates are named only by a pointer the user doesn't have (S1)
- [x] Edge cases tried on `archive-check.sh` (empty notices, extra directory, symlink,
      duplicate argument, corrupt archive); gaps are nits (N2)
- [x] Errors: archive-check's messages and exit codes as documented
- [x] No Rust code changed outside `Cargo.toml`; no panics or walks added

## What was tried

- **Coverage of the six targets.** `cargo tree --locked -e normal,build --target <t>` for
  each of the six targets, unioned (44 crates besides vinex), against the notices' `Used
  by` lines (40). The difference is exactly the four build dependencies (`autocfg`, `cc`,
  `find-msvc-tools`, `shlex`), which `ignore-build-dependencies` leaves out and which are
  not linked. `windows-sys`, `windows-link`, `anstyle-wincon`, `anstyle-query` (Windows)
  and `mimalloc`, `libmimalloc-sys` (musl) are all present. Proc-macro crates are listed
  although not linked: harmless.
- **Licence texts are real, not templates.** A script took each of the 16 crate sections
  and searched for its text verbatim in the listed crates' licence files in
  `~/.cargo/registry`: every section matched a real file (`windows-sys/license-mit` with
  Microsoft's line, `libmimalloc-sys/c_src/mimalloc/v2/LICENSE` with "Microsoft
  Corporation, Daan Leijen", `tinyvec/LICENSE-MIT.md`, which itself has no copyright line,
  etc.). No SPDX placeholder (`<year>`, `<copyright holders>`) and no HTML escaping.
  mimalloc's C files point to that `LICENSE`; no other licence in its sources.
- **The `WARN` branch of `notices`.** In a scratch export, a wrong checksum in
  `about.toml`'s `windows-sys` clarification: cargo-about exits 0, prints
  `[WARN] failed to validate all files specified in clarification …` (with ANSI colour
  codes around `WARN`, which `grep -E 'WARN|ERROR'` still matches), and the output drops
  Microsoft's line, so the staleness diff would also catch it.
- **Staleness.** `--frozen` makes cargo-about's `cargo metadata` locked and offline; a
  `Cargo.toml` change without its lock fails; `cargo fetch` without `--target` fetches for
  every platform; `about.hbs` and `about.toml` are re-rendered on every pull request.
  `.gitattributes -text` makes `git diff` compare bytes; it removes normalisation, so it
  can't hide a change (`git ls-files --eol`: `i/mixed w/mixed attr/-text`; 27 CRLF lines,
  all from `unicode-script`). `-text` is not `binary`: the diff stays readable in review.
- **deny.toml.** A GPL crate fails `licenses` (the author's case 19, including a path
  crate: `[licenses.private]` is not ignored). No `exceptions`, no `clarify`, no
  `ignore` in `[advisories]`; `unknown-registry`/`unknown-git` deny; path dependencies
  without a version are wildcards and denied. A crate outside the six targets' graph is
  not checked, which matches what ships (but see N1). Advisories: daily, on `main`, on
  pull requests that touch the root `Cargo.toml`/`Cargo.lock` (see N3).
- **archive-check.sh**, on hand-made tarballs: an empty `THIRD-PARTY-NOTICES.txt` → exit 0;
  an extra empty directory `vinex-t/docs/` → exit 0; `vinex` as a symlink to `/etc/passwd`
  → exit 0; a corrupt archive → exit 2; the same expected name twice → `missing` though
  present. Duplicated entries in an archive and `./`-prefixed or out-of-prefix paths are
  reported. `set -e` inside `list_zip` is off (it runs under `||`), but each branch
  returns its last command's status, so failures still exit 2.
- **The standard library in the binary.** `strings -a target/release/vinex` (the macOS
  release build) contains `addr2line-0.27.1`, `gimli-0.34.0`, `hashbrown-0.17.1` and
  `rustc-demangle-0.1.28` paths: std's own crates are linked (S1). `src/num.rs` calls
  `log10`, `log2`, `ln`, `ln_1p` and `sqrt` on `f64`, so musl's libm objects are in the
  Linux binaries (see the notes for the human).
- **`cargo package --list`** (read-only) prints 132 paths, including `.claude/`, `plans/`,
  `reviews/`, `fuzz/`, `tests/`, `SPEC.md`, `about.hbs`. Nothing can upload today
  (`publish = false`), and phase 6 task 5 adds the `include` list (src, Cargo files,
  README, CHANGELOG, both licences, the notices). No phase-4 finding; phase 6 must not drop
  that task. `readme` is inferred from `README.md`; `license` and `repository` are set.
- **Workflow security.** `deny.yml` matches `release.yml`'s rules: `permissions: {}`,
  `contents: read` per job, `persist-credentials: false`, SHA-pinned actions with the same
  pins as the other workflows, `pull_request` (not `_target`), no secrets, event data
  passed through `env`. The tool caches are written by the ref that ran; a pull request
  can't write `main`'s scope, and no release job uses these caches. `cargo install
  --locked` at pinned versions builds from crates.io checksums. No regression.
- **U11.** The quoted Visual Studio terms are accurate in substance: a fetch of the
  Visual Studio 2022 redistribution page shows it lists the CRT merge modules and
  `VC\redist` only, and says nothing about static libraries or the UCRT. No clause asks
  for a notice, so the absent MSVC section is right. See the notes for the human.

## Findings

### S1 (should-fix): the Rust standard library section omits the notices of the crates std is built from
- **Where:** `about.hbs` (the standard library section), `THIRD-PARTY-NOTICES.txt:512–538`
- **Scenario:** a user unpacks `vinex-aarch64-apple-darwin.tar.gz`. The binary contains
  std's `hashbrown` 0.17.1, `gimli` 0.34.0, `addr2line` 0.27.1 and `rustc-demangle`
  0.1.28 (their paths are in `strings -a target/release/vinex`). The notices say the
  standard library is "Used under the MIT License", give only "The Rust Project
  Developers" as the copyright, and send the reader to
  `share/doc/rust/COPYRIGHT-library.html` "in every Rust toolchain", a file someone who
  downloaded a binary doesn't have. Under MIT each of those crates' notices must ship
  with the binary (`hashbrown`'s is "Copyright (c) 2016 Amanieu d'Antras"), and it
  doesn't. The section was written to close exactly this kind of gap, and it leaves one
  open.
- **Expected:** a notice that is sufficient by itself.
- **Fix:** the cheap one is to use std and the crates it's built from under **Apache-2.0**:
  every one offers it (memchr is Unlicense OR MIT, which needs nothing), and none has a
  NOTICE file. Apache-2.0 §4 then asks only for the licence text in a binary
  distribution. Say "Used under the Apache License 2.0, as are the crates it is built from
  (listed in the toolchain's COPYRIGHT-library.html); the licence text is in
  LICENSE-APACHE beside this file", or render the Apache text into the section. The other
  option is to reproduce those crates' MIT notices, which means tracking them on every
  toolchain bump.

### N1 (nit): the target and licence lists are kept in three files with nothing checking they agree
- **Where:** `dist-workspace.toml` `targets`, `about.toml` `targets`/`accepted`,
  `deny.toml` `[graph] targets`/`[licenses] allow`
- **Scenario:** a later pull request adds `x86_64-unknown-freebsd` to
  `dist-workspace.toml` only. Then `cargo about` and `cargo deny` never see the
  dependencies that only FreeBSD pulls in, the archive ships without their notices or
  licence check, and every check stays green. A licence added to `deny.toml`'s `allow`
  but not to `accepted` makes `notices` fail only when a crate first uses it.
- **Fix:** a test in `tests/scripts.rs` (or a step in `notices`) that the three target
  lists are equal and the two licence lists are equal.

### N2 (nit): archive-check checks names only
- **Where:** `scripts/archive-check.sh`
- **Scenario:** the tried cases above: an empty `THIRD-PARTY-NOTICES.txt`, an extra empty
  directory, and `vinex` as a symlink all pass with "holds the 5 expected files". The
  `.zip` branches (`unzip -Z1`, bsdtar) run only on the Windows runners; no local test
  covers them. Unlikely with dist today, but "exactly the expected files" is stronger
  than what the script checks.
- **Fix (optional):** report directory entries other than `vinex-<target>/`; in the
  workflow, compare the archived notices and licences with the repository's (the author
  did this by hand once from the artifacts); a zip fixture (`bsdtar --format zip`) in
  the test.

### N3 (nit): the advisories job skips pull requests that change its own policy or step
- **Where:** `.github/workflows/deny.yml`, step "Does this run check advisories?"
  (`grep -xE 'Cargo\.(toml|lock)'`)
- **Scenario:** a pull request that edits `deny.toml`'s `[advisories]` (say, an `ignore`
  entry with a typo that breaks parsing) or the `cargo deny check advisories` step in
  `deny.yml` shows `advisories` green (skipped). The breakage first shows on the push to
  `main` or the next scheduled run. (`deny` parses `deny.toml` too, so a syntax error is
  caught; a broken advisories step is not.)
- **Fix:** also match `deny.toml` and `.github/workflows/deny.yml`.

### N4 (nit): `libmimalloc-sys` is listed twice in one section
- **Where:** `THIRD-PARTY-NOTICES.txt:269–271`
- **Scenario:** "Used by: - libmimalloc-sys 0.1.49 - libmimalloc-sys 0.1.49": the crate
  ships both `c_src/mimalloc/v2/LICENSE` and `v3/LICENSE` with the same text. A reader may
  take it for an error.
- **Fix:** a `[libmimalloc-sys.clarify]` naming the crate's `LICENSE.txt` and
  `c_src/mimalloc/v2/LICENSE` (the version that's built), or leave it.

### N5 (nit): the musl version behind the copied COPYRIGHT isn't recorded
- **Where:** Handover, task 3 ("`COPYRIGHT?h=v1.2.5`")
- **Scenario:** the Linux binaries link the self-contained musl that ships with Rust
  1.100.1. The Handover doesn't say which musl version that is, so nobody can tell
  whether the v1.2.5 COPYRIGHT matches it, or notice when a toolchain bump changes it.
- **Fix:** record where the version comes from (the Rust release notes or
  `src/ci/docker/scripts/musl-toolchain.sh` at the pinned toolchain's tag), and say in
  the about.hbs comment that this section follows the toolchain.

### N6 (nit): neither the README nor the SPEC line says who holds the copyright
- **Where:** `README.md`, `SPEC.md:6`
- **Scenario:** a user reads the README in an archive (or, after phase 6, on crates.io):
  it never mentions the licence, and no phase plans a "License" section. Someone reusing
  the spec under CC BY 4.0 must attribute "in the manner specified", but the line names
  no licensor.
- **Fix:** a short "License" section in the README (MIT OR Apache-2.0, at your option; the
  spec under CC BY 4.0; the notices file); for the SPEC, "© 2026 The vinex contributors.
  This specification is licensed under CC BY 4.0." Phase 5 or 6 can do it.

## Notes for the human (not findings)

- **U11, MSVC static CRT.** The author's reading holds. No clause asks for a notice. The
  Distributable List covers the merge modules and `VC\redist`, not `libcmt.lib` and the
  other static libraries that dist's default `msvc-crt-static` links. Its "require
  distributors and external end users to agree to terms that protect the Distributable
  Code" requirement isn't met by MIT/Apache-2.0. The UCRT part (`libucrt.lib`) comes from
  the Windows SDK and falls under the SDK's terms, which the Handover didn't read. This
  is the usual situation for statically linked Rust release binaries, and it doesn't
  block an open-source alpha. It is a decision for you, and the phase's Deviations
  list doesn't surface it: put it in the PR description. The alternative,
  dynamic CRT, makes users install the VC++ redistributable.
- **musl's libm.** The Linux binaries pull in musl's `log10`, `log1p` and similar functions,
  whose source headers carry Sun's "provided that this notice is preserved". The bundled
  musl COPYRIGHT names Sun but doesn't quote that text. That is musl's own documented
  practice, and distributions of static musl binaries follow it. Recorded, not raised.

## Verdict

**CHANGES REQUESTED**: one should-fix (S1); six nits (N1–N6).

## Resolution

Fix range `46d947e..f03bc5f` (base `7062fe8`). Each commit made with `<gate> && git
commit -s`; `git rebase --exec '<gate>' 7062fe8` over the seven: 7 × `PASS` (721, 722,
722, 723, 725, 725, 725 tests). CI on `f03bc5f`: see the Handover's addendum.

- **S1: fixed** in `46d947e` and `ae72548`. The standard library section is now "The Rust
  standard library (Apache-2.0)": licensed MIT OR Apache-2.0, used under Apache-2.0 with
  the text in `LICENSE-APACHE` beside the file, "Copyright (c) The Rust Project
  Contributors." (the Rust repository's `COPYRIGHT`), and the crates it is built from
  that the binaries name, each also used under Apache-2.0 (each offers it; crates.io:
  addr2line `Apache-2.0 OR MIT`, gimli and hashbrown `MIT OR Apache-2.0`, miniz_oxide
  `MIT OR Zlib OR Apache-2.0`, rustc-demangle `MIT/Apache-2.0`; `COPYRIGHT-library.html`
  lists no NOTICE file among its crates' notices):
  `addr2line 0.27.1 (Linux, macOS)`, `gimli 0.34.0 (Linux, macOS)`, `hashbrown 0.17.1`,
  `miniz_oxide 0.9.1 (Linux)`, `rustc-demangle 0.1.28`. The list comes from the crate
  source paths in each of the six release binaries of run 48972734785 (Windows names
  only hashbrown and rustc-demangle). It names the Unicode-3.0 section for core's
  Unicode tables, and points to `https://github.com/rust-lang/rust/blob/1.100.1/COPYRIGHT`
  instead of a toolchain file. Two checks: the test
  `the_notices_name_the_standard_library_and_its_crates` (seen failing on the old
  section: heading `(MIT OR Apache-2.0)`) fails if the section, its crates, the
  `LICENSE-APACHE` reference or the Unicode section go missing; and each `build` job runs
  the new `scripts/notices-check.sh` on its binary: every `<crate>-<version>/src/` path
  in it must be a `  - <crate> <version>` line in the notices (test
  `notices_check_reports_crates_the_notices_omit`, seen failing with exit 127; on the
  old notices file it prints the five std crates and exits 1). CI: 20, 20, 19, 19, 18,
  18 crates named on the six targets.
- **N1: fixed** in `2dcfc9e`: `release_targets_and_licences_agree_across_the_configuration`
  compares the three target lists and the two licence lists. Seen failing twice: a target
  dropped from `about.toml` (`assertion failed: about.toml`, five targets against six),
  and `ISC` added to `deny.toml`'s `allow` only.
- **N2: fixed** in `560ef2d`: the script also extracts the archive and reports
  `not a regular file <path>`, `empty <path>` and `unexpected directory <path>/` (the only
  directory allowed is a `.tar.gz`'s `vinex-<target>/`). Each seen failing first (exit 0
  where 1 was expected). `archive_check_reads_a_zip` builds a zip with `zip` and runs the
  zip branch (seen failing with the zip prefix broken). The bsdtar branch was run here on
  the x64 Windows zip with a `PATH` without `unzip`, and in CI on both Windows runners
  (`holds the 5 expected files`). Comparing the archived files' bytes with the
  repository's is not added: the non-empty check and the staleness job cover the cases
  found.
- **N3: fixed** in `a59c0b1`: the step also matches `deny.toml` and
  `.github/workflows/deny.yml`. Tried: against `560ef2d` it checks (`deny.yml` changed),
  against HEAD it skips; this pull request's run logs "this pull request changes the
  dependencies or their policy: checking advisories".
- **N4: fixed** in `b35068f`: a `libmimalloc-sys` clarification names its `LICENSE.txt`
  and `c_src/mimalloc/v3/LICENSE` (it builds v3 unless the `v2` feature is on, which
  vinex doesn't set); the crate is listed once.
- **N5: fixed** in `ae72548`: the section reads "musl libc 1.2.5 (MIT)". Source: Rust
  1.100.1's `src/ci/docker/scripts/musl.sh` (`MUSL=musl-1.2.5`) and
  `musl-toolchain.sh` (`MUSL_VER=1.2.5`, with three CVE patches). The cheap check: the
  toolchain's `self-contained/libc.a` holds the string `1.2.5`; on the musl `build` rows
  a step reads it and requires the notices line `musl libc <version> (MIT)` (CI: `musl in
  …/libc.a: 1.2.5` on both). `about.hbs` says the last two sections follow the toolchain.
- **N6: fixed** in `f03bc5f`: a "Licence" section in the README (copyright © 2026 The
  vinex contributors; the code under MIT or Apache-2.0 at the user's option, as roadmap
  D2 and `Cargo.toml` say, not MIT alone; SPEC.md under CC BY 4.0; the notices file), and
  SPEC.md's line now reads "Copyright © 2026 The vinex contributors. This specification
  is licensed under CC BY 4.0." `calc --check SPEC.md` passes.
- **U11 and musl's libm** (notes for the human): no code change; the Handover's U11
  paragraph now carries both, for the PR description.

