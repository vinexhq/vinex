# Security policy

## Supported versions

Security fixes go into the latest 0.1 prerelease (`0.1.0-alpha.N`) and, once 0.1.0 is
out, the latest 0.1.x release. Older versions are not patched: upgrade to the latest.

## Reporting a vulnerability

Report it privately through GitHub's private vulnerability reporting: the repository's
**Security** tab, then **Report a vulnerability**
(<https://github.com/vinexhq/vinex/security/advisories/new>). Please don't open a public
issue, pull request or discussion for it.

Reports are acknowledged within 7 days, on a best-effort basis. There is no security
email address; private vulnerability reporting is the only channel.

## Scope

The threat model is SPEC.md's [§14.6, "Limits and safety"](SPEC.md#146-limits-and-safety).
A vulnerability is anything that breaks it, for example:

- **Evaluation reaches outside the file.** Evaluation never reaches the network, the
  clock or randomness, and reads files only to resolve `import` inside the project root.
- **A file is read or written that shouldn't be.** vinex reads only regular `.vx`, `.md`
  and `.markdown` files and stdin, and refuses anything else with `error[path]` without
  printing any of it. Writes are safe: they never go through a symlink or into a
  read-only file, replace the file atomically (or write in place only in the cases
  §14.6 lists), and keep its permissions, group, ACL and extended attributes.
- **Hostile input does harm.** A malformed or malicious file must give a vinex error, never
  a crash, a hang past the resource limits, or output that carries raw control, bidi or
  invisible characters.
- **The release or the installers** (below) don't do what this page says.

## What a release guarantees

- **The one-line installers** trust HTTPS to `github.com` and GitHub's release storage.
- **The sh installer** checks each archive's SHA-256 against the value embedded in the
  installer, which comes from the **same release**. That catches corruption and a tampered
  mirror (`VINEX_DOWNLOAD_URL`), not a tampered release. Without `sha256sum` on `PATH` the
  check is skipped, with a message.
- **The PowerShell installer** checks nothing.
- **Published releases are immutable**: their assets and their tag can't change.
- **A manual download** can be verified: the command checks that the release workflow,
  run on `main`, produced those bytes:

  ```console
  gh attestation verify <file> --repo vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main
  ```

  No installer does this for you.
- **`VINEX_GITHUB_TOKEN`**, if set, is sent to whatever download URL is in use, mirrors
  included. Don't set it with a mirror.
