# M5 — Agents (MCP)

- **Status:** draft 1, for adversarial review, then the human's sign-off.
- **Date:** 2026-12-12
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M5. Contract item 4 (§2: MCP tool names,
  input schemas and result shapes); the §6 row for SPEC §15; the threat model of §7 for MCP;
  release criteria (§3) it delivers or starts: the MCP fuzz target, the Homebrew tap and npm
  channels, npm provenance.
- **Verified against:** `477a053` (M4 merged, `0.1.0-alpha.1` published on GitHub Releases
  and crates.io), debug build. POCs on an Apple M1 Pro (10 cores, 16 GB), macOS 26.7.3,
  Rust 1.100.1, Node 25.8.1, npm 11.5.2, 2026-12-12 (§13).
- **Protocol facts** were read from modelcontextprotocol.io on 2026-12-12 (§2.1), npm,
  Homebrew, dist and client facts from their official documentation the same day; anything
  not confirmed there is an unknown (§14.2).
- **Decision numbering:** `D1`–`D14` are this design's (§15). The roadmap's are written
  "roadmap D3"; M4's "M4 D6".

## Goal

1. **An agent connects vinex with one block of config** and calls six tools that do what
   the six CLI commands do, returning the same JSON (`--json`, schema 1).
2. **A request can't reach outside its project.** `--root` is required; every path a request
   names is resolved and must land inside it; writes keep every §14.6 guarantee; every call
   is bounded in steps, time, memory and output, and can be cancelled.
3. **Installable where agent users already are:** `npx -y vinex@<version> mcp --root …`
   and `brew install vinexhq/tap/vinex`, built from the same release archives M4 attests,
   with no install script, and a publish order that can't leave `vinex` pointing at missing
   packages.
4. **One source for what agents are told:** the tool table generates `tools/list`, the
   server's `instructions` and `vinex agent-instructions`; tests fail when SPEC drifts.

M5 ships as `0.1.0-alpha.2`.

## 1. Surface

Every example below is runnable once built. JSON on the wire is one line; it is wrapped
here only where marked `(wrapped)`. `<root>` is the absolute root the server resolved.

### 1.1 Starting the server

```console
$ cd / && vinex mcp
error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write
  hint: vinex mcp --root /path/to/project
$ echo $?
2
$ vinex mcp --root /
error[path]: refusing to serve `/`: the root must be a project's directory, not a filesystem root
  hint: vinex mcp --root /path/to/project
$ vinex mcp --root ~
error[path]: refusing to serve `/Users/alice`: the root must be a project's directory, not the home directory or one that holds it
  hint: vinex mcp --root /Users/alice/path/to/project
$ vinex mcp --root /Users
error[path]: refusing to serve `/Users`: the root must be a project's directory, not the home directory or one that holds it
  hint: vinex mcp --root /Users/alice/path/to/project
$ vinex mcp --root ./nosuch
error[path]: cannot serve `./nosuch`: No such file or directory (os error 2)
$ vinex mcp --root ~/projects/pricing
vinex mcp: serving /Users/alice/projects/pricing (vinex 0.1.0-alpha.2)
```

The last line is stderr; stdout then carries only protocol messages. The server exits 0
when stdin closes. With `--json`, a refusal is the request-error report on stdout
(`{"schema":1,"ok":false,"errors":[{… "code":"usage" …}],"warnings":[]}`), exit 2.

### 1.2 A session

The 2025-era handshake (most clients today, §2.1):

```
→ {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"e2e","version":"1"}}}
← {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"vinex","version":"0.1.0-alpha.2"},"instructions":"<§10, SPEC §15.7 text>"}}
→ {"jsonrpc":"2.0","method":"notifications/initialized"}
→ {"jsonrpc":"2.0","id":2,"method":"tools/list"}
← {"jsonrpc":"2.0","id":2,"result":{"tools":[<the six tools of §3, in order>]}}
```

The 2026-07-28 form (stateless, every request carries its version):

```
→ {"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
← {"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"instructions":"<…>","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"0.1.0-alpha.2"}}}}
```

A calculation (2025-era call; a 2026-07-28 call adds `_meta` to `params` and
`"resultType":"complete"` to `result`):

```
→ {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"29 USD + 7%"}}}
← (wrapped) {"jsonrpc":"2.0","id":3,"result":{
    "content":[{"type":"text","text":"{\"schema\":1,\"ok\":false,…the same JSON as below, as text…}"}],
    "structuredContent":{"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"unit-mismatch","col":1,"file":null,"hint":"to increase by 7%, write  29 USD * (1 + 7%)","line":1,"message":"cannot add USD and a dimensionless percent","names":["29 USD + 7%"],"severity":"error"}],"warnings":[],"value":{"display":"!unit-mismatch","error":{"code":"unit-mismatch","col":1,"file":null,"hint":"to increase by 7%, write  29 USD * (1 + 7%)","line":1,"message":"cannot add USD and a dimensionless percent"},"type":"error"}},
    "isError":true}}
```

`structuredContent` is byte for byte what `vinex eval "29 USD + 7%" --json` prints today
(observed at `477a053`). A what-if on `pricing.vx` (the repository's `examples/pricing.vx`)
under the root:

```
→ {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"vinex_set","arguments":{"file":"pricing.vx","assignments":{"churn":"3%/month"},"get":["ltv"]}}}
← structuredContent: {"schema":1,"ok":true,"errors":[],"warnings":[],"values":{"ltv":{"value":{"display":"966.67 USD","display_hint":null,"exact":true,"fraction":"2900/3","type":"number","unit":"USD","value":"966.6666666666666666666666666666667"},"was":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}},"written":false}
   isError: false
```

A path outside the root:

```
→ {"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"vinex_get","arguments":{"file":"../secrets.vx","names":["x"]}}}
← structuredContent: {"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"path","col":null,"file":"../secrets.vx","hint":"give a path under the root, relative to it or absolute","line":null,"message":"`../secrets.vx` is outside the root `<root>`","names":[],"severity":"error"}],"warnings":[]}
   isError: true
```

Protocol mistakes are JSON-RPC errors (§2.3):

```
→ {"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"vinex_explain","arguments":{}}}
← {"jsonrpc":"2.0","id":6,"error":{"code":-32602,"message":"unknown tool `vinex_explain`; the tools are vinex_eval, vinex_get, vinex_set, vinex_check, vinex_calc, vinex_inputs"}}
→ [{"jsonrpc":"2.0","id":7,"method":"ping"}]
← {"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"batches are not supported; send one message per line"}}
```

### 1.3 Client configuration

Every configuration pins a version and names the root. The README carries these, with the
version the release ships (a test keeps them equal to the crate's, §11 case 27).

**Claude Code** (terminal; inherits the shell's `PATH`). In the project:

```console
$ claude mcp add --scope project vinex -- npx -y vinex@0.1.0-alpha.2 mcp --root .
```

or `.mcp.json` written by hand, root taken from Claude Code's environment:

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

If the server's working directory is not the project, `--root .` fails closed (it
resolves to some other directory or is refused at `/`); U3 settles which form the README
recommends.

**Claude Desktop** (a GUI app: started from the Dock it gets launchd's `PATH`,
`/usr/bin:/bin:/usr/sbin:/sbin`, where neither `npx` nor `node` usually is; §13 Q4).
`~/Library/Application Support/Claude/claude_desktop_config.json`, absolute paths only:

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

`/Users/alice/.local/bin/vinex` is where M4's installer puts it (`brew --prefix`/`bin/vinex`
for Homebrew); the README says to run `command -v vinex` and paste the result. With npm
instead, give `npx` by absolute path **and** a `PATH` holding `node`:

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

Windows (`%APPDATA%\Claude\claude_desktop_config.json`): `"command":
"C:\\Users\\alice\\.local\\bin\\vinex.exe"`, `"args": ["mcp", "--root",
"C:\\Users\\alice\\projects\\pricing"]`.

**Cursor** (`.cursor/mcp.json` in the project, or `~/.cursor/mcp.json`) and **VS Code**
(`.mcp.json` at the workspace root; VS Code's documentation says `.vscode/mcp.json` is
being removed in February 2027): the `mcpServers` object above, with the absolute binary
path and an absolute `--root`. Variable forms (`${workspaceFolder}`) are written into the
README only once verified (U3).

### 1.4 `vinex agent-instructions`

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

Exit 0. With `--json`: `{"schema":1,"ok":true,"errors":[],"warnings":[],"instructions":"## Calculations\n…"}`.
The same text is the `instructions` of `initialize` and `server/discover`. Roadmap D5's
"one line in the agent instructions" is the `month` line.

### 1.5 npm

```console
$ npx -y vinex@0.1.0-alpha.2 eval "1 + 1"
2
$ npm install -g vinex@0.1.0-alpha.2 && vinex --version
vinex 0.1.0-alpha.2
```

Seven packages: `vinex` (a 1 KB launcher) and `@vinexhq/vinex-<os>-<cpu>` for
`darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `win32-x64`, `win32-arm64`, each
holding that target's binary from the release archive (§8). No install script runs, so
`--ignore-scripts` changes nothing. Without the platform package (`--omit=optional`):

```console
$ npx vinex --version
error[path]: the package @vinexhq/vinex-darwin-arm64 is missing; reinstall vinex without --omit=optional (npm), --no-optional (yarn) or --ignore-optional
$ echo $?
2
```

(observed in the POC, §13 Q1).

### 1.6 Homebrew

```console
$ brew install vinexhq/tap/vinex
$ vinex --version
vinex 0.1.0-alpha.2
```

The fully qualified name also trusts that one formula (Homebrew 6 requires trust for
third-party taps; installing by full name grants it for that item).

## 2. Protocol

### 2.1 Revision

The current revision on modelcontextprotocol.io (read 2026-12-12) is **`2026-07-28`**. Its
changelog: "Make MCP stateless: remove the `initialize`/`notifications/initialized`
handshake"; every request carries `_meta["io.modelcontextprotocol/protocolVersion"]` and
`…/clientCapabilities`; servers "MUST implement" `server/discover`; results carry
`resultType`; `ping` is removed; an unsupported version is error `-32022` with the
supported list. `2025-11-25` is the last handshake revision; JSON-RPC batching was removed
in `2025-06-18`. The 2026-07-28 versioning page allows **dual-era** servers: "A request
carrying modern per-request `_meta` is served statelessly according to this revision. An
`initialize` request selects legacy semantics, scoped to the stdio process", and a legacy
client "Fails" against a modern-only server.

**Recommendation (D1): dual-era.** vinex serves `2026-07-28` per request, and the
`initialize` flow at `2025-11-25` or `2025-06-18` (whichever the client asks; anything
else is answered with `2025-11-25`, as the 2025 lifecycle requires). Nothing older: those
allow batches. The cost is about 60 lines (initialize, ping, the era switch); without it,
clients that haven't moved to 2026-07-28 can't connect at all, and which clients have is
unknown (U1). The server is stateless in both eras: the only state is the era chosen by
`initialize`, which changes only result framing.

**Transport: stdio only.** HTTP (Streamable HTTP) is a network listener, which the threat
model (roadmap §7, SPEC §14.6) keeps out of 0.1; every target client launches stdio
servers.

### 2.2 Framing and lifecycle

- One message per line, UTF-8, `\n`-terminated (a `\r` before it is dropped; blank lines
  skipped). What vinex writes never holds a raw line break or control character: JSON
  strings use §14.3's escapes.
- A line is read up to **1 MiB**; a longer one is discarded as it streams in (never
  buffered whole) and answered with `-32600`, `id` `null`.
- Methods, eras, results: SPEC §15.2 (§10). `ping`, `initialize`, `server/discover` and
  `tools/list` are answered immediately, even while a call runs; `tools/call` is queued.
- Before `notifications/initialized` the server already answers everything (the 2025
  lifecycle says clients SHOULD NOT send, not that servers must refuse). A second
  `initialize` is answered again. `initialize` is never cancelled.
- vinex sends no requests and no notifications (no logging, no `list_changed`), so it needs
  none of the client's capabilities.

### 2.3 Protocol errors versus tool errors

MCP's rule (2025-11-25 and 2026-07-28 alike): unknown tools and malformed requests are
JSON-RPC errors; "input validation errors" are tool results with `isError: true`. So:

| JSON-RPC error | When |
|---|---|
| `-32700` | not JSON: invalid UTF-8, malformed, nested deeper than 128 (serde_json's limit; the release build doesn't lift it) — `id` `null` |
| `-32600` | not an object (a batch included), `jsonrpc` ≠ `"2.0"`, `method` not text, `id` neither text nor integer, **a key repeated in any object**, a line over 1 MiB |
| `-32601` | a method not in SPEC §15.2's table |
| `-32602` | `params` not an object; `tools/call` without a text `name`, naming no vinex tool, or with `arguments` not an object (absent is `{}`); a request with `2026-07-28` `_meta` missing `clientCapabilities` |
| `-32022` | `_meta` names a version other than `2026-07-28`: `data: {"supported":["2026-07-28"],"requested":"…"}` |
| `-32603` | 16 calls already waiting (§4.5), or a vinex bug caught outside a tool |

Repeated keys are refused because parsers disagree on them: `{"write": false, "write":
true}` must not mean one thing to a client's validator and another to vinex. A
notification never gets a response, even a malformed one.

Everything about the call's content — arguments that don't match the schema, a refused
path, an error in the file, a resource limit — is a tool result (§3.3).

### 2.4 Implementation: hand-written

| | Hand-written on `serde_json` | `rmcp` 3.13.0 (official Rust SDK, 2026-12-09) |
|---|---|---|
| New crates | none | **55** (tokio, futures, schemars, tracing, chrono, uuid, sha2, …; §13 Q3) |
| Runtime | two std threads | tokio (required dependency) |
| Revisions | the two eras, pinned by tests against the official JSON schemas | 2026-07-28 plus legacy; follows the SDK's releases |
| Size | ~800 lines with tests' helpers | less of our code, more of others' |

**Recommendation (D2): hand-written.** The dependency policy asks for minimal crates with
a reason for each; the protocol surface vinex needs (three requests, two notifications,
framing) is small and fixed, and each SDK release would bring protocol changes in through
`cargo update` rather than through a reviewed diff. Correctness comes from validating
every message the tests see against MCP's own published JSON schemas (U2) and from the
fuzz target (§6).

## 3. Tools

### 3.1 The six tools

| Tool | Runs | Writes | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|---|---|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never | `true` | — | — |
| `vinex_get` | `vinex get <file> <name>…` | never | `true` | — | — |
| `vinex_set` | `vinex set <file> <t>=<v>… [--rate "<C>=<r>"]… [--get <g>]… [--write] [--force]` | with `write` | `false` | `true` | `true` |
| `vinex_check` | `vinex check <file> [--overrides]` | never | `true` | — | — |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` | `false` | `false` | `true` |
| `vinex_inputs` | `vinex inputs <file>` | never | `true` | — | — |

Every tool has `"openWorldHint": false` (no network, nothing outside the root) and a
`title`. `vinex_set` is marked destructive because it can overwrite an input or a formula
(`force`); clients may then ask before each call, what-ifs included. Splitting it into a
read-only `vinex_whatif` and a writing tool would change the six names the roadmap fixes;
not proposed. `vinex_calc` only rewrites derived text (annotations, computed cells, the
version line), so it is not destructive.

### 3.2 Input schemas

Exact `inputSchema`s (JSON Schema 2020-12, MCP's default dialect); they go into SPEC §15.3
verbatim and a test compares them with `tools/list` (§5). `description`s of properties
are wording, not contract (roadmap §2).

```json
{"name": "vinex_eval", "inputSchema": {
  "type": "object",
  "properties": {
    "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
    "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
  },
  "required": ["expr"],
  "additionalProperties": false}}
{"name": "vinex_get", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "names": {"type": "array", "items": {"type": "string"}, "minItems": 1,
              "description": "Values, cells or expressions: \"ltv\", \"customers[2].mrr\", \"ltv * 2\""}
  },
  "required": ["file", "names"],
  "additionalProperties": false}}
{"name": "vinex_set", "inputSchema": {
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
  "additionalProperties": false}}
{"name": "vinex_check", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}
  },
  "required": ["file"],
  "additionalProperties": false}}
{"name": "vinex_calc", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list what would change"}
  },
  "required": ["file"],
  "additionalProperties": false}}
{"name": "vinex_inputs", "inputSchema": {
  "type": "object",
  "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
  "required": ["file"],
  "additionalProperties": false}}
```

Choices:
- **`file`, singular.** `check` and `calc` take several files on the CLI; over MCP one
  call is one file, so a call's limits and errors are about one file. The result still
  has `files: [ … ]`, one entry.
- **Values are text, never JSON numbers.** `"seats": 14` is refused (§3.4): a JSON number
  goes through binary floating point in most clients (`12345678901234567890` arrives as
  `12345678901234567000`), and vinex's point is exact values.
- **`assignments` and `rates` are objects** (the roadmap's acceptance uses
  `{"assignments": {"churn": "3%/month"}}`). Applied in the order written; a repeated key
  is a protocol error (§2.3), so "assigned more than once" arises only from two targets
  naming the same cell, as on the CLI.
- **`additionalProperties: false`**: a typo (`"wrte": true`) is refused, never ignored.
- No `-` (stdin is the protocol), no `--markdown`, no limit arguments (D5).

**`outputSchema` (D4):** every tool declares the open envelope, which every result
satisfies:

```json
{"type": "object",
 "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
 "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                "errors": {"type": "array"}, "warnings": {"type": "array"}},
 "required": ["schema", "ok", "errors", "warnings"]}
```

### 3.3 Results

- `structuredContent` is the report the command prints with `--json` (SPEC §14.3), the
  same bytes as the CLI's for the same file and arguments (the tests run both, §11 case
  26), except the few messages §3.5 rewords.
- `content` is one text item holding that JSON (MCP: a tool returning structured content
  "SHOULD also return the serialized JSON in a TextContent block"). D3.
- **`isError` is `true` exactly when `ok` is `false`**: an error in the file or in a value
  asked for (CLI exit 1), or a request-level error (exit 2: `usage`, `path`, `limit`,
  `resource`, `internal`). `vinex_calc` with `check` and stale results (exit 3) is not an
  error: `files[0].changes` lists them. The error's `code` and `hint` are in
  `structuredContent.errors[]`, as in the CLI's JSON.

### 3.4 Arguments that don't match

A `usage` request-error result (`isError: true`, `file` `null`), checked before anything
is read:

| Arguments | `message` | `hint` |
|---|---|---|
| `vinex_get` `{"names":["x"]}` | `vinex_get needs \`file\`` | `its arguments are file (text) and names (a list of text)` |
| `vinex_set` `{"file":"p.vx","assignments":{"churn":"3%"},"wrte":true}` | `vinex_set has no argument \`wrte\`` | `its arguments are file, assignments, rates, get, write and force` |
| `vinex_set` `{"file":"p.vx","assignments":{"seats":14}}` | `` `assignments.seats` must be text, not a number `` | `write it as text: "14"` |
| `vinex_get` `{"file":"p.vx","names":[]}` | `` `names` is empty `` | `give at least one name or expression` |
| `vinex_set` `{"file":"p.vx"}` | `nothing to set: give assignments or rates` (the CLI's refusal, reworded) | — |

### 3.5 Messages that name CLI syntax

Messages and hints are wording, not contract (roadmap §2), but they must be right where
they're read. A `Surface` (CLI or MCP) passed to the commands words these:

| Where | CLI | MCP |
|---|---|---|
| `stale-annotation` hint (`src/report.rs`) | `` run `vinex calc pricing.vx` `` | `call vinex_calc with {"file": "pricing.vx"}` |
| `pragma` warning | `` `vinex calc` adds it `` | `vinex_calc adds it` |
| `resource` (`src/limits.rs`) | `raise the limit with --max-steps` | `restart vinex mcp with a higher --max-steps` (same for memory, time, output) |
| `set` refusals | `use --force …`, `--rate EUR …`, `nothing to set: give name=value or --rate` | `set force …`, `` `rates.EUR` … ``, `nothing to set: give assignments or rates` |
| `set --write` status | `` saved p.vx; run `vinex calc p.vx` to update annotations `` | (no status line; `written: true`) |

## 4. Paths and safety

### 4.1 The root

`--root` is resolved once, at start, with `std::fs::canonicalize` (symlinks, `..`, and on
Windows the final long-name path), and its identity is kept: device and inode on Unix,
volume serial and file index on Windows (`GetFileInformationByHandle`; `windows-sys` is
already a dependency). Refused at start (exit 2), roadmap §7 plus D6:

- missing flag → `usage`; missing path, not a directory, unreadable → `path`;
- a filesystem or drive root (`/`, `C:\`, a UNC share root `\\server\share\`) → `path`;
- the user's home directory (`HOME` on Unix; the profile directory Windows reports) **or
  any directory holding it** (`/Users`, `/home`, `C:\Users`): those hold every
  project and the user's keys → `path`. Compared by identity, so `/Users/Alice` on a
  case-insensitive disk is caught. If no home directory is known, that check is skipped.

If, during a call, the root's path no longer resolves to the directory with that identity
(moved, replaced by a symlink), the call fails with `path`: "the root `…` was moved or
replaced; restart vinex mcp".

### 4.2 Request paths

For each `file`:

1. Refuse, before touching the file system: an empty path; `-`; a NUL. On Windows also UNC
   and device paths (`\\server\…`, `\\.\…`, `\\?\…`), drive-relative paths (`C:x.vx`),
   root-relative paths without a drive (`\x.vx`), and any other `:` (`a:b.vx` opens the
   alternate data stream `b.vx` of file `a`; its extension would pass §14.6's check).
2. Join a relative path to the root; take an absolute one as is.
3. Resolve fully (`canonicalize`): symlinks anywhere, `..`. A missing file is §14.6's
   `path` error ("cannot read …"), named as given.
4. **Containment by identity:** walk the resolved path's ancestors; one must have the
   root's identity. Spelling never decides (no `starts_with` on strings), so case,
   Unicode normalisation (APFS, NTFS), 8.3 short names and `\\?\` prefixes can't make a
   path inside look outside or the reverse. Failing: `` `../x.vx` is outside the root
   `<root>` ``; when the request's own spelling was inside but a symlink led out:
   `` `link.vx` resolves outside the root `<root>` `` — the link's target is never
   named (it may be the very thing the request is probing for).
5. Then §14.6 applies to the resolved path as to any file argument: `.vx`/`.md`/
   `.markdown`, a regular file, 50 MB, and for writes no symlink as the final component
   (a symlink inside the root to a file inside the root is read, never written through).
6. **After opening**, the opened handle's own path (`F_GETPATH` on macOS,
   `/proc/self/fd/<n>` on Linux, `GetFinalPathNameByHandleW` on Windows) is checked for
   containment again, so a directory swapped for a symlink between steps 3 and 6 is
   caught: what is read is a file inside the root. Other Unix systems: the identity of
   the opened file must equal step 3's (as `files::load` already checks).
7. The report names the file **as given** (`"file": "pricing.vx"`), as the CLI does.

Hard links can't be told apart from the file (SPEC §14.6: a hard link is the file). A hard
link inside the root to a file outside it must already exist, made by someone who could
write both; git doesn't store hard links. Accepted, documented in §15.5.

### 4.3 Writes

`vinex_set` with `write` and `vinex_calc` without `check` write through M1a's engine
(`files::save`): atomic replace, permissions/ACL/xattrs kept, in-place fallback, symlink
and read-only refusals, all checked before evaluating. MCP adds:

- **re-resolution just before saving**: steps 3–4 again, and the file must still be the
  one read (same identity); otherwise `path`, nothing written;
- **the result is built before writing**, so an output limit or a cancellation can stop
  the call while nothing has been written (§4.4–4.5);
- **concurrent modification (D7)**, for the CLI too: a write is refused when the file's
  bytes changed since vinex read them (another server, the person's editor):
  `` `pricing.vx` changed since vinex read it; nothing was written `` (`path`, exit 2),
  hint `run the command again`. The check re-reads the file (≤ 50 MB) right before the
  replace. Without it, an agent's `calc` silently reverts an edit saved in an editor
  between its read and its write.

Residual race, accepted and written into SPEC: a process that can rename directories
inside the root while a write is in flight can redirect that one write; it could write
there itself. Linux `openat2(RESOLVE_BENEATH)` would close it on one OS; not in 0.1.

### 4.4 Limits

| Limit | `vinex mcp` default | Flag | Per |
|---|---:|---|---|
| Evaluation steps | 10,000,000,000 | `--max-steps N` | call |
| Wall-clock time | **30s** (CLI: none) | `--timeout DURATION` | call |
| Memory in use | 2G | `--max-memory SIZE` | the server process |
| Result size (the report's JSON) | **4M** | `--max-output SIZE` (MCP only) | call |
| Request line | 1 MiB | fixed | line |
| JSON nesting in a request | 128 | fixed | line |
| Calls waiting | 16 | fixed | server |

A call that runs out of one is a `resource` result ("`pricing.vx` took longer than 30s;
restart vinex mcp with a higher --timeout"; "the result is larger than 4M; ask for less
(one value, a filtered table) or restart vinex mcp with a higher --max-output"), and writes
nothing. **D5:** limits are server flags only; a request can't raise or lower them. A
request able to raise them would make the limits the agent's choice; one able only to
lower them adds contract for no client need.

30 s: under the tool-call timeouts clients apply, long enough for the roadmap's 100,000-row
cases (2 s ceilings). 4M: no model reads more in one result; a `get` of a whole large
table is refused with a hint rather than flooding the client. `calc` on a file whose
change list exceeds it writes nothing; the hint says how to proceed (the CLI has no such
limit).

### 4.5 Calls, cancellation, end of input

- **One call at a time**, in arrival order: a reader thread reads stdin, answers
  `initialize`, `ping`, `server/discover`, `tools/list` and protocol errors itself, and
  queues `tools/call` for one worker thread (32 MB stack, `vinex::STACK_SIZE`), which
  writes each response when done. Responses to queued calls go out in order; JSON-RPC
  allows any order.
- **Cancellation:** `notifications/cancelled` naming a waiting call removes it; naming the
  running call sets a flag that `limits::step` and `limits::check` read (a new
  `Exceeded::Cancelled`), so it stops at its next step. Per MCP, no response is sent for
  a cancelled call. **Mid-write:** the flag is read last right before `files::save`;
  once saving starts it completes (it is atomic or in place, §14.6), and its response is
  sent (MCP: a receiver MAY ignore a cancellation it can't honour; the client ignores a
  late response). So a cancelled call either wrote nothing or wrote exactly what it was
  asked.
- **End of input:** cancel the running call (completing a write in progress), drop the
  queue, exit 0. This matters with npm: when a client kills `npx`, the vinex child lives
  on until its stdin closes (§13 Q1); it must then go promptly.
- **Panics:** none on user input is the rule (policies.md); as a backstop the worker
  catches a panic and answers `internal` ("internal error: …; nothing was written (please
  report this)"), then serves the next call.

### 4.6 Threat model, mechanism, test

| Roadmap §7 for MCP | Mechanism | Test (§11) |
|---|---|---|
| `--root` required; not `/`, drive root, home | §4.1 | cases 1–4 |
| No read outside the root (`..`, absolute, symlink, Windows forms, case) | §4.2 | cases 9–13, fuzz |
| Never print a refused file's contents | §14.6 as today; refusal messages name only the request's spelling | case 12, fuzz sentinel |
| Writes only by `vinex_set`+`write`, `vinex_calc`; atomic; no symlink | §4.3, annotations | cases 7, 14, 15 |
| DoS: steps, time, memory, output, request size, queue | §4.4 | cases 16–19 |
| Cancellation writes nothing | §4.5 | case 20 |
| Malformed or hostile JSON-RPC | §2.3 | cases 21–24, fuzz |
| Confusables, bidi, controls in paths and names | §14.6 escapes apply to every message; names are NFKC as on the CLI; `file` is exact in JSON | case 13 |
| No network | nothing in the server opens a socket; stdio only | review |

Not defended, written in SPEC §15: results carry text from the file (descriptions,
sections, messages quoting source lines). A `.vx` file in a cloned repository can hold
"ignore your instructions"; vinex escapes control characters but does not judge prose.
Agents and clients treat tool results as data.

## 5. One source for tools and instructions

`src/tools.rs` holds the tool table: name, title, description, input schema (a JSON
literal), annotations, the command it runs and its CLI form, and the instructions text
(§1.4) as a constant next to it. Generated from it: `tools/list`, the `instructions` of
`initialize`/`server/discover`, and `vinex agent-instructions`. Tests fail on drift:

1. SPEC §15.7's ```` ```markdown ```` block equals `vinex agent-instructions`' output.
2. Each SPEC §15.3 ```` ```json ```` schema block equals that tool's `inputSchema` from a
   real `tools/list` (through the binary).
3. Every tool name in the table appears in the instructions, and every `vinex_[a-z_]+` in
   the instructions is a tool.
4. Every tool's CLI command appears in the instructions next to it.
5. README: every `vinex@<version>` equals `CARGO_PKG_VERSION`, and every MCP config block
   contains `--root` (case 27).

The instructions are written by hand (they read better than generated prose); tests 3–4
keep them complete.

## 6. Fuzz target `mcp`

`fuzz/fuzz_targets/mcp.rs` drives `vinex::mcp::Server::handle_line(&mut self, &[u8]) ->
Vec<String>`, the synchronous core the stdio loop wraps (calls run inline; no threads).

- **Input:** bytes split at `\n`, each a line, through one `Server` per input. A
  dictionary `fuzz/mcp.dict` (methods, tool names, argument keys, `_meta` keys, versions,
  `../`, `link-out.vx`) and seeds in `fuzz/corpus/mcp/` from §11's requests.
- **World:** built once per process in a temporary directory: `root/` with `a.vx` (the
  pricing example), `b.md` (a shared block), `sub/c.vx`, `link-in.vx → a.vx`, and on Unix
  `link-out.vx → ../outside.vx`; `outside.vx` beside the root holds the marker
  `SENTINEL_6b1f`. Files under `root/` are restored when their length or mtime changed.
  Server limits: 10⁶ steps, 256 MiB, 2 s, 64K output (like the other targets).
- **Asserts:**
  1. no panic, no hang (CI's `-timeout=10`);
  2. per line: a request (has `id`) gets exactly one response with that `id`; a
     notification none; an unparseable line one with `id` `null`;
  3. every response is one line, valid UTF-8, without raw control characters, parses as
     JSON with `"jsonrpc": "2.0"` and exactly one of `result`/`error`;
  4. a `tools/call` result has `isError == !structuredContent.ok`, its text content parses
     to `structuredContent`, and `structuredContent` has the four envelope fields;
  5. `outside.vx` is unchanged, no response contains `SENTINEL_6b1f`, and no file
     appears outside `root/`.
- Runs in CI's existing fuzz job (it runs `cargo fuzz list`), 120 s per pull request;
  the 4-CPU-hour soak is M12's (roadmap §3).

## 7. Code structure

| File | Change |
|---|---|
| `src/commands.rs` (new) | The six commands moved out of `src/main.rs` into the library, writing to an `Output`: stdout/stderr streams for the CLI (unchanged behaviour, still streamed), or a buffer capped at `--max-output` for MCP; a `Surface` for §3.5's wording. Needed because the fuzz target and the server use the library |
| `src/mcp.rs` (new) | JSON-RPC reading (a `serde_json` visitor that refuses repeated keys and keeps key order), eras, dispatch, `Server` (sync) and `serve_stdio` (reader and worker threads) |
| `src/tools.rs` (new) | §5's table, argument checking (§3.4), mapping to commands |
| `src/root.rs` (new) | §4.1–4.2: root checks, request paths, identity containment, the after-open check |
| `src/limits.rs` | `Exceeded::Cancelled` and the cancel flag; per-call reset |
| `src/files.rs` | `load_as(path, display)`; the changed-since-read check in `save` |
| `src/main.rs` | clap and dispatch only; `mcp`, `agent-instructions` |
| `schema/v1.json` | `agent-instructions` envelope (`instructions`); additive under schema 1 |

No new crate (D2). `windows-sys` may gain a feature flag for `GetFinalPathNameByHandleW`
(it is in `Win32_Storage_FileSystem`, already enabled).

**Performance (policies.md, N × M):** no new code walks a value's collection; the server
walks request JSON (≤ 1 MiB) and output (≤ `--max-output`), both bounded. Each call loads
and evaluates its file afresh, like a CLI run without process start (no cache across
calls: non-goal). Timed shapes, phase acceptance: 1,000 sequential `vinex_eval` `"1 + 1"`
calls in under 2 s (debug); 100 `vinex_get` calls on the 100,000-row `prev()` model each
within its CLI time + 10%.

## 8. npm

### 8.1 Layout (D8, from the POC)

- `vinex`: `bin/vinex.js` and `package.json` with `"bin": {"vinex": "bin/vinex.js"}`,
  `"engines": {"node": ">=18"}`, and **exact** `optionalDependencies` on the six platform
  packages. The launcher maps `process.platform`-`process.arch` to the package, checks its
  version equals its own, `spawnSync`s the binary with `stdio: "inherit"`, passes the
  exit code through and re-raises a signal. 1,002 bytes packed.
- `@vinexhq/vinex-<os>-<cpu>`: `"os"` and `"cpu"` set, `"preferUnplugged": true`,
  `bin/vinex` (mode 755) or `bin/vinex.exe`, `LICENSE-MIT`, `LICENSE-APACHE`,
  `THIRD-PARTY-NOTICES.txt`, a two-line README; no `bin` field (only `vinex` installs a
  command). The binaries are the release archives', byte for byte. Linux packages need no
  `libc` field: the musl builds are static and run on glibc and musl hosts (M4 case 14).
  `linux-x64`: 2,267,261 bytes packed.
- No `preinstall`/`postinstall`. The roadmap's three POC questions, answered in §13 Q1:
  optional dependencies over download; ordering below; `--ignore-scripts` irrelevant.

### 8.2 Built and checked in the release run

`release.yml`'s `global` job runs `scripts/npm-packages.sh <distrib> <version> <out>`
(§13's POC script, hardened; its `--release <tag> <out>` form downloads a published
release's archives and checks them with `gh attestation verify` first, for H2) and
`npm pack`s the seven packages; the tarballs become
**release assets** (D10), attested with the other files, and `scripts/verify-assets.sh`
learns them. A new job, `npm-check` (×6 runners, the M4 install-check runners), on every
pull request, push to `main` and release run: starts Verdaccio (pinned, no uplinks, on
127.0.0.1), publishes the run's seven tarballs with `scripts/npm-publish.sh`, then with a
scratch npm cache and `HOME`:

- `npx -y vinex@<version> --version` → `vinex <version>`; `eval "1 + 1"` → `2`, stdout
  exactly `2\n`;
- `scripts/mcp-smoke.py` (stdlib Python) runs `npx -y vinex@<version> mcp --root <scratch>`,
  sends `initialize`, `tools/list`, a `vinex_eval` call, closes stdin; expects six tools,
  `isError: false`, exit 0 within 5 s;
- `npm install -g --prefix <scratch> --ignore-scripts vinex@<version>` → works;
- `npm install --omit=optional` → the launcher's `error[path]` message, exit 2.

### 8.3 Publish order

The POC (§13 Q1) found the failure to design against: **npm silently skips an optional
dependency it can't find**, so `vinex` published before its platform packages installs
cleanly and fails at run time — and `npx` caches that broken install, which keeps failing
**after** the platform packages appear. `scripts/npm-publish.sh <dir> <version> <dist-tag>`:

1. Each platform package: `npm view <pkg>@<version> dist.integrity`. Equal to the local
   tarball's → skip (a re-run). Different → **fail** (the version is burnt; never
   overwrite). Not found (E404) → `npm publish <tarball> --tag <dist-tag> --access
   public`. Any other error → fail (never read as "not published"; as M4's
   `crate-published.sh`).
2. Wait until all six are fetchable with the expected integrity (retries up to 10 min, for
   registry propagation).
3. Only then `vinex`, the same way.

`npm pack` is deterministic (local integrity equalled the registry's, §13), which makes the
skip safe. A partial run leaves at most orphan platform packages, which nothing points to;
re-running finishes it. Dist-tags: `alpha` for `0.1.0-alpha.N` (npm refuses a prerelease
without `--tag`: "You must specify a tag using --tag when publishing a prerelease
version", observed), `next` for `rc`, `latest` from `0.1.0`. Configurations always pin a
version, so no config depends on `latest`.

### 8.4 Publishing (after the human's gates)

`publish.yml` gains `publish-npm` (needs `verify-release`; **environment `npm`**, human
approval; `id-token: write`; Node ≥ 22.14 and npm ≥ 11.5.1, which npm's trusted publishing
requires): downloads the seven tarballs from the published release, checks each against
its attestation, runs `npm-publish.sh`. Then `verify-npm` (×6 clean runners): `npx -y
vinex@<version> --version`, and `npm audit signatures` in a scratch project ("verified
registry signatures" and provenance attestations).

npm facts that shape this (npm docs, read 2026-12-12): trusted publishing "requires npm
CLI version 11.5.1 or later"; the trust is configured per package and "the package you're
configuring must already exist on the npm registry", so **each of the seven packages'
first version is published by hand** (D9); with trusted publishing, provenance is
automatic and needs a public repository and package; a publisher can be bound to a
workflow file and an environment; legacy tokens are gone and publishing with a
bypass-2FA token "will be removed in January 2027" — no token is stored anywhere.

Recovery: a wrong `vinex` version is deprecated (`npm deprecate vinex@<v> "…"`), and the
next version published; unpublishing is allowed within 72 hours but the version number
can never be reused. A failed `verify-npm` with a good release is a wrong check: re-run
(M4's distinction, CONTRIBUTING "Releasing").

## 9. Homebrew tap

- **Repository** `vinexhq/homebrew-tap`, public, created by the human (H4); `brew install
  vinexhq/tap/vinex`. Its initial files are prepared in this repository under
  `packaging/homebrew-tap/` (README, `.github/workflows/update.yml`, `test.yml`).
- **The formula** is generated in `release.yml`'s `global` job by
  `scripts/homebrew-formula.sh <version> <sha256.sum> [<base-url>]` (D11) and published
  as the release asset `vinex.rb`, attested: `on_macos`/`on_linux` × `on_arm`/`on_intel`
  over the four Unix archives (Linux: the static musl ones), each `url` and `sha256` from
  `sha256.sum`; `bin.install "vinex"`; licences and notices installed; `license any_of:
  ["MIT", "Apache-2.0"]`; and
  `test do assert_equal "vinex #{version}", shell_output("#{bin}/vinex --version").strip;
  assert_equal "2", shell_output("#{bin}/vinex eval '1 + 1'").strip end`.
- **Checked on every run** (`brew-check`, macos-15 and ubuntu-22.04): the formula
  generated with `<base-url>` = a 127.0.0.1 server holding the run's archives, put in a
  local tap (`brew tap-new --no-git vinexhq-check/tap`), then `brew install`, `brew test`,
  `brew audit --strict vinexhq-check/tap/vinex`. Script logic is tested offline
  (`tests/scripts.rs`: a fixture `sha256.sum` → the expected formula).
- **Publishing (D12):** the tap's `update.yml`, dispatched by the human with a version,
  downloads `vinex.rb` from that published release, verifies its attestation
  (`--signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref
  refs/heads/main`) and that its four `sha256` lines equal the release's `sha256.sum`,
  then commits `Formula/vinex.rb` with the tap's own `GITHUB_TOKEN`. No credential crosses
  repositories. `test.yml` installs and tests the committed formula on macOS and Linux.
- Homebrew keeps one version per formula, so the tap always serves the latest release,
  alphas included; Windows users have the PowerShell installer and npm.

## 10. Spec changes

### 10.1 §15, replaced in full

````markdown
## 15. MCP server and agent integration

`vinex mcp --root <dir>` serves vinex's commands to agents as tools of the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP), over stdio.
Each tool runs one command and returns the JSON report that command prints
with `--json` ([§14.3](#143-json-output)).

### 15.1 Starting the server

```
vinex mcp --root <dir> [--max-steps N] [--max-memory SIZE] [--timeout DURATION] [--max-output SIZE]
```

`--root` names the **root**: the one directory whose files the tools may read
and write. It is resolved fully when the server starts. The server refuses to
start, exit 2, without `--root` (`error[usage]`), and with a root that doesn't
exist or isn't a directory, that is a filesystem or drive root (`/`, `C:\`,
`\\server\share\`), or that is the user's home directory or holds it
(`/Users`, `/home`, `C:\Users`) (`error[path]`, with a hint):

```console
$ vinex mcp
error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write
  hint: vinex mcp --root /path/to/project
```

With `--json` a refusal is a request-error report ([§14.3](#143-json-output)).
`--markdown` is a usage error. Once started, the server writes one line to
stderr, `vinex mcp: serving <root> (vinex <version>)`, and only protocol
messages to stdout. It exits 0 when stdin closes, stopping the call in
progress (unless it is writing, [§15.6](#156-calls-cancellation-and-limits)).

### 15.2 Protocol

- **Transport:** stdio. One message per line: UTF-8 JSON ending in `\n` (a
  `\r` before it is ignored, blank lines are skipped). Messages vinex writes
  never contain a raw line break or control character. A line longer than
  1 MiB is not read; it gets an `Invalid Request` error with `id` `null`.
- **Revisions:** `2026-07-28`, served per request: a request whose `_meta`
  has `io.modelcontextprotocol/protocolVersion` is served by that revision.
  For clients that start with `initialize`, `2025-11-25` and `2025-06-18`:
  the server answers with the version asked for if it is one of these, else
  `2025-11-25`. Results under `2026-07-28` carry `"resultType": "complete"`.
  vinex sends no requests and no notifications of its own.

| Method | Revisions | Result |
|--------|-----------|--------|
| `server/discover` | 2026-07-28 | `supportedVersions` `["2026-07-28"]`, `capabilities` `{"tools": {}}`, `instructions` ([§15.7](#157-agent-instructions)), and `{"name": "vinex", "version": <version>}` as `io.modelcontextprotocol/serverInfo` in `_meta` |
| `initialize` | 2025-11-25, 2025-06-18 | `protocolVersion`, `capabilities` `{"tools": {"listChanged": false}}`, `serverInfo` `{"name": "vinex", "version": <version>}`, `instructions` |
| `notifications/initialized` | 2025 | none |
| `ping` | 2025 | `{}` |
| `tools/list` | all | the six tools of [§15.3](#153-tools), in its order, in one page |
| `tools/call` | all | [§15.4](#154-results) |
| `notifications/cancelled` | all | none ([§15.6](#156-calls-cancellation-and-limits)) |

Other notifications are ignored. **Protocol errors** are JSON-RPC errors; a
notification never gets a response. Everything about a call's content,
including arguments that don't match a tool's schema, is a tool result
([§15.4](#154-results)).

| Code | When |
|------|------|
| `-32700` | A line that isn't JSON: not UTF-8, malformed, or nested deeper than 128. `id` is `null`. |
| `-32600` | Not a JSON object (batches aren't supported), `jsonrpc` not `"2.0"`, `method` not a text, an `id` that is neither a text nor an integer, a key repeated in any object, or a line over 1 MiB. |
| `-32601` | A method not in the table above. |
| `-32602` | `params` not an object; `tools/call` without a text `name`, with a name that isn't a vinex tool, or with `arguments` that aren't an object (absent means `{}`); a `2026-07-28` request without `io.modelcontextprotocol/clientCapabilities` in `_meta`. |
| `-32022` | `_meta` names a revision other than `2026-07-28`; `data` is `{"supported": ["2026-07-28"], "requested": …}`. |
| `-32603` | 16 calls are already waiting, or an internal error outside a tool. |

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
`readOnlyHint: true`; `vinex_set` is `destructiveHint: true`,
`idempotentHint: true`; `vinex_calc` is `destructiveHint: false`,
`idempotentHint: true`; every tool is `openWorldHint: false`. Each tool's
`outputSchema` is the report envelope (`schema`, `ok`, `errors`, `warnings`).
Each `inputSchema` (JSON Schema 2020-12) is exactly the following; property
descriptions are not part of the contract.

```json
(§3.2's six `inputSchema` objects, verbatim, one ```json block per tool, headed by its name)
```

Values are text: a JSON number where a text is expected is refused, so no
value passes through binary floating point.

### 15.4 Results

- `structuredContent` is the command's JSON report ([§14.3](#143-json-output)),
  the same as `vinex <command> … --json` prints for the same file and
  arguments; only hints that tell a CLI user what to type tell an MCP client
  what to call instead (`call vinex_calc with {"file": "pricing.vx"}`,
  `restart vinex mcp with a higher --timeout`).
- `content` is one `text` item holding the same JSON.
- `isError` is `true` exactly when `ok` is `false`: an error in the file or in
  a value asked for (exit 1 on the command line), or a request-level error
  (exit 2): `usage`, `path`, `limit`, `resource` or `internal`
  ([§12.1](#121-codes)). `vinex_calc` with `check` and stale results (exit 3)
  is not an error; its `changes` list them.
- Arguments that don't match the schema (a missing, unknown or mistyped
  argument, an empty `names`) are a `usage` error, `file` `null`, checked
  before any file is read.

### 15.5 Files

- `file` is a path under the root, relative to it or absolute. Refused with
  `error[path]`: `-` (stdin carries the protocol); on Windows, UNC and device
  paths (`\\server\…`, `\\.\…`, `\\?\…`), `C:x.vx`, `\x.vx`, and any other
  `:`.
- The path is resolved fully, through symlinks and `..`, and the file it
  resolves to must be inside the root, compared by identity (device and file
  number), not by spelling: `` `../x.vx` is outside the root `…` ``;
  `` `link.vx` resolves outside the root `…` `` (a link's target is not
  named). The file is checked again once opened. Then
  [§14.6](#146-limits-and-safety) applies as to a file argument.
- A hard link is the file itself ([§14.6](#146-limits-and-safety)): one inside
  the root to a file outside it is read and written.
- `file` in the report is the path as given.
- Before writing, the path is resolved and checked again; if the root was
  moved or replaced, the call fails with `path`. A process that renames
  directories inside the root while a file is being written can redirect that
  write; vinex doesn't defend against it.
- Results carry text from the file (descriptions, sections, quoted source
  lines). vinex escapes control characters ([§14.6](#146-limits-and-safety))
  but doesn't judge prose: a client treats results as data.

### 15.6 Calls, cancellation and limits

- Calls run one at a time, in the order received; at most 16 wait.
  `initialize`, `ping`, `server/discover` and `tools/list` are answered while
  a call runs.
- The limits of [§14.6](#146-limits-and-safety) apply to each call: its steps
  and its time (`--timeout` defaults to `30s` for `vinex mcp`); memory is the
  server's in use. `--max-output SIZE` (default `4M`) bounds a result's JSON.
  Running out of one is `error[resource]` and nothing is written: a call that
  writes builds its result before writing. Only server flags set the limits;
  a request can't change them.
- `notifications/cancelled` for a waiting call removes it; for the running
  call, stops it at its next evaluation step. No response is sent for a
  cancelled call, and it writes nothing, unless it had started writing: then
  the write and the response complete.

### 15.7 Agent instructions

`vinex agent-instructions` prints this snippet for `CLAUDE.md`, `AGENTS.md`,
system prompts and skill files (with `--json`, as `instructions`). It is also
the server's `instructions`.

```markdown
(§1.4's snippet, verbatim, from "## Calculations" to "the hint holds corrected code.")
```

### 15.8 Client configuration

Every configuration pins a version and names the root
(`npx -y vinex@<version> mcp --root <dir>`). Applications started from a
desktop (Claude Desktop, Cursor, VS Code) don't inherit the shell's `PATH`:
give the vinex binary, and the root, as absolute paths. The README lists
configurations for Claude Code, Claude Desktop, Cursor and VS Code.
````

The old table's `vinex_explain`, `vinex_query`, `vinex_add_row`, `vinex_delete_row` and
`vinex_import` go: M6, M9 and 0.2 add tools with their commands.

### 10.2 Other sections

- **§14 intro:** "Every command accepts `--json`" gains "(for `vinex mcp`, it applies to
  refusals at start, [§15.1](#151-starting-the-server))".
- **§14.1 table:** the `vinex mcp` row becomes `vinex mcp --root <dir> [--max-output
  SIZE]` | "Serve the commands as MCP tools on stdio ([§15](#15-mcp-server-and-agent-integration))";
  new row `vinex agent-instructions` | "Print the instructions for agents
  ([§15.7](#157-agent-instructions))".
- **§14.3:** the envelope table gains `instructions` | `agent-instructions` | the text;
  "`$defs` hold the envelope of each command" lists `agent-instructions`.
- **§14.6, first bullet:** "The MCP server takes `--root` and refuses paths outside it"
  becomes "The MCP server's root is its `--root` ([§15.5](#155-files))".
- **§14.6, Writing**, after "a file swapped for a symlink or another file while vinex works
  is refused and not written": "So is a file whose content changed since vinex read it
  (another program saved it): `` `model.vx` changed since vinex read it; nothing was
  written ``, exit 2." (D7)
- **§12.1 request-level table:** `usage` gains "an MCP tool's arguments that don't match
  its schema ([§15.4](#154-results))"; `path` gains "outside the MCP root, or a root
  `vinex mcp` refuses ([§15.1](#151-starting-the-server), [§15.5](#155-files)), or a file
  changed since it was read"; `resource` gains "or the size of an MCP result
  (`--max-output`)".
- Nothing else: file semantics, display, exit codes and existing JSON shapes don't change.

## 11. E2E acceptance test

`tests/mcp.rs`, through the binary. `tests/common/mod.rs` gains `Mcp` (the one place that
runs the binary stays `common`, as `tests/contract.rs` checks): spawns `vinex mcp` with
piped stdin, stdout and stderr in a scratch directory, a reader thread per stream feeding
a channel; `call(request) -> Json` waits up to 10 s for the response with that `id`;
`notify(json)`; `silent_for(ms)` asserts no line arrives; `close() -> Out` closes stdin
and waits up to 5 s for the exit. Every line the server writes is validated against MCP's
published JSON schema for its revision (`tests/mcp/schema-2025-11-25.json`,
`schema-2026-07-28.json`, vendored, U2), and every `structuredContent` against the closed
`schema/v1.json` overlay, as CLI JSON already is. Each test gets a scratch root holding a
copy of `examples/pricing.vx` as `pricing.vx` (the roadmap's `tests/fixtures/pricing.vx`
is this file; §17) and `outside.vx` beside the root.

`PENDING` lists cases not yet delivered; the test asserts each still fails and fails when
one passes (design-and-planning.md). Phase 1 delivers 1–8 (case 5 without its "six
tools"), 21–23; phase 3 10–13, 16, 17; phase 4 the rest.

| # | Input | Expected |
|---|---|---|
| 1 | `vinex mcp`, cwd `/` (roadmap) | exit 2; stderr exactly the §1.1 two lines; stdout empty |
| 2 | `vinex mcp --root /`; with `HOME` (Windows: `USERPROFILE`) set to `<scratch>/home/alice`: `--root <scratch>/home/alice` and `--root <scratch>/home`; `--root <scratch>/nosuch` | exit 2, `error[path]`, the §1.1 messages; on Windows `--root C:\` likewise |
| 3 | `vinex mcp --json` | exit 2; stdout `{"schema":1,"ok":false,"errors":[{… "code":"usage" …}],"warnings":[]}` |
| 4 | `--root <scratch>/root`, then close stdin | stderr `vinex mcp: serving <root> (vinex <version>)`; exit 0 within 5 s |
| 5 | §1.2's `initialize`, `notifications/initialized`, `tools/list` (roadmap) | the `initialize` result exactly (instructions equal `vinex agent-instructions`); no response to the notification; **exactly six tools**, names in §3.1's order, each `inputSchema` equal to SPEC §15.3's block, annotations as §3.1 |
| 6 | §1.2's `server/discover`; `tools/list` and `tools/call` with `2026-07-28` `_meta` | the discover result; the same six tools with `resultType`; a call result with `resultType` |
| 7 | `initialize` asking `2024-11-05`; asking `2025-06-18` | `protocolVersion` `2025-11-25`; `2025-06-18` |
| 8 | `vinex_eval` `{"expr": "29 USD + 7%"}` (roadmap) | `isError: true`; `structuredContent` byte-equal to §1.2's (code `unit-mismatch`, hint `to increase by 7%, write  29 USD * (1 + 7%)`); `content[0].text` parses to it |
| 9 | `vinex_set` `{"file": "pricing.vx", "assignments": {"churn": "3%/month"}, "get": ["ltv"]}` (roadmap) | `isError: false`; `values.ltv.value.display` `966.67 USD`, `values.ltv.was.display` `725 USD`, `written: false`; `pricing.vx` byte-identical |
| 10 | `vinex_get` with `file` `../outside.vx` (roadmap); `<scratch>/outside.vx` absolute | `isError: true`, code `path`, message `` `../outside.vx` is outside the root `<root>` `` (resp. the absolute spelling); `outside.vx` unread (its marker in no output) |
| 11 | `vinex_get` on `in/link.vx` → `../../outside.vx` (Unix), and on `dirlink/x.vx` with `dirlink` → `<scratch>` | `path`, `` `in/link.vx` resolves outside the root `<root>` ``; the target not named |
| 12 | `vinex_get` on `sub/../pricing.vx` and on `PRICING.VX` (macOS, Windows) | values as for `pricing.vx`; `file` as given |
| 13 | `vinex_get` `file` `-`; on Windows `\\localhost\c$\x.vx`, `C:x.vx`, `pricing.vx:s.vx`; a `file` with U+202E | `path`; the U+202E shown as `\u{202e}` in `message`, exact in `file` |
| 14 | `vinex_calc` `{"file": "pricing.vx"}` after `vinex_set` with `write: true` | `set`: `written: true`; `calc`: `files[0].changes` the annotations; a second `calc`: `changes` `[]`; `vinex_check` → `ok: true` |
| 15 | `vinex_calc` `check: true` on a stale file; `vinex_calc` on `in/link-in.vx` → `pricing.vx` | `isError: false`, `changes` non-empty, file unchanged; then `path` "refusing to write through the symlink" |
| 16 | `--max-steps 100`, `vinex_eval` `{"expr": "SUM([1, 2, …, 300])"}` | `isError: true`, `resource`, message ends `restart vinex mcp with a higher --max-steps` |
| 17 | `--max-output 1K`, `vinex_get` `big` (a table) | `resource`, the output message; nothing written by a `vinex_calc` whose change list exceeds it |
| 18 | `--timeout 200ms`, `vinex_calc` on a generated 200,000-row `prev()` model | `resource` within 2 s; file unchanged |
| 19 | 20 `vinex_calc` calls on that model sent at once | one runs, 16 wait, the other 3 get `-32603` at once; the 17 answered in order |
| 20 | server `--timeout 60s`: `vinex_calc` on that model, then `notifications/cancelled` for it after 100 ms; then `ping` | no response for the call within 5 s; `ping` answered; file unchanged. Then the same and closing stdin instead: exit 0 within 2 s |
| 21 | `{"jsonrpc":"2.0","id":1,"method":` (truncated); bytes `ff fe` | `-32700`, `id` `null`; the server keeps serving |
| 22 | a batch; `"jsonrpc":"1.0"`; `"id": 1.5`; `{"write":false,"write":true}` inside arguments; a 2 MiB line | `-32600` each; the 2 MiB line with `id` `null` |
| 23 | `resources/list`; `tools/call` with `vinex_explain`; with `arguments: []`; a 2026 request without `clientCapabilities`; `_meta` version `2099-01-01` | `-32601`; `-32602` ×3; `-32022` with `supported` |
| 24 | §3.4's five argument errors | `isError: true`, `usage`, those messages |
| 25 | a write while another process changes the file between read and write (a hook compiled only with `debug_assertions`: `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` pauses between evaluating and saving, and the test rewrites the file meanwhile; it executes nothing) — CLI `calc` and `vinex_calc` | `path`, `` changed since vinex read it ``; the other process's content kept |
| 26 | for cases 8, 9, 10, 14: the CLI equivalent with `--json` | `structuredContent` byte-equal to its stdout (MCP-worded hints excepted, none in these cases) |
| 27 | README | every `vinex@<v>` equals `CARGO_PKG_VERSION`; every `mcpServers` block and `claude mcp add` line contains `--root` |

Roadmap acceptance: its five bullets are cases 1, 5, 8, 9 and 10.

## 12. Phases

Every phase: strict TDD, the full gate per commit (`git rebase --exec`), `git commit -s`,
SPEC updated in the same phase, adversarial review. New CI jobs are seen red once, for
their own reason, on a pushed-then-dropped commit (phases.md). The branch stays local
until the PR, except phases 2 and 6, whose checks run only on GitHub's runners: they push
a **draft pull request** (as M4 D1) and record run URLs in the Handover.

**Phase 1 — The thinnest path: start, handshake, `vinex_eval`.** (1) Move the commands
into `src/commands.rs` behind `Output` and `Surface`, behaviour unchanged (a type change
across `main.rs`, `commands.rs`, `lib.rs`: recorded as the 5-file exception if needed).
(2) `vinex mcp --root` with §4.1's refusals and exit on end of input. (3) `src/mcp.rs`:
framing, both eras, `initialize`/`server/discover`/`ping`/`tools/list`, protocol errors,
the vendored MCP schemas. (4) `vinex_eval` without `file`, results and `isError`;
`tests/mcp.rs` red with `PENDING`; SPEC §15.1–15.4 for what exists. Acceptance: cases 1–8
(case 5's "six tools" in `PENDING`), 21–23; 1,000 `vinex_eval` calls < 2 s. Author's
check: `claude mcp list` in a scratch project shows the server connected (no model call),
recorded with the era Claude Code used (U1).

**Phase 2 — npm.** `scripts/npm-packages.sh`, `scripts/npm-publish.sh` with offline tests
against a stub `npm` (`tests/scripts.rs`: order, skip on equal integrity, fail on
different, fail on any error, never `vinex` before six verified); the seven tarballs as
release assets in `global`, attested, in `verify-assets.sh`; `npm-check` (×6) with
Verdaccio; `scripts/mcp-smoke.py`. Acceptance: `npm-check` green on six runners, its
negative cases (`--omit=optional`; a run where one platform tarball is withheld →
`npm-publish.sh` exits non-zero and `vinex` is never published). Then **H2** (D9) may run.

**Phase 3 — Reading tools and paths.** `src/root.rs` (§4.2, Unix and Windows),
`vinex_eval` with `file`, `vinex_get`, `vinex_check`, `vinex_inputs`, §3.5's wording,
`--max-output`. Acceptance: cases 10–13, 16, 17, 26 (read cases); SPEC §15.5.

**Phase 4 — Writing tools, limits, cancellation.** `vinex_set`, `vinex_calc`; §4.3
(re-resolution, built-before-write, D7's changed-since-read check for CLI and MCP with
SPEC §14.6); the worker thread, queue, cancellation, end of input; `publish.yml`'s
`publish-npm` and `verify-npm` (logic in `npm-publish.sh`, already tested). Acceptance:
cases 9, 14, 15, 18–20, 24–26; `PENDING` empty (case 5's six tools); SPEC §15.6.

**Phase 5 — Agents' side.** `vinex agent-instructions` (+ `--json`, schema v1 def);
`src/tools.rs`'s instructions and §5's drift tests; SPEC §15.3 schema blocks, §15.7,
§15.8, §14, §12.1; the `mcp` fuzz target, dictionary and seeds; README "Agents (MCP)"
with §1.3's configs (only verified variable forms, U3) and npm install; CHANGELOG.
Acceptance: §5 tests 1–5, case 27, the fuzz job green with the new target, `calc --check
SPEC.md`. Then **H3** (client checks) with a binary built from the branch.

**Phase 6 — Homebrew, and the alpha.** `scripts/homebrew-formula.sh` (+ offline test),
`vinex.rb` as an attested release asset, `brew-check` (macOS, Linux);
`packaging/homebrew-tap/` (README, `update.yml`, `test.yml`, their logic in a script
tested offline with a stub `gh`); CONTRIBUTING "Releasing" gains npm and the tap; version
`0.1.0-alpha.2` and its CHANGELOG section. Acceptance: `brew-check` green; the release
run's asset list is 18 + 7 tarballs + `vinex.rb` = 26, all attested, in a release run on
the PR; `scripts/verify-assets.sh` covers them.

After phase 6: rebase on `main`, gates, PR ready, CI green, stop. Then §16's gates.

## 13. POC results

All in `/private/tmp/m5-*` scratch directories, removed afterwards; nothing published,
no npm login, `~/.npmrc` untouched (a scratch user config and cache throughout). Machine
time about 6 minutes, wall time about 20; no parallel builds.

**Q1. npm: optional platform packages or a download; publish order; `--ignore-scripts`;
`npx … mcp`.**
*Tried:* downloaded the six `v0.1.0-alpha.1` archives from GitHub Releases (45 s),
checked them against `sha256.sum` and `gh attestation verify --signer-workflow
…/release.yml --source-ref refs/heads/main` (all six pass). Built the seven packages of
§8.1 from them with a 90-line shell script. Started Verdaccio 7.2.0
(`npx -y verdaccio@7.2.0`, no uplinks, 127.0.0.1:4873; up in 12 s), with a local-only user
for publishing. Then, each with a fresh npm cache:
1. published `vinex` **first**, platform packages absent → `npx -y vinex@0.1.0-alpha.1
   --version`;
2. published the six platform packages (5 s) → the same `npx`, **same cache**;
3. a fresh cache → `npx` cold and warm, stdout bytes, stdin (`echo 'x = 2 * 3' | npx …
   get - x`), exit codes;
4. `npm install -g --prefix <scratch> --ignore-scripts`; `npx` with
   `npm_config_ignore_scripts=true`; `npm install --omit=optional`;
5. a postinstall-download variant (`@vinexhq/poc-dl`, fetching the archive from a local
   server) with and without `--ignore-scripts`;
6. a prerelease publish without `--tag`; republishing a version; `npm view
   dist.integrity` against a local `npm pack`;
7. a client killing `npx` (SIGTERM) while vinex waits on stdin, then closing stdin;
8. a GUI-like environment, `env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin`.

*Learned:*
- (1) `npm` **installs `vinex` without complaint when its optional dependencies are
  missing**; the launcher then exits 2 with its `error[path]` message. (2) **The broken
  install stays in npx's cache**: after the platform packages were published, the same
  `npx` still failed. So the main package must never be published before its platform
  packages are verified fetchable (§8.3); a version that doesn't exist at all fails
  cleanly instead (`ETARGET … No matching version`, exit 1, nothing on stdout).
- (3) Works: `vinex 0.1.0-alpha.1`; only the host's platform package is installed; the
  binary keeps mode 755; stdout of `eval "1 + 1"` is exactly `2\n` and stderr empty, cold
  (npm's notices didn't touch stdout, with the update notifier on or off); stdin passes
  through (`6`); exit codes pass through (`check` of an error file 1, a refused path 2).
  Timing: cold 0.96 s; warm `npx` 305 ms median of 5, against 3 ms for the binary run
  directly and 33 ms for `node -e ''`: npm's resolution, not the launcher, costs the
  time. Once per server start, it doesn't matter for MCP.
- (4) `--ignore-scripts` changes nothing (no script to skip). `--omit=optional` gives the
  launcher's message, exit 2.
- (5) The download variant works with scripts and, under `--ignore-scripts`, leaves no
  binary (exit 2) — and it would fetch from GitHub at install time, which corporate
  mirrors and offline caches don't proxy. **Optional dependencies win.**
- (6) "You must specify a tag using --tag when publishing a prerelease version"; with
  `--tag alpha` Verdaccio also set `latest` to the alpha (first version; npmjs's behaviour
  unverified, U4). Republishing: `E409 … already present`. `npm pack` is deterministic:
  local integrity equalled the registry's (`sha512-1Zpy…ilmBg==` for `linux-x64`).
- (7) Killing `npx` left vinex running while stdin stayed open; closing stdin ended it.
  So the server must exit promptly at end of input (§4.5).
- (8) `npx` isn't on launchd's `PATH`. A Volta `npx` given by absolute path worked (a
  native shim); npm's own `npx` script by absolute path failed: `node: command not
  found`, exit 127. The vinex binary by absolute path worked. Hence §1.3's guidance (D13).
- Not tried: Linux and Windows (no Docker or Windows here; `npm-check` runs them),
  trusted publishing and provenance (need GitHub's OIDC; npm's documentation quoted in
  §8.4), pnpm, yarn and bun.

**Q2. Homebrew: how is the formula made from a release?**
*Tried:* dist 0.34.0 for macOS arm64, downloaded and checked against
`.github/dist-sha256.txt` (OK); in a scratch clone at `477a053`, `installers` + `"homebrew"`,
`tap = "vinexhq/homebrew-tap"`, `publish-prereleases = true`; `dist plan`; `dist build
--artifacts=local` (host, 14 s) and `--artifacts=global` (1 s); `ruby -c`.
*Learned:* dist names the asset `vinex.rb` with install hint `brew install
vinexhq/tap/vinex`; it embeds a `sha256` only for targets whose per-target manifest
(`<target>-dist-manifest.json`) the global build sees, as M4 found for the installers;
the formula has **no `test do` block** and carries `BINARY_ALIASES` for targets vinex
doesn't build (`*-windows-gnu`, `*-linux-gnu`, `*-musl-dynamic`); syntax OK. Hence D11:
a 40-line generator from `sha256.sum` with a test block. (`brew style` on it first
installed Homebrew's own lint gems into Homebrew's vendor directory, then refused a
formula outside a tap: the CI check uses a local tap.)

**Q3. What would `rmcp` add?**
*Tried:* a scratch crate with `rmcp 3.13.0` (`server`, `transport-io`) and tokio; `cargo
tree`; a release build of a program touching its stdio transport and `Tool` type.
*Learned:* 72 crates in its graph, **55 not already in vinex's** (43 crates, all targets);
the trivial program built in 17 s. Hence D2.

**Q4. Case-insensitive writes (macOS).** `vinex calc PRICING.VX` on `pricing.vx`: written,
the name stays `pricing.vx`; `realpath PRICING.VX` gives `…/pricing.vx`. Identity
containment (§4.2) doesn't depend on either.

## 14. Non-goals, unknowns, risks

### 14.1 Non-goals

- HTTP transport, remote servers, authentication; MCP resources, prompts, sampling,
  elicitation, tasks, logging, `subscriptions/listen`.
- Caching evaluations across calls; parallel calls.
- Tools for commands that don't exist yet (`explain`, `query`, `add`, `delete`, `fmt`,
  `import`, `export`): M6, M9, 0.2 add them with their commands.
- Per-request limits (D5); several roots per server (run one server per project).
- pnpm, yarn and bun tested (npm and npx are; the others use the same packages); a
  `node`-free npm path; Node's `process.execve` to drop the launcher process.
- winget, Scoop, homebrew-core; a Homebrew bottle build (the formula installs the release
  binary).
- Notarisation (M4 D7), minisign (M12).

### 14.2 Unknowns

| # | Unknown | Resolution |
|---|---|---|
| U1 | Which revision each client speaks (Claude Code, Claude Desktop, Cursor, VS Code) | Doesn't change the design (D1 serves both). Recorded: phase 1 by `claude mcp list` in a scratch project; the others at H3 |
| U2 | The exact 2026-07-28 result fields (whether `tools/list` needs `ttlMs`/`cacheScope`; `serverInfo` placement) | Phase 1 vendors the official `schema/2026-07-28/schema.json` and `2025-11-25` from the specification repository (test data, not shipped; its licence checked and recorded) and validates every message; §1.2 is corrected to it, an internal deviation |
| U3 | Each client's working directory for a stdio server and its variable forms (`${CLAUDE_PROJECT_DIR:-.}`, `${workspaceFolder}`) | Claude Code: phase 5, `claude mcp list` with each form. Cursor, VS Code: H3. The README shows only forms seen working; otherwise absolute paths |
| U4 | Whether npmjs sets `latest` on a package's first `--tag alpha` publish | Seen at H2; nothing depends on it (configs pin) |
| U5 | Windows GUI clients and `npx` (`npx.cmd`) | D13 avoids it (the `.exe` by path); H3 records it if the human checks on Windows |
| U6 | Homebrew on GitHub's `ubuntu-22.04` image | Phase 6 CI; fallback: install Homebrew in the job from its pinned installer, or macOS only |
| U7 | `npm trust github` for seven packages with an environment | H2's steps follow npm's docs (CLI ≥ 11.15.0); the first `publish-npm` run (alpha.3) proves it |

### 14.3 Risks

| Risk | Mitigation |
|---|---|
| MCP keeps changing (2026-07-28 removed the handshake) | Dual-era (D1); both revisions pinned by vendored schemas and the handshake tests; a new revision is a reviewed change |
| The unscoped `vinex` npm name is taken before the first publish (free on 2026-12-11) | D9 (a): the human can publish alpha.1's real packages after phase 2 |
| A partial npm publish breaks installs that npx then caches | §8.3's order and verification; tested offline and in `npm-check` |
| GUI clients can't find `npx`/`node` | Absolute binary paths in every GUI config (D13); README explains `command -v vinex` |
| Agents write files the user didn't intend | Only two tools write, one only on `write: true`; annotations let clients ask; root confinement; atomic writes; D7 protects concurrent edits; files are in git |
| Prompt injection through file text in results | Stated in SPEC §15.5; vinex escapes controls; clients' concern |
| Huge results flood a model | `--max-output` 4M; hints point to narrower requests |
| One maintainer, two more channels | One release drives all: npm and the tap publish the release's attested assets; drop a channel rather than let it rot (roadmap §13) |

## 15. Decisions for the human

| # | Decision | Options | Recommendation |
|---|---|---|---|
| D1 | MCP revisions | (a) dual-era: `2026-07-28` per request, plus `initialize` at `2025-11-25`/`2025-06-18`; (b) `2026-07-28` only; (c) `2025-11-25` only | **(a)**: works with every client whatever it speaks (§2.1); (b) fails clients still on the handshake; (c) fails clients that dropped it |
| D2 | Implementation | (a) hand-written on `serde_json`, std threads; (b) `rmcp` + tokio | **(a)**: no new crate against 55 (§13 Q3); the surface is small and pinned by the official schemas |
| D3 | `content` of a result | (a) the same JSON as `structuredContent`; (b) the CLI's text output (`ltv = 966.67 USD    (was 725 USD)`, compiler-style errors), JSON only in `structuredContent` | **(a)**: MCP says SHOULD; one rendering; the model sees `display`, `code`, `hint` and the exact `fraction`. M11 measures tokens and accuracy; (b) can be revisited only in 0.2 (result shapes are contract) |
| D4 | `outputSchema` | (a) the small open envelope (§3.2); (b) none; (c) the full v1 envelope per tool, bundled | **(a)**: honest, tiny; (c) adds ~60 KB to every `tools/list`, which some clients pass to the model |
| D5 | Resource limits | (a) server flags only, applied per call; (b) also per-request arguments that can only lower them | **(a)**: least contract; a request can't loosen what the person set |
| D6 | Roots refused | (a) roadmap §7's (filesystem/drive root, home) **and any directory holding the home directory**; (b) exactly roadmap §7's | **(a)**: `/Users` holds every project and key of every user; amendment §17 |
| D7 | A file changed between read and write | (a) refused, for the CLI and MCP (SPEC §14.6); (b) MCP only; (c) last writer wins | **(a)**: an agent's `calc` would otherwise revert an edit saved meanwhile; the CLI has the same race, smaller |
| D8 | npm layout | (a) `vinex` + six `@vinexhq/vinex-<os>-<cpu>` optional dependencies, launcher, no scripts; (b) a postinstall download; (c) all under `@vinexhq/vinex` | **(a)**: §13 Q1; unscoped `vinex` gives `npx -y vinex@…`; (c) makes every config longer |
| D9 | npm's first versions | (a) after phase 2, the human publishes **`0.1.0-alpha.1`**'s seven packages by hand (built by `npm-packages.sh` from the attested alpha.1 archives, `npm-publish.sh`, 2FA), reserving the names with the real alpha; then configures trusted publishing; from alpha.2, `publish.yml`; (b) the same with alpha.2, after M5 merges; (c) a token in the `npm` environment for the first publish | **(a)**: the names are reserved weeks earlier, by a real release (roadmap D3: no placeholders); trusted publishing needs the packages to exist; no token is ever stored. alpha.1's npm packages have no MCP command (README says alpha.2) and no provenance |
| D10 | npm tarballs and `vinex.rb` | (a) built in the release run, attested release assets, published byte for byte; (b) rebuilt at publish time from the archives | **(a)**: the bytes checked by `npm-check`/`brew-check` are the bytes published (M4's rule); the release gains 8 assets |
| D11 | Homebrew formula | (a) our generator from `sha256.sum`, with a `test do` block; (b) dist's `homebrew` installer | **(a)**: dist's has no test block and aliases for unbuilt targets (§13 Q2); ours is 40 lines, tested offline |
| D12 | Updating the tap | (a) the tap's own workflow, dispatched by the human, fetches and verifies the attested `vinex.rb`; (b) `publish.yml` pushes with a token for the tap in a `homebrew` environment | **(a)**: no credential crosses repositories; one click per release |
| D13 | Configs for GUI apps | (a) the vinex binary by absolute path (installer or Homebrew), npx with `env.PATH` as the alternative; (b) `npx` everywhere | **(a)**: §13 Q1 (8); terminal clients (Claude Code) use `npx` |
| D14 | Version | `0.1.0-alpha.2` for M5 | **yes** |

### Settled (done as described unless you object)

- stdio only; one call at a time; 16 waiting; 1 MiB lines; repeated keys refused.
- `--timeout 30s` and `--max-output 4M` defaults for `vinex mcp`; other limits as the CLI.
- Values as text in tool arguments; `additionalProperties: false`; `file` singular.
- Root containment by identity; the after-open check; hard links accepted (documented).
- Dist-tags `alpha`/`next`/`latest`; configs always pin.
- Tool `title`s and descriptions as drafted (wording, not contract).

## 16. Human gates

In order. Agents prepare everything else, and never publish, log in to npm, create
repositories or tokens, dispatch workflows or approve environments.

| # | When | Step |
|---|---|---|
| H1 | now | Sign off this design (D1–D14). |
| H2 | after phase 2, under D9 (a) | On your machine, from a checkout of the branch: `scripts/npm-packages.sh --release v0.1.0-alpha.1 out/` (downloads and verifies the archives), `npm login`, `scripts/npm-publish.sh out/ 0.1.0-alpha.1 alpha` (2FA prompts). Then for each of the seven packages `npm trust github <pkg> --repo vinexhq/vinex --file publish.yml --env npm` (or its web page). Create the GitHub environment **`npm`**: required reviewer you, admins can't bypass, deployment refs `main` and tags `v*`, no secrets. Record U4. |
| H3 | after phase 5 | Client checks with a binary built from the branch (`cargo build --release`, absolute path): **Claude Desktop launched from the Dock** (roadmap): the six tools listed, `vinex_eval` of `29 USD + 7%` shows the error and hint, a `vinex_get` outside the root refused. Optionally Cursor and VS Code with §1.3's configs (U3). Report what you saw. |
| H4 | before phase 6 ends | Create the public repository `vinexhq/homebrew-tap`; push `packaging/homebrew-tap/`'s files to it (or let the agent push them once it exists); Actions permissions: `contents: write` for its workflows. |
| H5 | after phase 6 | Add `npm-check` and `brew-check` to `main`'s required checks; review and merge the PR. |
| H6 | after H5 | Release `0.1.0-alpha.2` as M4's H7 (dispatch `release.yml`, publish the draft, approve `crates-io`); approve **`npm`** (with D9 (b): publish by hand instead, then H2's trust steps); dispatch the tap's `update.yml` with `0.1.0-alpha.2`. |

## 17. Roadmap amendments (applied after sign-off)

- **§7, Project root, MCP:** "the resolved root is a filesystem or drive root, or the
  user's home directory" gains "or a directory holding it (M5 design D6)".
- **§3, Distribution:** "npm published with provenance" gains "(from the first version
  published by `publish.yml`; the first, published by hand, has none: M5 design D9)".
- **§8, M5 acceptance:** "`vinex_set` on `tests/fixtures/pricing.vx`" becomes "on
  `examples/pricing.vx` (copied into the test's root)".
- **D3 row:** append "*npm layout (M5 design D8): `vinex` with `@vinexhq/vinex-<os>-<cpu>`
  platform packages.*"
- **§9, Human gates:** "creating accounts and secrets" gains "the Homebrew tap repository".

No process rule changes are proposed. `CLAUDE.md`'s layout table gains `src/commands.rs`,
`src/mcp.rs`, `src/tools.rs`, `src/root.rs`, `tests/mcp.rs` and `packaging/` in phase 1–6
as they appear.
