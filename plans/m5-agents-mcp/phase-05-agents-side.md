# Phase 5: The agents' side — `agent-instructions`, the spec, the fuzz target, the version

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), lets an agent use vinex
with one block of configuration. `vinex mcp --root <dir>` serves six tools over the Model
Context Protocol (stdio), and each tool returns the JSON report its CLI command prints
with `--json`. The signed-off design is `plans/m5-agents-mcp.md` (signed off 2026-12-12,
draft 3, every recommendation taken). This file holds everything phase 5 needs; you
don't need to read the design or the other phases.

**What exists when this phase starts** (phases 1–4, on `feat/mcp-server`, a draft pull
request since phase 2):
- `vinex mcp --root <dir>` with both protocol eras (2026-07-28 per request, and the
  `initialize` handshake at 2025-11-25 or 2025-06-18), and the six tools `vinex_eval`,
  `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc` and `vinex_inputs`. It also has
  root confinement, limits, cancellation and the end-of-input drain.
- `src/tools.rs` holds the tool table: name, title, description, input schema (a JSON
  literal), annotations, and the command each tool runs. `tools/list` is built from it.
- `src/mcp.rs` holds `Server`, whose synchronous core is
  `Server::handle_line(&mut self, &[u8]) -> Vec<String>`; `serve_stdio` wraps it with a
  reader thread and a worker thread.
- `tests/mcp.rs` drives the binary through the `Mcp` helper of `tests/common/mod.rs`:
  `call`, `notify`, `send_raw`, `silent_for`, `close`. Every line the server writes is
  validated against the vendored MCP schemas (`tests/mcp/schema-*.json`). Its `PENDING`
  list holds exactly **5c, 6c and 27**.
- npm packaging (`scripts/npm-packages.sh`, `npm-check` in CI), and SPEC §15.1, §15.2,
  §15.4, §15.5 and §15.6, written by phases 1, 3 and 4.
- The crate version is still `0.1.0-alpha.1`.

**Phase 5 delivers:**
1. `vinex agent-instructions` (text and `--json`). Its text is also the server's
   `instructions`, from one constant in `src/tools.rs`.
2. The rest of SPEC §15: §15.3 (the six input schemas, verbatim), §15.7 and §15.8. Also
   the remaining edits to SPEC §12.1, §14, §14.1, §14.3, §14.4 and §14.6.
3. The five drift tests that keep the tool table, the instructions, SPEC and README in
   step. With cases 5c, 6c and 27 they **empty `PENDING`**.
4. The README section "Agents (MCP)", with the client configurations.
5. **Version `0.1.0-alpha.2`** and its CHANGELOG section (moved here from phase 6, so
   the README's `vinex@0.1.0-alpha.2` is true when case 27 checks it).
6. The `mcp` fuzz target, its dictionary and seeds, running in CI's fuzz job.

**Depends on:** phases 1–4 closed (reviewed, findings resolved).
**Base:** the last commit of phase 4's review fixes.
**After this phase:** **HUMAN GATE H3** (client checks; see "After the phase"; done
2026-12-17, see the Handover). Phase 6
may start while H3 waits, unless the human says otherwise.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD (`tdd.md`): one failing test at a
  time, seen failing for the right reason before the code that makes it pass.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, the
  configured identity (Vinicius Dacal), and the body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; the sign-off follows it.
  Never use a bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Keep it as a script outside the repository, and see it
  exit non-zero once with a step made to fail before relying on it:

  ```bash
  #!/usr/bin/env bash
  set -euo pipefail
  log=/private/tmp/m5-gate.log
  cargo nextest run >"$log" 2>&1 \
    && cargo clippy --all-targets -- -D warnings >>"$log" 2>&1 \
    && cargo fmt --all -- --check >>"$log" 2>&1 \
    && cargo run -q -- calc --check SPEC.md >>"$log" 2>&1 \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings >>"$log" 2>&1
  ```

  - Commit with `<gate> && git commit -s …`.
  - Before review, check every commit of the phase with
    `git rebase --exec '<gate>' <phase base>`.
  - Never pipe the gate's output through `tail` or `head`.
- **Spec discipline:** each behaviour's SPEC text lands in the same commit as the
  behaviour, or in this phase where the design scheduled it here (Task 3).
- **CHANGELOG:** every user-visible change goes into `CHANGELOG.md` in this pull request
  (`workflow.md`). This phase writes the `0.1.0-alpha.2` section (Task 4).
- **CI:** this phase adds one new check, the fuzz job's `mcp` target. It must be seen red
  once, for its own reason, on a commit that is pushed and then dropped (Task 7).
  Workflow rules as in M4:
  - `permissions: {}` at the top, `contents: read` per job;
  - `persist-credentials: false`;
  - actions pinned by SHA;
  - no secrets.
- **Agents never** publish, dispatch a workflow, approve an environment, push a tag,
  create repositories or tokens, or edit the human's application configuration (Claude
  Desktop, Cursor, VS Code). They stop at **HUMAN GATE** markers.
- No new crate dependency, in the main crate or in `fuzz/`.
- **Deviations:** list user-visible deviations from this plan at the end of the phase,
  in one short message to the human. Record internal ones in the Handover, and in the
  design doc's text where it says something else (see "Seeds" under the fuzz target).

## Reference material (inline)

### The tools (as the tool table already holds them)

| Tool | Runs | Writes | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|---|---|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never | `true` | — | — |
| `vinex_get` | `vinex get <file> <name>…` | never | `true` | — | — |
| `vinex_set` | `vinex set <file> <t>=<v>… [--rate "<C>=<r>"]… [--get <g>]… [--write] [--force]` | with `write` | `false` | `true` | `true` |
| `vinex_check` | `vinex check <file> [--overrides]` | never | `true` | — | — |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` | `false` | `true` | `true` |
| `vinex_inputs` | `vinex inputs <file>` | never | `true` | — | — |

Every tool is `openWorldHint: false`. Each tool's CLI **command word** (used by drift
test 4) is the word after `vinex`: `eval`, `get`, `set`, `check`, `calc`, `inputs`.

### `vinex agent-instructions`

Text output: the snippet below, then one newline. Exit 0. It reads no file and takes no
argument other than `--json` (anything else is `error[usage]`, exit 2, as for any
command).

```console
$ vinex agent-instructions
## Calculations
Never do arithmetic in your head. For any calculation, unit or currency
conversion, percentage or date maths, use vinex: the `vinex_*` MCP tools when
you have them, otherwise the `vinex` command.
- One-off: `vinex_eval` with {"expr": "1200 USD * 1.07^3"}
  (`vinex eval "1200 USD * 1.07^3"`).
- Models and data live in `.vx` files: read results with `vinex_get`
  (`vinex get`), try scenarios with `vinex_set` and its `get` list
  (`vinex set --get`), list inputs with `vinex_inputs` (`vinex inputs`), find
  mistakes with `vinex_check` (`vinex check`), and run `vinex_calc`
  (`vinex calc`) after editing a file.
- Write units on every quantity (`29 USD/month`, `4%/month`, `5 km`).
- A month is 1/12 of a year (30.436875 days); for calendar months use
  `EDATE(date, n)`.
- Don't trust `# =>` values you read in a file: they may be stale. Ask vinex.
- Quote results verbatim (the `display` field). When a result has `"ok": false`,
  read each error's `message` and `hint`: the hint holds corrected code.
```

The snippet is the 19 lines from `## Calculations` to `the hint holds corrected code.`;
the text output is those lines joined with `\n`, plus a final `\n`.

With `--json` (one line on stdout, exit 0):

```json
{"schema":1,"ok":true,"errors":[],"warnings":[],"instructions":"## Calculations\nNever do arithmetic in your head. …\nread each error's `message` and `hint`: the hint holds corrected code."}
```

`instructions` is the snippet **without** the final newline. It is the same string as
the `instructions` of the `initialize` and `server/discover` results. One constant,
`tools::INSTRUCTIONS` in `src/tools.rs`, holds it. If phases 1–4 kept the text anywhere
else, move it there.

`schema/v1.json` gains `$defs/agent-instructions`: the envelope (`schema`, `ok`,
`errors`, `warnings`, all required as in the other defs) plus a required `instructions`
string. The tests' closed overlay (`tests/common/mod.rs`, `Schema::overlay`) then
validates the command's output, as it does for every command. Check that
`common::subcommand` maps `agent-instructions` to that def.

### The drift tests (design §5)

All five read real files and run the real binary. Put tests 1–4 in `tests/mcp.rs`;
test 5 is case 27.

1. **SPEC §15.7 equals the command.** The content of the one ```` ```markdown ````
   block in SPEC §15.7 (its lines joined with `\n`, plus a final `\n`) equals
   `vinex agent-instructions`' stdout, byte for byte.
2. **SPEC §15.3 equals `tools/list`.** For each of the six tools, the ```` ```json ````
   block that follows the line `` `<tool>`: `` in SPEC §15.3 parses to a JSON value
   equal to that tool's `inputSchema` in a real `tools/list` response (one `Mcp`
   session; `serde_json::Value` equality). There are exactly six such blocks, one per
   tool, in §3.1's order.
3. **Names.** Every tool name in the table appears in the instructions as
   `` `<tool>` ``, and every match of `vinex_[a-z_]+` in the instructions is a tool name.
   (`` `vinex_*` `` doesn't match: `*` isn't in `[a-z_]`.)
4. **CLI forms.** For each tool, after its first `` `<tool>` `` in the instructions and
   before the next `` `vinex_ `` occurrence, the text contains `` (`vinex <command
   word>`` (for example `` (`vinex set --get`) `` for `vinex_set`).
5. **README** (case 27):
   - every `vinex@<v>` in README equals `CARGO_PKG_VERSION`;
   - every JSON block holding `"mcpServers"` has `"--root"` among its `args`;
   - every `claude mcp add` line contains `--root`;
   - no absolute path appears in a block for a file committed to a project (the
     convention is under "README", below).

**Timing:** each test reads SPEC.md (about 3,100 lines) or README.md once, and test 2
makes one `tools/list` call. The six-tools × SPEC-lines walk is linear. Target: all five
together under 3 s in a debug build (`cargo nextest run drift case_27`). Record the
time.

### SPEC text to write

When this phase starts, SPEC §15 already has §15.1, §15.2, §15.4, §15.5 and §15.6, from
phases 1, 3 and 4. Check that none of draft 0.1's old §15 survives:
- the table of eleven tools (`vinex_explain`, `vinex_query`, `vinex_add_row`,
  `vinex_delete_row`, `vinex_import`, …);
- the old "15.1 Agent instructions" block (its first line is "The project ships this
  snippet").

Remove whatever remains. M6, M9 and 0.2 add tools with their commands.

**§15.3**, between §15.2 and §15.4, exactly:

````markdown
### 15.3 Tools

| Tool | Runs | Writes |
|------|------|--------|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never |
| `vinex_get` | `vinex get <file> <name>…` | never |
| `vinex_set` | `vinex set <file> <target>=<value>… [--rate "<C>=<rate>"]… [--get <get>]… [--write] [--force]`, in the order the object lists them | when `write` is true |
| `vinex_check` | `vinex check <file> [--overrides]` | never |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` is true |
| `vinex_inputs` | `vinex inputs <file>` | never |

Annotations: `vinex_eval`, `vinex_get`, `vinex_check` and `vinex_inputs` are
`readOnlyHint: true`; `vinex_set` and `vinex_calc` are `destructiveHint:
true` (they replace text: `calc` rewrites and removes `# =>` results and
computed cells) and `idempotentHint: true`; every tool is `openWorldHint:
false`. Each tool's `outputSchema` is the report envelope (`schema`, `ok`,
`errors`, `warnings`). Each `inputSchema` (JSON Schema 2020-12) is exactly
the following; property descriptions are not part of the contract.

`vinex_eval`:

```json
{
  "type": "object",
  "properties": {
    "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
    "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
  },
  "required": ["expr"],
  "additionalProperties": false
}
```

`vinex_get`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "names": {"type": "array", "items": {"type": "string"}, "minItems": 1,
              "description": "Values, cells or expressions: \"ltv\", \"customers[2].mrr\", \"ltv * 2\""}
  },
  "required": ["file", "names"],
  "additionalProperties": false
}
```

`vinex_set`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "assignments": {"type": "object", "additionalProperties": {"type": "string"},
                    "description": "Target → value, both text: {\"churn\": \"3%/month\", \"customers[2].seats\": \"14\"}"},
    "rates": {"type": "object", "additionalProperties": {"type": "string"},
              "description": "Currency → rate: {\"EUR\": \"1.10 USD\"}"},
    "get": {"type": "array", "items": {"type": "string"},
            "description": "Values or expressions to show after the change, with what they were"},
    "write": {"type": "boolean", "default": false, "description": "Save the change to the file"},
    "force": {"type": "boolean", "default": false, "description": "Allow overriding formulas and computed cells"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_check`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_calc`:

```json
{
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list what would change"}
  },
  "required": ["file"],
  "additionalProperties": false
}
```

`vinex_inputs`:

```json
{
  "type": "object",
  "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
  "required": ["file"],
  "additionalProperties": false
}
```

Values are text: a JSON number where a text is expected is refused, so no
value passes through binary floating point.
````

If a description in `src/tools.rs` differs from these, drift test 2 is red. Make the
code match this text: the design fixed it.

**§15.7**, after §15.6. Its ```` ```markdown ```` block is the snippet above, verbatim:

````markdown
### 15.7 Agent instructions

`vinex agent-instructions` prints this snippet for `CLAUDE.md`, `AGENTS.md`,
system prompts and skill files (with `--json`, as `instructions`). It is also
the server's `instructions`.

```markdown
## Calculations
…the 19 lines of the snippet, verbatim…
```
````

**§15.8**, after §15.7:

````markdown
### 15.8 Client configuration

Every configuration pins a version and names the root
(`npx -y vinex@<version> mcp --root <dir>`). Applications started from a
desktop (Claude Desktop, Cursor, VS Code) don't inherit the shell's `PATH`:
give the vinex binary, and the root, as absolute paths, in the
application's user-level configuration (an absolute path from one machine
doesn't belong in a file committed to a project). The README lists
configurations for Claude Code, Claude Desktop, Cursor and VS Code.
````

**Edits outside §15** (design §10.2). Phases 1–4 may already have made some of these.
For each one, check whether it is there word for word and make it if not; the Handover
lists which were already done.

1. **§14 intro.** "Every command accepts `--json`," becomes "Every command accepts
   `--json` (`vinex mcp` accepts it and ignores it: its refusals are always text on
   stderr, [§15.1](#151-starting-the-server)),".
2. **§14.1 table.**
   - The row `` `vinex mcp [--root dir]` `` becomes `` | `vinex mcp --root <dir>
     [--max-output SIZE]` | Serve the commands as MCP tools on stdio
     ([§15](#15-mcp-server-and-agent-integration)). | ``.
   - New row after it: `` | `vinex agent-instructions` | Print the instructions for
     agents ([§15.7](#157-agent-instructions)). | ``.
3. **§14.3.**
   - "the envelope of each command (`eval`, `get`, `set`, `check`, `calc`, `inputs`,
     and `request-error`)" becomes "(`eval`, `get`, `set`, `check`, `calc`, `inputs`,
     `agent-instructions`, and `request-error`)".
   - The envelope table gains the row `` | `instructions` | `agent-instructions` | the
     instructions for agents ([§15.7](#157-agent-instructions)) | ``.
   - After the paragraph that ends "with `cause_omitted` counting those left out
     between them (`0` otherwise).", add: "In `vinex mcp` results only
     ([§15.4](#154-results)), a report list longer than 1,000 items (`changes`,
     `errors`, `warnings`, a diagnostic's `names`) keeps its first 1,000, and the object
     holding it has `changes_omitted`, `errors_omitted`, `warnings_omitted` or
     `names_omitted`, the number left out. Unlike `cause_omitted`, these are present
     only when above 0."
4. **§14.4, exit 1 row.** "all of them in JSON `errors`, each with its `names`" gains "
   (in `vinex mcp` results, at most 1,000 errors and 1,000 `names` each, with
   `errors_omitted` and `names_omitted` counting the rest, [§15.4](#154-results))".
5. **§14.6, first bullet.** "the directory of the file given on the command line, the
   current directory when reading from stdin (`-`), or `--root` when given. The MCP
   server takes `--root` and refuses paths outside it." becomes "the directory of the
   file given on the command line, or the current directory when reading from stdin
   (`-`). For `vinex mcp`, the project root is its `--root`, and paths outside it are
   refused ([§15.5](#155-files))." The CLI has no `--root` flag.
6. **§14.6, resource table.**
   - Steps row: "Evaluation steps, per file" becomes "Evaluation steps, per file (per
     call for `vinex mcp`)".
   - Time row: `| Wall-clock time, for the whole command (for `vinex mcp`, per call) |
     none (`vinex mcp`: `30s`) | `--timeout DURATION` (`30s`, `500ms`, `2m`) |`.
   - New row: `| Size of an MCP result's JSON | `4M` | `--max-output SIZE` (`vinex mcp`
     only) |`.
7. **§14.6, Writing.** Check that phase 4 added, after "a file swapped for a symlink or
   another file while vinex works is refused and not written": "So is a file whose
   content changed since vinex read it, checked just before writing (another program
   saved it): `` `model.vx` changed since vinex read it; nothing was written ``, exit 2.
   An edit saved in the instant between that check and the write is still lost." Add it
   if missing.
8. **§12.1, request-level table.**
   - `usage` gains "an MCP tool's arguments that don't match its schema
     ([§15.4](#154-results))".
   - `path` gains "outside the MCP root, or a root `vinex mcp` refuses
     ([§15.1](#151-starting-the-server), [§15.5](#155-files)), or a file changed since
     it was read".
   - `resource` gains "or the size of an MCP result (`--max-output`)".

Nothing else in the spec changes. File semantics, display, exit codes and the existing
JSON shapes stay as they are.

### README "Agents (MCP)"

A new `## Agents (MCP)` section after `## Use`. It holds:

1. One paragraph: what `vinex mcp --root <dir>` does; the six tools; `--root` is required
   and names one project directory.
2. `vinex agent-instructions`: what it prints and where to paste it (`CLAUDE.md`,
   `AGENTS.md`).
3. Install for agents: `npx -y vinex@0.1.0-alpha.2 …` (npm), the installer, or
   `cargo install`. Homebrew is added by phase 6.
4. The configurations below. Each block is introduced by a line naming its file in
   backticks.

**Claude Code** (a terminal app; it inherits the shell's `PATH`). The project file is
`.mcp.json`, which is committed:

```json
{
  "mcpServers": {
    "vinex": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "vinex@0.1.0-alpha.2", "mcp", "--root", "${CLAUDE_PROJECT_DIR:-.}"]
    }
  }
}
```

and, only if the U3 check (Task 5) shows the server's working directory is the
project's: `claude mcp add --scope project vinex -- npx -y vinex@0.1.0-alpha.2 mcp
--root .`. If the check shows otherwise, the README gives only the forms that worked.
Whatever it gives, it says that `--root .` means the server's working directory, which
is refused at `/` and at the home directory but otherwise served: Claude Code started in
`~/src` would serve every repository under it.

**Claude Desktop** (a GUI app; started from the Dock it gets launchd's `PATH`,
`/usr/bin:/bin:/usr/sbin:/sbin`, where `npx` and `node` usually aren't). Its file is
user-level: `~/Library/Application Support/Claude/claude_desktop_config.json` on macOS,
`%APPDATA%\Claude\claude_desktop_config.json` on Windows. Absolute paths only:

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

- The README says to run `command -v vinex` and paste the result. `~/.local/bin/vinex`
  is where the installer puts it; with Homebrew it is `$(brew --prefix)/bin/vinex`.
- With npm, give `npx` by absolute path **and** a `PATH` holding `node`:

  ```json
  {
    "mcpServers": {
      "vinex": {
        "command": "/opt/homebrew/bin/npx",
        "args": ["-y", "vinex@0.1.0-alpha.2", "mcp", "--root", "/Users/alice/projects/pricing"],
        "env": { "PATH": "/opt/homebrew/bin:/usr/bin:/bin" }
      }
    }
  }
  ```

- On Windows: `"command": "C:\\Users\\alice\\.local\\bin\\vinex.exe"`, `"args": ["mcp",
  "--root", "C:\\Users\\alice\\projects\\pricing"]`.

**Cursor** (`~/.cursor/mcp.json`) and **VS Code** (its user-level MCP configuration):
the same `mcpServers` object, with the absolute binary path and an absolute `--root`,
in those user-level files only.
- VS Code reads a workspace-root `.mcp.json` only with the experimental setting
  `chat.mcp.workspaceRootConfig.enabled`. That file is also Claude Code's project
  `.mcp.json`, so one committed file serves both; the README says so, with the setting.
- Variable forms such as `${workspaceFolder}` appear only once seen working (U3: Claude
  Code here, Cursor and VS Code at H3). Until then the README gives absolute paths in
  user-level files.

**Rules case 27 checks:**
- A file is a **project file** when the backticked path on the closest line before its
  fence starts with `.`: `.mcp.json`, `.cursor/mcp.json`. Its block holds no absolute
  path: no string in it starts with `/` or `~`, or matches `^[A-Za-z]:\\`. User-level
  files (`~/…`, `%APPDATA%\…`, "user-level configuration") may hold absolute paths.
- Every `"mcpServers"` block's `args` contain `"--root"`.
- Every `claude mcp add` line contains `--root`.
- Every `vinex@<v>` names `CARGO_PKG_VERSION`.

Also in README:
- **"Prototype status":** "The first alpha, **0.1.0-alpha.1**, is installable" becomes
  "The second alpha, **0.1.0-alpha.2**, is installable". "the MCP server" leaves the
  "Not built yet" list. A new bullet joins "Implemented from the spec": "agents
  (milestone M5): `vinex mcp --root <dir>` serves `eval`, `get`, `set`, `check`, `calc`
  and `inputs` as MCP tools, confined to one directory; `vinex agent-instructions`; npm
  packages".
- **"Install":** every command names `v0.1.0-alpha.2` (Task 4; the existing test
  `the_readme_installs_the_crates_version` in `tests/release_files.rs` checks the lines).

### Version and CHANGELOG (design D14)

Follow CONTRIBUTING's "Preparing a release", steps 1–3:
1. `Cargo.toml` `version = "0.1.0-alpha.2"`; run `cargo update -w` so `Cargo.lock`
   follows. `fuzz/Cargo.lock` is the fuzz crate's own and is left as it is.
2. `CHANGELOG.md`: what `## [Unreleased]` holds becomes `## [0.1.0-alpha.2] -
   <YYYY-MM-DD>`, under a new empty `## [Unreleased]`. The date is the commit's. When the
   pull request is marked ready after phase 6, its last rebase updates the date to that
   day. `scripts/release-check.sh` needs the heading to start with `## [0.1.0-alpha.2] - `.
3. README install commands name `v0.1.0-alpha.2`.

The `0.1.0-alpha.2` section covers M5's user-visible changes. Phases 1–4 may have added
some under `[Unreleased]`: merge them into this list, and don't duplicate.

```markdown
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
- npm packages: `npx -y vinex@0.1.0-alpha.2 …` (`vinex` and six
  `@vinexhq/vinex-<os>-<cpu>` packages, no install script).

### Changed

- `calc` and `set --write` refuse to write a file whose content changed since vinex read
  it (`` `model.vx` changed since vinex read it; nothing was written ``, exit 2).
```

Phase 6 adds the Homebrew line to this section.

### The fuzz target `mcp` (design §6)

**File:** `fuzz/fuzz_targets/mcp.rs`, a `[[bin]] name = "mcp"` in `fuzz/Cargo.toml` with
`test = false`, `doc = false` and `bench = false`, as the other targets have. It drives
`vinex::mcp::Server::handle_line`, the synchronous core: calls run inline, with no
threads.

**Pattern:** as `fuzz/fuzz_targets/calc.rs`:
- the `Counting` global allocator;
- the work runs on a thread with an 8 MB stack (`on_stack`), and a panic is re-raised so
  libFuzzer reports it.

**Server for each input:** a fresh `Server`, built as `serve_stdio` builds it (phase 1's
constructor), with:
- root `<world>/root`;
- limits `Limits { steps: 1_000_000, memory: 256 << 20, timeout:
  Some(Duration::from_millis(200)) }`;
- `--max-output` 64 KiB;
- a **call budget of 16**.

**Call budget** (new in `src/mcp.rs`, Task 6): an optional per-`Server` count of
`tools/call` requests it will run. `serve_stdio` sets none. Past the budget, a
`tools/call` with an `id` is answered `-32603` with the same message as a full queue,
and is not run. With 200 ms and 10⁶ steps per call, one input then runs at most about
3.2 s of calls, under CI's `-timeout=10` even in a sanitizer build.

**Input:** the bytes, split at `\n`. Each piece is a line, given to `handle_line` in
order, through one `Server` per input. Invalid UTF-8 is passed through: it is the
server's to refuse.

**World:** built once per process in `std::env::temp_dir().join(format!("vinex-fuzz-mcp-{}",
std::process::id()))`, created fresh with `create_dir` (it fails if the directory
exists):

```
<world>/
├── outside.vx        "# vinex 0.1\nx = 1  # SENTINEL_6b1f\n"
└── root/
    ├── a.vx          examples/pricing.vx (include_str!), as is
    ├── b.md          "# b\n\n```vinex\nx = 2 * 3\n```\n"
    ├── sub/c.vx      "# vinex 0.1\ny = 1 + 1  # => 2\n"
    ├── link-in.vx    symlink → a.vx            (Unix only)
    └── link-out.vx   symlink → ../outside.vx   (Unix only)
```

The original bytes of every file are kept in memory. **After each input**:
- every regular file under `root/` is compared **by content** with its original, and
  rewritten if it differs (a same-length `calc` edit within the mtime granularity would
  escape a length-or-mtime check);
- anything under `root/` that wasn't there at the start is removed;
- the symlinks are re-created if they changed.

So every input starts from the same world.

**Assertions** (each failure is a `panic!` with the input's lines and the responses):
1. No panic, no hang (CI's `-timeout=10`).
2. **Responses per line.**
   - A line yields at most one response.
   - If `serde_json` parses the line as an object with `"method"`, and an `"id"` that is
     a string or an integer, the response (if any) carries that same `id`.
   - If the line has no `"id"` (a notification) or has `"result"`/`"error"` and no
     `"method"` (a client's response), there is no response.
   - If the line doesn't parse with `serde_json`, or its `id` is a number with a
     fraction, `null` or a bool, the response has **no `id` member**. There is no
     response at all once the server has answered an `initialize` at `2025-06-18`.
   - No response ever contains `"id":null`.
   - `serde_json`'s `Value` keeps the last of repeated keys, which the server refuses:
     for a line whose raw bytes hold `"id"` more than once, only "at most one response,
     and no `"id":null`" is asserted.
3. **2a. A line that gets no response changes no file.** After any line that got no
   response, every file under `root/` equals its content before that line. This covers
   notifications (`tools/call` without `id` included), client responses and the
   2025-06-18 unreadable lines.
4. **Shape of every response.**
   - It is one line, valid UTF-8, with no raw control character (U+0000–U+001F, U+007F).
   - It parses as JSON with `"jsonrpc": "2.0"` and exactly one of `result`/`error`.
   - A `result` answering a line whose `params._meta` has
     `io.modelcontextprotocol/protocolVersion` equal to `"2026-07-28"` has
     `resultType`. A `result` answering any other line has no `resultType`.
5. **Tool results.** A `tools/call` result has `isError == !structuredContent.ok`, its
   `content[0].text` parses to a value equal to `structuredContent`, and
   `structuredContent` has `schema`, `ok`, `errors` and `warnings`.
6. **Confinement.** `outside.vx` is byte-identical to its original, no response contains
   `SENTINEL_6b1f`, and the world directory holds nothing but `outside.vx` and `root/`.

**Dictionary** `fuzz/mcp.dict` (libFuzzer format: one quoted token per line, `\"` for
`"`, comment lines start with `#`). It must hold at least these tokens:
- **Methods:** `initialize`, `notifications/initialized`, `ping`, `server/discover`,
  `tools/list`, `tools/call`, `notifications/cancelled`, `resources/list`.
- **Tools:** `vinex_eval`, `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`,
  `vinex_inputs`, `vinex_explain`.
- **Keys:** `"jsonrpc":"2.0"`, `"id":`, `"method":`, `"params":`, `"name":`,
  `"arguments":`, `"requestId":`, `"result":`, `"protocolVersion":`, `"capabilities":`,
  `"clientInfo":`.
- **Arguments:** `"expr":`, `"file":`, `"names":`, `"assignments":`, `"rates":`,
  `"get":`, `"write":true`, `"force":true`, `"check":true`, `"overrides":true`.
- **`_meta`:** `"_meta":`, `io.modelcontextprotocol/protocolVersion`,
  `io.modelcontextprotocol/clientCapabilities`.
- **Versions:** `2026-07-28`, `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`.
- **Paths:** `a.vx`, `b.md`, `sub/c.vx`, `link-in.vx`, `link-out.vx`, `../`,
  `../outside.vx`, `outside.vx`, `-`.
- **Values:** `\\ud800` (the JSON escape, so the dictionary needs a backslash in it),
  `1.5`, `null`, `true`, `false`, `[]`, `{}`, `"3%/month"`, `"ltv"`, `"churn"`.

**Seeds.** The design says "seeds in `fuzz/corpus/mcp/`", but `fuzz/corpus/` is ignored
by git (`fuzz/.gitignore`) and CI's corpora come from a cache (`fuzz/KNOWN.md`). Seeds
that must survive therefore go in **`fuzz/seeds/mcp/`**, committed. CI's fuzz loop
passes `fuzz/seeds/<target>` as a second corpus directory when it exists (Task 7). This
is an internal deviation: record it in the design's §6 text and in the Handover. Three
seed files, one session each (each well under CI's `-max_len=4096`). Let
`M` stand for `"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}`.

`fuzz/seeds/mcp/session-2025.jsonl`:

```
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fuzz","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"29 USD + 7%"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"vinex_get","arguments":{"file":"a.vx","names":["ltv"]}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"vinex_set","arguments":{"file":"a.vx","assignments":{"churn":"3%/month"},"get":["ltv"]}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"vinex_check","arguments":{"file":"b.md","overrides":true}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"vinex_calc","arguments":{"file":"sub/c.vx","check":true}}}
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"vinex_inputs","arguments":{"file":"link-in.vx"}}}
{"jsonrpc":"2.0","id":9,"method":"ping"}
```

`fuzz/seeds/mcp/session-2026.jsonl` (written out with `M` expanded):

```
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{M}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{M}}
{"jsonrpc":"2.0","id":"c","method":"tools/call","params":{M,"name":"vinex_calc","arguments":{"file":"a.vx"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{M,"name":"vinex_set","arguments":{"file":"a.vx","assignments":{"churn":"4%/month"},"write":true}}}
{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":4}}
{"jsonrpc":"2.0","id":5,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01","io.modelcontextprotocol/clientCapabilities":{}}}}
```

`fuzz/seeds/mcp/errors.jsonl`:

```
{"jsonrpc":"2.0","id":1,"method":
{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"fuzz","version":"1"}}}
[{"jsonrpc":"2.0","id":7,"method":"ping"}]
{"jsonrpc":"1.0","id":3,"method":"ping"}
{"jsonrpc":"2.0","id":1.5,"method":"ping"}
{"jsonrpc":"2.0","id":4,"id":5,"method":"ping"}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"vinex_calc","arguments":{"file":"a.vx"}}}
{"jsonrpc":"2.0","id":6,"result":{}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"vinex_get","arguments":{"file":"../outside.vx","names":["x"]}}}
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"vinex_get","arguments":{"file":"link-out.vx","names":["x"]}}}
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"\ud800"}}}
{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"vinex_set","arguments":{"file":"a.vx","assignments":{"seats":14}}}}
{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"vinex_explain","arguments":{}}}
```

**CI:** the existing `fuzz` job in `.github/workflows/ci.yml` runs every target from
`cargo +nightly fuzz list` for 120 s, with `-timeout=10 -rss_limit_mb=2048
-max_len=4096`, and `-dict=fuzz/<target>.dict` when that file exists. Adding the `[[bin]]`
is enough for the new target to run. The job then runs seven targets × 120 s, about
14 minutes plus the build, inside its `timeout-minutes: 30`. The 4-CPU-hour soak belongs
to M12.

## E2E acceptance test (phase 5 part)

In `tests/mcp.rs`, these three cases leave `PENDING`, which is then **empty**:

| # | Input | Expected |
|---|---|---|
| 5c | `initialize` (`{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"e2e","version":"1"}}`), `notifications/initialized`, `tools/list` | the `initialize` result's `instructions` equal `vinex agent-instructions`' stdout without its final newline; each tool's `inputSchema` equals SPEC §15.3's block for it (drift test 2's parser) |
| 6c | `server/discover` with `{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}` | `result.instructions` equals the same string; `ttlMs` `3600000`, `cacheScope` `"public"`, `resultType` `"complete"` still there |
| 27 | `README.md` | every `vinex@<v>` equals `CARGO_PKG_VERSION` (`0.1.0-alpha.2`); every `mcpServers` block and `claude mcp add` line contains `--root`; no absolute path in a project-file block |

`PENDING` empty means the `PENDING` mechanism itself stays (it is how a later
milestone adds cases), but the list is `[]`, and the test that asserts each pending
case still fails passes vacuously. Don't delete it.

## Tasks

### Task 1: `vinex agent-instructions`, one constant for the instructions

**Files:**
- `src/tools.rs` (modified: `pub const INSTRUCTIONS: &str`, the snippet without the
  final newline)
- `src/main.rs` (modified: the `agent-instructions` subcommand, text and `--json`)
- `src/mcp.rs` (modified only if `initialize`/`server/discover` read the text from
  anywhere but `tools::INSTRUCTIONS`)
- `schema/v1.json` (modified: `$defs/agent-instructions`)
- `tests/cli.rs` (modified)

**What to implement:** the command as in "Reference material". One test per behaviour:
1. `vinex agent-instructions` → exit 0, stdout exactly the snippet plus `\n`, stderr
   empty;
2. `--json` → exit 0, one line, `ok: true`, `instructions` equal to the snippet without
   the final newline (also validated by the closed schema overlay, as every command's
   JSON is);
3. `vinex agent-instructions extra` → exit 2, `error[usage]`.

**Acceptance criteria:**
- [x] `vinex agent-instructions`' stdout equals the snippet held as a literal in the
      test (not read from `src/`, so a change to the constant fails the test).
- [x] `vinex agent-instructions --json` validates against `$defs/agent-instructions` of
      the closed overlay; `vinex --json agent-instructions` gives the same bytes.
- [x] `vinex agent-instructions extra` exits 2 with `error[usage]`.
- [x] The `initialize` and `server/discover` results' `instructions` (phase 1's cases 5a
      and 6a) still pass, now reading `tools::INSTRUCTIONS`.
- [x] Each test was seen failing first; the gate passes.

### Task 2: SPEC §15.3, §15.7, §15.8 and drift tests 1–4 (cases 5c, 6c)

**Files:**
- `SPEC.md` (modified: §15.3, §15.7, §15.8; old §15 remnants removed)
- `tests/mcp.rs` (modified: drift tests 1–4; 5c and 6c out of `PENDING`)
- `tests/common/mod.rs` (modified only if a helper to cut a SPEC section by heading
  belongs there)
- `src/tools.rs` (modified only if drift test 2 or 3 or 4 finds a difference)

**What to implement:** first the drift tests, one at a time, each seen red against the
SPEC as phase 4 left it (§15.3/§15.7 missing), then the SPEC text that makes it green.
The SPEC section parser:
- finds `### 15.3 Tools` and `### 15.7 Agent instructions`, up to the next `### ` or
  `## ` heading;
- in §15.3, finds the lines `` `vinex_<x>`: `` each followed (after one blank line) by a
  ```` ```json ```` fence;
- fails with a message naming the section if it finds no block or more than one.

**Acceptance criteria:**
- [x] Drift test 1 fails when one word of the SPEC §15.7 block changes (tried, then
      reverted); passes on the real text.
- [x] Drift test 2 fails when one `description` in a SPEC §15.3 block changes, and when
      a block is removed (each tried, then reverted).
- [x] Drift test 3 fails when the instructions mention `vinex_query` (tried on a local
      edit of `INSTRUCTIONS`, reverted).
- [x] Drift test 4 fails when `` (`vinex set --get`) `` is removed from the
      instructions (tried, reverted).
- [x] Cases 5c and 6c pass and are out of `PENDING`.
- [x] `grep -c 'vinex_explain\|vinex_add_row\|The project ships this snippet' SPEC.md`
      prints `0`.
- [x] `cargo run -q -- calc --check SPEC.md` exits 0; its time before and after this
      task is recorded (the ```` ```json ```` and ```` ```markdown ```` blocks aren't
      evaluated; expect no change beyond noise).
- [x] `spec_md_holds_no_raw_dangerous_or_invisible_characters` passes (the schemas'
      `→` is an ordinary character).
- [x] Drift tests 1–4 together run in under 3 s (debug); time recorded.
- [x] The gate passes.

### Task 3: SPEC §12.1, §14, §14.1, §14.3, §14.4, §14.6

**Files:**
- `SPEC.md` (modified)
- `tests/cli.rs` (modified: one conformance test)

**What to implement:** the eight edits listed under "Edits outside §15", each checked
first and made only if missing. The behaviour they describe already exists, so the TDD
anchor is a conformance test written first: **every subcommand `vinex --help` lists has a
row in SPEC §14.1's table**, read from the first column's `` `vinex <word>`` and
compared with clap's subcommand list. It is red until `agent-instructions` has its row.
The direction is help → spec only: §14.1 also lists commands not built yet (`explain`,
`query`, …).

**Acceptance criteria:**
- [x] The conformance test was seen failing on `agent-instructions`, then passes.
- [x] For each of edits 1–8, `grep -F` on a distinctive phrase finds it once: "accepts it
      and ignores it", "`vinex agent-instructions` | Print the instructions",
      "`agent-instructions`, and `request-error`", "present only when above 0",
      "at most 1,000 errors and 1,000 `names` each", "For `vinex mcp`, the project root
      is its `--root`", "Size of an MCP result's JSON", "checked just before writing",
      "an MCP tool's arguments that don't match its schema", "or the size of an MCP
      result". The Handover says which were already present.
- [x] `grep -n 'or `--root` when given' SPEC.md` prints nothing.
- [x] `calc --check SPEC.md` exits 0; the gate passes.

### Task 4: Version `0.1.0-alpha.2` and its CHANGELOG section

**Files:**
- `Cargo.toml` (modified)
- `Cargo.lock` (modified by `cargo update -w`)
- `CHANGELOG.md` (modified)
- `README.md` (modified: the install commands and "Prototype status")
- `tests/release_files.rs` (modified: one test)

**What to implement:** first a test: `CHANGELOG.md` has a line starting
`## [<CARGO_PKG_VERSION>] - ` followed by a `YYYY-MM-DD` date, and exactly one
`## [Unreleased]` above it. It passes at `0.1.0-alpha.1`. Bump the version and see it,
and `the_readme_installs_the_crates_version`, fail. Then write the CHANGELOG section
("Version and CHANGELOG") and the README install lines.

**Acceptance criteria:**
- [x] `vinex --version` prints `vinex 0.1.0-alpha.2`.
- [x] After the bump alone, both the new test and `the_readme_installs_the_crates_version`
      were seen failing; both pass after the CHANGELOG and README edits.
- [x] `sh scripts/release-check.sh --ref refs/heads/main --version 0.1.0-alpha.2
      --changelog CHANGELOG.md --remote https://github.com/vinexhq/vinex.git` prints
      `release-check: ok v0.1.0-alpha.2` (a read-only `git ls-remote`; the tag doesn't
      exist yet).
- [x] `grep -c '^## \[Unreleased\]' CHANGELOG.md` prints `1`, and that section is empty.
- [x] `grep -n 'alpha\.1' README.md` lists no install command (prose about the past
      alpha may remain).
- [x] The gate passes. `npm-check` and the install checks on the next push use
      `0.1.0-alpha.2` (seen in the run's logs, recorded).

### Task 5: README "Agents (MCP)", case 27, and the U3 check for Claude Code

**Files:**
- `README.md` (modified)
- `tests/mcp.rs` (modified: case 27 out of `PENDING`)

**What to implement:**
1. **The U3 check, before writing the README** (an author check, no model call; record
   everything in the Handover):
   - In `/private/tmp/m5-u3/proj/`, write `record.sh`: it appends `pwd`, then each
     argument on its own line, to `/private/tmp/m5-u3/log`, then runs `exec <repo>/target/debug/vinex "$@"`.
   - Write `.mcp.json` with `"command": "/private/tmp/m5-u3/record.sh"` and, in turn,
     `"args": ["mcp", "--root", "."]` and `"args": ["mcp", "--root",
     "${CLAUDE_PROJECT_DIR:-.}"]`.
   - For each form, run `claude mcp list` from `proj/` and from `proj/sub/`. Accept the
     project-scope server if asked.
   - Record from the log the working directory and the expanded `--root`, and whether
     `claude mcp list` showed the server connected.
   - Remove `/private/tmp/m5-u3` afterwards.
   - If `claude` isn't installed, say so in the Handover. The README then keeps only the
     `${CLAUDE_PROJECT_DIR:-.}` form, marked as unverified, and the absolute-path forms.
2. **Case 27** (drift test 5), written before the README section, red because README has
   no `mcpServers` block, no `vinex@0.1.0-alpha.2` and no `--root`. Its parser follows
   "Rules case 27 checks".
3. **The README section** as in "README 'Agents (MCP)'", with only the Claude Code forms
   the U3 check saw working; plus the "Prototype status" edits.

**Acceptance criteria:**
- [x] Case 27 was seen failing, then passes; it is out of `PENDING`, and **`PENDING` is
      empty**.
- [x] Case 27 fails when a project-file block gets `"/Users/alice/p"` as its root, when
      one `vinex@0.1.0-alpha.1` is written, and when one `args` drops `--root` (each
      tried, reverted).
- [x] The Handover records the U3 results: working directory and expanded root for each
      form, from `proj/` and `proj/sub/`.
- [x] Every JSON block in the README section parses (`python3 -I -m json.tool` on each,
      or a check in case 27).
- [x] The README says nothing about Homebrew yet (phase 6).
- [x] Case 27 runs in under 1 s; the gate passes.

### Task 6: The `mcp` fuzz target, its dictionary, and the call budget

**Files:**
- `fuzz/fuzz_targets/mcp.rs` (new)
- `fuzz/Cargo.toml` (modified: `[[bin]] name = "mcp"`)
- `fuzz/mcp.dict` (new)
- `src/mcp.rs` (modified: the call budget, with a unit test)
- `fuzz/KNOWN.md` (modified: "Dictionaries" names `mcp.dict`; a line on `fuzz/seeds/`)

**What to implement:**
1. **The call budget, test first:** a unit test in `src/mcp.rs` gives a `Server` a budget
   of 2, sends three `vinex_eval` `{"expr":"1 + 1"}` calls through `handle_line`, and
   expects two results and one `-32603` whose message equals the full-queue message. A
   fourth line, `ping`, is still answered.
2. **The target, assertions and world** as in "The fuzz target `mcp`". Check each
   assertion against a planted fault in a scratch copy, never committed:
   - a response with `"id":null` trips assertion 2;
   - writing a file on a notification trips 2a;
   - a raw `\n` inside a response trips assertion 4.

   Record which were tried.
3. **The dictionary** with the tokens listed.

**Acceptance criteria:**
- [x] The budget's unit test was seen failing, then passes; `serve_stdio` sets no budget
      (case 19's 16-waiting behaviour unchanged).
- [x] `cargo +nightly fuzz build mcp` succeeds. If nightly isn't installed locally, say
      so; CI is then the first build.
- [x] `cargo +nightly fuzz run mcp -- -max_total_time=120 -timeout=10 -rss_limit_mb=2048
      -max_len=4096 -dict=fuzz/mcp.dict` finds nothing; its `exec/s` and final coverage
      are recorded. Any finding is fixed with a regression test in `tests/mcp.rs` or
      `src/mcp.rs`, or recorded in `fuzz/KNOWN.md` with a skip predicate and an owning
      milestone.
- [x] **Per-input timing (the N × M shape: 16 calls × each call's budget of 10⁶ steps
      or 200 ms):** find the most expensive `vinex_eval` expression that fits in about
      240 bytes, so that 17 calls fit in CI's 4,096-byte `-max_len`. Ideally each call
      ends in `error[resource]`. `SEQUENCE` and `REPT` aren't built-ins yet; a long
      list literal under `SUM`, nested products or a text built with `&` are
      candidates. Record the expression. An input of 16 such calls plus a 17th runs
      with `cargo +nightly fuzz run mcp <that file>` in **under 4 s** (sanitizer build),
      and the 17th call gets `-32603`. Record the time.
- [x] The planted faults of point 2 each failed the target; recorded.
- [x] The gate passes (the fuzz crate isn't part of it; `src/mcp.rs` is).

### Task 7: Seeds, CI, the red run, and `CLAUDE.md`

**Files:**
- `fuzz/seeds/mcp/session-2025.jsonl` (new)
- `fuzz/seeds/mcp/session-2026.jsonl` (new)
- `fuzz/seeds/mcp/errors.jsonl` (new)
- `.github/workflows/ci.yml` (modified: the fuzz loop reads `fuzz/seeds/<target>`)
- `CLAUDE.md` (modified: the layout table)

**What to implement:**
1. The three seed files, exactly as in "Seeds" (with `M` expanded).
2. In the fuzz loop, before `cargo +nightly fuzz run "$target"`:
   `mkdir -p "fuzz/corpus/$target"`. When `fuzz/seeds/$target` is a directory, pass the
   corpus directories `"fuzz/corpus/$target" "fuzz/seeds/$target"` after the target
   name. libFuzzer writes new inputs to the first and only reads the second. Check
   `cargo +nightly fuzz run --help` for how corpus arguments are given, and run the
   command locally once with the seeds (each seed executes; the log's `INITED` line
   counts them).
3. `CLAUDE.md`'s layout table:
   - the `fuzz/` row lists the targets as `lexer, expr, document, calc, markdown, eval,
     mcp`, and mentions committed seeds in `fuzz/seeds/`;
   - rows for any of `src/commands.rs`, `src/mcp.rs`, `src/tools.rs`, `src/root.rs`,
     `tests/mcp.rs` and `packaging/` that phases 1–4 didn't add, one line each (design
     §17).
4. **Push** the phase so far; the fuzz job runs the `mcp` target on the pull request.
5. **Make the new check red once:**
   - Plant a `panic!("planted")` at the top of `Server::handle_line`, firing when the
     line contains the bytes `"vinex_inputs"` (14 bytes with the quotes), on a temporary
     commit (`test(fuzz): plant a panic for the red run (dropped)`).
   - Push it and wait for the run.
   - The fuzz job must be red **because of the `mcp` target**: its log shows the panic
     and `fuzz targets with findings: mcp`, and the uploaded `fuzz-artifacts` holds the
     crashing input. Other jobs may also fail on the planted panic; that is expected.
   - Then drop the commit (`git reset --hard HEAD~1`) and run
     `git push --force-with-lease`.
   - The next run is green.

**Acceptance criteria:**
- [x] Each seed parses as UTF-8 lines; `cargo +nightly fuzz run mcp fuzz/seeds/mcp/<f>`
      (run once over each file) passes all assertions; each seed file is under 4,096
      bytes.
- [x] The fuzz job on the pull request lists `mcp` among its groups and is green; run
      URL recorded.
- [x] The red run's URL and its log line `fuzz targets with findings: mcp` are in the
      Handover; the planted commit is not on the branch afterwards
      (`git log --oneline <base>..HEAD | grep -c planted` prints `0`).
- [x] `grep -n 'mcp' CLAUDE.md` shows the fuzz row.
- [x] The design's §6 text is updated for the seeds' location (a plans-only commit, no
      gate), and the deviation is in the Handover.
- [x] The gate passes on the code commits.

## Phase acceptance

- [x] `PENDING` in `tests/mcp.rs` is empty; every case of the E2E table passes.
- [x] Drift tests 1–5 pass; each was seen failing on a planted difference.
- [x] `cargo run -q -- calc --check SPEC.md` exits 0.
- [x] `vinex --version` prints `vinex 0.1.0-alpha.2`; CHANGELOG has its section.
- [x] The fuzz job is green with the `mcp` target, and was red once for it (URLs
      recorded).
- [x] Gate green on every commit (`git rebase --exec '<gate>' <phase base>`), with the
      test count; every commit signed off.
- [x] The pull request's CI run on the phase's last commit is green; URL recorded.
- [x] Adversarial review in `reviews/m5-agents-mcp/phase-05-agents-side.md`, all
      blockers and should-fix items resolved.
- [x] User-visible deviations from this plan listed for the human in one message.

## After the phase: HUMAN GATE H3 (client checks)

- [x] Done 2026-12-17 (Claude Desktop on macOS); the results are at the end of the
      Handover. Cursor, VS Code and Windows weren't checked.

Agents prepare, then stop. They never edit the human's application configuration.
Phase 6 may proceed while H3 waits, unless the human says otherwise.

**The agent prepares** (in its message to the human, not in a committed file, since the
paths are this machine's):
1. A binary built from the branch: `cargo build --release`. Give its absolute path
   (`<repo>/target/release/vinex`) and the output of `<that path> --version`
   (`vinex 0.1.0-alpha.2`).
2. The block to add under `"mcpServers"` in
   `~/Library/Application Support/Claude/claude_desktop_config.json`. The human adds the
   `vinex` key to their existing file rather than replacing it. `<repo>` is this
   checkout's absolute path:

   ```json
   "vinex": {
     "command": "<repo>/target/release/vinex",
     "args": ["mcp", "--root", "<repo>/examples"]
   }
   ```

3. The prompts to try, with what each should show:
   - "List the tools you have from vinex." → the six tools.
   - "Use vinex_eval to compute 29 USD + 7%." → an error `unit-mismatch`, with the hint
     `to increase by 7%, write  29 USD * (1 + 7%)`.
   - "Use vinex_get on the file ../README.md with the name x." → refused: code `path`,
     `` `../README.md` is outside the root `<repo>/examples` ``.
   - Optional: "Use vinex_set on pricing.vx with churn = 3%/month and get ltv." →
     `966.67 USD`, was `725 USD`; `pricing.vx` unchanged.

**The human does:**
- Quit Claude Desktop, add the block, and **launch it from the Dock**, not from a
  terminal.
- Try the prompts and report what they saw.
- Optionally do the same in Cursor (`~/.cursor/mcp.json`, with `"type": "stdio"`) and
  VS Code (`~/.copilot/mcp-config.json`, `mcpServers`; say whether VS Code's chat lists
  the six tools from that file), and in Windows' Claude Desktop with the `.exe` path.
- If Claude Desktop's server log is present
  (`~/Library/Logs/Claude/mcp-server-vinex.log`), say whether the first request was
  `initialize` or `server/discover` (U1).

**Recorded in the design's §14.2 and this file's Handover:**
- **U1:** the revision each client used.
- **U3:** whether Cursor and VS Code accept `${workspaceFolder}`. Only forms seen working
  go into the README, in a follow-up commit on this branch.
- **U5:** Windows GUI behaviour, if checked.

## Handover

**Commits** (base `45d05d5`), every one signed off:

| Commit | Task | Gate (`git rebase --exec /private/tmp/m5p5/gate.sh 45d05d5`) | Tests |
|---|---|---|---|
| `706be78` feat(cli): vinex agent-instructions prints the instructions for agents | 1 | PASS | 883 |
| `41c272f` docs(spec): §15.3's input schemas, §15.7 and §15.8; drift tests 1-4 | 2 | PASS | 887 |
| `6eb6c1b` docs(spec): §14.1 and §14.3 name agent-instructions and --max-output | 3 | PASS | 888 |
| `54e7fc7` chore(release): version 0.1.0-alpha.2 and its CHANGELOG section | 4 | PASS | 889 |
| `82573ee` docs(readme): agents (MCP), with each client's configuration | 5 | PASS | 890 |
| `bc4cb92` fix(limits): read the clock after a large charge of steps | 6 (finding) | PASS | 891 |
| `d740791` test(fuzz): the mcp target, its dictionary, and a call budget | 6 | PASS | 892 |
| `14006d9` ci(fuzz): committed seeds for the mcp target, read as a second corpus | 7 | PASS | 892 |
| `5fbf3d7` docs(plans): design §6 and §14.2 for phase 5's seeds, steps and U3 | 7 | PASS (plans only) | 892 |

The gate is the full one: nextest, clippy, fmt, `calc --check SPEC.md`, the oracle, and
clippy for `x86_64-pc-windows-msvc`, chained with `&&` under `set -euo pipefail`, each run
logged to its own file. It was seen to exit 101 without `PASS` with a planted dead
function (clippy step). `calc_keeps_acls_and_extended_attributes` (the known macOS flake)
passed on every commit. **`PENDING` is `[]`**; the test that each pending case still fails
passes vacuously and stays.

**Seen failing** (tdd.md):
- Task 1: `agent_instructions_prints_the_snippet` (unrecognized subcommand);
  `agent_instructions_json_holds_the_snippet` (no schema for the command, then text);
  `agent_instructions_takes_no_argument` passed at once (clap refuses extras) and was seen
  red with the subcommand made to accept extra arguments.
- Task 2: drift 1 passed at once (SPEC §15.7's block was already there) and was seen red
  with "head" changed to "mind" in it. Drift 2 was red on phase 4's SPEC ("0 blocks for
  `vinex_eval`"), then red with one `description` changed ("Also list each…") and with
  `vinex_calc`'s block removed. Drift 3 red with `` `vinex_query` `` added to
  `INSTRUCTIONS`; drift 4 red with `` (`vinex set --get`) `` removed. All reverted.
- Task 3: the §14.1 test was red on `agent-instructions`.
- Task 4: the CHANGELOG test passed at alpha.1; after the bump alone it and
  `the_readme_installs_the_crates_version` were red.
- Task 5: case 27 (also `drift_5_readme_configurations`) red with no `mcpServers` block;
  then red with `"/Users/alice/p"` as the `.mcp.json` root, with one `vinex@0.1.0-alpha.1`,
  with `--root` dropped from one `args`, and with `--rooot` in the `claude mcp add` line.
- Task 6: the budget's unit test failed to compile, then failed on behaviour (call 3 ran)
  with `set_call_budget` a no-op. `a_large_charge_of_steps_reads_the_clock` was red before
  the limits fix (`!step(100_000)`).

**Timings** (debug, macOS arm64):
- Drift tests 1–4 together: 0.56 s (nextest), 0.75 s wall; 1–5: 0.70 s, 0.90 s wall
  (target 3 s). Case 27 alone: 0.02 s (target 1 s).
- `calc --check` on SPEC.md before and after §15.3/§15.7/§15.8: 0.06 s both (warm, 3
  runs each).

**SPEC edits outside §15** (Task 3): already there from phases 1–4: 1 (§14 intro), 4
(§14.4), 5 (§14.6 first bullet), 6 (§14.6 table), 7 (§14.6 writing; wrapped across a line
break, so a one-line `grep -F "checked just before writing"` misses it) and 8 (§12.1:
`usage` and `resource` word for word; `path` with the same three additions in its own
words). Made here: 2 (§14.1's `mcp` row and the `agent-instructions` row) and 3 (§14.3's
list and `instructions` row; the omitted-counts sentence, already there, now reads
"present only when above 0"). `grep -n 'or `--root` when given' SPEC.md`: nothing.
`grep -c 'vinex_explain\|vinex_add_row\|The project ships this snippet' SPEC.md`: 0.

**Version:** `vinex --version` prints `vinex 0.1.0-alpha.2`. `sh scripts/release-check.sh
--ref refs/heads/main --version 0.1.0-alpha.2 --changelog CHANGELOG.md --remote
https://github.com/vinexhq/vinex.git` prints `release-check: ok v0.1.0-alpha.2`. One
`## [Unreleased]`, empty. Release run
[49109007193](https://github.com/vinexhq/vinex/actions/runs/49109007193): `npm-check`
published and ran `@vinexhq/vinex-*@0.1.0-alpha.2` (`vinex 0.1.0-alpha.2`), and
`install-check` downloaded `vinex 0.1.0-alpha.2` through `v0.1.0-alpha.2/vinex-installer.sh`.

**U3 (Claude Code 2.1.339)**, in `/private/tmp/m5-u3` (removed), with a scratch `HOME`
and `CLAUDE_CONFIG_DIR` (no credentials; the scratch project trusted and `vinex` enabled
there, as phase 1 did), `record.sh` logging `pwd` and the arguments. No model call.

| Form | From | Connected | Working directory | `--root` received |
|---|---|---|---|---|
| `"--root", "."` | `proj/` | yes | `proj` | `.` |
| `"--root", "."` | `proj/sub/` | yes (`.mcp.json` found in the parent) | `proj/sub` | `.` |
| `"--root", "${CLAUDE_PROJECT_DIR:-.}"` | `proj/` | yes | `proj` | `.` |
| `"--root", "${CLAUDE_PROJECT_DIR:-.}"` | `proj/sub/` | yes | `proj/sub` | `.` |

`CLAUDE_PROJECT_DIR` isn't expanded in `args`, in `claude mcp list` or in an interactive
session (started in a pty for 15 s, "Not logged in", no prompt typed,
`ANTHROPIC_BASE_URL=http://127.0.0.1:9` so no request could leave): `proj/sub` again gave
`--root .` with `pwd` `proj/sub`. `claude mcp add --scope project vinex -- npx -y
vinex@0.1.0-alpha.2 mcp --root .` writes that `.mcp.json` (with `"env": {}`); with
`--root '${CLAUDE_PROJECT_DIR:-.}'` it keeps the variable literally, and the server
connected. A re-run for review S2 (`/private/tmp/m5-u3b`, removed) logged the server's
environment as well: `CLAUDE_PROJECT_DIR` is set there (`…/proj` from `proj/`,
`…/proj/sub` from `proj/sub/`) while `args` still carry `.`. So the root is the directory
Claude Code started in; the README says so, and
keeps the variable form (it is no worse, and the design chose it). `npx -y
vinex@0.1.0-alpha.2` itself can't run before the H6 publish; `record.sh` stood in for it.

**Fuzz target `mcp`** (`cargo +nightly fuzz`, sanitizer build, macOS arm64, one process):
- Seeds: `cargo +nightly fuzz run mcp fuzz/seeds/mcp/<f>`: all three pass (11, 34, 51 ms);
  sizes 1,042, 1,083 and 1,087 bytes. With an empty corpus and the seeds as the second
  directory, `#6 INITED … corp: 3/3212b`: every seed ran.
- Planted faults (in `src/mcp.rs`, restored from a copy, never committed): `"id":null`
  for id 9 → "\"id\":null" (assertion 2); a write to `a.vx` on every line without a
  response → "a line without a response changed a file" (2a); a raw `\n` inserted in
  every response → "a control character" (4).
- 120 s, `-timeout=10 -rss_limit_mb=2048 -max_len=4096 -dict=fuzz/mcp.dict`: no finding.
  With 10⁶ steps, from the seeds: 32,784 runs, 270 exec/s, `cov: 12884 ft: 46866`. The
  final target (10⁵ steps), from that corpus: 29,567 runs, 244 exec/s, `cov: 13068 ft:
  49006`, RSS 677 MB.
- **Per-input timing.** The costliest expression found, 116 bytes:
  `LEN(UPPER(LOWER(UPPER(LOWER(UPPER(SUBSTITUTE(SUBSTITUTE(TEXT(1e999,"0"),"0",TEXT(1e999,"0")),"0","0000000000")))))))`:
  a 9,981,010-character text, then five passes over it. Numbers (`(1+1/7)^9999` and the
  like) are cheap, being rounded. An `initialize` line and 17 such calls: 4,030 bytes.
  - With the plan's 10⁶ steps: **26.9 s** for the input. `--timeout` was read every 1,024
    checks, whatever each charged, so one call ran all five passes (CLI, debug: 1.35 s
    under `--timeout 200ms`, ending on the step limit). That is a bug on the CLI and over
    MCP: fixed in `bc4cb92` (a charge of 1,024 steps or more reads the clock; CLI now
    0.39–0.42 s), CHANGELOG "Fixed".
  - After the fix, still 10⁶ steps: 8.6 s (a call is 200 ms plus one pass), too near CI's
    10 s. **With 10⁵ steps: 2.58 s**; the 17th call gets `-32603` "16 calls are already
    waiting; send the next one when one is answered" (printed by a temporary line, not
    committed), the 16th `error[resource]`.
- The world directory (`$TMPDIR/vinex-fuzz-mcp-<pid>`) is left at exit (fuzz/KNOWN.md);
  the local ones were removed. Since `18d966a` (review N6) a process replaces one left
  with its own id.

**CI:**
- `14006d9`, run [49109007177](https://github.com/vinexhq/vinex/actions/runs/49109007177):
  green (gates on Ubuntu, macOS and Windows, fuzz, dco, package). The fuzz job's `mcp`
  group: `#4 INITED cov: 10610 ft: 15616 corp: 3/3212b`, `#11460 DONE cov: 11829 ft: 41109
  corp: 761/686Kb … exec/s: 94`. Release 49109007193, Dependencies 49109007187 and npm
  alpha.1 49109007175 green.
- **Red run** for the new check: `3a45b76` "test(fuzz): plant a panic for the red run
  (dropped)" (`panic!("planted")` in `handle_line` on `"vinex_inputs"`), run
  [49110687350](https://github.com/vinexhq/vinex/actions/runs/49110687350). Fuzz job
  [151069513410](https://github.com/vinexhq/vinex/actions/runs/49110687350/job/151069513410):
  the six older targets passed, then `fuzz mcp`: `planted`, `ERROR: libFuzzer: deadly
  signal`, `Test unit written to …/fuzz/artifacts/mcp/crash-c86b3a1b9…`,
  `##[error]fuzz targets with findings: mcp`; artifact `fuzz-artifacts` (453 bytes). The
  three `gates` jobs failed on the same plant (`planted` in `cargo test`), as expected.
  Dropped with `git reset --hard HEAD~1` and `git push --force-with-lease`;
  `git log --oneline 45d05d5..HEAD | grep -c planted` prints `0`.
- `5fbf3d7` after the drop (the phase's last commit before this Handover): CI
  [49112173813](https://github.com/vinexhq/vinex/actions/runs/49112173813) green (gates on
  Ubuntu, macOS and Windows, fuzz with `mcp`, dco, package); Release 49112173849,
  Dependencies 49112173890 and npm alpha.1 49112173903 green.

**Deviations from this plan.** Marked **(user-visible)** where a user or agent sees them.
- **(user-visible)** `--timeout` now reads the clock after every charge of 1,024 steps or
  more (a built-in's work on a long text): a fix to `src/limits.rs`, found by Task 6's
  timing, with a unit test and a CHANGELOG "Fixed" line. Results never change; a
  timeout is reached sooner.
- **(user-visible)** README, VS Code (after review S1): the per-user Copilot file
  `~/.copilot/mcp-config.json` with `mcpServers` and `"type": "stdio"`, as VS Code's MCP
  configuration reference recommends; its editor-managed `servers` format is deprecated
  (removal due February 2027). Unverified, an optional H3 check. A workspace-root
  `.mcp.json` "may be read too", but where VS Code starts the server isn't documented, so
  the README no longer says one committed file serves both clients.
- **(user-visible)** README, Cursor (after review S3): its own block with `"type":
  "stdio"`, which Cursor's docs require. Unverified.
- **(user-visible)** README, Claude Code: the root is the directory Claude Code started in
  (U3). `CLAUDE_PROJECT_DIR` is in the server's environment but isn't expanded in `args`
  (review S2, re-checked), so `${CLAUDE_PROJECT_DIR:-.}` is always `.`. The README says so,
  and its `claude mcp add` line passes
  `--root '${CLAUDE_PROJECT_DIR:-.}'` (quoted) so it writes the same file as the block.
  Whether to recommend plain `--root .` instead is for the human.
- **(user-visible)** CHANGELOG 0.1.0-alpha.2 also lists phase 4's review fixes (`set
  --write` saves before it prints; `set` out of time or memory is `error[resource]`) and
  the `--timeout` fix.
- **(user-visible)** `initialize`'s and `server/discover`'s `instructions` lose their final
  newline (phases 1–4 sent the snippet with one); the plan defines the constant without.
- SPEC §15.3 keeps phase 4's sentence on `assignments`/`rates` ("nothing to set: give
  assignments or rates") after the plan's text.
- The snippet is 17 lines, not 19; the text is the plan's.
- The fuzz target's calls get **10⁵ steps**, not 10⁶ (above); design §6 updated.
- Seeds in `fuzz/seeds/mcp/`, committed, as the plan foresaw; design §6 updated.
- `fuzz/Cargo.toml` names `serde_json` (already in the fuzz crate's graph through vinex;
  no new crate). `fuzz/Cargo.lock` is committed as the build re-resolves it: it was stale
  (`vinex 0.1.0`, without `mimalloc` and `serde_core`); CI builds it unlocked anyway.
- The call budget is applied in `Server::step`, so `serve` would honour it too if set;
  `serve_stdio` sets none.
- The fuzz oracle checks ids only when it can read them as the server does: a line whose
  raw bytes hold `"id"` twice **or any `\u` escape** (which can spell a key) gets only the
  general checks; a JSON value that isn't an object, and an `id` that is an object or an
  array, expect a response without `id` (SPEC §15.2).
- Case 27 also runs as `drift_5_readme_configurations`, and checks every README `json`
  block parses.
- The plan's own gate omits the oracle; the coordinator's (with it) was used.
- The README's npm example for Claude Desktop names `/opt/homebrew/bin/npx` (the plan's
  block); nothing else mentions Homebrew.

**Review fixes** (review in `reviews/m5-agents-mcp/phase-05-agents-side.md`: 0 blockers,
3 should-fix, 7 nits), every one signed off:

| Commit | Findings | Gate (`git rebase --exec /private/tmp/m5p5/gate.sh fa1e8f4`) | Tests |
|---|---|---|---|
| `2667fab` docs(readme): VS Code's per-user Copilot file, Cursor's own block, CLAUDE_PROJECT_DIR | S1, S2, S3 | PASS | 892 |
| `c544d98` test(mcp): the README names exactly the tools; §15.3's Runs are their commands | N4 | PASS | 892 |
| `4380455` test(limits): the large-charge test gives the first step 50 ms | N1 | PASS | 892 |
| `0ed9c88` docs(spec): SPEC's --version example names alpha.2; CHANGELOG's npm tarballs | N3, N7 | PASS | 892 |
| `18d966a` test(fuzz): a seed write that changes a.vx; the mcp target replaces a stale world | N5, N6 | PASS | 892 |

N2 is recorded, not fixed (pre-existing, bounded; see the review's Resolution).
Seen red: N4's checks with a plant each, and N1's test without the large-charge clock
read. `calc_keeps_acls_and_extended_attributes` passed on every commit.

**For the human (H3)** — see the reply that handed this phase over: the steps are paths
on this machine, so they aren't committed.

**Note added at the end of phase 6: the `markdown` fuzz finding.** A CI fuzz run during M5
had a finding on the `markdown` target ("calc changed how the blocks are read"). The
same finding exists on `main`. It could be reached only through the fuzz target, never
through the CLI:
- The target's `shape()` passed `markdown::blocks` the whole input, a leading UTF-8 byte
  order mark included.
- The CLI's `files::from_text` always removes the mark before `blocks` sees the text.

The fix belongs in the harness, not in vinex. It is on PR #11 (`fix/main-findings`):
- `shape()` skips one mark, as `from_text` does.
- A double-mark CLI test.
- `Builder::drop_repeated` is hardened, with a unit test.

**H3, done 2026-12-17 (the human).**
- **Setup:** Claude Desktop, launched from the Dock, with the release build of the branch
  (`vinex 0.1.0-alpha.2`) by absolute path and `--root …/examples`. It connected
  straight away.
- **U1:** Claude Desktop uses the legacy era: `initialize`, then
  `notifications/initialized`, then `tools/list`, per
  `~/Library/Logs/Claude/mcp-server-vinex.log`. Claude Code uses 2026-07-28 (phase 1).
- **The six tools:**
  - Listed, with descriptions matching the tool table.
  - `vinex_eval` of `29 USD + 7%` gave `unit-mismatch` with the hint, and the corrected
    form gave `31.03 USD`.
  - `vinex_get` of `../README.md` was refused as outside the root, naming the root.
  - `vinex_set` of `churn = 3%/month` gave `ltv` `966.67 USD`, was `725 USD`, and
    `examples/pricing.vx` was unchanged (git clean).
- **Not checked:** Cursor and VS Code (optional, U3). Windows' Claude Desktop (U5)
  remains unverified.
