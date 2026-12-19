# vinex

Plain-text, reactive calculations that humans and LLMs can both read, write,
diff and trust. Spreadsheets, the way Markdown does documents.

```vinex skip
# vinex 0.1
price = 29 USD/month
churn = 4%/month
cac   = 180 USD

ltv     = price / churn  # => 725 USD
payback = cac / price    # => 6.2069 months

table customers
| plan | seats | seat_price: USD/month | mrr = seats * seat_price |
| ---- | ----: | --------------------: | -----------------------: |
| pro  |    12 |                    29 |            348 USD/month |
| team |    40 |                  23.2 |            928 USD/month |

total_mrr = SUM(customers.mrr)  # => 1,276 USD/month
```

The language is defined in [SPEC.md](SPEC.md). This repository holds the
**prototype** implementation in Rust.

## Install

vinex 0.1.0-alpha.3 is an alpha. Alphas are GitHub *prereleases*, which
`releases/latest` never serves, so every command below names its tag.

### macOS and Linux

Download the installer, then run it (it fails loudly if the download does):

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.3/vinex-installer.sh -o vinex-installer.sh && sh vinex-installer.sh
```

```console
downloading vinex 0.1.0-alpha.3 aarch64-apple-darwin
installing to /Users/alice/.local/bin
  vinex
everything's installed!
```

Or pipe it to `sh`:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.3/vinex-installer.sh | sh
```

Careful in scripts: when the tag doesn't exist (a mistyped version), `curl` fails, `sh`
runs an empty script and the pipe **exits 0** with nothing installed (exit 22 under
`set -o pipefail`). The download-then-run form exits 22.

The Linux binaries are static (musl): installed this way, vinex needs no glibc, whatever
its version.

### Homebrew (macOS and Linux)

```sh
brew install vinexhq/tap/vinex
```

The tap follows the latest release, alphas included, and the fully qualified name
trusts this one formula (Homebrew 6 and later load a third-party tap's formula only once
it is trusted). Uninstall with `brew uninstall vinex` (which also drops the formula's trust), then remove
the tap with `brew untap vinexhq/tap`.

On Linux, Homebrew may also install its own `glibc` and `gcc`, several hundred MB (seen
on Ubuntu 22.04), although vinex needs neither: it does so for a formula without bottles,
and vinex's formula has none. The shell installer above installs vinex alone.

### Windows

In PowerShell or `cmd`:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.3/vinex-installer.ps1 | iex"
```

This is the way to install on Windows. It puts `vinex.exe` in `.local\bin` under
PowerShell's `$HOME` (usually `%USERPROFILE%\.local\bin`) and adds that directory to
your user `Path`; open a new terminal to use it. Git Bash and MSYS2 aren't supported:
the sh installer would run there, but untested, and without adding vinex to the Windows
`Path`.

### Agents and CI

`VINEX_UNMANAGED_INSTALL=<dir>` installs only the binary, in `<dir>`: no receipt, no
`PATH` or shell file edits.

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/vinexhq/vinex/releases/download/v0.1.0-alpha.3/vinex-installer.sh -o vinex-installer.sh && VINEX_UNMANAGED_INSTALL="$HOME/bin" sh vinex-installer.sh
```

`<dir>` is created if needed, and isn't added to `PATH`: in GitHub Actions, append it
to `GITHUB_PATH` yourself (a managed install does that itself).

### Installer variables

| Variable | Effect |
|----------|--------|
| `VINEX_INSTALL_DIR`, `CARGO_DIST_FORCE_INSTALL_DIR` | install there |
| `VINEX_UNMANAGED_INSTALL=<dir>` | install only the binary there: no receipt, no `PATH` edits |
| `VINEX_NO_MODIFY_PATH=1`, `INSTALLER_NO_MODIFY_PATH=1` | no `PATH` edits |
| `XDG_BIN_HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME` | move the binary (`$XDG_BIN_HOME`, else `$XDG_DATA_HOME/../bin`), and the env scripts and the receipt (`$XDG_CONFIG_HOME/vinex`) |
| `VINEX_DOWNLOAD_URL`, `INSTALLER_DOWNLOAD_URL` | download the archives from another base URL. `INSTALLER_DOWNLOAD_URL` is generic: a value set for another dist-built tool redirects vinex too |
| `VINEX_INSTALLER_GITHUB_BASE_URL`, `VINEX_INSTALLER_GHE_BASE_URL` | another GitHub host; the release path `/vinexhq/vinex/releases/download/<tag>` is appended |
| `VINEX_GITHUB_TOKEN` | sent as `Authorization: Bearer` to **whatever download URL is in use**, mirrors included: don't set it with a mirror |
| `HTTPS_PROXY`, `ALL_PROXY` | proxy |

An overridden URL may be plain `http://`: the installer doesn't insist on HTTPS there.

### What the installer writes

The sh installer, in an empty `HOME`:

```text
~/.local/bin/vinex
~/.config/vinex/env.sh
~/.config/vinex/env.fish
~/.config/vinex/vinex-receipt.json
~/.profile                              (created)
~/.zshrc                                (created, whatever your shell)
~/.config/fish/conf.d/vinex.env.fish
```

In general, the binary goes to the first of `$XDG_BIN_HOME`, `$XDG_DATA_HOME/../bin` and
`~/.local/bin` that is set, and `env.sh`, `env.fish` and the receipt to
`${XDG_CONFIG_HOME:-~/.config}/vinex/`. The line `. "$HOME/.config/vinex/env.sh"` is
added once to `~/.profile` (created if missing), to every existing one of `.bashrc`,
`.bash_profile` and `.bash_login`, and to the first existing of `.zshrc` and `.zshenv`
(creating `.zshrc` if neither exists); the fish file is always written. With
`VINEX_NO_MODIFY_PATH=1`, only the binary and the receipt are written.

The PowerShell installer writes `vinex.exe` (above), the receipt in
`%LOCALAPPDATA%\vinex\` (or `$env:XDG_CONFIG_HOME\vinex`), and the user `Path` entry.

### Uninstalling

Delete the binary (`~/.local/bin/vinex`, or `vinex.exe` on Windows) and
`~/.config/vinex/` (Windows: `%LOCALAPPDATA%\vinex\`). Then remove the
`. "$HOME/.config/vinex/env.sh"` lines from the shell files listed above and
`~/.config/fish/conf.d/vinex.env.fish`, or on Windows the `.local\bin` entry of your
user `Path` (Settings → System → About → Advanced system settings → Environment
Variables).

### Verifying a download

Every file of a release has a GitHub artifact attestation made by the release
workflow, run on `main`. To install from a downloaded archive, check it first (with
the [GitHub CLI](https://cli.github.com/)):

```console
gh attestation verify vinex-x86_64-unknown-linux-musl.tar.gz --repo vinexhq/vinex --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main
sha256sum -c vinex-x86_64-unknown-linux-musl.tar.gz.sha256
```

On macOS, check the digest with `shasum -a 256 -c vinex-aarch64-apple-darwin.tar.gz.sha256`.

A binary downloaded with a browser is quarantined: on macOS, clear it with
`xattr -d com.apple.quarantine vinex`; on Windows, with `Unblock-File vinex.exe`. The
one-liners don't set it. What the installers and releases guarantee is in
[SECURITY.md](SECURITY.md).

### From crates.io

With a Rust toolchain (1.100 or newer); `--version` is needed for a prerelease:

```sh
cargo install vinex --version 0.1.0-alpha.3 --locked
```

## Build

```console
cargo build --release
./target/release/vinex --help
```

## Use

```console
$ vinex eval "1250 * 1.07^12"
2,815.2395

$ vinex eval "PMT(6%/year to %/month, 30 years, 300_000 USD)"
-1,798.65 USD/month

$ vinex calc examples/pricing.vx          # recompute and write `# =>` results
$ vinex calc --check examples/pricing.vx  # CI: exit 3 if results are out of date
$ vinex check examples/pricing.vx         # errors and warnings, writes nothing

$ vinex get examples/pricing.vx ltv payback
ltv = 725 USD
payback = 6.2069 months

$ vinex set examples/pricing.vx churn=3%/month --get ltv
ltv = 966.67 USD    (was 725 USD)

$ vinex get examples/pricing.vx "customers where seats > 20 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| team |   928 USD/month |
| ent  | 3,000 USD/month |

$ vinex inputs examples/pricing.vx
```

Every command accepts `--json`. Markdown files work too: only ` ```vinex `
blocks are read and written (`isolated` and `skip` attributes are supported).
`vinex calc --check SPEC.md` recomputes every example in the spec and is part
of the test suite.

## Agents (MCP)

`vinex mcp --root <dir>` serves vinex to agents over the
[Model Context Protocol](https://modelcontextprotocol.io) (stdio), as eleven tools:
`vinex_eval`, `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`,
`vinex_inputs`, `vinex_explain`, `vinex_query`, `vinex_add`, `vinex_delete` and
`vinex_fmt`. Each runs its command and returns the JSON that command prints
with `--json`. `--root` is required and names one project directory: every file
a tool reads or writes must be inside it ([SPEC §15](SPEC.md#15-mcp-server-and-agent-integration)).

`vinex agent-instructions` prints a short block telling an agent to compute with
vinex instead of in its head; paste it into `CLAUDE.md` or `AGENTS.md`. The
server also gives it to clients as its instructions.

Install for agents with npm (`npx -y @vinexhq/vinex@0.1.0-alpha.3 …`, no install
script), with the installer above, or with `cargo install`. Every configuration below
pins the version and passes `--root`.

### Claude Code

Claude Code is started from a terminal and inherits its `PATH`. The project's
`.mcp.json`, committed with the project:

```json
{
  "mcpServers": {
    "vinex": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "@vinexhq/vinex@0.1.0-alpha.3", "mcp", "--root", "."]
    }
  }
}
```

or, to write that file, `claude mcp add --scope project vinex -- npx -y @vinexhq/vinex@0.1.0-alpha.3 mcp --root .`.
Claude Code asks you to approve a project's server the first time.

The root is the directory Claude Code was started in. Start Claude Code at the
project's top directory. Started in a subdirectory, vinex serves only that
subdirectory; started in `~/src`, every repository under it. `/` and the home
directory are refused.

### Claude Desktop

Claude Desktop is a GUI app. Started from the Dock, it gets launchd's `PATH`
(`/usr/bin:/bin:/usr/sbin:/sbin`), where `npx` and `node` usually aren't, so give
the vinex binary and the root as absolute paths. Its configuration is per user:
`~/Library/Application Support/Claude/claude_desktop_config.json` on macOS,
`%APPDATA%\Claude\claude_desktop_config.json` on Windows. Run `command -v vinex`
and paste what it prints (the installer puts vinex in `~/.local/bin`); add the
`vinex` entry to the `mcpServers` you already have:

```json
{
  "mcpServers": {
    "vinex": {
      "command": "/Users/alice/.local/bin/vinex",
      "args": ["mcp", "--root", "/Users/alice/projects/pricing"]
    }
  }
}
```

- With npm, give `npx` by absolute path and a `PATH` that holds `node`:

  ```json
  {
    "mcpServers": {
      "vinex": {
        "command": "/opt/homebrew/bin/npx",
        "args": ["-y", "@vinexhq/vinex@0.1.0-alpha.3", "mcp", "--root", "/Users/alice/projects/pricing"],
        "env": { "PATH": "/opt/homebrew/bin:/usr/bin:/bin" }
      }
    }
  }
  ```

- On Windows: `"command": "C:\\Users\\alice\\.local\\bin\\vinex.exe"`,
  `"args": ["mcp", "--root", "C:\\Users\\alice\\projects\\pricing"]`.

Quit Claude Desktop and start it again after editing the file. Not yet checked by
hand with 0.1.0-alpha.3.

### Cursor

Not yet checked by hand. Cursor's per-user file is `~/.cursor/mcp.json`; its
servers need `"type": "stdio"`. Absolute paths, as for Claude Desktop:

```json
{
  "mcpServers": {
    "vinex": {
      "type": "stdio",
      "command": "/Users/alice/.local/bin/vinex",
      "args": ["mcp", "--root", "/Users/alice/projects/pricing"]
    }
  }
}
```

### VS Code

Not yet checked by hand. VS Code's Copilot reads MCP servers from the per-user
`~/.copilot/mcp-config.json` (`$COPILOT_HOME/mcp-config.json` when that is set),
with the same block as Cursor's above, absolute paths included. VS Code's
editor-managed `mcp.json` (its `servers` format) is deprecated. A workspace-root
`.mcp.json`, Claude Code's project file, may be read too, but where VS Code then
starts the server isn't documented: from the Dock that could be `/`, which vinex
refuses as a root. Keep absolute paths in per-user files, never in a file
committed to a project.

## Prototype status

The third alpha, **0.1.0-alpha.3**, is installable (above). It is a prototype: the
format and the CLI may still change before 0.1.0.

Implemented from the spec:

- exact rational arithmetic, percents, units and unit algebra, currencies and
  `rate` declarations (with `rate-conflict` detection), dates
- value declarations, `fn`, `unit`, `##` sections and descriptions
- tables: typed and unit columns, computed columns, per-row overrides,
  `prev()`, `row()`, `where`, `sort by`, `select`, `limit`, `t[i]`, `t[pred]`
- grids with A1 references and ranges, and `table … excel`, in Excel mode
- error values with codes, locations and hints; cycle detection
- CLI: `eval`, `get`, `set` (including table cells, `--rate`, `--write`),
  `check`, `calc`, `inputs`, `explain`, `query`, `add`, `delete`, `fmt`;
  Markdown files; `--json`; exit codes
- 73 built-in functions (logic, aggregates, maths, text, dates, `PMT`,
  `PV`, `FV`, `NPV`, `XLOOKUP`, `NUMBER`, `UNITOF`)
- safety (milestone M1a): no crash or hang on any known input; numbers bounded
  to 10^±10000 and rounded to 34 digits past 1,000; dates 0001-01-01 to
  9999-12-31; vinex reads and writes only `.vx` and Markdown files, never
  through symlinks, and replaces files atomically; `calc` and `set --write`
  edits are exact and idempotent; Markdown blocks found per CommonMark; CI on
  Linux, macOS and Windows with fuzzing
- evaluator (milestone M1b): demand-driven and iterative, so long chains of
  values, rows and operators never exhaust the stack; results don't depend on
  evaluation order; cycles and unknown names can't be hidden by `IFERROR`;
  `check` finds misspelled names without evaluating and warns about shadowed
  names; `@name` for the enclosing row in filters; lazy tables; resource
  limits (`--max-steps`, `--max-memory`, `--timeout`) that never change a
  result; performance ceilings enforced in CI
- text safety (milestone M2): UTF-8 with an optional BOM; UTF-16/UTF-32 and
  invalid bytes reported with their location; bidi, line-structure, tag and
  invisible characters refused in code and comments (Trojan Source) and
  escaped in all output; names normalised to NFKC; `confusable-name`
  (including look-alikes of built-ins, units and keywords) and `case-name`
  warnings
- language core and JSON contract (milestone M3a): every `--json` output has
  one envelope, value shape and diagnostic shape (`"schema": 1`), described by
  [schema/v1.json](schema/v1.json) and validated by the tests; errors and
  warnings in one compiler layout everywhere, located where they started with
  the values and cells they passed through (`cause`); the `convention`
  warning for month and year conversions; small amounts show 3 significant
  digits (`0.015 USD`, `0.0137%`) and huge or tiny ones scientific form
  (`1.60694e60`, `2e-8 USD`); errors and blanks in built-in arguments,
  lookups and conditions follow one rule; `check --overrides`; `A:A` and
  `1:1` ranges; ISO 4217 currencies
- built-in semantics (milestone M3b): every built-in has one written meaning
  (SPEC §13) and is characterised against an independent reference in
  `tests/builtins/*.vx`: Microsoft's documented results, a vinex rule citing
  its spec section, or a closed form that `scripts/oracle.py` (Python,
  standard library only) recomputes without vinex's code. Finance with units
  and a payment period (`FV(6%/year, 10 years, -100 USD/month)` is
  `15,816.95 USD`), text functions on raw values (`LEN(1234567)` is `7`),
  `FLOOR` and `CEILING` (`s·⌊x/s⌋`, `s·⌈x/s⌉`: `FLOOR(-2.5, 2)` is `-4`), the
  `DATE` year rule, text ordering, and Excel mode's coercions (`TRUE`/`FALSE`,
  dates as serials on Excel's calendar, the reference rule)
- agents (milestone M5): `vinex mcp --root <dir>` serves `eval`, `get`, `set`,
  `check`, `calc` and `inputs` as MCP tools, confined to one directory (every
  path walked from it); each call bounded in steps, time (`--timeout`, 30s by
  default), memory and output (`--max-output`, 4M), and cancellable;
  `vinex agent-instructions`; `calc` and `set --write` refuse to write a file
  that changed since vinex read it; npm packages and a Homebrew tap
- reading and editing (milestone M6): `explain` shows how a value or cell is
  computed, `query` evaluates a table expression, `add` and `delete` edit table
  rows (refusing an edit that would make an error, unless `--force`), and `fmt`
  lays files out canonically (aligned `=` and `# =>`, padded tables), checking
  that nothing changes meaning; each is an MCP tool too

Not built yet:

- `import` between files, `fx update`
- Excel and CSV import/export
- `OFFSET`, `INDIRECT`, `INDEX`, `MATCH`, `VLOOKUP`, `HLOOKUP`, the
  conditional aggregates (`SUMIFS`, …), most statistics,
  `IRR`/`XIRR`/`RATE`/`NPER`, and a few text and date functions
- irrational results (`SQRT(2)`, `LN`, fractional powers) are accurate to
  about 16 digits instead of 34; they are flagged as inexact (M8)
- `--precision` / `--exact`
- per-row conditional aggregates and lookups are O(rows²) (`SUMIFS`, `XLOOKUP`
  over the same table; indexes come in M8)

## Test

```console
cargo test
python3 -I scripts/oracle.py --check tests/builtins/
```

The first runs every test, including the spec's examples and the built-ins'
characterisation files; the second recomputes those files' closed-form
references independently.

## Licence

Copyright © 2026 The vinex contributors.

The code is licensed under either the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your option. The specification,
[SPEC.md](SPEC.md), is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The third-party
software in the release binaries, with its licences, is listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
