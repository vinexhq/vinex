# vinex's Homebrew tap

[vinex](https://github.com/vinexhq/vinex) is a plain-text, reactive calculation format:
named values, exact arithmetic, units and currencies, and a CLI built for agents.

```sh
brew install vinexhq/tap/vinex
```

The fully qualified name also trusts this one formula: Homebrew 6 loads a formula from a
third-party tap only once it is trusted. To remove it all: `brew uninstall vinex`, then
`brew untap vinexhq/tap` and `brew untrust vinexhq/tap`.

On Linux, Homebrew may also install its own `glibc` and `gcc`, several hundred MB (seen
on Ubuntu 22.04), although vinex, a static binary, needs neither: it does so for a
formula without bottles, and this one has none. vinex's shell installer installs it
alone: see [Install](https://github.com/vinexhq/vinex#install).

## What this tap holds

One formula, `Formula/vinex.rb`, for the latest vinex release on macOS and Linux (Apple
silicon and Intel; arm64 and x86_64), alphas included. Homebrew keeps one version per
formula, so `brew upgrade vinex` follows each release.

On Windows, use the PowerShell installer or npm: see
[Install](https://github.com/vinexhq/vinex#install) in vinex's README.

## How it is updated

The formula is a release asset of vinex, `vinex.rb`, generated from the release's
archives and attested by its release workflow. Don't edit `Formula/vinex.rb` by hand.

For each release, the maintainer runs **Actions → Update vinex → Run workflow** from
`main` with the version just released (without the `v`). The workflow (`update.yml`)
refuses a version older than the tap's formula, and a run from another branch; then it:

1. downloads the release's `vinex.rb` and `sha256.sum`, checks both were made by vinex's
   release workflow on `main` (`gh attestation verify`), and that the formula's
   digests, URLs and version are the release's;
2. installs that file, runs its test and `brew audit --strict` on Apple silicon and
   Intel macOS and on Linux;
3. only then commits it as `Formula/vinex.rb`.

A person's push or pull request changing the formula runs the same tests (`test.yml`).
`update.sh` holds the logic of both. This README, `update.sh` and the two workflows are
written and tested in vinex's repository (`packaging/homebrew-tap/`) and copied here
unchanged: change them there (vinex's CONTRIBUTING.md, "The Homebrew tap's files").

## Licence

The files of this tap are under the same licence as vinex: MIT OR Apache-2.0.
