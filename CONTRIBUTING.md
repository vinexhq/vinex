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

Added in phase 6.
