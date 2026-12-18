# Phase 6: Homebrew, and the finished pull request

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), lets an agent connect vinex
with one block of configuration and makes vinex installable where agent users already
are: `npx -y vinex@<version> mcp --root …` and `brew install vinexhq/tap/vinex`. Every
channel is built from the release archives that M4's release run builds and attests. The
design is `plans/m5-agents-mcp.md`, signed off on 2026-12-12 (draft 3, `fa2b2e3`) with
every recommendation. This file holds everything phase 6 needs; you don't need to read
the design or the other phase files.

**What already exists when this phase starts** (phases 1–5, on `feat/mcp-server`, with a
draft pull request open since phase 2):
- `vinex mcp --root <dir>` serves six tools (`vinex_eval`, `vinex_get`, `vinex_set`,
  `vinex_check`, `vinex_calc`, `vinex_inputs`); `vinex agent-instructions` exists; the
  fuzz target `mcp` runs in CI's `fuzz` job.
- npm packaging:
  - `scripts/npm-packages.sh` and `scripts/npm-publish.sh` (with `--expect`);
  - the seven npm tarballs, attested release assets built in `release.yml`'s `global` job;
  - the jobs `npm-check` (×6), `npm-pack-alpha1` and `npm-check-alpha1`;
  - `publish.yml`'s `publish-npm` and `verify-npm`, whose logic is in `scripts/verify-npm.sh`.
- The crate's version is **`0.1.0-alpha.2`**, and `CHANGELOG.md` has its section (phase
  5). The README's MCP configurations name `vinex@0.1.0-alpha.2`.
- A release run (`release.yml` dispatched on `main`, by the human only) builds **25
  files**: M4's 18 plus the seven npm tarballs. `release.yml`'s `draft-release`
  attests all 25 and drafts the release (`scripts/draft-release.sh`).
  `publish.yml`'s `verify-attestations` checks them (`scripts/verify-assets.sh`). The
  three lists of files (the `attest-build-provenance` `subject-path` in `release.yml`,
  `files=` in `draft-release.sh`, `files=` in `verify-assets.sh`) name the same 25.

**Phase 6 delivers the Homebrew channel and finishes the feature:**
1. `scripts/homebrew-formula.sh`, our formula generator (design D11). `global` uses it to
   write `vinex.rb`, which becomes the **26th** attested release asset (D10).
2. `brew-check` on every run: `macos-15` and `ubuntu-22.04` install the run's formula
   from a local server, test it, audit the formula that will be published, and check the
   two formulas differ only in their URL prefix.
3. `packaging/homebrew-tap/`: the tap repository's initial files. Its `update.yml` is
   dispatched by the human per release. It fetches, verifies and tests the published
   `vinex.rb` before committing it (D12). Its logic is in `update.sh`, tested offline.
4. CONTRIBUTING's "Releasing" gains npm and the tap. The README gains the Homebrew
   install. The CHANGELOG records the tap.
5. **HUMAN GATE H4** (task 6): the human creates `vinexhq/homebrew-tap` and pushes its
   files.
6. The finish: the alpha.1 npm jobs are removed if H2 is done. Then the retrospective,
   rebase, PR description, a ready PR, green CI, and STOP. **HUMAN GATES H5 and H6** come
   after the pull request.

**Depends on:** phases 1–5 (all reviewed and resolved). H2 (alpha.1 on npm, trusted
publishing, the `npm` environment) should be done; task 7 says what to do if it isn't.
H3 (client checks) is done after phase 5. **Base:** the commit that closes phase 5.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD, one test at a time: every script
  behaviour below is one test in `tests/scripts.rs` (or `tests/release_files.rs`), seen
  failing for the right reason before the code that makes it pass.
- **Every commit:** `git commit -s`, message `<type>(<scope>): <description>`, the
  configured identity (Vinicius Dacal), body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (the `Signed-off-by` follows
  it). Never bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Save it as a script outside the repository
  (`/private/tmp/m5p6/gate.sh`). Before relying on it, see it exit non-zero once with a
  step made to fail:

  ```bash
  #!/usr/bin/env bash
  set -euo pipefail
  log=/private/tmp/m5p6/gate.log
  cargo nextest run >"$log" 2>&1 \
    && cargo clippy --all-targets -- -D warnings >>"$log" 2>&1 \
    && cargo fmt --all -- --check >>"$log" 2>&1 \
    && cargo run -q -- calc --check SPEC.md >>"$log" 2>&1 \
    && python3 -I scripts/oracle.py --check tests/builtins/ >>"$log" 2>&1 \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings >>"$log" 2>&1 \
    && echo PASS
  ```

  Commit with `<gate> && git commit -s …`. Before review, check every commit of the phase
  with `git rebase --exec '<gate>' <phase base>` and record per-commit `PASS` and test
  counts in the Handover.
- **Tests never touch the developer's machine**:
  - a test that runs a script gives it a scratch `HOME`, `TMPDIR` and working directory;
  - stubs (`gh`, `brew`, `git`) go first on `PATH` and log their calls to a file;
  - a test that runs the real `git` clears inherited `GIT_*` variables (`isolated()` in
    `tests/scripts.rs`);
  - no test runs the real `brew` or reaches the network.
- **Scripts:** POSIX `sh`, as the existing `scripts/*.sh` (`set -u`, `set -f`, exit 1 on a
  failed check, exit 2 on a usage error). They pass `shellcheck`. Workflows pass
  `actionlint`.
- **Workflow rules** (M4's, unchanged):
  - `permissions: {}` at the top, and each job lists only what it needs;
  - `persist-credentials: false` on every checkout, except the tap's `commit` job;
  - no `secrets:` other than the job's own token;
  - actions pinned by SHA, reusing the pins already in this repository:
    - `actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1` (v7.0.1);
    - `actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9` (v7.0.2);
    - `actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333` (v8.0.2);
    - `actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8` (v4.2.2).
- **Workflow files can't be tested locally.** Each push is followed by reading the run
  (`gh run view <id> --log-failed`), and the result goes in the Handover. Before pushing,
  run what can run on this machine (task 3: `brew-check.sh` against a local `dist build`
  on macOS).
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish a
  release, create a repository or token, log in to npm, or push to the tap. Human gates
  are marked **HUMAN GATE**, and agents stop there.
- No new crate. Homebrew is the runner's own (U6 below).
- Every **user-visible deviation** from this plan or the design is listed for the human
  at the end of the phase, and recorded in the design doc.

## Reference material (inline)

### Why our own generator, not dist's (design §13 Q2, D11)

dist 0.34.0 can write a Homebrew formula (`installers = ["homebrew"]`). In the design's
POC:
- its formula had **no `test do` block**;
- it carried `BINARY_ALIASES` for targets vinex doesn't build (`*-windows-gnu`,
  `*-linux-gnu`, `*-musl-dynamic`);
- it embedded a `sha256` only for targets whose per-target manifest the global build
  saw.

A 40-line generator from `sha256.sum`, with a test block and tested offline, is smaller
than adapting dist's. So `dist-workspace.toml` does **not** gain `"homebrew"`.

### `sha256.sum` (input)

`global` writes it with `dist build --artifacts=global`, into `target/distrib/`. It has
one line per archive, `<64 hex digits> *<name>` (dist's format), and the file ends with an
empty line:

```
3f…(64)… *vinex-aarch64-apple-darwin.tar.gz
9c…(64)… *vinex-x86_64-apple-darwin.tar.gz
1a…(64)… *vinex-aarch64-unknown-linux-musl.tar.gz
7d…(64)… *vinex-x86_64-unknown-linux-musl.tar.gz
5e…(64)… *vinex-aarch64-pc-windows-msvc.zip
b2…(64)… *vinex-x86_64-pc-windows-msvc.zip
```

It may also name `source.tar.gz`. The generator reads only the four Unix archives' lines.
Each Unix archive holds a single directory `vinex-<target>/` with `vinex`, `README.md`,
`CHANGELOG.md`, `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD-PARTY-NOTICES.txt` (M4 case 18).
Homebrew enters that directory before `install` runs.

### `scripts/homebrew-formula.sh`

```
sh scripts/homebrew-formula.sh <version> <sha256.sum> [<base-url>]
```

- `<version>`: `X.Y.Z` or `X.Y.Z-<pre>` (`^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$`);
  anything else → exit 2.
- `<base-url>` defaults to `https://github.com/vinexhq/vinex/releases/download/v<version>`.
  `brew-check` passes `http://127.0.0.1:<port>`. A trailing `/` is refused (exit 2).
- The formula goes to stdout and nothing else is written.
- Exit 1, naming each problem on stderr:
  - one of the four archives has no line in `sha256.sum`, or more than one
    (`sha256.sum: no line for vinex-x86_64-apple-darwin.tar.gz`);
  - an archive's line is malformed (not 64 lowercase hex digits, a space, `*` or a
    space, then the name).
- It reads `sha256.sum` once (≤ 20 lines), so it is linear. **Timing:** < 100 ms per
  run, and the task's tests together run in < 5 s (debug).

**The formula, exactly** (`<v>`, `<base>` and the four `<sha:…>` are substituted;
two-space indentation; a final newline):

```ruby
# Generated by scripts/homebrew-formula.sh for vinex <v>. Do not edit:
# each release's attested vinex.rb replaces this file.
class Vinex < Formula
  desc "Plain-text, reactive calculations with exact arithmetic, units and currencies"
  homepage "https://github.com/vinexhq/vinex"
  version "<v>"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    on_arm do
      url "<base>/vinex-aarch64-apple-darwin.tar.gz"
      sha256 "<sha:vinex-aarch64-apple-darwin.tar.gz>"
    end
    on_intel do
      url "<base>/vinex-x86_64-apple-darwin.tar.gz"
      sha256 "<sha:vinex-x86_64-apple-darwin.tar.gz>"
    end
  end

  on_linux do
    on_arm do
      url "<base>/vinex-aarch64-unknown-linux-musl.tar.gz"
      sha256 "<sha:vinex-aarch64-unknown-linux-musl.tar.gz>"
    end
    on_intel do
      url "<base>/vinex-x86_64-unknown-linux-musl.tar.gz"
      sha256 "<sha:vinex-x86_64-unknown-linux-musl.tar.gz>"
    end
  end

  def install
    bin.install "vinex"
    prefix.install "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt"
  end

  test do
    assert_equal "vinex #{version}", shell_output("#{bin}/vinex --version").strip
    assert_equal "2", shell_output("#{bin}/vinex eval '1 + 1'").strip
  end
end
```

Notes:
- **`version` is explicit.** The archive names carry no version. Homebrew may read
  `0.1.0` (without `-alpha.2`) from the release URL's path. Then `brew test` would compare
  `vinex 0.1.0-alpha.2` with `vinex 0.1.0`, and the local URL has no version at all. The
  line is the same in both modes, so the URL-equivalence check still holds.
- **Linux takes the musl archives:** they are static and run under Homebrew on any glibc
  (M4 case 14).
- `README.md` and `CHANGELOG.md` are installed into the prefix by Homebrew itself (its
  "metafiles"). `THIRD-PARTY-NOTICES.txt` is not a metafile name, so it is installed
  explicitly, with the licences beside it.
- `desc` follows `brew audit`'s rules: no leading article, no trailing period, no formula
  name, ≤ 80 characters.

### `vinex.rb` as a release asset (design D10)

- **`global` writes the file.** It adds one step after "Build the installers":
  `sh scripts/homebrew-formula.sh "$VERSION" target/distrib/sha256.sum >
  target/distrib/vinex.rb`. `VERSION` is `releases[0].app_version` from
  `target/distrib/dist-manifest.json`. The `dist` artifact then has 26 files.
- **The same step checks the list.** It checks that `target/distrib/` holds exactly the 26
  names, using the list shared with the scripts below. This is the evidence on every pull
  request: agents can't run a release, and `draft-release` runs only when the human
  dispatches on `main`.
- **`draft-release`** attests 26 files: `vinex.rb` joins `subject-path`.
  `scripts/draft-release.sh` drafts and re-checks 26.
- **`scripts/verify-assets.sh`** (run by `publish.yml`'s `verify-attestations` at H6)
  expects 26 and verifies `vinex.rb`'s attestation like the others. It also checks
  `vinex.rb` agrees with the release:
  - its four `sha256 "…"` values equal `sha256.sum`'s lines for the four Unix archives;
  - its four `url` lines start with
    `https://github.com/vinexhq/vinex/releases/download/v<version>/`;
  - its `version` line is `version "<version>"`.

  An attestation binds bytes, not meaning: an attested `vinex.rb` from another run would
  pass it.
- `vinex.rb` is **not** listed in `sha256.sum`. That file is dist's, and `vinex.rb` is made
  from it after it is written. Its attestation covers it.
- The release body's install tables come from dist and don't mention Homebrew; the README
  does (task 5).

### `brew-check` (new job in `release.yml`)

| | |
|---|---|
| Needs | `global` |
| Runs on | matrix `macos-15`, `ubuntu-22.04`; `fail-fast: false` |
| Events | every run (`pull_request`, `push` to `main`, dispatch) |
| Permissions | `contents: read` |
| Env | `HOMEBREW_NO_AUTO_UPDATE=1`, `HOMEBREW_NO_ANALYTICS=1`, `HOMEBREW_NO_ENV_HINTS=1`, `HOMEBREW_NO_INSTALL_CLEANUP=1` |

Steps (each its own step, so each can be made red on its own):

1. Download the `dist` artifact. Find `brew`:
   - on macOS it is on `PATH`;
   - on `ubuntu-22.04` it is at `/home/linuxbrew/.linuxbrew/bin/brew`, so run
     `eval "$(/home/linuxbrew/.linuxbrew/bin/brew shellenv)"` and pass `PATH` on through
     `GITHUB_PATH`;
   - `brew` absent → the step **fails**. It never skips (U6).
2. Start a server: `python3 -I -m http.server --bind 127.0.0.1 <port> --directory <dist>`
   in the background, with its log to a file.
3. **URL equivalence** (design S14):
   - `sh scripts/brew-check.sh equivalence --dist <dist> --version <v> --base
     http://127.0.0.1:<port>`;
   - it generates the local formula and replaces the base in it with
     `https://github.com/vinexhq/vinex/releases/download/v<v>`;
   - the result must equal `<dist>/vinex.rb` byte for byte, or the diff is printed and the
     step fails.

   This shows the formula installed here and the one published differ only in the four
   URLs' prefix.
4. **Install:** `sh scripts/brew-check.sh install --dist <dist> --version <v> --base
   http://127.0.0.1:<port>`.
   - It runs `brew tap-new --no-git vinexhq-check/tap`, writes the local formula to that
     tap's `Formula/vinex.rb`, and runs `brew install --formula vinexhq-check/tap/vinex`.
   - It then checks that `$(brew --prefix vinex)/LICENSE-MIT`, `LICENSE-APACHE` and
     `THIRD-PARTY-NOTICES.txt` exist.
5. **Test:** `sh scripts/brew-check.sh test` runs `brew test vinexhq-check/tap/vinex`.
6. **Audit:** `sh scripts/brew-check.sh audit --dist <dist>`.
   - It replaces the tap's `Formula/vinex.rb` with **`<dist>/vinex.rb`**, the formula that
     will be published, and runs `brew audit --strict --formula vinexhq-check/tap/vinex`.
   - The audit runs offline (no `--online`), so the GitHub URLs aren't fetched.
   - Auditing the release-mode file checks the bytes users get. It also avoids an audit
     complaint about `http://127.0.0.1` URLs.
7. Always (`if: always()`): stop the server, `brew uninstall vinex`, `brew untap
   vinexhq-check/tap`, and print the server log.

**U6 — Homebrew on `ubuntu-22.04`.** If it is missing, or fails for a reason unrelated to
vinex:
- first fallback: install Homebrew in the job from its installer, pinned by commit and
  checked by digest;
- second fallback: macOS only, with Linux covered by the tap's `update.yml` at H6. This is
  a deviation and is recorded.

**Timing:** each `brew-check` job finishes within 15 minutes (`timeout-minutes: 15`).
`brew-check.sh`'s offline tests take < 5 s together.

### `packaging/homebrew-tap/` (the tap's initial files)

These files are written here and copied as the root of `vinexhq/homebrew-tap` by the
human at H4. They don't run in this repository: GitHub reads only the root `.github/`.

```
packaging/homebrew-tap/
├── README.md
├── update.sh
└── .github/workflows/
    ├── update.yml
    └── test.yml
```

`Formula/vinex.rb` is not among them; `update.yml` writes it at the first release (H6).

**`update.sh`** (POSIX sh, run from the tap's root):

```
sh update.sh fetch  <version> <out-dir>
sh update.sh test   <formula>
sh update.sh commit <formula> <version>
```

- **`fetch`** checks `<version>` (the same pattern as above; exit 2 otherwise), then:
  1. `gh release download v<version> --repo vinexhq/vinex --pattern vinex.rb --pattern
     sha256.sum --dir <out-dir>`;
  2. `gh attestation verify <out-dir>/<f> --repo vinexhq/vinex --signer-workflow
     vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` for `f` in
     `vinex.rb` and `sha256.sum`;
  3. checks the four `sha256 "…"` values of `vinex.rb` equal `sha256.sum`'s four Unix
     archive lines, the four URLs start with
     `https://github.com/vinexhq/vinex/releases/download/v<version>/`, and the formula has
     `version "<version>"`.

  Any failure → exit 1, naming it. Nothing is written outside `<out-dir>`.
- **`test`** runs `brew tap-new --no-git vinexhq-update/tap`, copies `<formula>` to its
  `Formula/vinex.rb`, then:
  - `brew install --formula vinexhq-update/tap/vinex`, which downloads from the public
    release;
  - `brew test vinexhq-update/tap/vinex`;
  - `brew audit --strict --formula vinexhq-update/tap/vinex`;
  - always `brew untap` at the end.

  It stops at the first failure and exits 1.
- **`commit`** copies `<formula>` to `Formula/vinex.rb`.
  - Unchanged (`git diff --quiet`) → it prints `Formula/vinex.rb is already vinex <version>`
    and exits 0.
  - Changed → it runs `git add Formula/vinex.rb`,
    `git commit -m "vinex <version>"` (author `github-actions[bot]`, set with
    `-c user.name=… -c user.email=41898282+github-actions[bot]@users.noreply.github.com`),
    and `git push origin HEAD:main`.
  - A failing `git` → exit 1.

**`update.yml`** (`workflow_dispatch`, input `version`, required, text):
- `permissions: {}`;
- `concurrency: { group: update, cancel-in-progress: false }`;
- jobs:

| Job | Needs | Runs on | Permissions | Steps |
|-----|-------|---------|-------------|-------|
| `fetch` | — | `ubuntu-latest` | `contents: read`, `attestations: read` | checkout (no credentials); `sh update.sh fetch "$VERSION" out` (`GH_TOKEN: ${{ github.token }}`; `VERSION` from the input via `env:`, never interpolated into the script); upload `out/vinex.rb` as artifact `formula` |
| `test` | `fetch` | matrix `macos-15`, `ubuntu-22.04` (`fail-fast: false`) | `contents: read` | checkout; brew on `PATH` as in `brew-check`; download `formula`; `sh update.sh test formula/vinex.rb` |
| `commit` | `fetch`, `test` | `ubuntu-latest` | `contents: write` | checkout **with** credentials (it pushes); download `formula`; `sh update.sh commit formula/vinex.rb "$VERSION"` |

The tests run inside `update.yml`, before `commit`, because a push made with
`GITHUB_TOKEN` starts no workflow run (GitHub's rule). A `test.yml` triggered by
`update.yml`'s push would never run, so the formula would go live untested (design S15).
`commit` runs only if both `test` jobs passed, since a failed matrix leg fails `test`. No
credential crosses repositories: the tap's own token pushes to the tap, and the release is
public.

**`test.yml`** runs on `push` and `pull_request` touching `Formula/**`, which only a
person's push or PR can trigger. It runs `sh update.sh test Formula/vinex.rb` on
`macos-15` and `ubuntu-22.04`, with `contents: read`.

**`README.md` (tap):**
- `brew install vinexhq/tap/vinex`. The fully qualified name also trusts this one formula;
  Homebrew 6 requires trust for third-party taps.
- What the tap is: one formula, the latest vinex release, alphas included. Homebrew keeps
  one version per formula.
- How it is updated: the maintainer dispatches `update.yml` with a version. It verifies
  the release's attested `vinex.rb` and installs and tests it on macOS and Linux before
  committing. Don't edit `Formula/vinex.rb` by hand.
- Windows users: the PowerShell installer or npm (link to the vinex README).
- Licence: the formula file is under the same licence as vinex (MIT OR Apache-2.0).

### New CI checks and how each is made red once (phases.md)

Each is seen red **for its own reason** on a temporary commit that is pushed and then
dropped (`git push --force-with-lease`). The Handover links each red run. Every check
inside `brew-check` is its own step, so each is made red on its own:

| New check | Made red by (pushed, then dropped) |
|---|---|
| `brew-check` install | one `sha256` in the generated formula altered |
| `brew-check` test | the `test do` block expecting `vinex 0.0.0` |
| `brew-check` audit | a planted `brew audit --strict` offence (a `desc` ending in a period) |
| `brew-check` URL equivalence (S14) | the local mode adding a `version` line the release mode lacks (a second `version` line, emitted only with a `<base-url>`) |
| `verify-assets.sh` with `vinex.rb` | `vinex.rb` left out of the release assets |

How to plant each one:
- **install:** `homebrew-formula.sh` flips the last hex digit of the first `sha256`, but
  only with a `<base-url>`. The equivalence step then also goes red, but `brew install`
  fails with `SHA256 mismatch`, which is the evidence for this row.
- **audit:** the planted `desc` ends in `.` in both modes.
- **`verify-assets.sh`:** it runs only in `publish.yml` after a real release, which no
  agent can cause. Its red is shown in two places, and the Handover links the run:
  - offline, by test `verify_assets_fails_when_vinex_rb_is_missing` (task 2);
  - on the pushed commit, where `global`'s list check fails with `missing asset vinex.rb`
    once the planted commit stops writing it.

`tap update.yml` and `test.yml` run first in the tap, at H6. They can't be seen red
before then. Their logic is `update.sh`'s, tested offline (task 4), which
design-and-planning.md requires for jobs that run only at a human gate. The Handover says
so.

### Human gates around this phase

| Gate | Where | Who does what |
|------|-------|---------------|
| H2 | after phase 2 (should be done) | the human published alpha.1's npm packages, set up trusted publishing and the `npm` environment. Task 7 checks the Handover of phase 2 for it |
| H3 | after phase 5 (done) | client checks |
| **H4** | **task 6, before this phase ends** | the human creates `vinexhq/homebrew-tap` and pushes `packaging/homebrew-tap/`'s files; the agent only prepares and then reads |
| **H5** | after the PR is ready (task 9) | required checks, review, merge |
| **H6** | after H5 (task 10) | the alpha.2 release: GitHub, crates.io, npm, the tap |

## E2E acceptance (phase 6 part)

The MCP E2E test (`tests/mcp.rs`) has an empty `PENDING` list since phase 5. It must stay
green. This phase's acceptance is CI and the offline script tests:

| # | Where | Input | Expected |
|---|-------|-------|----------|
| brew-1 | `tests/scripts.rs` | `homebrew-formula.sh 0.1.0-alpha.2 <fixture sha256.sum>` | stdout byte-equal to the formula above with the fixture's digests and the GitHub base |
| brew-2 | `brew-check` (×2) | the run's archives from `127.0.0.1` | install, test and audit green; the URL-equivalence step green |
| brew-3 | `global` | the run's `target/distrib/` | exactly 26 files; `vinex.rb`'s four digests equal `sha256.sum`'s |
| brew-4 | `tests/scripts.rs` | `update.sh` against stub `gh`/`brew`/`git` | the behaviours of task 4 |
| brew-5 | the tap, at H6 | `update.yml` with `0.1.0-alpha.2` | `fetch`, `test` ×2 and `commit` green; `brew install vinexhq/tap/vinex` → `vinex 0.1.0-alpha.2` |

## Tasks

### Task 1: The formula generator (brew-1)

**Files:**
- `scripts/homebrew-formula.sh` (new)
- `tests/scripts.rs` (modified)

**What to implement:** the script exactly as in "Reference material". Write the tests one
at a time, each seen failing first. Build the fixture `sha256.sum` inside the test, as
`DraftFixture` does: six archives plus `source.tar.gz`, `*` separators, a final empty
line.

**Acceptance criteria:**
- [x] `homebrew_formula_writes_the_release_formula`: stdout equals the expected text
      byte for byte, with the base
      `https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.2`; exit 0;
      stderr empty.
- [x] `homebrew_formula_with_a_base_url_changes_only_the_url_prefix`: with
      `http://127.0.0.1:8000`, the output equals the release formula once that prefix is
      replaced; exactly four lines differ.
- [x] `homebrew_formula_names_an_archive_missing_from_sha256_sum`: a fixture without
      `vinex-x86_64-apple-darwin.tar.gz` → exit 1, stderr
      `sha256.sum: no line for vinex-x86_64-apple-darwin.tar.gz`, stdout empty.
- [x] `homebrew_formula_refuses_a_duplicated_or_malformed_line`: a repeated archive line,
      and a 63-digit digest → exit 1, each named.
- [x] `homebrew_formula_exits_2_on_a_bad_version_or_usage`: `0.1`, `v0.1.0`, a missing
      argument, a base ending in `/` → exit 2 with a `usage:` line.
- [x] Timing: `cargo nextest run homebrew_formula` < 5 s; one run of the script < 100 ms
      (`time`, recorded).
- [x] `shellcheck scripts/homebrew-formula.sh` clean; on macOS `brew style` isn't needed
      (`brew-check` audits).

### Task 2: `vinex.rb`, the 26th attested release asset (brew-3)

**Files:**
- `.github/workflows/release.yml` (modified: `global`'s new step; `draft-release`'s
  `subject-path`)
- `scripts/draft-release.sh` (modified: the list)
- `scripts/verify-assets.sh` (modified: the list; the `vinex.rb` checks)
- `tests/scripts.rs` (modified: `RELEASE_FILES` gains `vinex.rb`; the fixture writes a
  consistent `vinex.rb` with `homebrew-formula.sh`; new tests)

**What to implement:**
- `global`'s step: it reads the version from the manifest
  (`python3 -I -c '…["releases"][0]["app_version"]'`), writes `vinex.rb`, then checks that
  `target/distrib/` holds exactly the 26 names (it reads the list from
  `scripts/verify-assets.sh --list`, a new flag that prints `files` and exits 0).
- `draft-release`: `vinex.rb` joins `subject-path`.
- The scripts' lists gain `vinex.rb`.
- `verify-assets.sh` gains the three `vinex.rb` checks ("Reference material").
- `verify-assets.sh` also binds each `npm-*.tgz` to its name (phase 2 review N4: an
  attestation binds no name, and the seven tarballs aren't in `sha256.sum`): it reads
  `package/package.json` from each and checks `name` is the asset's package
  (`npm-vinex.tgz` → `vinex`, `npm-vinex-<key>.tgz` → `@vinexhq/vinex-<key>`) and
  `version` is the release's. `npm-publish.sh` checks the same before any npm call, so
  this moves the refusal to `verify-attestations`, before the `npm` environment's
  approval.

**Acceptance criteria:**
- [x] `release_file_lists_agree`: the 26 names in `release.yml`'s `subject-path`,
      `draft-release.sh`'s `files` and `verify-assets.sh --list` are the same set, with
      no duplicates. Seen failing with one list lacking `vinex.rb`.
- [x] The existing `draft_release_*` and `verify_assets_*` tests pass with 26 files.
- [x] `verify_assets_fails_when_npm_tarballs_are_swapped`: the fixture's
      `npm-vinex-linux-x64.tgz` and `npm-vinex-linux-arm64.tgz` swapped → exit 1, stderr
      `npm-vinex-linux-arm64.tgz is @vinexhq/vinex-linux-x64, not @vinexhq/vinex-linux-arm64`.
- [x] `verify_assets_fails_when_vinex_rb_is_missing`: stderr `missing asset vinex.rb`,
      exit 1.
- [x] `verify_assets_fails_when_vinex_rb_disagrees_with_sha256_sum`: one digest changed
      in `vinex.rb` → exit 1, stderr
      `vinex.rb: sha256 for vinex-aarch64-apple-darwin.tar.gz is not sha256.sum's`.
- [x] `verify_assets_fails_when_vinex_rb_names_another_version`: URLs for `v0.1.0-alpha.1`
      in a `0.1.0-alpha.2` release → exit 1, naming the URL.
- [x] On the pushed branch, `global`'s log lists 26 files, and the `dist` artifact holds
      `vinex.rb`, which equals `homebrew-formula.sh` run locally on the artifact's
      `sha256.sum` (checked by hand, recorded).
- [x] Timing: the lists are ≤ 30 names. The new tests run in < 5 s together.

### Task 3: `brew-check` (brew-2)

**Files:**
- `scripts/brew-check.sh` (new: subcommands `equivalence`, `install`, `test`, `audit`,
  `cleanup`)
- `.github/workflows/release.yml` (modified: the `brew-check` job)
- `tests/scripts.rs` (modified)

**What to implement:** the job and the script as in "Reference material". The script
calls `brew` and `sh scripts/homebrew-formula.sh`; tests run it against a stub `brew`
that logs its calls and can be told to fail one subcommand (`BREW_STUB_FAIL=test`).

**Acceptance criteria:**
- [x] `brew_check_equivalence_passes_the_same_formula`: a `dist` whose `vinex.rb` the
      generator wrote → exit 0.
- [x] `brew_check_equivalence_fails_on_any_other_difference`: one added line in
      `<dist>/vinex.rb` → exit 1, the unified diff on stdout naming the line.
- [x] `brew_check_install_uses_a_local_tap`: the stub's log is exactly
      `tap-new --no-git vinexhq-check/tap`, `--repository vinexhq-check/tap` (to find
      the tap's directory), `install --formula vinexhq-check/tap/vinex`, `--prefix vinex`.
      The tap's `Formula/vinex.rb` is the local-mode formula.
- [x] `brew_check_audits_the_release_formula`: after `audit`, the tap's `Formula/vinex.rb`
      equals `<dist>/vinex.rb` (GitHub URLs), and the log ends with
      `audit --strict --formula vinexhq-check/tap/vinex`.
- [x] `brew_check_fails_when_brew_fails`: `BREW_STUB_FAIL=test` → `test` exits 1.
- [x] **Local run** on this Mac (recorded in the Handover):
  - in a scratch clone at this phase's head, `dist build --artifacts=local` and
    `--artifacts=global`, with the per-target manifest copied as `release.yml` does;
  - `homebrew-formula.sh` into the scratch `target/distrib/`;
  - serve it from `127.0.0.1`, then `equivalence`, `install`, `test` and `audit`.

  All four exit 0, and `vinex --version` from the Cellar prints `vinex 0.1.0-alpha.2`.
  Then `cleanup`, after which `brew list vinex` fails and `brew tap` doesn't list
  `vinexhq-check/tap`. **Before running, note** that `brew` may install its own gems into
  Homebrew's vendor directory (seen in the design's POC). Nothing else outside the scratch
  directory may change.
- [x] CI: `brew-check (macos-15)` and `brew-check (ubuntu-22.04)` green on the PR (or
      U6's fallback taken and recorded as a deviation).
- [x] The five red-once runs of the table above, linked in the Handover.
- [x] Timing: offline tests < 5 s; each CI job < 15 min (recorded).

### Task 4: The tap's files, and `update.sh` tested offline (brew-4)

**Files:**
- `packaging/homebrew-tap/update.sh` (new)
- `packaging/homebrew-tap/.github/workflows/update.yml` (new)
- `packaging/homebrew-tap/.github/workflows/test.yml` (new)
- `packaging/homebrew-tap/README.md` (new)
- `tests/scripts.rs` (modified)

**What to implement:** as in "Reference material". The tests run `update.sh` against
stubs `gh`, `brew` and `git` first on `PATH`. The stubs log their calls, can fail a named
subcommand, and the `gh` stub serves fixture files for `release download`. Build those
fixtures with `homebrew-formula.sh`. `commit`'s tests use a real `git` in a scratch
repository through `isolated()` (no inherited `GIT_*`), with a bare repository as
`origin`.

**Acceptance criteria:**
- [x] `tap_update_fetch_verifies_both_attestations_then_the_digests`: the `gh` log is
      `release download v0.1.0-alpha.2 …`, then `attestation verify …/vinex.rb … --signer-workflow
      vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main`, then the
      same for `sha256.sum`; exit 0.
- [x] `tap_update_fetch_refuses_a_sha256_that_differs_from_sha256_sum` → exit 1, naming
      the archive.
- [x] `tap_update_fetch_refuses_a_formula_whose_attestation_fails` → exit 1, and no
      digest check is reported as passed.
- [x] `tap_update_fetch_refuses_urls_or_a_version_for_another_release` → exit 1.
- [x] `tap_update_fetch_exits_2_on_a_bad_version`: `latest`, `v0.1.0`,
      `0.1.0;rm -rf /` → exit 2, and no `gh` call.
- [x] `tap_update_test_stops_at_the_first_failing_brew_step`: `BREW_STUB_FAIL=test` →
      exit 1, no `audit` call, `untap` still called.
- [x] `tap_update_commit_skips_an_unchanged_formula`: exit 0, the message, no new commit,
      nothing pushed.
- [x] `tap_update_commit_commits_and_pushes_a_new_formula`: the bare `origin` has one
      new commit `vinex 0.1.0-alpha.2` changing only `Formula/vinex.rb`.
- [x] `tap_update_yml_commits_only_after_both_tests`: in `update.yml`:
  - `commit`'s `needs` is exactly `[fetch, test]`;
  - only `commit` has `contents: write`;
  - `test`'s matrix is `macos-15` and `ubuntu-22.04`;
  - no `${{ inputs.version }}` appears inside a `run:` block (the version goes through
    `env:`).

  This is text checks on the file. Seen failing with `needs: fetch`.
- [x] `actionlint` on both tap workflows (run with the tap's directory as a fake repository
      root), and `shellcheck` on `update.sh`: clean.
- [x] Timing: the tap tests < 10 s together; `update.sh fetch` reads ≤ 20 lines.

### Task 5: CONTRIBUTING, README, CHANGELOG, CLAUDE.md

**Files:**
- `CONTRIBUTING.md` (modified: "Releasing")
- `README.md` (modified: Install gains Homebrew)
- `CHANGELOG.md` (modified: the `0.1.0-alpha.2` section's Added)
- `CLAUDE.md` (modified: layout table)
- `tests/release_files.rs` (modified: the README test)

**What to implement:**
- **CONTRIBUTING "Releasing"** gains, keeping its structure and its "release is wrong /
  check is wrong" split:
  - *The first npm versions (once).* H2's procedure, as done after phase 2:
    `gh run download <run> -n npm-v0.1.0-alpha.1`, `npm-publish.sh --expect`,
    `npm trust github <pkg> --repo vinexhq/vinex --file publish.yml --env npm
    --allow-publish`, the `npm` environment. Prerequisites: 2FA, npm ≥ 11.15.0, no
    bypass-2FA token.
  - *Making the release*:
    - the draft's assets are **26**;
    - after `crates-io`, approve **`npm`** and watch `publish-npm` and `verify-npm`;
    - then Actions in `vinexhq/homebrew-tap` → `update.yml` → Run workflow with the
      version, and watch `fetch`, `test` (×2) and `commit`.
  - *Recovery*:
    - **npm:** a wrong version is deprecated (`npm deprecate vinex@<v> "…"`) and the next
      one published; unpublishing is possible within 72 hours, but the number can never
      be reused; a red `verify-npm` with a good release is a wrong check, so re-run it.
    - **The tap:** a red `update.yml` committed nothing, so fix and re-dispatch. If a
      committed formula is wrong, the maintainer reverts that commit in the tap (a
      person's push, which runs `test.yml`), then releases the next version.
- **README Install** gains "### Homebrew (macOS and Linux)" with
  `brew install vinexhq/tap/vinex` and one sentence: the tap follows the latest release,
  alphas included, and the fully qualified name trusts this formula.
- **CHANGELOG** `## [0.1.0-alpha.2] …` → `### Added` gains: "Homebrew:
  `brew install vinexhq/tap/vinex` (macOS and Linux), from the release's attested
  formula."
- **CLAUDE.md** layout table:
  - if phase 2 added a `packaging/` row (`packaging/verdaccio/`), it gains `homebrew-tap/`
    ("the Homebrew tap's files, pushed to `vinexhq/homebrew-tap` by the maintainer");
  - otherwise add the row: `| \`packaging/\` | files for other repositories and tools: the
    Homebrew tap (\`homebrew-tap/\`) and the pinned local npm registry
    (\`verdaccio/\`) |`.

**Acceptance criteria:**
- [x] `the_readme_installs_the_crates_version` also requires the line
      `brew install vinexhq/tap/vinex`; seen failing before the README change.
- [x] Case 27 (README pins `vinex@0.1.0-alpha.2` and `--root` in every MCP config) still
      green.
- [x] CONTRIBUTING names `vinex.rb`, 26 assets, the `npm` approval, `verify-npm`, and
      the tap's `update.yml`. Read through once, as the human will follow it at H6.

### Task 6 — HUMAN GATE H4: the tap repository (agents stop here until done)

**Files:** none (agent), apart from the Handover.

**When:** after this phase's review fixes are pushed. The review's S3 found that
changing `packaging/homebrew-tap/` after the copy had no procedure, so the copy waits
for the final files. Any later change uses the same procedure.

**The agent** sends the human one message with the steps (the Handover's "HUMAN GATE
H4") and waits. The human follows CONTRIBUTING's "The Homebrew tap's files":
1. creates the **public** repository `vinexhq/homebrew-tap`, with no template and no
   initial files;
2. in its Settings → Actions → General, allows actions. The workflow permissions may
   stay read-only, and `main` gets no rule requiring pull requests or checks that
   GitHub Actions can't bypass;
3. copies `packaging/homebrew-tap/`'s four files to it from a checkout of this branch,
   with the section's commands (signed off, pushed by the human). Agents never push to
   a repository's default branch.

**Then the agent checks, read-only, and records the results in the Handover:**
- `gh api repos/vinexhq/homebrew-tap --jq .visibility` → `public`;
- for each of the four files, `gh api repos/vinexhq/homebrew-tap/contents/<path> --jq
  .content | base64 -d` equals the file in `packaging/homebrew-tap/`;
- `gh workflow list --repo vinexhq/homebrew-tap` lists the update and test workflows.

The agent never dispatches them. If a file differs, the agent tells the human which one;
it doesn't push.

**Acceptance criteria:**
- [ ] The three checks above pass and are recorded.

### Task 7: Remove the alpha.1 npm jobs (the phase's last implementation commit)

**Files:**
- the workflow holding `npm-pack-alpha1` and `npm-check-alpha1` (phase 2 put them beside
  `npm-check`; find them with `grep -rn 'npm-pack-alpha1' .github/workflows`)
- `tests/scripts.rs` or `tests/release_files.rs` (modified, only if a test names these
  jobs)

**What to implement:**
- Read phase 2's Handover and the design's sign-off section to see if **H2 is recorded
  done**: alpha.1's seven packages published from the `npm-v0.1.0-alpha.1` artifact, and
  trusted publishing configured. Confirm with
  `npm view vinex@0.1.0-alpha.1 version --registry https://registry.npmjs.org`. That is a
  read, no login.
- **Done:** delete both jobs in one commit,
  `ci(npm): drop the alpha.1 npm jobs now that H2 is done`.
- **Not done:** keep them, and the PR description says so under "Human gates pending",
  since H6's npm step needs H2 first.

**Acceptance criteria:**
- [ ] Either the jobs are gone and CI on the pushed commit is green, or they are kept,
      with the reason in the Handover and the PR description.

### Task 8: Finish the feature; hand over to the human

**Files:**
- `plans/retrospectives/m5-agents-mcp.md` (new)
- `plans/m5-agents-mcp.md` (modified: every deviation recorded, in a "Deviations"
  section)
- `reviews/m5-agents-mcp/` (deleted in the last commit before merge)

**What to implement** (`.claude/rules/workflow.md`, "After all phases"):
1. This phase's adversarial review: a fresh reviewer agent gets the phase diff, this file
   and the design's §9 and §16. Resolve it, then close any fix re-review.
2. **The retrospective**: what went well, what went wrong, how to avoid it (concrete
   actions), and the process changes adopted, with rule files updated if any. Include the
   M5 numbers:
   - the test count;
   - the fuzz `mcp` corpus size;
   - the timings of the phases' N × M shapes;
   - `npm-check` and `brew-check` durations.
3. **The design doc** records each deviation from the signed-off design (user-visible
   ones were already put to the human, per phase).
4. `git fetch origin main && git rebase origin/main` (`--signoff` if any commit lacks
   it). Run the gate over the whole range with `git rebase --exec`. Then
   `sh scripts/dco-check.sh $(git merge-base HEAD origin/main) HEAD`. Push with
   `--force-with-lease`.
5. **The PR description** (`gh pr edit`):
   - **User-visible changes:** `vinex mcp`, its six tools and their schemas;
     `vinex agent-instructions`; D7's changed-since-read refusal in the CLI; npm
     (`npx -y vinex@0.1.0-alpha.2`); Homebrew (`brew install vinexhq/tap/vinex`); the 26
     release assets; the version.
   - **Spec changes:** SPEC §15 rewritten; §14 intro, §14.1, §14.3, §14.4, §14.6, §12.1.
   - **New dependencies:** none for the crate; development tools: Verdaccio (pinned by
     `packaging/verdaccio`'s lockfile), Homebrew on CI runners.
   - **Each phase:** summary, review findings and resolutions.
   - **E2E status:** `tests/mcp.rs` green with `PENDING` empty; `npm-check`,
     `npm-check-alpha1` (if kept) and `brew-check` green; brew-5 and the npm publish run at
     H6.
   - **Human gates pending:**
     - the exact required-check names to add at H5, copied from `gh pr checks`, at least
       every `npm-check (…)` and the four `brew-check (macos-15)`,
       `brew-check (macos-15-intel)`, `brew-check (ubuntu-22.04)`,
       `brew-check (ubuntu-22.04-arm)` (two legs added by review N2);
     - H6's steps, as in task 10.
   - The attribution line: `🤖 Generated with [Claude Code](https://claude.com/claude-code)`.
6. The last commit deletes `reviews/m5-agents-mcp/` (its findings are summarised in the PR
   description).
7. `gh pr ready`, then `gh pr checks <n> --watch` until green. If `main` moves: rebase,
   gate, force-push with a lease.
8. **Stop**, and tell the human the PR is ready, with the H5 list.

**Acceptance criteria:**
- [ ] Every CI check on the PR is green, and the PR is marked ready.
- [ ] `dco-check.sh` over the range exits 0.
- [ ] `reviews/m5-agents-mcp/` is absent at the PR head.
- [x] The retrospective exists; the design doc lists the deviations; `README.md` and
      `CHANGELOG.md` cover every user-visible change.

### Task 9 — HUMAN GATE H5: required checks and merge (agents stop)

**Files:** none (agent).

**The human:**
1. adds `npm-check` (each runner's check, by its exact name in the PR description) and
   `brew-check (macos-15)`, `brew-check (ubuntu-22.04)` to the `main` ruleset's required
   checks (`npm-check-alpha1`, if kept, is not required: it disappears after H2);
2. reviews the pull request;
3. squash-merges it.

The agent does nothing until asked.

### Task 10 — HUMAN GATE H6: release `0.1.0-alpha.2` (agents stop)

**Files:** none (agent).

**The human**, following CONTRIBUTING "Releasing" (task 5):
1. Actions → `release.yml` → **Run workflow** on `main`.
2. When the run is green, opens the draft linked in its summary, checks its **26** assets
   against the summary's digests, and publishes it as a prerelease.
3. Watches `publish.yml`:
   - `verify-release`, `verify-attestations` (now also checking `vinex.rb`) and
     `verify-unknown-version`;
   - then approves **`crates-io`** and watches `verify-crate`;
   - approves **`npm`** and watches `publish-npm` and `verify-npm`.
   
   With D9 (a), H2 must be done first. If it isn't, the human publishes by hand as in H2,
   then sets up trusted publishing.
4. In `vinexhq/homebrew-tap`: Actions → `update.yml` → Run workflow with
   `0.1.0-alpha.2`. Watches `fetch`, `test` (macOS, Linux) and `commit`.
5. Optionally, on a Mac: `brew install vinexhq/tap/vinex && vinex --version` →
   `vinex 0.1.0-alpha.2`.

**Recovery:** as in CONTRIBUTING. A red check in a job running for the first time is
usually a wrong check: re-run it. For the tap:
- a red `fetch` or `test` committed nothing;
- a red `commit` after green tests (a push refused) can be re-dispatched; `commit` skips
  an unchanged formula.

**After H6** (only if the human asks): an agent reads the runs (`gh run view`, read-only)
and records brew-5 and the npm publish in the retrospective, through a follow-up docs pull
request.

## Phase acceptance

- [x] Tasks 1–5 done: offline tests green, gate `PASS` on every commit
      (`git rebase --exec`), test count recorded.
- [x] `brew-check` green on both runners; `global` lists 26 files; the five red-once runs
      linked.
- [x] H4 done and checked (task 6).
- [x] Task 7 done (jobs removed, or kept with the reason).
- [x] Adversarial review in `reviews/m5-agents-mcp/phase-06-homebrew.md`, all blockers and
      should-fix items resolved before task 8 deletes the directory.
- [ ] Task 8: the PR is ready and green; the agent has stopped.
- [ ] brew-5 and the npm publish pass at H6 (the human's run).

## Handover


**Commits** (base `24dcdd0`, phase 5's last), every one signed off:

| Commit | Task | Gate (`git rebase --exec /private/tmp/m5p6/gate.sh 24dcdd0`) | Tests |
|---|---|---|---|
| `0e9ad75` feat(release): homebrew-formula.sh writes the Homebrew formula | 1 | PASS | 897 |
| `62b8684` feat(release): vinex.rb, the 26th attested release asset | 2 | PASS | 902 |
| `2d258fc` ci(brew): brew-check installs, tests and audits the run's formula | 3 | PASS | 910 |
| `b7007be` feat(brew): the Homebrew tap's files, update.sh tested offline | 4 | PASS | 921 |
| `9f016b1` docs(release): Homebrew in the README; npm and the tap in Releasing | 5 | PASS | 921 |

The gate is the full one (`/private/tmp/m5p6/gate.sh`: nextest, clippy, fmt,
`calc --check SPEC.md`, the oracle, clippy for `x86_64-pc-windows-msvc`, chained with `&&`
under `set -euo pipefail`, logged to a file). Before it was relied on it was seen to exit
101 with a stub `cargo` failing `nextest` (first step) and 1 with one failing `fmt`
(third step), without `PASS`. Each commit was also gated when made (`<gate> && git commit
-s`). Once, under a load average of 12 (another worktree building), the gate of `62b8684`
failed on `running_out_of_a_resource_stops_the_work_at_once` (tests/evaluator.rs: 4.4 s
with `--max-steps 1000` against 7.5 s without, where it needs under half): it passed alone
(6.7 s run) and in the re-run gate; the commit doesn't touch that code. Not one of the
known flakes; recorded here. `calc_keeps_acls_and_extended_attributes` passed throughout.
**Tests at the tip: 921** (phase 5 ended at 892).

**Seen failing** (tdd.md), each before the code that made it pass, unless marked:
- Task 1: `homebrew_formula_writes_the_release_formula` (no script);
  `…_with_a_base_url_changes_only_the_url_prefix` (0 lines differed);
  `…_names_an_archive_missing_from_sha256_sum` (exit 0); `…_refuses_a_duplicated_or_malformed_line`
  (exit 0 on the repeated line; also red with the hex check removed);
  `…_exits_2_on_a_bad_version_or_usage` (exit 0/1).
- Task 2: `release_file_lists_agree` red without `--list`, then red with only release.yml
  lacking `vinex.rb`; `verify_assets_fails_when_vinex_rb_disagrees_with_sha256_sum` (exit 0);
  `verify_assets_fails_when_npm_tarballs_are_swapped` (exit 0). Passed at once, then seen
  red under a mutant: `verify_assets_fails_when_vinex_rb_is_missing` (`vinex.rb` removed
  from the script's list), `verify_assets_fails_when_vinex_rb_names_another_version` (the
  URL check, then the version check, each disabled), the npm version check (disabled).
  The existing manifest-version test now gives its fixture an alpha.2 `vinex.rb` and npm
  tarballs, so the manifest stays its only fault.
- Task 3: `brew_check_install_uses_a_local_tap`, `brew_check_fails_when_brew_fails`,
  `brew_check_audits_the_release_formula`, `brew_check_cleanup_uninstalls_and_untaps`
  (each: usage error, the subcommand didn't exist); the qualified `--prefix` (log
  mismatch). Passed at once, then red under a mutant: `…_equivalence_fails_on_any_other_difference`
  (diff skipped), `…_install_fails_without_the_notices_in_the_prefix` (status kept 0),
  `…_exits_2_on_a_usage_error` (`test` accepting options).
- Task 4: every `tap_update_*` red first (no script, exit 0, or usage), except
  `…_fetch_refuses_a_formula_whose_attestation_fails`, `…_test_stops_at_the_first_failing_brew_step`
  and `…_commit_fails_when_git_fails`, written after the code and seen red under a mutant
  each (attestation failure not fatal; `brew test` failure ignored; push failure ignored).
  `tap_update_yml_commits_only_after_both_tests` red with `needs: fetch`, then under three
  mutants (`${{ inputs.version }}` in a `run:`, `contents: write` on `fetch`, a
  one-runner matrix).
- Task 5: `the_readme_installs_the_crates_version` red before the README's Homebrew line.

**Timings** (debug, macOS arm64): `homebrew-formula.sh` one run 0.024 s (target 100 ms);
`cargo nextest run homebrew_formula` 0.44 s wall (5 tests; target 5 s); the four new
`verify_assets_*` 1.8 s and `release_file_lists_agree` 0.25 s (target 5 s); `brew_check`
1.6 s (8 tests; target 5 s); `tap_update` 1.7 s (11 tests; target 10 s). The lists are 26
names; `update.sh fetch` reads `sha256.sum` (8 lines) and `vinex.rb` (40) once.

**Lint:** `shellcheck` clean on `homebrew-formula.sh`, `brew-check.sh`, `verify-assets.sh`,
`draft-release.sh` and `packaging/homebrew-tap/update.sh`; `actionlint` clean on
`release.yml`, and on the tap's `update.yml` and `test.yml` with the tap's directory copied
to a scratch git repository as its root.

**Local run (task 3)**, macOS arm64, Homebrew 5.1.1, in a scratch clone of `62b8684` with
task 3's files (`/private/tmp/m5p6/clone`, removed): dist 0.34.0 downloaded and checked
against `.github/dist-sha256.txt` (`cargo-dist-aarch64-apple-darwin.tar.xz: OK`);
`dist build --artifacts=local --target aarch64-apple-darwin` (14.7 s), the per-target
manifest copied as `release.yml` does, `dist build --artifacts=global`. This Mac builds only
its own archive, so the three other Unix archives were stand-in files with their lines
added to `sha256.sum` (the arm64 macOS formula downloads only its own archive; the audit
doesn't fetch). `homebrew-formula.sh` wrote `vinex.rb`; `python3 -I -m http.server --bind
127.0.0.1 8738`; `HOMEBREW_NO_AUTO_UPDATE`, `_ANALYTICS`, `_ENV_HINTS`,
`_INSTALL_CLEANUP` set, and `HOMEBREW_CACHE`, `HOMEBREW_LOGS`, `HOMEBREW_TEMP` under
`/private/tmp/m5p6`. `equivalence` exit 0 (0.04 s), `install` exit 0 (6.1 s; the three
files found under `/opt/homebrew/opt/vinex`), `test` exit 0 (3.9 s), `audit` exit 0 (5.5 s).
`/opt/homebrew/Cellar/vinex/0.1.0-alpha.2/bin/vinex --version` → `vinex 0.1.0-alpha.2`.
With a planted `desc` ending in `.`, `audit` exited 1: `line 4, col 86: Description
shouldn't end with a full stop.` Then `cleanup` exit 0; `brew list vinex` → `No available
formula with the name "vinex"`, exit 1; `brew tap` doesn't list `vinexhq-check/tap`;
`/opt/homebrew/bin/vinex`, `/opt/homebrew/Cellar/vinex` and
`/opt/homebrew/Library/Taps/vinexhq-check` absent. **Changed outside `/private/tmp`:**
`brew test` and `brew audit` installed three gems into Homebrew's vendor bundle
(`/opt/homebrew/Library/Homebrew/vendor/bundle`: `drb-2.2.3`, `minitest-6.0.2`,
`rexml-3.4.4`), as the design's POC foresaw. `brew tap` and `brew list --versions` are
the same before and after. No `brew upgrade`, no auto-update.

**CI.**
- `2d258fc`, Release run [49123881018](https://github.com/vinexhq/vinex/actions/runs/49123881018),
  green: `global` logs `target/distrib/ holds 26 files:` and the formula; `brew-check
  (ubuntu-22.04)` 82 s and `brew-check (macos-15)` 63 s (target 15 min), Homebrew 7.0.20
  and 7.0.19 on the runners. Its `dist` artifact (26 files) downloaded to
  `/private/tmp/m5p6/artifact-49123881018`: `homebrew-formula.sh 0.1.0-alpha.2
  <artifact>/sha256.sum` is byte-identical to the artifact's `vinex.rb` (`cmp`; sha256
  `533152ff…51fa3e`). `verify-assets.sh` run on that artifact with a pass-through `gh`
  (a pull request's run has no attestations): exit 0, so the new `vinex.rb` and npm-name
  checks pass on real bytes.
- On ubuntu-22.04, `brew install` also installed Homebrew's `glibc` 2.39 and `gcc` 16.2.0
  (with binutils, gmp, isl, mpfr, libmpc, lz4, xz, zlib-ng-compat, zstd and
  linux-headers) as implicit dependencies: Homebrew does so on a Linux older than its own
  baseline for a formula without bottles, although vinex is a static musl binary. See
  "For the human".
- Tip `9f016b1`, all green: Release [49127313229](https://github.com/vinexhq/vinex/actions/runs/49127313229) (build ×6, `global`, `brew-check` ×2, `npm-check` ×6, `install-check` ×9, `perf` ×3, `release-scripts`; `release-check` and `draft-release` skipped, as on any pull request), CI [49127313235](https://github.com/vinexhq/vinex/actions/runs/49127313235) (`gates` ×3, `fuzz`, `dco`, `package`), npm alpha.1 [49127313246](https://github.com/vinexhq/vinex/actions/runs/49127313246), Dependencies [49127313222](https://github.com/vinexhq/vinex/actions/runs/49127313222). No job re-run.

**Red runs** (each plant pushed as `test(ci): plant — …, to be dropped`, its runs read,
then dropped with `git reset --hard HEAD~1` and `git push --force-with-lease`):

| # | Check made red | Plant | Run | Seen |
|---|---|---|---|---|
| 1 | `brew-check` install | `homebrew-formula.sh` flips the last hex digit of **every** `sha256`, only with a `<base-url>` | Release [49125011892](https://github.com/vinexhq/vinex/actions/runs/49125011892) | both jobs red at `brew install from a local tap`: `Formula vinex (0.1.0-alpha.2) reports different checksum: a6364d01…` (ubuntu-22.04), `…: 9bfc59d7…` (macos-15); `URL equivalence` red as well (as the plan expects), `brew test` skipped, `brew audit` green |
| 2 | `brew-check` test | `test do` expects `vinex 0.0.0` (both modes) | Release [49125738783](https://github.com/vinexhq/vinex/actions/runs/49125738783) | both jobs red at `brew test`: `Minitest::Assertion: Expected: "vinex 0.0.0"` / `Actual: "vinex 0.1.0-alpha.2"`; install green |
| 3 | `brew-check` audit | `desc` ends in `.` (both modes) | the same run | both jobs red at `brew audit --strict of the published formula`: `line 4, col 86: Description shouldn't end with a full stop.` |
| 4 | `brew-check` URL equivalence (S14) | a second `version` line, only with a `<base-url>` | the same run | both jobs red at `URL equivalence`: the diff's `+  version "0.1.0-alpha.2"`, then `brew-check: the formula for http://127.0.0.1:8738 differs from vinex.rb in more than its URL prefix` |
| 5 | `verify-assets.sh` with `vinex.rb` (via `global`'s list check) | `global` doesn't write `vinex.rb` | Release [49126316181](https://github.com/vinexhq/vinex/actions/runs/49126316181) | `global` red at `Write the Homebrew formula and check the release's files`: `missing asset vinex.rb`, then `target/distrib/ holds 25 files:`; no `dist` artifact; both `brew-check` jobs skipped |

Rows 2–4 were one push: they are three steps, each run whatever the one before did (`if:
!cancelled()`), and each went red with its own message while `brew install` stayed green.
Row 1 flips all four digests, not the first only: the first is the arm64 macOS archive's,
so the Linux job would have stayed green. `verify-assets.sh` itself runs only in
`publish.yml` after a real release: its offline red is
`verify_assets_fails_when_vinex_rb_is_missing` (above). The CI workflow's `gates` jobs
were red on the plant commits too (the offline tests catch each plant), as expected.

The tap's `update.yml` and `test.yml` run first in the tap at H6 and can't be seen red
before: their logic is `update.sh`'s, tested offline (task 4), as design-and-planning.md
requires for a job that runs only at a human gate.

**Task 7 (the alpha.1 npm jobs): removed** (2026-12-17), after H2 was done (phase 2's
Handover: `@vinexhq/vinex@0.1.0-alpha.1` and the six platform packages published,
trusted publishing on all seven, the `npm` environment created). The commit deletes
`.github/workflows/npm-alpha1.yml` (`npm-pack-alpha1`, `npm-check-alpha1`), the
`packaging/npm/alpha1-integrities.txt` that only H2's `--expect` read, its test
`alpha1_integrities_are_committed_for_h2`, and CONTRIBUTING's hand-publish steps, which
become a record of what was done. `npm-publish.sh --expect` stays, with its tests. Gate
`PASS`, 936 tests (one fewer). Before the removal the jobs were kept while H2 was pending (the
unscoped name, refused later): `npm view vinex@0.1.0-alpha.1
version --registry https://registry.npmjs.org` (scratch `HOME`, no login) →
`E404 … 'vinex@0.1.0-alpha.1' could not be found`. `npm-pack-alpha1` and
`npm-check-alpha1` stay in `npm-alpha1.yml`; the PR description says so under "Human gates
pending". The H2 artifact (run 49062639914, artifact 16654741401) was not touched. Every
push since phase 2 (phases 3–6) made another `npm-v0.1.0-alpha.1` artifact (21 besides
16654741401 on 2026-12-13); they are left as phases 3–5 left theirs. H2's steps name the
run, so they stay unambiguous; the human may delete the others.

**Task 6 (H4):** done 2026-12-17 by the agent, on the human's instruction ("can you do
h4?"), following CONTRIBUTING's "The Homebrew tap's files" from this branch at `f98aff7`.
`gh repo create vinexhq/homebrew-tap --public --description "Homebrew tap for vinex"`. The
Actions settings needed no change: `enabled: true`, `allowed_actions: all`, default
workflow permissions `read`. `repos/vinexhq/homebrew-tap/rulesets` returned `[]`, and
`main` has no protection. The copy is tap commit `52fd225` ("The tap's files, from vinex
f98aff7", signed off by the configured identity), pushed to `main`; `git status --short`
showed `A` for the four paths. Checks: `.visibility` → `public`; the cmp loop printed
nothing, so all four files are byte-identical; `gh workflow list` → "Test the formula"
and "Update vinex", both active; `gh run list` was empty, so the push started no run.
Neither workflow was dispatched.

**Deviations from this plan.** None is user-visible in vinex's behaviour; marked
**(user-visible)** where a user or the maintainer sees the difference.
- **(user-visible)** README: the Homebrew section has two sentences (the plan's, plus
  `brew uninstall vinex`), and says Homebrew 6 and later need the trust.
- **(user-visible, maintainer)** CONTRIBUTING's "Releasing" also lists the 26 assets in
  its introduction, fixes the stale "18 assets", and says which publish waits for which
  check (npm doesn't wait for `verify-unknown-version`).
- **(user-visible, maintainer)** The tap's `update.yml` keeps the formula artifact in
  `$RUNNER_TEMP/formula/` and `fetch`'s output in `$RUNNER_TEMP/out/`, not `formula/` and
  `out/` in the checkout: on macOS's case-insensitive file system `formula/` is the
  checkout's `Formula/`.
- `brew-check.sh install` reads `brew --prefix vinexhq-check/tap/vinex`, not `--prefix
  vinex`: the qualified name can't resolve to another tap's or a future core `vinex`, and
  Homebrew 6+ trusts it (installed by that name).
- `brew-check.sh cleanup` runs `brew uninstall --formula vinexhq-check/tap/vinex`
  (tolerated when nothing is installed), then `brew untap` only if the tap exists, and
  fails only when the tap stays; `brew untap` refuses a tap whose formula is installed.
  The tap's `update.sh test` does the same at its end; a failed untap fails the step.
- `update.sh commit` stages `Formula/vinex.rb` and compares the index (`git diff
  --cached --quiet`): the plan's `git diff --quiet` misses the first release's file,
  which is untracked.
- `homebrew-formula.sh` also refuses (exit 2) a `<base-url>` that isn't a plain
  `http(s)://` URL of `[0-9A-Za-z.:/_~%+-]` (it is written into Ruby strings). Its
  messages for the plan's other cases: `sha256.sum: more than one line for <archive>`,
  `sha256.sum: malformed line for <archive>`.
- `verify-assets.sh`: besides the plan's checks, each npm tarball's `version`
  (`npm-vinex.tgz is version 0.1.0-alpha.0, not 0.1.0-alpha.1`) and an unreadable one
  (`<asset>: cannot read package/package.json`); for `vinex.rb`, `url <url> names none of
  the four Unix archives` and `no url for <archive>`. The URL message is `vinex.rb: url
  <url> is not in release v<version>`.
- `draft-release` also `needs: brew-check` (as phase 2 made it need `npm-check`): a
  release run drafts nothing whose formula failed its checks.
- `brew-check` serves on port 8738; its clean-up step tolerates every failure (it runs
  `if: always()`), and the server's log may end in a `BrokenPipeError` (Homebrew's `curl`
  closing a connection early), which is harmless.
- Red runs: row 1 flips all four digests; rows 2–4 shared one push (above).
- Homebrew on the runners is 7.0.x, not 6 as the plan assumed; tap trust behaves as
  documented for 6 (installing by the qualified name trusts it).
- No SPEC change: SPEC.md says nothing about distribution channels (the design's §10 has
  none for Homebrew).

**Review fixes.** The review (`reviews/m5-agents-mcp/phase-06-homebrew.md`) found 0
blockers, 3 should-fix and 6 nits. Each fix is signed off; how each finding was
resolved is in the review's Resolution.

| Commit | Findings | Gate (`git rebase --exec` over the fix commits only, base `6346b09`) | Tests |
|---|---|---|---|
| `d9c67e0` fix(tap): update.sh refuses a version older than the tap's | S1 | PASS | 925 |
| `b7a202f` fix(tap): update.sh names a missing vinex.rb; commit only from main | N1, N3 | PASS | 927 |
| `dde50d1` ci(brew): install on Intel macOS too; clean-up removes the tap's trust | N2, N6 (trust part undone by `57b88a1`) | PASS | 928 |
| `45eb3e0` docs(brew): Homebrew's glibc and gcc on Linux; updating the tap's files | S2, S3, N4, N5, N6 | PASS | 928 |
| `b1272fc` ci(brew): install on Linux arm64 too, every branch of the formula | N2 | PASS | 928 |
| `57b88a1` fix(brew): brew uninstall drops the trust; no untrust step | N6 | PASS | 928 |
| `6ce0178` docs(readme): M5's status names the call limits, D7's refusal and Homebrew | task 8 (README coverage) | PASS (gated at commit, after the `rebase --exec`) | 928 |

Each commit was also gated at commit (`<gate> && git commit -s`). One gate run of
`d9c67e0` failed on `calc_keeps_acls_and_extended_attributes`, the known macOS flake;
the re-run passed. A second run failed on rustfmt's layout of the new test, which was
fixed before the commit.

**Red runs for the review's new checks.** Each was a plant pushed as `test(ci): plant —
…, to be dropped`. Its runs were read, then it was dropped (`git reset --keep HEAD~1`,
`git push --force-with-lease`). `git log 6346b09..origin/feat/mcp-server` holds no plant.

| # | Check | Plant | Run | Seen |
|---|---|---|---|---|
| 6 | `brew-check (macos-15-intel)` (new leg) | `on_arm`/`on_intel` swapped inside `on_macos` (both modes) | Release [49131430213](https://github.com/vinexhq/vinex/actions/runs/49131430213) | red at `brew test`: `/usr/local/Cellar/vinex/0.1.0-alpha.2/bin/vinex: Bad CPU type in executable`. `brew audit --strict` was also red on **both** macOS legs: `Binaries built for a non-native architecture were installed into vinex's prefix.` `brew test` on macos-15 passed (Rosetta). |
| 7 | `brew-check (ubuntu-22.04-arm)` (new leg) | the same swap inside `on_linux` | Release [49132682749](https://github.com/vinexhq/vinex/actions/runs/49132682749) | red at `brew test`: `…/bin/vinex: Exec format error`, and at the audit (`non-native architecture`). `brew-check (ubuntu-22.04)` was red the same way. |

The same two pushes answered two questions:
- **`ubuntu-22.04-arm` has Homebrew.** The first push ran it as a probe. It has 7.0.20
  and arm64 bottles of glibc and gcc, and the leg passed in 78 s. The image notes said
  it had no Homebrew. The leg was kept (`b1272fc`).
- **Tap trust after uninstall.** The second push printed `brew trust` after each
  clean-up stage:
  - Install by the qualified name: `Trusted formula vinexhq-check/tap/vinex`.
  - `brew uninstall`: the entry is gone (Linux 7.0.20: "No trusted taps, formulae,
    casks or commands"; macOS 7.0.19: only the image's own `hashicorp/tap/packer`
    left).
  - `brew untrust vinexhq-check/tap` then printed `Not trusted tap`.
  - So the READMEs give `brew uninstall vinex` and `brew untap vinexhq/tap`
    (`57b88a1`).
  - `dde50d1`'s trust check in `brew-check.sh cleanup` was removed. It was vacuous: the
    first push, with `brew untrust` planted out, stayed green, and the workflow's
    clean-up step tolerates failure anyway.

**CI at the fix tip:** `6ce0178`, every run green:
- Release [49135025533](https://github.com/vinexhq/vinex/actions/runs/49135025533): the
  build ×6, `global` (26 files), `brew-check` ×4, `npm-check` ×6, `install-check` ×9,
  `perf` ×3 and `release-scripts`.
  - `brew-check` took 65 s on macos-15, 149 s on macos-15-intel, 98 s on ubuntu-22.04
    and 83 s on ubuntu-22.04-arm (target 15 min).
  - On attempt 1, `perf (aarch64-apple-darwin)` got no runner: no steps, no log,
    cancelled after 15 min. **Re-run failed jobs** passed it on attempt 2.
- CI [49135025383](https://github.com/vinexhq/vinex/actions/runs/49135025383): `gates` on
  Ubuntu, macOS and Windows, `fuzz` (every target, the markdown one included), `dco` and
  `package`.
- npm alpha.1 49135025372 and Dependencies 49135025482.

**Deviations, review round.** Marked **(user-visible)** where a user or the maintainer
sees them:
- **(user-visible)** README and the tap's README:
  - uninstall is `brew uninstall vinex` (which drops the trust), then `brew untap
    vinexhq/tap`;
  - on Linux, Homebrew may also install its own glibc and gcc, and the shell installer
    installs vinex alone (S2, N6).
- **(user-visible, maintainer)** The tap's `update.sh`:
  - refuses an older version and a commit from a branch other than `main`;
  - names a release without `vinex.rb` (S1, N1, N3).
- **(user-visible, maintainer)** CONTRIBUTING gains "The Homebrew tap's files". Step 8
  waits for `verify-release` and `verify-attestations` and names the version just
  released (S3, N5). H4 is that procedure.
- **(maintainer)** `brew-check` and the tap's workflows run on four runners (N2). H5's
  required checks gain `brew-check (macos-15-intel)` and `brew-check (ubuntu-22.04-arm)`.
- The tap doesn't run `update.sh`'s offline tests (S3): the reason is in the review's
  Resolution.

**For the human.** On Linux older than Homebrew's baseline (seen on ubuntu-22.04),
`brew install vinexhq/tap/vinex` pulls in Homebrew's `glibc` and `gcc` (hundreds of MB),
although vinex needs neither. Homebrew adds them to formulae installed without a bottle,
and bottles are a non-goal of the design (§14). The review's S2 settled whether the
README should say so: both READMEs now do, and point to the shell installer
(`45eb3e0`).

**Rebase.** Rebased on `f32b1ba` (PR #11, "fix: bugs found during M5") on 2026-12-17;
SHAs above are pre-rebase. Tip `4c4f28c` → `c23aa93`.
- One textual conflict: `tests/scripts.rs`, in `feat(npm): the launcher and
  npm-packages.sh` (now `3e79f3a`). Both sides appended tests at the end; both kept.
- PR #11's guard (`no_script_pipes_into_a_reader_that_stops_early`) refused two M5
  lines. Each was rewritten in the commit that added it, so every commit passes the guard:
  - `scripts/npm-publish.sh`'s owner check (`824c98f`, and the `8fa457e` conflict it
    caused): `awk '($1 "") == ENVIRON["ME"] …'`, not `awk | grep -F -x -q`;
  - `scripts/homebrew-formula.sh`'s `check_version` (`fe8e462`): the same ERE in
    `awk 'BEGIN { … ARGV[1] ~ /…/ }'`, not `printf | grep -E -q -x`.
- `packaging/homebrew-tap/update.sh` had the same version check. The guard doesn't scan
  `packaging/`, but it was rewritten the same way (`d37a5f7`, and the `4c949e9` conflict
  it caused). H4 copies these bytes.
- `scripts/draft-release.sh`, `scripts/verify-assets.sh`, `publish.yml` and the fuzz
  target's `shape()` merged without conflict: PR #11's `case` and `[[ =~ ]]` checks stand
  beside M5's 26-asset, npm and brew checks.
- Gates: the full gate (this phase's, as above) PASS on `c23aa93`, 936 tests. Nextest,
  clippy and fmt PASS on each of the six commits above. `scripts/dco-check.sh`: 95
  commits signed off.

### HUMAN GATE H4: the tap repository (the human's steps)

Do this now: the review's fixes are pushed, so the tap's files are final for this pull
request. These steps are CONTRIBUTING's "The Homebrew tap's files". Steps 2 and 3 are
the same commands for a later change to `packaging/homebrew-tap/`, and re-running them
changes nothing. Agents never create the repository or push to it.

1. Create the repository, public and empty (no README, licence or `.gitignore`):
   ```sh
   gh repo create vinexhq/homebrew-tap --public --description "Homebrew tap for vinex"
   ```
   The name must be exactly `homebrew-tap` under `vinexhq`: `brew install
   vinexhq/tap/vinex` resolves to it. If it already exists (a re-run), skip this step.
2. In `vinexhq/homebrew-tap`, Settings → Actions → General:
   - **Actions permissions:** allow actions. Either all, or "Allow actions created by
     GitHub": the workflows use only `actions/checkout`, `actions/upload-artifact` and
     `actions/download-artifact`, pinned by SHA.
   - **Workflow permissions:** the default may stay "Read repository contents and
     packages permissions". `update.yml`'s `commit` job asks for `contents: write`
     itself.
   - No branch protection or ruleset on `main` that requires pull requests or status
     checks, unless GitHub Actions may bypass it. `commit` pushes `Formula/vinex.rb` to
     `main` directly, as `github-actions[bot]`.
3. Copy the tap's four files from this branch, as yourself, signed off:
   ```sh
   cd <your vinex checkout>
   git fetch origin && git checkout feat/mcp-server && git pull --ff-only
   src="$PWD/packaging/homebrew-tap"
   rev=$(git rev-parse --short HEAD)
   tap=$(mktemp -d)
   git clone https://github.com/vinexhq/homebrew-tap.git "$tap"
   cd "$tap"
   git switch main 2>/dev/null || git switch -c main   # -c: the empty tap's first commit
   mkdir -p .github/workflows
   cp "$src/README.md" "$src/update.sh" .
   cp "$src/.github/workflows/update.yml" "$src/.github/workflows/test.yml" .github/workflows/
   git add README.md update.sh .github/workflows/update.yml .github/workflows/test.yml
   git status --short   # these paths only: A the first time, M after, none if up to date
   git diff --cached --quiet || { git commit -s -m "The tap's files, from vinex $rev" && git push -u origin main; }
   cd - && rm -rf "$tap"
   ```
   There is no `Formula/` yet. `update.yml` writes `Formula/vinex.rb` at the first
   release (H6), and `test.yml` runs only on changes to `Formula/**`, so this push
   starts no run. The commands were run against local bare repositories: an empty one
   (four `A` lines, a root commit on `main`), the same again (nothing listed, no
   commit), and after a change to `update.sh` (one `M` line, one commit).
4. Tell the agent. It then checks, read-only, and records the results in this Handover:
   ```sh
   gh api repos/vinexhq/homebrew-tap --jq .visibility        # public
   for p in README.md update.sh .github/workflows/update.yml .github/workflows/test.yml; do
     gh api "repos/vinexhq/homebrew-tap/contents/$p" --jq .content | base64 -d |
       cmp -s - "packaging/homebrew-tap/$p" || echo "differs: $p"
   done                                                      # prints nothing
   gh workflow list --repo vinexhq/homebrew-tap              # "Update vinex", "Test the formula"
   ```
   It never dispatches them. If a file differs, it says which one and doesn't push; the
   fix is step 3 again.

### HUMAN GATE H5 (after the pull request is ready): required checks, review, merge

1. In `vinexhq/vinex`, Settings → Rules → the `main` ruleset → "Require status checks to
   pass": add the four `brew-check (macos-15)`, `brew-check (macos-15-intel)`,
   `brew-check (ubuntu-22.04)`, `brew-check (ubuntu-22.04-arm)` and the six
   `npm-check (ubuntu-22.04)`, `npm-check (ubuntu-22.04-arm)`, `npm-check (macos-15)`,
   `npm-check (macos-15-intel)`, `npm-check (windows-2022)`, `npm-check (windows-11-arm)`
   (the PR description lists them as `gh pr checks` names them). Not
   `npm-check-alpha1 (…)` or `npm-pack-alpha1`: they go once H2 is done.
2. Review the pull request.
3. Squash-merge it.

The agent does nothing until asked.

### HUMAN GATE H6 (after H5): release 0.1.0-alpha.2

Before: **H2** done (alpha.1's npm packages published by hand, trusted publishing set
for the seven, the `npm` environment; CONTRIBUTING "The first npm versions"), **H4**
done, **H5** merged. If the release day isn't the CHANGELOG's `2026-12-13`, a pull request
updates that heading's date first.

1. Actions → `release.yml` → **Run workflow** on `main` (`gh workflow run release.yml
   --ref main`).
2. When the run is green, open the draft linked in its summary, check its **26** assets
   against the summary's digests, and publish it as a **prerelease**.
3. Watch `publish.yml`: `verify-release`, `verify-attestations` (now also `vinex.rb`'s
   digests, URLs and version, and each npm tarball's package and version) and
   `verify-unknown-version`. Then approve **`crates-io`** and watch `verify-crate`; approve
   **`npm`** and watch `publish-npm` and `verify-npm` (×6).
4. Once `verify-release` and `verify-attestations` are green: in `vinexhq/homebrew-tap`,
   Actions → **Update vinex** → **Run workflow** from `main` with `0.1.0-alpha.2` (or
   `gh workflow run update.yml -R vinexhq/homebrew-tap --ref main -f
   version=0.1.0-alpha.2`). Watch `fetch`, `test (macos-15)`, `test (macos-15-intel)`,
   `test (ubuntu-22.04)`, `test (ubuntu-22.04-arm)` and `commit`. `Formula/vinex.rb` appears on the tap's `main`,
   committed by `github-actions[bot]` as `vinex 0.1.0-alpha.2`.
5. Optionally, on a Mac: `brew install vinexhq/tap/vinex && vinex --version` →
   `vinex 0.1.0-alpha.2`.

Recovery: CONTRIBUTING "Recovery". A red check in a job running for the first time is
usually a wrong check: re-run it. In the tap, a red `fetch` or `test` committed nothing
(fix, dispatch again); a red `commit` after green tests can be dispatched again (`commit`
leaves an unchanged formula as it is). After H6, only if asked, an agent reads the runs
and records brew-5 and the npm publish in the retrospective (a follow-up docs pull
request).
