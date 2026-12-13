# Phase 6: Homebrew, and the finished pull request

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 0e9ad75..6346b09 (base 24dcdd0)
- **Date:** 2026-12-13

## Changes
- .github/workflows/release.yml (modified: `global` writes `vinex.rb` and checks the 26 names; new `brew-check`; `draft-release` attests `vinex.rb` and needs `brew-check`)
- scripts/homebrew-formula.sh (new)
- scripts/brew-check.sh (new)
- scripts/verify-assets.sh (modified: `--list`, npm tarball name/version, `vinex.rb` agreement)
- scripts/draft-release.sh (modified: 26 files)
- packaging/homebrew-tap/{README.md,update.sh,.github/workflows/update.yml,.github/workflows/test.yml} (new)
- tests/scripts.rs, tests/release_files.rs (modified)
- README.md, CONTRIBUTING.md, CHANGELOG.md, CLAUDE.md (modified)
- plans/m5-agents-mcp/phase-06-homebrew.md (Handover, H4/H5/H6 steps)

## Gates
- Author's Handover: every commit 0e9ad75..9f016b1 PASS under `git rebase --exec` with the
  full gate (nextest, clippy, fmt, `calc --check SPEC.md`, oracle, Windows clippy); 921
  tests at the tip; Release run 49127313229 and CI run 49127313235 green at `9f016b1`;
  five red runs linked for the new checks (not re-run by the reviewer).

## Checklist
- [x] Delivers what the phase file asks for (tasks 1–5; task 6/H4 pending the human; task 7 kept, H2 not done)
- [x] TDD compliance — the Handover names a red for every new test, mutants for those written after the code
- [x] Matches SPEC.md (no SPEC change; SPEC says nothing about distribution channels)
- [x] Edge cases: CRLF, upper-case hex, text-mode (`  `) and binary-mode (` *`) lines, a path-prefixed name, a missing file, a directory, odd base URLs and versions (all fail closed or are refused, see Scenarios tried)
- [ ] Errors: right code, location and hint (N3: a release without `vinex.rb` is reported as a failed attestation)
- [x] No panics on user input; no unbounded recursion or quadratic paths (8-line and 40-line inputs, read once)

## Scenarios tried (no finding)
- `homebrew-formula.sh` with `sha256.sum` in text mode (`<hex>  <name>`): accepted, same
  formula. CRLF lines: `no line for` ×4, exit 1. Upper-case hex: `malformed line for` ×4,
  exit 1. A line for `sub/vinex-aarch64-apple-darwin.tar.gz`: ignored (the real line is
  used). Missing file or a directory: exit 1. Base URLs `https://a/%23{x}`, `http://`,
  `https:///`, `http://a:b@c`: exit 2. Versions `1.2.3+build`, `1.2.3-`: exit 2.
- H4 step 2 against an empty bare repository: `git clone` warns "empty repository",
  `git switch -c main` succeeds (also with `init.defaultBranch=master`). H4 step 4:
  macOS `base64 -d` decodes GitHub's line-wrapped content.
- `update.sh commit` against a real local remote: a re-run with the same formula prints
  `already vinex <v>` and pushes nothing.
- Tap trust: docs.brew.sh/Tap-Trust confirms that installing a fully qualified name
  trusts only that item on Homebrew 6+, so the README's command and sentence hold.
- `update.yml`: the version reaches `run:` only through `env:` and `check_version`
  limits it to `[0-9A-Za-z.-]`; only `commit` has `contents: write`; `commit` needs both
  matrix legs.
- `brew-check` equivalence: the substitution is literal, and both files come from the
  same generator and `sha256.sum`. Any mode-dependent line other than the four URL
  prefixes shows up in the diff (red run 4).

## Findings

### S1 (should-fix): `update.yml` commits an older version over a newer one
- **Where:** packaging/homebrew-tap/update.sh `commit` (and `fetch`); CONTRIBUTING
  "Making the release" step 8 and H6 step 4, whose example is `0.1.0-alpha.2`.
- **Scenario:** the tap holds `vinex 0.1.0-alpha.3`. Releasing alpha.3, the maintainer
  pastes the documented example and dispatches **Update vinex** with `0.1.0-alpha.2`.
  `fetch` verifies alpha.2's attested files, `test` passes on both runners and `commit`
  pushes `vinex 0.1.0-alpha.2`. Reproduced with `update.sh commit` against a local bare
  remote: alpha.3, then alpha.2 → exit 0, `dd5c018 vinex 0.1.0-alpha.2` on top of
  `7af57ee vinex 0.1.0-alpha.3`. New installs now get the older version. `brew upgrade`
  never downgrades, so existing users notice nothing, and no check reports it.
- **Expected:** a dispatch for a version older than the one in `Formula/vinex.rb` is
  refused (exit 1, naming both versions), unless an explicit input allows it for a
  deliberate rollback. An alternative is to refuse a version that isn't vinex's newest
  published release (`gh release list --exclude-drafts --limit 1`).
- **Fix:** add the guard to `fetch` (it reads the checked-out `Formula/vinex.rb`) with an
  offline test. Use a placeholder in the CONTRIBUTING/H6 examples (`<version>`), or say
  "the version just released".

### S2 (should-fix): the README says Linux needs no glibc, but Homebrew installs glibc and gcc
- **Where:** README.md "Homebrew (macOS and Linux)", just below "The Linux binaries are
  static (musl): no glibc version is needed."; the tap's README.
- **Scenario:** a user on Ubuntu 22.04 runs `brew install vinexhq/tap/vinex` as
  documented. Homebrew also installs its own `glibc` 2.39 and `gcc` 16.2.0 (with
  binutils, gmp, isl, mpfr, libmpc, lz4, xz, zlib-ng-compat, zstd and linux-headers):
  hundreds of MB, for a static musl binary. This is the author's own observation on
  `brew-check (ubuntu-22.04)`, recorded under "For the human". The README promises the
  opposite one paragraph earlier.
- **Expected:** the README (and the tap's README) says that on a Linux whose glibc is
  older than Homebrew's (e.g. Ubuntu 22.04), Homebrew also installs its own glibc and
  gcc, and that the shell installer avoids this.
- **Fix:** one sentence in both READMEs. Answer to the author's question: yes, it
  should say so.

### S3 (should-fix): no procedure for changing the tap's files after H4, and H4 is scheduled before this review's fixes
- **Where:** phase file "HUMAN GATE H4" and task 6; CONTRIBUTING (no section);
  CLAUDE.md ("pushed to `vinexhq/homebrew-tap` by the maintainer").
- **Scenario:** the human does H4 now, as task 6 asks "before this phase ends". The fix
  for S1 (or N1) then changes `packaging/homebrew-tap/update.sh` or `update.yml`. H4
  step 4's read-only `cmp` reports the difference, and the agent "doesn't push". The
  human can't re-run H4: `gh repo create` fails (the repository exists), the clone
  already has `main`, and `git status --short` shows `M`, not "exactly four lines, each
  `A `". The same happens for any later change to `packaging/homebrew-tap/` after the
  merge. `test.yml` runs only on `Formula/**`, so a hand-copied `update.sh` is never
  tested in the tap. The tap then silently runs code that differs from what vinex's
  tests cover.
- **Expected:** H4 happens after the review's fix commits (or the Handover says to
  redo step 4's check after them). There are written steps to update an existing tap
  from `packaging/homebrew-tap/` (clone, copy the four files, `git diff --stat`, commit
  `-s`, push, then the same `cmp` check). CONTRIBUTING says that a change to
  `packaging/homebrew-tap/` must be copied to the tap after the merge.
- **Fix:** reorder task 6 after the review resolution. Add an "Updating the tap's files"
  paragraph to CONTRIBUTING "Releasing" and reference it from H4.

### N1 (nit): `update.yml` dispatched from a branch pushes that branch's commits to the tap's `main`
- **Where:** packaging/homebrew-tap/update.yml `commit` job; update.sh `git push origin HEAD:main`.
- **Scenario:** **Run workflow** has a "Use workflow from" branch selector. If the
  maintainer picks branch `wip` (one unreviewed commit adding `evil.txt` on top of
  `main`), `commit` checks out `wip`, runs `wip`'s `update.sh`, and fast-forwards `main`
  to `wip` plus the formula. Reproduced locally: `main` gains `d50dbf3 unreviewed` and
  `1982bda vinex 0.1.0-alpha.2`.
- **Fix:** `if: github.ref == 'refs/heads/main'` on the jobs, or have `update.sh commit`
  refuse when `HEAD` isn't `origin/main`.

### N2 (nit): `brew-check` installs two of the formula's four branches
- **Where:** release.yml `brew-check` matrix `[macos-15, ubuntu-22.04]`; the tap's
  `update.yml`/`test.yml` use the same matrix. The tap's README claims "Apple silicon and
  Intel; arm64 and x86_64".
- **Scenario:** a generator edit swaps the `url`/`sha256` pairs of `on_intel` and
  `on_arm` inside `on_macos`, and the byte-exact unit test is updated with it.
  `verify-assets.sh` and `update.sh`'s `agrees` pass: each archive still has one `url`
  with `sha256.sum`'s digest, and neither checks which block holds it. `brew-check
  (macos-15)` installs the x86_64 binary on arm64, which runs if Rosetta is present. The
  formula goes out, and Intel Macs get an arm64 binary ("Bad CPU type in executable").
  The Linux arm64 branch is never installed anywhere.
- **Fix:** add `macos-15-intel` (already used by `npm-check`) to `brew-check` and the
  tap's matrices. Or have `agrees`/verify-assets check that the arm block names
  `aarch64` and the intel block `x86_64`.

### N3 (nit): a release without `vinex.rb` is reported as a failed attestation
- **Where:** packaging/homebrew-tap/update.sh `fetch`.
- **Scenario:** a dispatch with `0.1.0-alpha.1` (a release made before `vinex.rb`
  existed). `gh release download --pattern vinex.rb --pattern sha256.sum` downloads
  only `sha256.sum` and succeeds. The next message is `update: the attestation of
  vinex.rb does not verify`, which suggests tampering when the file simply doesn't
  exist.
- **Fix:** after the download, check that both files exist, and say
  `release v<v> has no vinex.rb`.

### N4 (nit): stale count in publish.yml
- **Where:** .github/workflows/publish.yml:94, "Case 27: the release holds the 18 assets".
- **Scenario:** the phase updates every other list and comment to 26 (and CONTRIBUTING
  fixes its own stale "18"). Someone reading `verify-attestations` is told 18 while
  `verify-assets.sh` enforces 26.
- **Fix:** "the 26 assets".

### N5 (nit): CONTRIBUTING step 8 isn't conditional on `publish.yml`'s checks
- **Where:** CONTRIBUTING "Making the release" step 8; H6 step 4.
- **Scenario:** `verify-attestations` is red (e.g. a swapped npm tarball, so a wrong
  release). Steps 5 and 7 are explicitly gated ("If they are green, approve
  `crates-io`"), but step 8 is not. The maintainer dispatches the tap update anyway, and
  the release's formula goes live while crates.io and npm are held back.
- **Fix:** "Once `verify-release` and `verify-attestations` are green" at the start of
  step 8.

### N6 (nit): the uninstall instructions leave the tap and its trust behind
- **Where:** README.md Homebrew section.
- **Scenario:** a user follows "Uninstall with `brew uninstall vinex`". `brew tap` still
  lists `vinexhq/tap`, and `brew trust` still lists the formula.
- **Fix:** "then `brew untap vinexhq/tap` to remove the tap".

**Counts:** 0 blockers, 3 should-fix, 6 nits. **CHANGES REQUESTED**

## Resolution


Fix commits, each gated at commit (`<gate> && git commit -s`), then `git rebase --exec`
over the fix range only. The gate results, test counts and red runs are in the phase
file's Handover, "Review fixes".

- **S1 — fixed, `d9c67e0`.** `update.sh` refuses a version older than the tap's
  formula:
  - `fetch` refuses it before downloading anything (`update: the tap has vinex
    0.1.0-alpha.3, newer than 0.1.0-alpha.2: dispatch the version just released`,
    exit 1). `commit` refuses it again before copying, since the tap may have changed
    in between.
  - Versions are ordered as SemVer orders them. `tap_update_fetch_orders_versions_as_semver_does`
    walks 23 versions: SemVer's §11 example, 0.9 → 0.10, `1.0.1-9` → `1.0.1-10`, and
    20-digit numbers that a double can't tell apart. It was seen failing with three
    mutants: numbers compared as doubles, words before numbers, a longer prerelease
    not after a shorter one.
  - A tap formula whose version can't be read is refused, not taken as older.
  - The same version still passes (a re-run).
  - A deliberate rollback stays a revert by hand in the tap (CONTRIBUTING, Recovery).
  - The docs no longer give a version to paste: CONTRIBUTING step 8 and the tap's
    README say "the version just released" (`45eb3e0`). H6 step 4 keeps
    `0.1.0-alpha.2`, which is that release.
- **S2 — fixed, `45eb3e0`.**
  - README: "installed this way, vinex needs no glibc" now applies to the shell
    installer only.
  - The Homebrew section says Homebrew may also install its own `glibc` and `gcc`
    (several hundred MB, seen on Ubuntu 22.04) for a formula without bottles, and
    points to the shell installer.
  - The tap's README says the same.
- **S3 — fixed, `45eb3e0` and the plans commit.**
  - CONTRIBUTING gains "The Homebrew tap's files": creating the tap once (repository
    and settings), then one copy procedure for the first time and every change after.
  - The procedure was run against local bare repositories:
    - empty: four `A` lines and a root commit on `main`;
    - the same again: nothing listed, no commit;
    - after a change to `update.sh`: one `M` line, one commit.
  - It ends with a byte-for-byte check (`gh api … | base64 -d | cmp -s`). CLAUDE.md's
    `packaging/` row points to the section.
  - Task 6 (H4) now comes after this review's fixes, and its steps are this procedure.
  - **The tap doesn't run `update.sh`'s offline tests**, which is not cheap:
    - They are Rust tests in `tests/scripts.rs`, driving `update.sh` through stub `gh`
      and `brew` and a bare git origin.
    - Running them in the tap means building vinex's test crate there, or porting about
      30 tests to shell. Either way, a second copy of the tests that would drift from
      the first.
    - Instead, the tap must run the tested bytes, checked by the procedure's `cmp`.
    - Every `update.yml` run exercises `fetch`, `test` and `commit` for real.
- **N1 — fixed, `b7a202f`.**
  - `commit` refuses unless HEAD is `refs/remotes/origin/main` (`update: HEAD is not
    the tap's main: dispatch update.yml from main`). Tested with the reviewer's
    scenario: a `wip` branch with an unreviewed commit, after which `origin` is
    unchanged.
  - The guard sits where the push happens. A run from another branch also uses that
    branch's `update.yml` and `update.sh`, so no guard holds against a branch made to
    remove it. Against picking the wrong branch by mistake, which is the scenario, it
    holds.
  - CONTRIBUTING step 8 and the tap's README say "from `main`".
- **N2 — fixed, `dde50d1` and `b1272fc`.**
  - `brew-check` and the tap's `update.yml` and `test.yml` now run on `macos-15`,
    `macos-15-intel`, `ubuntu-22.04` and `ubuntu-22.04-arm`: one runner per branch of
    the formula.
  - `ubuntu-22.04-arm` has Homebrew 7.0.20 and arm64 bottles of glibc and gcc. The
    image notes said it had no Homebrew; a probe run showed otherwise.
  - `brew_installs_run_on_every_branch_of_the_formula` holds the three matrices to the
    same four runners.
  - **Red runs:**
    - Swapped macOS blocks, Release [49131430213](https://github.com/vinexhq/vinex/actions/runs/49131430213):
      `brew-check (macos-15-intel)` was red at `brew test` with `…/bin/vinex: Bad CPU
      type in executable`.
    - The same run shows the scenario was already caught once: `brew audit --strict`
      was red on **both** macOS runners, with `Binaries built for a non-native
      architecture were installed into vinex's prefix`. Apple silicon's `brew test`
      passed through Rosetta.
    - Swapped Linux blocks, Release [49132682749](https://github.com/vinexhq/vinex/actions/runs/49132682749):
      `brew-check (ubuntu-22.04-arm)` was red at `brew test` with `…/bin/vinex: Exec
      format error`, and at the audit.
- **N3 — fixed, `b7a202f`.** After the download, `fetch` checks both files exist:
  `update: release v0.1.0-alpha.2 has no vinex.rb` (or `sha256.sum`).
- **N4 — fixed, `45eb3e0`.** publish.yml: "the 26 assets".
- **N5 — fixed, `45eb3e0`.** Step 8 starts "Once `verify-release` and
  `verify-attestations` are green (step 4), and the tap's files are those of the
  release's commit". H6 step 4 says the same.
- **N6 — fixed, `45eb3e0`, then `57b88a1`.**
  - Both READMEs: `brew uninstall vinex` (which also drops the formula's trust), then
    `brew untap vinexhq/tap`.
  - Why no `brew untrust`: a probe on the runners printed the trust store after each
    clean-up stage. `brew install vinexhq-check/tap/vinex` recorded `Trusted formula
    vinexhq-check/tap/vinex`, and `brew uninstall` removed the entry, on Linux
    (Homebrew 7.0.20) and on macOS (7.0.19). `brew untrust` on the tap then printed
    `Not trusted tap`.
  - `dde50d1` had first added `brew untrust` and a trust check to `brew-check.sh
    cleanup`. `57b88a1` removed both: the check was vacuous, since the clean-up step
    tolerates failure.
