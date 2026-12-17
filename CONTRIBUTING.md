# Contributing to vinex

Thank you for helping. vinex is pre-1.0: the format and the CLI still change, and
[SPEC.md](SPEC.md) is the source of truth for both. Code that disagrees with the spec is
a bug in one of them; a change to language behaviour starts with the spec.

## Building and testing

You need the Rust toolchain pinned in `rust-toolchain.toml` (rustup installs it) and
Python 3, standard library only: the tests run `scripts/oracle.py` through `python3`, or
else `python`.

```console
cargo build
cargo nextest run                            # unit + CLI tests, in parallel (cargo install cargo-nextest --locked)
cargo nextest run <filter>                   # just the tests whose name matches
cargo test                                   # the same suite one binary at a time (CI)
cargo clippy --all-targets -- -D warnings    # lint
cargo fmt --all -- --check                   # format check (cargo fmt --all to fix)
cargo run -q -- calc --check SPEC.md         # every spec example recomputes to what's written
python3 -I scripts/oracle.py --check tests/builtins/   # closed-form references recompute
```

Every commit passes the quality gates:

```console
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check
```

Without cargo-nextest, `cargo test` is the same gate, slower.

### Changing dependencies

Dependencies are kept few. A pull request that adds or updates one also needs:

- [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) 0.22.3: `cargo deny check`
  passes (`deny.toml` lists the licences, sources and advisories allowed);
- [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3: regenerate the
  notices that ship in every archive, and commit them:
  `cargo about generate --frozen about.hbs -o THIRD-PARTY-NOTICES.txt`.

CI runs both and fails when the notices are stale.

## Developer Certificate of Origin

vinex has no contributor licence agreement. Instead, every commit is signed off under
the Developer Certificate of Origin, which says that you wrote the change, or otherwise
have the right to submit it under the project's licences:

```text
Developer Certificate of Origin
Version 1.1

Copyright (C) 2004, 2006 The Linux Foundation and its contributors.

Everyone is permitted to copy and distribute verbatim copies of this
license document, but changing it is not allowed.


Developer's Certificate of Origin 1.1

By making a contribution to this project, I certify that:

(a) The contribution was created in whole or in part by me and I
    have the right to submit it under the open source license
    indicated in the file; or

(b) The contribution is based upon previous work that, to the best
    of my knowledge, is covered under an appropriate open source
    license and I have the right under that license to submit that
    work with modifications, whether created in whole or in part
    by me, under the same open source license (unless I am
    permitted to submit under a different license), as indicated
    in the file; or

(c) The contribution was provided directly to me by some other
    person who certified (a), (b) or (c) and I have not modified
    it.

(d) I understand and agree that this project and the contribution
    are public and that a record of the contribution (including all
    personal information I submit with it, including my sign-off) is
    maintained indefinitely and may be redistributed consistent with
    this project or the open source license(s) involved.
```

Sign every commit off with `git commit -s`. Git adds a trailer with the name and email
of your git configuration, which must be the commit's author:

```text
Signed-off-by: Alice Example <alice@example.com>
```

The `dco` check fails a pull request when any commit other than a merge lacks a
`Signed-off-by` that matches its author (names compared exactly, emails without case).
To sign off commits you have already made, run `git rebase --signoff <base>` and push
again.

You keep the copyright of your contributions. The code is licensed under
[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option, and the specification
(`SPEC.md`) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); your
contribution is licensed the same way.

## Pull requests

A pull request needs:

- **Tests first.** Each behaviour comes from a test that was seen failing; a bug fix
  starts with a test that reproduces it.
- **The quality gates**, green on every commit.
- **`SPEC.md` updated** for any change to language or CLI behaviour, with checked
  examples (`calc --check SPEC.md` recomputes them).
- **A `CHANGELOG.md` entry** under `## [Unreleased]` for every user-visible change,
  under `Added`, `Changed`, `Fixed` or `Security`.
- **Every commit signed off** (above).

Open an issue first for a large change, so the design can be agreed before the code.

## Releasing

Releases are made by the maintainer, by hand, through GitHub's web UI or `gh`. No
workflow can create a tag or publish a release: a ruleset on all tags lets only the
repository admin create, update or delete any tag, and a release workflow run leaves a
**draft** for the maintainer to publish. Published releases are immutable. Agents prepare releases but never
dispatch a workflow, publish a draft, approve the `crates-io` or `npm` environment, push
to the Homebrew tap or hold a publishing credential.

A release reaches four channels from the same attested files: the GitHub release (26
assets: the six archives and their `.sha256`, the two installers, `sha256.sum`, the
source tarball and its `.sha256`, `dist-manifest.json`, the seven npm tarballs and the
Homebrew formula `vinex.rb`), crates.io, npm and the tap `vinexhq/homebrew-tap`.

### Preparing a release

A pull request, merged to `main` like any other:

1. `version` in `Cargo.toml` becomes the new version (`0.1.0-alpha.N`, then `0.1.x`), and
   `cargo update -w` updates `Cargo.lock`.
2. In `CHANGELOG.md`, `## [Unreleased]` becomes `## [<version>] - <date>`, under a new
   empty `## [Unreleased]`. The release is titled from that heading, and its notes are
   that section.
3. The README's install commands name the new tag (a test checks them against
   `Cargo.toml`).

### The first crates.io version (once, before the first release)

crates.io's trusted publishing can't publish a crate's first version, so `0.1.0-alpha.1`
is published by hand, on your own machine:

1. Sign in to crates.io and create an API token (scope `publish-new`).
2. `git checkout <merge commit> && cargo publish --locked`. The package records that
   commit; release alpha.1 from it (below).
3. On crates.io: vinex → Settings → Trusted Publishing → add GitHub: owner `vinexhq`,
   repository `vinex`, workflow `publish.yml`, environment `crates-io`.
4. Delete the token.

Later versions are published by `publish.yml` through trusted publishing: no token
exists.

### The first npm versions (once, before the first release with npm)

npm's trusted publishing, like crates.io's, can't publish a package's first version, so
`0.1.0-alpha.1`'s seven packages (`@vinexhq/vinex` and `@vinexhq/vinex-<os>-<cpu>`) are
published by hand, on your own machine, from the tarballs CI built and checked:

1. Prerequisites: 2FA on for your npm account ("authorization and writes"); npm 11.15.0
   or later (`npm trust` needs it); no granular access token with "bypass 2FA" on the
   account; your account owns the npm org `vinexhq`.
2. `gh run download <run> -R vinexhq/vinex -n npm-v0.1.0-alpha.1 -D out`, where `<run>`
   is the "npm alpha.1" run whose `npm-check-alpha1` passed (the M5 pull request names
   it). Nothing is rebuilt.
3. `diff packaging/npm/alpha1-integrities.txt out/integrities.txt` prints nothing; if it
   prints anything, stop.
4. `npm login`.
5. `sh scripts/npm-publish.sh --expect packaging/npm/alpha1-integrities.txt out
   0.1.0-alpha.1 alpha`. It publishes the six platform packages, then `@vinexhq/vinex`,
   and refuses (before any publish) a tarball other than those CI checked, or an
   `@vinexhq/vinex` that exists without you as an owner. If it stops part-way, run it
   again: what's published is skipped.
6. For each of the seven packages, trusted publishing:
   `npm trust github <package> --repo vinexhq/vinex --file publish.yml --env npm
   --allow-publish`.
7. Create the GitHub environment **`npm`**: required reviewer you, administrators can't
   bypass, deployment branches and tags `main` and `v*`, no secrets.
8. `rm -rf out`.

Later versions are published by `publish.yml` (`publish-npm`) through trusted
publishing, with provenance: no npm token exists.

### The Homebrew tap's files

The tap `vinexhq/homebrew-tap` holds `Formula/vinex.rb`, which its own `update.yml`
writes, and four files written and tested here, in `packaging/homebrew-tap/`:
`README.md`, `update.sh`, `.github/workflows/update.yml` and
`.github/workflows/test.yml`. Their tests run here (`tests/scripts.rs`, against stubs),
not in the tap, so the tap must run these files byte for byte: once a pull request
changing `packaging/homebrew-tap/` is merged, copy them to the tap (below) before the
next release's tap update.

Once, create the tap:

1. `gh repo create vinexhq/homebrew-tap --public --description "Homebrew tap for vinex"`
   (no README, licence or `.gitignore`). The name must be exactly `homebrew-tap` under
   `vinexhq`: `brew install vinexhq/tap/vinex` resolves to it.
2. In its Settings → Actions → General: allow actions (all, or GitHub's own: the
   workflows use only `actions/checkout`, `actions/upload-artifact` and
   `actions/download-artifact`, pinned by SHA). The workflow permissions may stay
   read-only: `update.yml`'s `commit` job asks for `contents: write` itself.
3. No branch protection or ruleset on `main` that requires pull requests or status
   checks, unless GitHub Actions may bypass it: `commit` pushes `Formula/vinex.rb` to
   `main` directly, as `github-actions[bot]`.

Then copy the files, the first time and after every change, from a vinex checkout at
the merged commit (the same commands either way; re-running them changes nothing):

```sh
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

Then check that the tap holds them (prints nothing when it does):

```sh
for p in README.md update.sh .github/workflows/update.yml .github/workflows/test.yml; do
  gh api "repos/vinexhq/homebrew-tap/contents/$p" --jq .content | base64 -d |
    cmp -s - "packaging/homebrew-tap/$p" || echo "differs: $p"
done
```

A push of these files alone starts no workflow in the tap (`test.yml` runs on changes to
`Formula/`).

### Making the release

1. For a version already on crates.io (alpha.1, published by hand above): check that
   `main` is still the commit it was packaged from. These two commands print the same
   commit:

   ```sh
   sh scripts/crate-commit.sh vinex 0.1.0-alpha.1
   git ls-remote https://github.com/vinexhq/vinex.git refs/heads/main
   ```

   If `main` has moved on (another pull request merged), don't release it as that
   version: prepare the next one. The release run's `release-check` refuses it too.
2. Actions → `release.yml` → **Run workflow** on `main` (or
   `gh workflow run release.yml --ref main`).
3. When the run is green, open the draft **linked in the run summary**, check its 26
   assets against the summary's digests, and click **Publish release** (as a
   prerelease, for an alpha).
4. Watch `publish.yml`: `verify-release`, `verify-attestations` (which also checks that
   `vinex.rb` agrees with `sha256.sum` and the version, and that each npm tarball holds
   its own package at that version) and `verify-unknown-version` (cases 26–28).
5. If they are green, approve `crates-io`. A version already on crates.io (alpha.1,
   published by hand above) is skipped.
6. Watch `verify-crate` (case 29: the crate installs, reports the version, and was
   packaged from the tag's commit).
7. Approve **`npm`**, then watch `publish-npm` (the seven tarballs, each attestation
   verified first; the platform packages, then `@vinexhq/vinex`) and `verify-npm` (on six
   runners, `npx` runs the version, and every package has a verified signature and
   attestation). A version already on npm with the same tarball is skipped.
8. Once `verify-release` and `verify-attestations` are green (step 4), and the tap's
   files are those of the release's commit ("The Homebrew tap's files"): in
   `vinexhq/homebrew-tap`, Actions → **Update vinex** (`update.yml`) → **Run workflow**
   from `main`, with the version just released, without the `v`. Watch `fetch`
   (refuses a version older than the tap's; then the release's `vinex.rb` and
   `sha256.sum`, their attestations, the formula's digests, URLs and version), `test`
   on macOS and Linux, arm64 and x86_64 (installed from the release, its test
   block, `brew audit --strict`) and `commit` (runs only if every `test` job passed;
   refuses a run from another branch; pushes `Formula/vinex.rb`).

### Recovery

A red release run, or a draft not published, leaves nothing public: delete the draft.

A red check in `publish.yml` (`verify-release`, `verify-attestations`,
`verify-unknown-version` or `verify-crate`) blocks the publishes after it until it is
green: crates.io waits for the first three, npm for `verify-release` and
`verify-attestations`. Read its log first: it says whether the release is wrong or the
check is.

**The release is wrong**: an installed `vinex` reports another version or doesn't
run, an asset fails its checksum or its attestation, the manifest names another
version, or the crate on crates.io comes from another commit.

- The release is public, and the run published no crate (unless `verify-crate` is the
  red one).
- Delete the release, or mark it broken in its notes (an immutable release's title and
  notes can still be edited; its assets can't). Once the release is deleted its tag can
  be deleted too, but GitHub never lets that tag name be used again.
- **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since it was
  published by hand. After a red `verify-crate`, `cargo yank` that version.
- Fix, then release the next alpha. Version numbers are never reused.

**The check is wrong**: a runner or network failure (a download that times out, a
runner that doesn't start), or a bug in the workflow or a script, in a job that has
never run before H7. `verify-unknown-version` says nothing about the release: it
checks a tag that doesn't exist (`v0.1.0-alpha.99`), so a red one is always this case.

- Keep the release, and yank nothing.
- A transient failure: **Re-run failed jobs** on the run.
- A bug: fix it on `main` through a pull request, then dispatch `publish.yml` with the
  tag (Actions → `publish.yml` → **Run workflow**, tag `v<version>`), which runs the
  fixed checks against the same release.
- Either way, `crates-io` needs your approval again, and a version already on crates.io
  is skipped.

**npm.** A wrong version on npm is deprecated (`npm deprecate @vinexhq/vinex@<version> "<why>"`,
and the same for each `@vinexhq/vinex-<key>`), then the next version is released.
Unpublishing is possible within 72 hours, but a version number can never be reused, so
deprecate rather than unpublish. A red `verify-npm` with a good release (`npx` runs it
on another runner, the signatures verify by hand) is a wrong check: re-run it.
`publish-npm` stopping part-way leaves at most platform packages nothing points to:
re-run it; what's published is skipped.

**The Homebrew tap.** A red `fetch` or `test` in `update.yml` committed nothing: fix
the cause (in vinex, through a pull request, if `vinex.rb` itself is wrong; then copy
the tap's files if they changed) and dispatch it again. A refused older version or
another branch is a mistyped dispatch: dispatch the version just released, from `main`. A red `commit` after green tests (a refused push) can be dispatched again:
`commit` leaves an unchanged formula as it is. If a committed formula turns out wrong,
revert that commit in the tap yourself (your push runs `test.yml` on the reverted
formula; reverting the tap's first formula deletes it, and `test.yml` then fails, having
nothing to test), then release the next version.
