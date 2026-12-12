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
workflow can create a tag or publish a release: a tag ruleset lets only the repository
admin create `v*` tags, and a release workflow run leaves a **draft** for the maintainer
to publish. Published releases are immutable. Agents prepare releases but never
dispatch the workflow, publish a draft, approve the `crates-io` environment or hold a
publishing credential.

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
2. `git checkout <merge commit> && cargo publish --locked`.
3. On crates.io: vinex → Settings → Trusted Publishing → add GitHub: owner `vinexhq`,
   repository `vinex`, workflow `publish.yml`, environment `crates-io`.
4. Delete the token.

Later versions are published by `publish.yml` through trusted publishing: no token
exists.

### Making the release

1. Actions → `release.yml` → **Run workflow** on `main` (or
   `gh workflow run release.yml --ref main`).
2. When the run is green, open the draft **linked in the run summary**, check its 18
   assets against the summary's digests, and click **Publish release** (as a
   prerelease, for an alpha).
3. Watch `publish.yml`: `verify-release`, `verify-attestations` and
   `verify-unknown-version` (cases 26–28).
4. If they are green, approve `crates-io`. A version already on crates.io (alpha.1,
   published by hand above) is skipped.
5. Watch `verify-crate` (case 29).

### Recovery

- A red release run, or a draft not published, leaves nothing public: delete the draft.
- A red `verify-release`: the release is public, and the run published no crate.
  - Delete the release, or mark it broken in its notes (an immutable release's title
    and notes can still be edited; its assets can't). Once the release is deleted its
    tag can be deleted too, but GitHub never lets that tag name be used again.
  - **For alpha.1, also `cargo yank --version 0.1.0-alpha.1 vinex`**, since it was
    published by hand.
  - Fix, then release the next alpha. Version numbers are never reused.
- A red `verify-crate`: `cargo yank` that version, and release the next alpha.
- `publish.yml` can be dispatched with a tag (Actions → `publish.yml` → **Run
  workflow**, tag `v<version>`) to re-run the checks; it reaches crates.io only through
  another approval, and skips a version already published.
