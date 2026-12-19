# Changelog

All notable changes to vinex are recorded here. The format follows
[Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/). The first alpha's "Changed" and "Fixed"
compare with the prototype first merged to `main`.

## [Unreleased]

## [0.1.0-alpha.3] - 2026-12-19

### Added

- `vinex explain <file> <name>`: how a value or table cell is computed, step by step
  (`--json`: `explain`); MCP tool `vinex_explain`.
- `vinex query <file> <table-expr>`: a table expression as a Markdown table, or JSON
  with the declared rows it came from; MCP tool `vinex_query`.
- `vinex add <file> <table> col=value…` and `vinex delete <file> <table>[<row>]
  [--all]`: append and delete table rows, refusing an edit that would make a value or
  cell an error unless `--force`; MCP tools `vinex_add`, `vinex_delete`.
- `vinex fmt <file>… [--check]`: the canonical layout of SPEC §14.7; MCP tool
  `vinex_fmt`. A fuzz target checks it is idempotent and keeps meaning.

### Changed

- `vinex mcp` serves eleven tools; the agent instructions name them.
- Tables printed by `get`, `query`, `eval` and `set --get`, and computed cells written
  by `calc`, are padded by display width (East Asian wide characters count two
  columns).
- `examples/pricing.vx` is formatted with `vinex fmt`.
- npm: until `@vinexhq/vinex` has a stable version, each prerelease is published under
  the `latest` dist-tag, so `npx -y @vinexhq/vinex` runs the newest one. After the first
  stable release, alphas go back to `alpha` and release candidates to `next`. Until
  then the `alpha` dist-tag stays at `0.1.0-alpha.2`.

### Fixed

- `set --write` and `calc` no longer write a file larger than 50 MB, which vinex then
  refused to read: the write is refused (`error[limit]`, exit 2) and the file is left as
  it was. `calc -` and `set - --write` no longer print such a document either.

## [0.1.0-alpha.2] - 2026-12-18

### Added

- `vinex mcp --root <dir>`: an MCP server on stdio with six tools (`vinex_eval`,
  `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`, `vinex_inputs`), each returning
  the JSON its command prints with `--json`. It serves MCP 2026-07-28 per request and the
  `initialize` handshake at 2025-11-25 and 2025-06-18. Every path a request names must
  resolve inside the root; `/`, the home directory and directories holding it are
  refused as roots. Each call is bounded in steps, time (`--timeout`, 30s by default),
  memory and output size (`--max-output`, 4M), and can be cancelled.
- `vinex agent-instructions` prints the snippet to put in `CLAUDE.md` or `AGENTS.md`
  (`--json`: as `instructions`).
- npm packages: `npx -y @vinexhq/vinex@0.1.0-alpha.2 …` (`@vinexhq/vinex` and six
  `@vinexhq/vinex-<os>-<cpu>` packages, no install script). Their tarballs are also
  attached to the GitHub release, with attestations.
- Homebrew: `brew install vinexhq/tap/vinex` (macOS and Linux), from the release's
  attested formula (the release asset `vinex.rb`).

### Changed

- `calc` and `set --write` refuse to write a file whose content changed since vinex read
  it (`` `model.vx` changed since vinex read it; nothing was written ``, exit 2).
  `set --write` saves before it prints the values asked for, so a refused write prints
  none.

### Fixed

- `set` on a file it couldn't read whole for lack of time or memory reported a
  misleading usage error (`error[usage]: no table t`); it is now `error[resource]`, as
  for `get` and `eval`.
- `--timeout` is checked after every built-in's work on a long text: a run of them (on
  texts of millions of characters) could overshoot it many times over.

## [0.1.0-alpha.1] - 2026-12-12

### Added

- The vinex format, defined by `SPEC.md`: named values, exact rational arithmetic,
  units and currencies with `rate` declarations, dates, user functions, Markdown-style
  tables with typed and computed columns, grids with A1 references, Excel mode
  (`table … excel` and grids; unstable in 0.1), and `# =>` result annotations.
- The `vinex` CLI: `eval`, `get`, `set` (`--write`, `--rate`), `check`, `calc`
  (`--check` exits 3 when results are out of date) and `inputs`. `vinex` blocks in
  Markdown files are read and written (`isolated` and `skip`).
- 73 built-in functions, each characterised against Microsoft's documented results, a
  rule of the spec or an independent closed form. New: `FLOOR` and `CEILING`, and
  optional arguments for `SUBSTITUTE`, `FIND` and `WEEKDAY` (Excel's types).
- `@name` refers to the enclosing table row: `SUM((orders where customer == @customer).amount)`.
- One JSON contract for every `--json` output, schema v1 (`schema/v1.json`): an
  envelope with `errors`, `warnings` and `diagnostics`; each diagnostic names the values
  it affects and the `cause` chain that led to it.
- One error format everywhere: `file:line:col: error[code]: message`, with an excerpt,
  a caret and a hint.
- Warnings: `shadowed-name`, `confusable-name`, `case-name`, `invisible-text`,
  `ambiguous-select` and `convention` (calendar ↔ fixed time conversions).
- Limits: 10,000,000 table rows, list items and text characters, 256 levels of nesting
  and 50 MB per file; `--max-steps`, `--max-memory` (default 2 GB) and `--timeout`
  stop a file with `error[resource]` and write nothing.
- Release archives for Linux (x86_64, arm64; static musl), macOS (x86_64, arm64) and
  Windows (x64, arm64), each with `README.md`, `CHANGELOG.md`, the licences and
  `THIRD-PARTY-NOTICES.txt`; sh and PowerShell installers. Alphas are GitHub
  prereleases, installed by naming their tag (README, "Install").
- The crate on crates.io: `cargo install vinex --version 0.1.0-alpha.1 --locked`.
- `vinex --version` (or `-V`) prints `vinex <version>`.
- Licences: MIT OR Apache-2.0 for the code, CC BY 4.0 for the specification.
  `CONTRIBUTING.md` (contributions are signed off under the Developer Certificate of
  Origin) and `SECURITY.md`.

### Changed

- Evaluation is demand-driven and iterative: a million-term expression or a
  million-row chain runs on a fixed 32 MB stack, and a formula reads only the columns
  it uses, so a column that filters or sorts its own table works.
- A cycle wins at the point of reading: any value that reads one is `!cycle`, which no
  function (`IFERROR`, `IS…`, `COUNT`) turns into a value. Cycles are found only on paths
  actually evaluated, and `check` reports each one once.
- `check` and `calc` find unknown names without evaluating, in untaken branches and
  uncalled functions too.
- Numbers stay exact up to 1,000 digits, then round to 34 significant digits; magnitudes
  stay within 10^±10000. Huge and tiny numbers display in scientific form, and every
  display reads back as itself.
- Identifiers follow UAX #31 and are normalised to NFKC (`ｐｒｉｃｅ` is `price`);
  keywords count only in ASCII.
- Finance functions take the rate's time unit as the period:
  `FV(6%/year, 10 years, -100 USD/month)` is `15,816.95 USD`. Currencies never convert
  inside them.
- A built-in argument of the wrong kind is `type`, and a fraction where a whole number
  is needed is `arg`; empty inputs follow Excel (`MEDIAN([])` is `domain`).
- Character functions read a plain number's canonical text (`LEN(1234567)` is `7`) and
  refuse quantities, dates and booleans; `PROPER`, `TRIM` and `TEXT` follow Excel's
  rules.
- Rates must agree exactly around every loop of `rate` declarations.
- Using a blank is a `blank` error outside Excel mode; in Excel mode blanks coerce, dates
  are serials and aggregates skip text and booleans from cells, as Excel does.
- Anything shaped like a date is a date: `2026-02-29` is a `parse` error, not a
  subtraction. Dates run from 0001-01-01 to 9999-12-31.

### Fixed

- Inputs that crashed or hung the prototype give errors instead: huge exponents
  (`1e999999`), deep nesting, zero or negative unit sizes, finance functions dividing by
  zero, mixed-type sorts.
- `set --write` writes exactly what was typed (`29.999` stays `29.999`) and reads the
  file back before saving; `calc` keeps each line's own line ending and quotes text
  that would read back differently.
- Examples nested in other Markdown blocks, lists or blockquotes are never evaluated or
  written; blocks are found with a CommonMark parser.
- `calc` removes stale annotations and is stable when run twice.

### Security

- vinex reads and writes only `.vx`, `.md` and `.markdown` files and stdin; any other
  path is `error[path]` and nothing from it is printed.
- Writes never follow a symlink or touch a read-only file. A write normally replaces
  the file atomically, keeping its permissions, group, ACL and extended attributes. It
  writes in place instead, which is not atomic, only in the cases SPEC §14.6 lists: a
  file with several hard links or another owner, a group, ACL or extended attributes
  the new file can't be given exactly, or a directory where no new file can be created.
- Evaluation never reaches the network.
- Bidi, line-structure and tag characters are errors anywhere in a file, invisible
  characters are errors in code, and all output escapes them. UTF-16, UTF-32, NUL bytes
  and invalid UTF-8 are `parse` errors.
- `SECURITY.md`: how to report a vulnerability (GitHub private vulnerability
  reporting), and what the installers and releases do and don't guarantee.
- `cargo deny` checks the dependencies' licences and sources on every pull request,
  and their security advisories daily and before every release.
- Every release asset has a GitHub artifact attestation from the release workflow run
  on `main`, which `gh attestation verify` checks; published releases are immutable.
