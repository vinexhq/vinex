# M5 — Agents (MCP)

- **Status:** **signed off 2026-12-12** (draft 3, `fa2b2e3`), all recommendations: D1–D15
  all (a), D14 yes, the Settled list as written (see "Sign-off" below). Reviewed
  adversarially twice (`reviews/m5-agents-mcp/design.md`: B1–B2, S1–S17, N1–N22, then
  R1–R9; how each was handled is in its Resolution sections). Phase plans:
  `plans/m5-agents-mcp/phase-01-…` to `phase-06-…`.
- **Date:** 2026-12-12
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M5. Contract item 4 (§2: MCP tool names,
  input schemas and result shapes); the §6 row for SPEC §15; the threat model of §7 for MCP;
  release criteria (§3) it delivers or starts: the MCP fuzz target, the Homebrew tap and npm
  channels, npm provenance.
- **Verified against:** `477a053` (M4 merged, `0.1.0-alpha.1` published on GitHub Releases
  and crates.io), debug build. POCs on an Apple M1 Pro (10 cores, 16 GB), macOS 26.7.3,
  Rust 1.100.1, Node 25.8.1, npm 11.5.2, 2026-12-12 (§13).
- **Protocol facts** were read from modelcontextprotocol.io on 2026-12-12 (§2.1) and every
  message shape in this draft was checked against the published JSON schemas
  (`schema/{2025-06-18,2025-11-25,2026-07-28}/schema.json` of
  `modelcontextprotocol/modelcontextprotocol@main`, downloaded 2026-12-12); npm,
  Homebrew, dist and client facts come from their official documentation the same day;
  anything not confirmed there is an unknown (§14.2).
- **Decision numbering:** `D1`–`D15` are this design's (§15). The roadmap's are written
  "roadmap D3"; M4's "M4 D6".

## Sign-off

Signed off by the human on **2026-12-12**: every recommendation of §15 (D1–D15 all (a),
D14 yes) and the Settled list as written.

| # | Decision taken |
|---|----------------|
| D1 | (a) dual-era: `2026-07-28` per request, plus `initialize` at `2025-11-25`/`2025-06-18` |
| D2 | (a) hand-written JSON-RPC on `serde_json`, std threads; no new crate |
| D3 | (a) `content` is one text item holding the same JSON as `structuredContent` |
| D4 | (a) every tool's `outputSchema` is the small open envelope of §3.2 |
| D5 | (a) limits are server flags only, applied per call |
| D6 | (a) the refused set of §4.1: no-parent roots; by identity, home, its ancestors, its file system's mount point and that mount point's ancestors; under WSL the Windows drives, their ancestors, `Users` and every profile |
| D7 | (a) a write is refused when the file changed since vinex read it, for the CLI and MCP |
| D8 | (a) npm: `@vinexhq/vinex` plus six `@vinexhq/vinex-<os>-<cpu>` optional dependencies, launcher, no scripts (the main package was the unscoped `vinex` until npm refused that name, 2026-12-17: §18) |
| D9 | (a) after phase 2 the human publishes alpha.1's seven packages by hand from CI's `npm-v0.1.0-alpha.1` artifact (`--expect`), then configures trusted publishing; `publish.yml` from alpha.2 |
| D10 | (a) npm tarballs and `vinex.rb` built in the release run, attested release assets, published byte for byte |
| D11 | (a) our formula generator from `sha256.sum`, with a `test do` block |
| D12 | (a) the tap's own `update.yml`, dispatched by the human, fetches, verifies and tests the attested `vinex.rb` before committing it |
| D13 | (a) GUI configs give the vinex binary by absolute path; npx with `env.PATH` as the alternative |
| D14 | **yes**: `0.1.0-alpha.2`, bumped in phase 5 |
| D15 | (a) by-product report lists capped at 1,000 with `<list>_omitted` (only when above 0); what a call asks for never cut |

Human gates done:
- **H1** (2026-12-12): this sign-off.

Roadmap amendments of §17 applied to `plans/roadmap-0.1.md` on 2026-12-12.

## Goal

1. **An agent connects vinex with one block of config** and calls six tools that do what
   the six CLI commands do, returning the same JSON (`--json`, schema 1).
2. **A request can't reach outside its project.** `--root` is required; every path a request
   names is resolved and must land inside it; writes keep every §14.6 guarantee; every call
   is bounded in steps, time, memory and output, and can be cancelled.
3. **Installable where agent users already are:** `npx -y @vinexhq/vinex@<version> mcp --root …`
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
when stdin closes (after answering the calls it received, §4.5) or when stdout is closed.
Refusals at start are always text on stderr, `--json` or not: stdout belongs to the
protocol, and a client that launched the server with a stray `--json` would read a
report there as a malformed message (MCP stdio: the server "MUST NOT write anything to
its stdout that is not a valid MCP message"). On Windows, paths are shown without the
`\\?\` prefix `canonicalize` adds (`C:\Users\alice\projects\pricing`, `\\server\share\p`
for `\\?\UNC\server\share\p`), so a path copied from a message is accepted back.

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
← {"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"instructions":"<…>","ttlMs":3600000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"0.1.0-alpha.2"}}}}
→ {"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
← {"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[<the six tools>],"ttlMs":3600000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"0.1.0-alpha.2"}}}}
```

The 2026-07-28 schema requires `ttlMs` and `cacheScope` on `DiscoverResult` and
`ListToolsResult` (both `required`), and `resultType` on every result. vinex's are fixed:
`ttlMs` 3,600,000 (an hour; the list changes only with the binary, which means a new
process) and `cacheScope` `"public"` (nothing in either result is user-specific: the root
is not in them). Every 2026-07-28 result carries `serverInfo` in `_meta` (the schema's
`ResultMetaObject`: servers "SHOULD include this field on every response").

A calculation (2025-era call; a 2026-07-28 call adds `_meta` to `params`, and
`"resultType":"complete"` and `_meta.serverInfo` to `result`):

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
← {"jsonrpc":"2.0","error":{"code":-32600,"message":"batches are not supported; send one message per line"}}
```

An error for a message whose `id` can't be read has **no `id` member**: MCP's
`JSONRPCErrorResponse` makes `id` optional, and when present a `RequestId` (text or
integer), never `null` (2025-11-25 and 2026-07-28 schemas). The 2025-06-18 schema requires
`id` on every error, so in a session that negotiated 2025-06-18 such a line gets no
response at all, only a line on stderr (§2.3).

### 1.3 Client configuration

Every configuration pins a version and names the root. The README carries these, with the
version the release ships (a test keeps them equal to the crate's, §11 case 27).

**Claude Code** (terminal; inherits the shell's `PATH`). In the project:

```console
$ claude mcp add --scope project vinex -- npx -y @vinexhq/vinex@0.1.0-alpha.2 mcp --root .
```

or `.mcp.json` written by hand, the same command (the root is the directory Claude Code
was started in; §18, 2026-12-17):

```json
{
  "mcpServers": {
    "vinex": {
      "type": "stdio",
      "command": "npx",
      "args": ["-y", "@vinexhq/vinex@0.1.0-alpha.2", "mcp", "--root", "."]
    }
  }
}
```

`--root .` is the server's working directory, whatever it is: refused at `/` or at the
home directory, but served if it is some other directory. Claude Code started in `~/src`
would serve every repository under it. U3 settles which form the README recommends; the
`claude mcp add` line is shown only if the working directory is verified to be the
project's.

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
      "args": ["-y", "@vinexhq/vinex@0.1.0-alpha.2", "mcp", "--root", "/Users/alice/projects/pricing"],
      "env": { "PATH": "/opt/homebrew/bin:/usr/bin:/bin" }
    }
  }
}
```

Windows (`%APPDATA%\Claude\claude_desktop_config.json`): `"command":
"C:\\Users\\alice\\.local\\bin\\vinex.exe"`, `"args": ["mcp", "--root",
"C:\\Users\\alice\\projects\\pricing"]`.

**Cursor** (`~/.cursor/mcp.json`) and **VS Code** (its user-level MCP configuration):
the `mcpServers` object above, with the absolute binary path and an absolute `--root`.
A file committed to a project (`.cursor/mcp.json`, `.mcp.json`) never holds an absolute
path from one person's machine: the README puts absolute paths only in user-level
files. VS Code reads a workspace-root `.mcp.json` only with the experimental setting
`chat.mcp.workspaceRootConfig.enabled` (VS Code's MCP configuration reference; its
`.vscode/mcp.json` is being removed in February 2027); that file is also Claude Code's
project `.mcp.json`, so one committed file serves both, and the README says so with the
setting. Variable forms (`${workspaceFolder}`) are written into the README only once
verified (U3).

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
$ npx -y @vinexhq/vinex@0.1.0-alpha.2 eval "1 + 1"
2
$ npm install -g @vinexhq/vinex@0.1.0-alpha.2 && vinex --version
vinex 0.1.0-alpha.2
```

Seven packages: `@vinexhq/vinex` (a 1 KB launcher) and `@vinexhq/vinex-<os>-<cpu>` for
`darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `win32-x64`, `win32-arm64`, each
holding that target's binary from the release archive (§8). No install script runs, so
`--ignore-scripts` changes nothing. Without the platform package (`--omit=optional`):

```console
$ npx vinex --version
error[path]: the package @vinexhq/vinex-darwin-arm64@0.1.0-alpha.2 is missing; vinex needs it to run on this platform
  hint: npm install @vinexhq/vinex@0.1.0-alpha.2 --include=optional; with npx, delete the _npx directory in npm's cache (the directory `npm config get cache` prints), then run the npx command again
$ echo $?
2
```

(the first line observed in the POC, §13 Q1, in its earlier wording; the hint is S13's,
reworded after phase 2's review S1: `npm cache npx rm` needs `--force` on npm 11 and 12
and doesn't exist on npm 10, and `~/.npm` isn't npm's cache on Windows; deleting `_npx`
in the directory `npm config get cache` prints was checked on npm 10, 11 and 12).
npx keeps a broken install in its cache (§13 Q1 (2)), and a user can get one without
vinex's publish order being wrong: `omit=optional` in a user or corporate `.npmrc`, a
registry mirror that synced `vinex` before its platform package, or a CDN that cached
a 404. The hint names both ways out; `npm-check` pins its text.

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
supported list. `2025-11-25` is the last handshake revision. JSON-RPC batching was added
in `2025-03-26` ("Added support for JSON-RPC batching") and removed in `2025-06-18`. The
2026-07-28 versioning page allows **dual-era** servers: "A request
carrying modern per-request `_meta` is served statelessly according to this revision. An
`initialize` request selects legacy semantics, scoped to the stdio process", and a legacy
client "Fails" against a modern-only server.

**Recommendation (D1): dual-era.** vinex serves `2026-07-28` per request, and the
`initialize` flow at `2025-11-25` or `2025-06-18` (whichever the client asks; anything
else is answered with `2025-11-25`, as the 2025 lifecycle requires). Nothing older:
`2025-03-26` allows batches, and `2024-11-05` has no `structuredContent` and no tool
`title`, which vinex's results rely on; a client asking for either is answered
`2025-11-25` and disconnects if it can't speak it. The cost is about 60 lines
(initialize, ping, the era rules of §2.2); without it, clients that haven't moved to
2026-07-28 can't connect at all, and which clients have is unknown (U1). The server keeps
no state about a client beyond whether `initialize` was received, and a request carrying
2026-07-28 `_meta` is served by that revision whatever came before (the versioning
page's rule).

`-32022`'s `supported` lists only `2026-07-28`, unlike the versioning page's dual-era
example (`["2026-07-28", "2025-11-25"]`): per-request `_meta` exists only in 2026-07-28,
so a `_meta` naming `2025-11-25` is a request vinex can't serve by that revision's rules
(it has no per-request version); legacy revisions are reached only through `initialize`,
which a client falls back to on its own. Listing them would invite a retry with a
`_meta` vinex would refuse again.

**Transport: stdio only.** HTTP (Streamable HTTP) is a network listener, which the threat
model (roadmap §7, SPEC §14.6) keeps out of 0.1; every target client launches stdio
servers.

### 2.2 Framing and lifecycle

- One message per line, UTF-8, `\n`-terminated (a `\r` before it is dropped; blank lines
  skipped). A last line without `\n` before end of input is read like any other. What
  vinex writes never holds a raw line break or control character: JSON strings use
  §14.3's escapes.
- A line is read up to **1 MiB**; a longer one is discarded as it streams in (never
  buffered whole) and answered with `-32600` without `id`.
- Methods and results: SPEC §15.2 (§10). `ping`, `initialize`, `server/discover` and
  `tools/list` are answered immediately, even while a call runs; `tools/call` is queued.
- vinex sends no requests and no notifications (no logging, no `list_changed`), so it needs
  none of the client's capabilities.

**Which revision serves a request (S1).** *Modern `_meta`* means `params._meta` has the
key `io.modelcontextprotocol/protocolVersion`. *Initialized* means this process has
answered an `initialize`. Decided per request, first matching row:

| Request | Served |
|---|---|
| modern `_meta`, version not a text, or `…/clientCapabilities` missing or not an object | `-32602` |
| modern `_meta`, a version other than `2026-07-28` | `-32022`, `data` `{"supported":["2026-07-28"],"requested":"<it>"}` |
| modern `_meta` `2026-07-28`, method `initialize` or `ping` (not in 2026-07-28) | `-32601` |
| modern `_meta` `2026-07-28`, any other method of §15.2 | by 2026-07-28, initialized or not: `resultType`, `serverInfo` in `_meta`; `ttlMs`/`cacheScope` on `server/discover` and `tools/list` |
| `initialize` | negotiated as §2.1; the process is now initialized at that version (a second `initialize` negotiates again; it is never cancelled) |
| `ping` | `{}`, initialized or not (2025 framing) |
| `server/discover` | `-32602`: it needs modern `_meta` |
| `tools/list`, `tools/call`, initialized | by the negotiated 2025 revision: no `resultType`, no `_meta` |
| `tools/list`, `tools/call`, not initialized | `-32602`: "send initialize first, or give io.modelcontextprotocol/protocolVersion in _meta" |

Before `notifications/initialized` arrives the server already answers (the 2025 lifecycle
says clients SHOULD NOT send, not that servers must refuse); the notification itself has
no effect.

**Messages that aren't requests (S2, S3).**
- A message without an `id` member is a **notification**. Only
  `notifications/cancelled` (§4.5) and `notifications/initialized` (no effect) are acted
  on. Any other, `tools/call` included, is ignored: never executed, never answered, so
  nothing is written without a response that says so. A notification never gets a
  response, even a malformed one.
- A message without `method` that has `result` or `error` (a response from the client;
  vinex sends no requests) is ignored, with one line on stderr. JSON-RPC: never answer a
  response.
- **Ids** are a text or an integer, compared by type and value: `"1"` and `1` are
  different ids, and a `notifications/cancelled` naming `"1"` doesn't touch call `1`.
- A `tools/call` whose `id` equals that of a call waiting or running (MCP: the client
  MUST NOT reuse one) is **ignored**, with one line on stderr, and not run (R7): an
  error carrying that `id` would be taken by the client as the answer to its earlier
  call, which then gets a second response. The earlier call is unaffected, and a
  cancellation naming the `id` reaches it.
- **Errors without `id`.** When the `id` can't be read (the line isn't JSON, is over
  1 MiB, nests deeper than 128, repeats the `id` key) or isn't a text or an integer
  (`1.5`, `null`, `true`), the error response has **no `id` member** (2025-11-25 and
  2026-07-28: `JSONRPCErrorResponse.id` is optional; `RequestId` is never `null`). In a
  process initialized at `2025-06-18`, whose schema requires `id` on every error, such a
  line gets no response, only a line on stderr.
- A text holding a lone surrogate (`"\ud800"`) is valid JSON grammar but no Unicode text;
  `serde_json` refuses it, so the line is unreadable: `-32700` without `id`. Its `id`
  isn't recovered (a parser that half-reads a refused line is a second parser to fuzz);
  the client sees the error and times the call out. Documented in SPEC §15.2.
- A number beyond binary64's range (`1e400`) anywhere in a line, an `id`, an argument or
  `_meta`, is refused by `serde_json` the same way: `-32700` without `id` (phase 1
  review, finding 3). No client that goes through binary64 can send one.

### 2.3 Protocol errors versus tool errors

MCP's rule (2025-11-25 and 2026-07-28 alike): unknown tools and malformed requests are
JSON-RPC errors; "input validation errors" are tool results with `isError: true`. So:

| JSON-RPC error | When |
|---|---|
| `-32700` | not JSON: invalid UTF-8, malformed, a lone surrogate, nested deeper than 128, a number beyond binary64 anywhere — no `id` |
| `-32600` | not an object (a batch included), `jsonrpc` ≠ `"2.0"`, `method` not text, `id` neither text nor integer (no `id`), **a key repeated in any object** (no `id` if the key is `id`), a line over 1 MiB (no `id`) |
| `-32601` | a method not in SPEC §15.2's table; `initialize` or `ping` with modern `_meta` |
| `-32602` | `params` not an object; `tools/call` without a text `name`, naming no vinex tool, or with `arguments` not an object (absent is `{}`); modern `_meta` with a version that isn't text or without an object `clientCapabilities`; `server/discover` without modern `_meta`; `tools/*` without modern `_meta` before `initialize` |
| `-32022` | modern `_meta` naming a version other than `2026-07-28`: `data: {"supported":["2026-07-28"],"requested":"…"}` |
| `-32603` | 16 calls already waiting (§4.5), or a vinex bug caught outside a tool |

Repeated keys are refused because parsers disagree on them: `{"write": false, "write":
true}` must not mean one thing to a client's validator and another to vinex. The depth
limit is counted by vinex's own visitor (§7), not left to `serde_json`'s
`unbounded_depth` feature, which the test harnesses' dev-dependency turns on (N22).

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
every message the tests see against MCP's own published JSON schemas (§11) and from the
fuzz target (§6).

## 3. Tools

### 3.1 The six tools

| Tool | Runs | Writes | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|---|---|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never | `true` | — | — |
| `vinex_get` | `vinex get <file> <name>…` | never | `true` | — | — |
| `vinex_set` | `vinex set <file> <t>=<v>… [--rate "<C>=<r>"]… [--get <g>]… [--write] [--force]` | with `write` | `false` | `true` | `true` |
| `vinex_check` | `vinex check <file> [--overrides]` | never | `true` | — | — |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` | `false` | `true` | `true` |
| `vinex_inputs` | `vinex inputs <file>` | never | `true` | — | — |

Every tool has `"openWorldHint": false` (no network, nothing outside the root) and a
`title`. `vinex_set` is marked destructive because it can overwrite an input or a formula
(`force`); clients may then ask before each call, what-ifs included. Splitting it into a
read-only `vinex_whatif` and a writing tool would change the six names the roadmap fixes;
not proposed. `vinex_calc` is destructive too: MCP's `destructiveHint` is false only when
"the tool performs only additive updates", and `calc` replaces `# =>` text, removes
annotations (`"removed": true`, SPEC §14.3) and overwrites computed cells, so a `# =>`
a person typed as a target is overwritten. It stays idempotent (a second run changes
nothing).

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
  26), except the few messages §3.5 rewords and report lists over 1,000 items (D15).
- `content` is one text item holding that JSON (MCP: a tool returning structured content
  "SHOULD also return the serialized JSON in a TextContent block"). D3.
- **`isError` is `true` exactly when `ok` is `false`**: an error in the file or in a value
  asked for (CLI exit 1), or a request-level error (exit 2: `usage`, `path`, `limit`,
  `resource`, `internal`). `vinex_calc` with `check` and stale results (exit 3) is not an
  error: `files[0].changes` lists them. The error's `code` and `hint` are in
  `structuredContent.errors[]`, as in the CLI's JSON.
- **Long report lists are capped (D15, S7).** In an MCP result, a report list longer than
  **1,000** items keeps its first 1,000, and the object holding it gains
  `<list>_omitted` with the count left out: `changes`/`changes_omitted` in a `calc` file
  entry, `errors`/`errors_omitted` and `warnings`/`warnings_omitted` in the envelope, a
  diagnostic's `names`/`names_omitted`. Capped lists are a by-product of the call, not
  what it was asked for. Unlike `cause_omitted` (SPEC §14.3, always present), a
  `<list>_omitted` member is **present only when above 0** (R6), so a result whose lists
  are short is byte-equal to the CLI's JSON; additive under schema 1 (optional members in
  `schema/v1.json`). **What the call asks for is never capped** (R5): a value, a list, a
  table or a column; `vinex_inputs`' `inputs` (each entry carries the input's value,
  and an agent that can't see an input's name can't ask for it) and `vinex_check`'s
  `overrides` with `overrides: true`. Those are whole or refused by `--max-output`,
  because a silently cut answer is a wrong one; 1,500 inputs are a few hundred KB, well
  under 4M. Capping a report list loses no work: `calc` still wrote every change, the
  file is the record, and `vinex_check` or `vinex_get` reads it. The CLI doesn't cap (its
  output is streamed, and a person can page it); so for these lists only,
  `structuredContent` differs from the CLI's JSON (case 26 uses short lists).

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
Windows the final long-name path), and its identity is kept: device and inode on Unix;
on Windows the volume serial and the 128-bit file id of `FileIdInfo`
(`GetFileInformationByHandleEx`; the 64-bit `nFileIndex` isn't unique on ReFS, which Dev
Drives use; `windows-sys` is already a dependency). Messages show Windows paths without
the `\\?\` prefix (`\\?\UNC\server\share` as `\\server\share`), so a path copied from a
message is accepted back (§4.2 step 1 refuses `\\?\`).

Refused at start (exit 2), roadmap §7 plus **D6 (a)**, each compared by identity, never
by spelling (so `/Users/Alice` on a case-insensitive disk is caught):

- missing flag → `usage`; missing path, not a directory, unreadable → `path`;
- **a filesystem, drive or share root**: a resolved path with no parent (`/`, `C:\`,
  `\\server\share\`) → `path`;
- **a directory holding the home directory, by path or by mount (D6, R4)**: the root's
  identity is in the *refused set*, built once at start from the home directory `H`:
  - `H` and each of its ancestors (`/Users/alice`, `/Users`, `/`);
  - the mount point `M` of the file system holding `H`, and each of *its* ancestors.
    `M` is `statfs`'s `f_mntonname` on macOS and the BSDs, the longest mount point in
    `/proc/self/mountinfo` that is a prefix of `H`'s resolved path on Linux, and
    `GetVolumePathNameW` on Windows (`windows-sys`' `Win32_Storage_FileSystem`, already
    enabled);
  - **under WSL** (`/proc/self/mountinfo` lists Windows drives: type `drvfs`, or `9p`
    whose options say `aname=drvfs`): each such mount point `D`, its ancestors, `D/Users`
    and every directory in `D/Users`. That is the Windows home and every other Windows
    profile, wherever `[automount] root` puts the drives (`/mnt/c`, or `/c` with `root
    = /`).

  Comparing identities rather than paths means a second path to the same directory is
  refused too: on macOS `M` is `/System/Volumes/Data`, so `/System/Volumes/Data`,
  `/System/Volumes` and `/System` are refused, and `/System/Volumes/Data/Users` has
  `/Users`' identity; a Docker bind of `/home` at `/data` has `/home`'s identity.

The **home directory** is `HOME` on Unix and `USERPROFILE` on Windows, read from the
environment so tests can redirect it; if unset, the OS's (`getpwuid_r`; Windows
`FOLDERID_Profile`); if neither, the home checks are skipped and the server says so on
stderr. If `M` can't be found (no `/proc`, an error), only that part is skipped, also
said on stderr. Not refused: anything else. In a devcontainer or Codespace, `H`
(`/home/vscode`) is on the container's root file system, so `M` is `/` and only `/` is
added; `/workspaces/<repo>`, a bind mount, is served. A disk mounted at `/Volumes/USB` is
served if asked (on Windows the same disk at `E:\` is a drive root and refused).
`/mnt/c/Users/alice/projects/p` under WSL is served. D6 (b) would refuse every mount
point, which breaks devcontainers; (c), the roadmap's literal list, misses
`/System/Volumes/Data` and the WSL drives. Draft 2's per-layout rules (a `Users` child,
`/mnt/<letter>`) are replaced: they missed `/System/Volumes`, `/mnt/c/Users/alice` and
drives mounted outside `/mnt`.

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
3. **Lexical containment (S5):** fold `.` and `..` in the joined path without touching the
   file system, and note whether the result is under the root's path (as given or as
   resolved, component by component). This decides only *which message* a failure
   gets, never whether a path is accepted (step 5 decides that), and never stands in
   for resolving: after a symlink, `link/..` is the parent of `link`'s *target*, not
   the directory holding `link`.
4. Resolve fully (`canonicalize`): symlinks anywhere, `..`. **If resolving fails**
   (missing, `EACCES`, a loop), the OS's reason is shown only for a path known to be
   inside:
   - lexically outside → `` `../x.vx` is outside the root `<root>` ``;
   - otherwise take the **unfolded** joined path, components as written (`..`
     included), and resolve its longest prefix the OS can resolve, one component at a
     time, following symlinks as the OS does (R3). If that prefix resolves outside the
     root (step 5) → `` `link/../x.vx` resolves outside the root `<root>` ``, whatever
     the folded spelling said; inside → §14.6's `path` error with the OS's reason
     (`cannot read …`), named as given. The failing lookup then happened in a directory
     inside the root, so its reason says nothing about the rest of the disk.

   So the answer about a path outside the root is the same whether it exists, is missing
   or is unreadable, through `..`, absolute paths and symlinks alike. (A lexically
   outside spelling of a missing file inside the root, `/private/tmp/r/x.vx` for root
   `/tmp/r`, is reported as outside; existing, it is served.)
5. **Containment by identity:** walk the resolved path's ancestors; one must have the
   root's identity. Spelling never decides the refusal (no `starts_with` on strings), so
   case, Unicode normalisation (APFS, NTFS), 8.3 short names and `\\?\` prefixes can't
   make a path inside look outside or the reverse. Failing, when the lexical check of
   step 3 passed (a symlink led out): `` `link.vx` resolves outside the root `<root>` ``
   — the link's target is never named (it may be the very thing the request is probing
   for).
6. Then §14.6 applies to the resolved path as to any file argument: `.vx`/`.md`/
   `.markdown`, a regular file, 50 MB, and for writes no symlink as the final component
   (a symlink inside the root to a file inside the root is read, never written through).
7. **After opening**, the opened handle's own path (`F_GETPATH` on macOS,
   `/proc/self/fd/<n>` on Linux, `GetFinalPathNameByHandleW` on Windows) is checked for
   containment again, so a directory swapped for a symlink between steps 4 and 7 is
   caught: what is read is a file inside the root. If that path is outside, the opened
   file is still accepted when its identity equals step 4's resolved file (N10: macOS's
   `F_GETPATH` may return *another* name of a hard-linked file, the one its name cache
   saw last, and a hard link is the file, §15.5); a swapped directory gives a different
   file, so the swap is still caught. Other Unix systems: the identity of the opened
   file must equal step 4's (as `files::load` already checks).
8. The report names the file **as given** (`"file": "pricing.vx"`), as the CLI does;
   absolute paths in messages are shown without Windows' `\\?\` prefix (§4.1).

**Amended in phase 3's review (B1, B2, S1; user-visible).** Steps 2–5 and 7 are replaced
by a walk from the root. Resolving with `canonicalize` looked at names outside the root
(`../x/../root/pricing.vx` answered differently whether `x` existed), and the check after
opening raced the resolution. Now:
- The root is opened, and its identity checked. Each name is then looked up in the
  directory held (`fstatat` without following, `openat` with `O_NOFOLLOW|O_DIRECTORY`;
  on Windows, directory handles without delete sharing, so they can't be renamed or
  removed while held).
- A `..` at the root is refused, `is outside`, even if the path comes back. So is an
  absolute path that doesn't start with the root's path as given or resolved (compared
  component by component, case aside on Windows). Nothing outside is ever looked up.
- A symlink is followed inside the root. A relative target continues from the link's
  directory; an absolute target must start with the root, else `resolves outside`.
- A name followed by another name, or by a trailing `/`, must be a directory ("Not a
  directory", as the CLI says). On Windows `..` is folded before the walk, as Win32
  does.
- The file is opened through the last directory held, never following a link, and must
  have the identity the walk saw, else `changed while vinex was reading it`. Step 7's
  check of the opened handle's own path stays as a second check.

What users see change: a path that leaves the root and comes back (`../root/x.vx`,
`/tmp/../tmp/root/x.vx`), an absolute path through another spelling of the root (other
letter case, an 8.3 name), and a link whose absolute target spells the root differently
are refused as outside, where step 4 served them.

Hard links can't be told apart from the file (SPEC §14.6: a hard link is the file). A hard
link inside the root to a file outside it must already exist, made by someone who could
write both; git doesn't store hard links. Accepted, documented in §15.5.

### 4.3 Writes

`vinex_set` with `write` and `vinex_calc` without `check` write through M1a's engine
(`files::save`): atomic replace, permissions/ACL/xattrs kept, in-place fallback, symlink
and read-only refusals, all checked before evaluating. MCP adds:

- **re-resolution just before saving**: steps 3–5 again, and the file must still be the
  one read (same identity); otherwise `path`, nothing written;
- **the result is built before writing**, so an output limit or a cancellation can stop
  the call while nothing has been written (§4.4–4.5);
- **concurrent modification (D7)**, for the CLI too: a write is refused when the file's
  bytes changed since vinex read them (another server, the person's editor):
  `` `pricing.vx` changed since vinex read it; nothing was written `` (`path`, exit 2),
  hint `run the command again`. The check re-reads the file (≤ 50 MB) just before
  writing. Without it, an agent's `calc` silently reverts an edit saved in an editor
  between its read and its write. It narrows the race, not closes it: an edit landing
  between that re-read and the rename (`ReplaceFileW`) is still lost, and SPEC says
  "checked just before writing", not more (N18).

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
| Items of a report list in a result (D15) | 1,000, then `<list>_omitted` | fixed | list |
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
table is refused with a hint rather than flooding the client. Report lists are capped at
1,000 items before the output limit applies (§3.3, D15), so a `calc` that changes every
row of a 100,000-row table writes them all and returns a result of about 50 KB (1,000
changes and `"changes_omitted": 99000`), well under 4M: the agent can nearly always run
the `calc` its instructions tell it to. Not always (R8): caps are per list, so 1,000
diagnostics each naming 1,000 places can still pass 4M, and such a `calc` writes nothing
(the result is built before writing); its `resource` hint says to run `vinex_check` and
fix the errors first, or restart with a higher `--max-output`. What `--max-output` still refuses is a value too
large to return, which the agent can narrow (one cell, a filtered expression).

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
  once saving starts it completes (it is atomic or in place, §14.6), and **no response
  is sent** (N4): 2026-07-28's stdio rule is that after a cancellation the server "MUST
  NOT send any further messages for it", and a 2025 client ignores a late response
  anyway. MCP's cancellation page also lets a receiver ignore a cancellation it can't
  honour; the two can't both be followed, and SPEC §15.6 says which vinex does: a
  cancelled call either wrote nothing or wrote exactly what it was asked, and the client
  is not told which. The agent re-reads the file (`vinex_check`) to know.
- **End of input (S4):** the client has sent everything it will send; the calls already
  received are answered. The server stops reading, lets the queue run for **at most one
  `--timeout` in total** (30 s by default) from the end of input, then cancels what is
  left (a write in progress completes), drops the rest without responses, and exits 0.
  So `printf '<initialize>\n<tools/call>\n' | vinex mcp --root .` prints both responses.
  The exit never waits on a worker blocked outside `files::save` (a read of a dataless
  iCloud file being downloaded, a stalled network share): after the bound, the process
  exits and the OS ends the thread. `--timeout` and cancellation are checked between
  evaluation steps, so neither interrupts a blocking read; SPEC §15.6 says so. With npm
  this matters: when a client kills `npx`, the vinex child lives on until its stdin
  closes (§13 Q1); it then goes within the bound. A consequence, stated in SPEC §15.6
  (R9): end of input doesn't tell a client that closed stdin from one that died, so a
  call received before it, a `vinex_set` with `write: true` included, may write after
  the client is gone; the first response that fails with `EPIPE` stops the rest.
- **stdout closed (N7):** a write to stdout that fails (`EPIPE`, the client went away
  without closing stdin) ends the server quietly with exit 0: the running call is
  cancelled (a write in progress completes), the queue dropped, nothing more is written:
  nobody can read the answers. Writes go through `write_all` with the
  error handled, never `println!` (which panics on `EPIPE`); `SIGPIPE` is already
  ignored by Rust's runtime.
- **Panics:** none on user input is the rule (policies.md); as a backstop the worker
  catches a panic and answers `internal` ("internal error: …; nothing was written (please
  report this)"), then serves the next call.

### 4.6 Threat model, mechanism, test

| Roadmap §7 for MCP | Mechanism | Test (§11) |
|---|---|---|
| `--root` required; not `/`, drive root, home, a directory holding it by path or by mount, WSL's Windows profiles (D6) | §4.1 | cases 1–3 |
| No read outside the root (`..`, absolute, symlink, Windows forms, case); no existence oracle | §4.2 | cases 10–13, fuzz |
| Never print a refused file's contents | §14.6 as today; refusal messages name only the request's spelling | case 12, fuzz sentinel |
| Writes only by `vinex_set`+`write`, `vinex_calc`; atomic; no symlink; never from a notification | §4.3, §2.2, annotations | cases 9, 14, 15, 22, fuzz |
| DoS: steps, time, memory, output, request size, queue | §4.4, D15 | cases 16–19 |
| Cancellation writes nothing, or exactly what was asked if saving had started | §4.5 | case 20 |
| Malformed or hostile JSON-RPC | §2.2–2.3 | cases 21–24, fuzz |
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
5. README: every `@vinexhq/vinex@<version>` equals `CARGO_PKG_VERSION`, and every MCP config block
   contains `--root` (case 27). Claude Code's `.mcp.json` block has `--root .`, and its
   `claude mcp add` line runs the same command (§18, 2026-12-17).

The instructions are written by hand (they read better than generated prose); tests 3–4
keep them complete.

## 6. Fuzz target `mcp`

`fuzz/fuzz_targets/mcp.rs` drives `vinex::mcp::Server::handle_line(&mut self, &[u8]) ->
Vec<String>`, the synchronous core the stdio loop wraps (calls run inline; no threads).

- **Input:** bytes split at `\n`, each a line, through one `Server` per input. **At most
  16 `tools/call` lines per input** are run; later ones are answered `-32603` as if the
  queue were full (S16). With 200 ms and 10⁵ steps per call, one input runs at most
  about 3 s of calls, under CI's `-timeout=10` even in a sanitizer build. (Phase 5: 10⁶
  steps let a call pass its 200 ms by a built-in's work on a 10,000,000-character text;
  16 such calls took 8.6 s in the sanitizer build, 2.6 s at 10⁵.) A
  dictionary `fuzz/mcp.dict` (methods, tool names, argument keys, `_meta` keys, versions,
  `../`, `link-out.vx`) and seeds committed in `fuzz/seeds/mcp/` (phase 5: `fuzz/corpus/`
  is ignored by git and cached in CI, so CI passes `fuzz/seeds/<target>` as a second
  corpus).
- **World:** built once per process in a temporary directory: `root/` with `a.vx` (the
  pricing example), `b.md` (a shared block), `sub/c.vx`, `link-in.vx → a.vx`, and on Unix
  `link-out.vx → ../outside.vx`; `outside.vx` beside the root holds the marker
  `SENTINEL_6b1f`. After each input, every file under `root/` is compared **by content**
  with its original and restored if it differs (N15: a same-length `calc` edit within the
  mtime granularity would escape a length-or-mtime check), and anything new under
  `root/` is removed, so every input starts from the same world. Server limits: 10⁵
  steps, 256 MiB, 200 ms, 64K output.
- **Asserts:**
  1. no panic, no hang (CI's `-timeout=10`);
  2. per line (§2.2): a request with a readable, valid `id` gets exactly one response
     with that `id`; a notification none; a client's response none; a line whose `id`
     can't be read or is invalid one error response **without an `id` member** (none
     once the `Server` is initialized at `2025-06-18`); no response ever has `"id":
     null`;
  2a. **a notification changes no file**: after a line without `id`, `tools/call`
     included, every file under `root/` is byte-identical to before it;
  3. every response is one line, valid UTF-8, without raw control characters, parses as
     JSON with `"jsonrpc": "2.0"` and exactly one of `result`/`error`; a result to a
     request with 2026-07-28 `_meta` has `resultType`, and one served by a 2025 revision
     hasn't (the era table of §2.2);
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
| `src/mcp.rs` (new) | JSON-RPC reading (a `serde_json` visitor that refuses repeated keys, keeps key order and counts nesting itself, 128, N22), the era table (§2.2), dispatch, `Server` (sync) and `serve_stdio` (reader and worker threads, end of input, `EPIPE`) |
| `src/tools.rs` (new) | §5's table, argument checking (§3.4), mapping to commands, the report-list caps (D15) |
| `src/root.rs` (new) | §4.1–4.2: root checks (D6: the refused set from home, its mount point and WSL's drives), home lookup, request paths, lexical then identity containment, the after-open check, Windows display without `\\?\` |
| `src/limits.rs` | `Exceeded::Cancelled` and the cancel flag; per-call reset |
| `src/files.rs` | `load_as(path, display)`; the changed-since-read check in `save` |
| `src/main.rs` | clap and dispatch only; `mcp`, `agent-instructions` |
| `schema/v1.json` | `agent-instructions` envelope (`instructions`); the optional `<list>_omitted` members (D15); additive under schema 1 |

No new crate (D2). `GetFinalPathNameByHandleW` and `GetFileInformationByHandleEx`
(`FileIdInfo`) are in `windows-sys`'s `Win32_Storage_FileSystem`, already enabled.

**Performance (policies.md, N × M):** no new code walks a value's collection; the server
walks request JSON (≤ 1 MiB) and output (≤ `--max-output`), both bounded. Each call loads
and evaluates its file afresh, like a CLI run without process start (no cache across
calls: non-goal). Timed shapes, phase acceptance: 1,000 sequential `vinex_eval` `"1 + 1"`
calls in under 2 s (debug); 100 `vinex_get` calls on the 100,000-row `prev()` model each
within its CLI time + 10%; `vinex_calc` on a 100,000-row table whose computed column all
changed (D15's shape: one list of 100,000 changes, capped once per call): it writes, the
result is under 64 KB with `"changes_omitted": 99000`, within the CLI `calc`'s time
+ 10%. *(Deviation, phase 4: the response line is 85.9 KB, not under 64 KB: the 1,000
entries appear twice, escaped in `content`'s text and in `structuredContent`. The cap
stays 1,000; case 17a bounds the line at 128 KB.)*

## 8. npm

### 8.1 Layout (D8, from the POC)

- `vinex`: `bin/vinex.js` and `package.json` with `"bin": {"vinex": "bin/vinex.js"}`,
  `"engines": {"node": ">=18"}`, and **exact** `optionalDependencies` on the six platform
  packages. The launcher maps `process.platform`-`process.arch` to the package, checks its
  version equals its own, `spawnSync`s the binary with `stdio: "inherit"`, passes the
  exit code through and re-raises a signal. When the platform package is missing it
  prints §1.5's two lines (exit 2). 1,002 bytes packed (POC; the hint adds about 150).
- **All seven** carry `"license": "MIT OR Apache-2.0"`, `"homepage":
  "https://github.com/vinexhq/vinex"` and `"repository": {"type": "git", "url":
  "git+https://github.com/vinexhq/vinex.git"}` (S10): npm's provenance check compares
  `repository.url` with the publishing repository and refuses a publish without it
  (`E422 … "repository.url" is ""`), which would first show at H6, after GitHub and
  crates.io have the release. `tests/scripts.rs` asserts the three fields on
  `npm-packages.sh`'s output for every package.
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
release's archives and checks them with `gh attestation verify` first, for phase 2's
`npm-pack-alpha1`) and
`npm pack`s the seven packages; the tarballs become
**release assets** (D10), attested with the other files, and `scripts/verify-assets.sh`
learns them. A new job, `npm-check` (×6 runners, the M4 install-check runners), on every
pull request, push to `main` and release run: starts Verdaccio (pinned, no uplinks, on
127.0.0.1), publishes the run's seven tarballs with `scripts/npm-publish.sh`, then with a
scratch npm cache and `HOME`:

- `npx -y @vinexhq/vinex@<version> --version` → `vinex <version>`; `eval "1 + 1"` → `2`, stdout
  exactly `2\n`;
- `scripts/mcp-smoke.py` (stdlib Python) runs `npx -y @vinexhq/vinex@<version> mcp --root <scratch>`,
  sends `initialize`, waits for its response, then `tools/list` and waits, then a
  `vinex_eval` call and waits, and only then closes stdin (S4: no race with end of
  input); expects `vinex_eval` among the tools (not a count: phase 2 has one tool, phase
  4 six), `isError: false`, exit 0 within 5 s of closing;
- `npm install -g --prefix <scratch> --ignore-scripts @vinexhq/vinex@<version>` → works;
- `npm install --omit=optional` → the launcher's two lines of §1.5 exactly, exit 2.

Each of the five is its own step, so each can be made red on its own (S17, §12).
Verdaccio is pinned whole: `packaging/verdaccio/package.json` and its committed
`package-lock.json`, installed with `npm ci --ignore-scripts` (N14), not `npx -y
verdaccio@<v>`, whose transitive dependencies would float on every run.

**alpha.1's tarballs: built once, checked, published as is (S11, R1, R2).** Phase 2 adds
two jobs to the workflow that runs `npm-check`, for as long as H2 hasn't happened:

- `npm-pack-alpha1` (one Linux runner) runs `npm-packages.sh --release v0.1.0-alpha.1
  out/` (downloads the published archives, `gh attestation verify`s them, builds the
  seven tarballs with the branch's launcher) and uploads `out/` as the run artifact
  `npm-v0.1.0-alpha.1`: the seven `.tgz` and `integrities.txt` (`<tarball>
  <sha512-integrity>` lines, also printed in the log), kept 90 days. The tarballs are
  built **once**; nothing assumes two `npm pack` runs on different machines (zlib
  versions, Windows mode bits) give the same bytes.
- `npm-check-alpha1` (×6) downloads that artifact and runs the four steps alpha.1 can
  pass: `--version`, `eval`, `install -g` and `--omit=optional` (the launcher, and so
  its hint, is the branch's). The smoke step is left out because alpha.1 has no `mcp`
  command (D9); the branch's own tarballs run it in `npm-check`.

The Handover records the run's URL, and `integrities.txt` is committed as
`packaging/npm/alpha1-integrities.txt` (phase 2 review S3). At H2 the human downloads
that artifact (`gh run download <run> -n npm-v0.1.0-alpha.1 -D out/`), checks
`out/integrities.txt` equals the committed `packaging/npm/alpha1-integrities.txt`, and
publishes `out/` with `npm-publish.sh --expect packaging/npm/alpha1-integrities.txt`,
which refuses any tarball whose integrity differs: the first real npm publish is the very
files CI ran, and nothing is rebuilt on the human's machine. If the artifact has expired,
the human re-runs the job (agents never dispatch), `npm-check-alpha1` runs on the new
tarballs first, and the new integrities replace the committed file in a new commit. After
H2, phase 6's last commit removes both jobs (kept if H2 hasn't happened yet, noted in the
PR).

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
2. Wait until all six are fetchable with the expected integrity (by default 60 tries
   10 s apart, for registry propagation; `NPM_PUBLISH_TRIES` and
   `NPM_PUBLISH_INTERVAL_S` override them, so the stub tests run the give-up path in
   well under a second, N21). Giving up exits non-zero before step 3.
3. Only then `@vinexhq/vinex`, the same way.

`--expect <file>` (H2's mode) takes `<tarball> <sha512-integrity>` lines and checks every
local tarball against them before step 1; a tarball not listed, or listed with another
integrity, fails the run before anything is published.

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
its attestation, runs `npm-publish.sh`. Then `verify-npm` (×6 clean runners) runs
`scripts/verify-npm.sh <version>`: `npx -y @vinexhq/vinex@<version> --version` in a scratch
cache, and `npm audit signatures` in a scratch project ("verified registry signatures"
and provenance attestations for all seven). Its logic is tested offline against a stub
`npm`/`npx` (`tests/scripts.rs`: a wrong version, a missing attestation, a failing
`npx` each exit non-zero; S17, design-and-planning.md's rule for jobs that run only at a
human gate); the workflow step only calls it.

npm facts that shape this (npm docs, read 2026-12-12): trusted publishing "requires npm
CLI version 11.5.1 or later"; the trust is configured per package and "the package you're
configuring must already exist on the npm registry", so **each of the seven packages'
first version is published by hand** (D9); with trusted publishing, provenance is
automatic and needs a public repository and package; a publisher can be bound to a
workflow file and an environment; legacy tokens are gone and publishing with a
bypass-2FA token "will be removed in January 2027" — no token is stored anywhere.
Creating the trust (npm-trust's page): `npm trust` needs npm ≥ 11.15.0 (CLI) and at
least one permission flag, `--allow-publish` or `--allow-stage-publish` ("At least one
of these flags is required"; `--allow-publish` defaults to `false`); the account needs
2FA on, and no granular token with bypass-2FA may be used for it (H2).

Recovery: a wrong `vinex` version is deprecated (`npm deprecate @vinexhq/vinex@<v> "…"`), and the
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
  `brew audit --strict vinexhq-check/tap/vinex`. A further step (S14) checks that this
  formula and the run's `vinex.rb` (generated with the GitHub URLs) are **the same text
  once the base URL is substituted**: the only thing `<base-url>` changes is the prefix
  of the four `url` lines, so a URL-template or `version` difference between the two
  modes fails here, not in the tap. Script logic is tested offline (`tests/scripts.rs`: a
  fixture `sha256.sum` → the expected formula, both modes).
- **Publishing (D12):** the tap's `update.yml`, dispatched by the human with a version,
  downloads `vinex.rb` from that published release, verifies its attestation
  (`--signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref
  refs/heads/main`) and that its four `sha256` lines equal the release's `sha256.sum`,
  then **installs and tests that same file** in a local tap (`brew install`, `brew test`,
  `brew audit --strict`) on macOS and Linux runners, from the public release's URLs
  (S14: the bytes users will install, checked before anyone can install them). Only a
  last job that `needs` both test jobs commits `Formula/vinex.rb`, with the tap's own
  `GITHUB_TOKEN`. No credential crosses repositories. Testing lives inside `update.yml`
  because a push made with `GITHUB_TOKEN` starts no workflow (GitHub's rule, S15): a
  `test.yml` triggered by that push would never run. `test.yml` stays, for the human's
  pushes and pull requests to the tap. The fetch, verify, test and commit logic is
  `packaging/homebrew-tap/update.sh`, tested offline with stub `gh`, `brew` and `git`
  (`tests/scripts.rs`: a failing `brew test` → no commit; a `sha256` that differs from
  `sha256.sum` → no commit).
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
start, exit 2, without `--root` (`error[usage]`), and with a root
(`error[path]`, with a hint) that:

- doesn't exist or isn't a directory;
- is a filesystem, drive or share root (`/`, `C:\`, `\\server\share\`);
- is the user's home directory (`HOME`; on Windows `USERPROFILE`) or holds it
  (`/Users`, `/home`, `C:\Users`);
- is the mount point of the file system holding the home directory, or holds
  it (macOS: `/System/Volumes/Data`, `/System/Volumes`, `/System`);
- under WSL, is a mounted Windows drive, holds one, or is its `Users`
  directory or a directory in it (`/mnt/c`, `/mnt/c/Users`,
  `/mnt/c/Users/alice`, wherever the drives are mounted).

Directories are compared by identity, not by spelling, so another path to a
refused directory is refused too. Everything else is served, other mount
points included (a devcontainer's `/workspaces/<repo>`,
`/mnt/c/Users/alice/projects/p`).

```console
$ vinex mcp
error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write
  hint: vinex mcp --root /path/to/project
```

A refusal is always text on stderr, with `--json` too: stdout carries only
protocol messages. `--markdown` is a usage error. Once started, the server
writes one line to stderr, `vinex mcp: serving <root> (vinex <version>)`.
Windows paths are shown without the `\\?\` prefix.

When stdin closes, the server answers the calls it has received, for at
most one `--timeout` in total, then cancels what is left and exits 0
([§15.6](#156-calls-cancellation-and-limits)):

```console
$ printf '%s\n' '<initialize request>' '<tools/call request>' | vinex mcp --root .
```

prints both responses. When stdout is closed, it exits 0 at its next
response, which can't be written.

### 15.2 Protocol

- **Transport:** stdio. One message per line: UTF-8 JSON ending in `\n` (a
  `\r` before it is ignored, blank lines are skipped). Messages vinex writes
  never contain a raw line break or control character. A last line without
  `\n` is read. A line longer than 1 MiB is not read; it gets an `Invalid
  Request` error without `id`.
- **Revisions:** `2026-07-28`, served per request: a request whose `_meta`
  has `io.modelcontextprotocol/protocolVersion` is served by that revision,
  whatever came before it. For clients that start with `initialize`,
  `2025-11-25` and `2025-06-18`: the server answers with the version asked
  for if it is one of these, else `2025-11-25`, and serves the requests
  without that `_meta` by it. Results under `2026-07-28` carry
  `"resultType": "complete"` and `{"name": "vinex", "version": <version>}`
  as `io.modelcontextprotocol/serverInfo` in `_meta`. vinex sends no
  requests and no notifications of its own.

Which revision serves a request, first matching row (*modern `_meta`*: `_meta`
has `io.modelcontextprotocol/protocolVersion`):

| Request | Served |
|---------|--------|
| modern `_meta` whose version isn't a text, or without an object `io.modelcontextprotocol/clientCapabilities` | `-32602` |
| modern `_meta` naming a revision other than `2026-07-28` | `-32022` |
| modern `_meta` `2026-07-28`: `initialize` or `ping` | `-32601` |
| modern `_meta` `2026-07-28`: any other method | by `2026-07-28` |
| `initialize` | negotiates the revision, as above |
| `ping` | `{}` |
| `server/discover` | `-32602` |
| `tools/list`, `tools/call`, after `initialize` | by the negotiated revision |
| `tools/list`, `tools/call`, before any `initialize` | `-32602` |

| Method | Revisions | Result |
|--------|-----------|--------|
| `server/discover` | 2026-07-28 | `supportedVersions` `["2026-07-28"]`, `capabilities` `{"tools": {}}`, `instructions` ([§15.7](#157-agent-instructions)), `ttlMs` `3600000`, `cacheScope` `"public"` |
| `initialize` | 2025-11-25, 2025-06-18 | `protocolVersion`, `capabilities` `{"tools": {"listChanged": false}}`, `serverInfo` `{"name": "vinex", "version": <version>}`, `instructions` |
| `notifications/initialized` | 2025 | none |
| `ping` | 2025 | `{}` |
| `tools/list` | all | the six tools of [§15.3](#153-tools), in its order, in one page; under 2026-07-28 also `ttlMs` `3600000`, `cacheScope` `"public"` |
| `tools/call` | all | [§15.4](#154-results) |
| `notifications/cancelled` | all | none ([§15.6](#156-calls-cancellation-and-limits)) |

A message without an `id` is a notification. Only the two above have an
effect; any other, `tools/call` included, is ignored: never run, never
answered. A message without `method` that has `result` or `error` (a
response) is ignored, and so is a `tools/call` whose `id` is that of a call
still waiting or running. Ids are a text or an integer and are compared with
their type: `"1"` is not `1`. **Protocol errors** are JSON-RPC errors; a
notification never gets a response. When the request's `id` can't be read
or isn't a text or an integer, the error has no `id`; in a session that
negotiated `2025-06-18`, whose errors must have one, such a line gets no
response. Everything about a call's content, including arguments that don't
match a tool's schema, is a tool result ([§15.4](#154-results)).

| Code | When |
|------|------|
| `-32700` | A line that isn't JSON: not UTF-8, malformed, a text with a lone surrogate (`"\ud800"`), or nested deeper than 128; or a line holding, anywhere, a number beyond binary64's range (`1e400`). No `id`. |
| `-32600` | Not a JSON object (batches aren't supported), `jsonrpc` not `"2.0"`, `method` not a text, an `id` that is neither a text nor an integer, a key repeated in any object, or a line over 1 MiB. |
| `-32601` | A method not in the table above, or not in the request's revision. |
| `-32602` | `params` not an object; `tools/call` without a text `name`, with a name that isn't a vinex tool, or with `arguments` that aren't an object (absent means `{}`); the revision rows above. |
| `-32022` | Modern `_meta` names a revision other than `2026-07-28`; `data` is `{"supported": ["2026-07-28"], "requested": …}`: the earlier revisions have no per-request version and are reached through `initialize`. |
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
`readOnlyHint: true`; `vinex_set` and `vinex_calc` are `destructiveHint:
true` (they replace text: `calc` rewrites and removes `# =>` results and
computed cells) and `idempotentHint: true`; every tool is `openWorldHint:
false`. Each tool's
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
  arguments, apart from long lists (below); only hints that tell a CLI user what to type tell an MCP client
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
- A report list longer than 1,000 items (`changes`, `errors`, `warnings`, a
  diagnostic's `names`) keeps its first 1,000, and the object holding it
  gets `<list>_omitted`, the number left out, only when that is above 0.
  What a call asks for is never cut (values, `vinex_inputs`' `inputs`,
  `vinex_check`'s `overrides`): one too large for `--max-output` is
  `error[resource]`.

### 15.5 Files

- `file` is a path under the root, relative to it or absolute. Refused with
  `error[path]`: `-` (stdin carries the protocol); on Windows, UNC and device
  paths (`\\server\…`, `\\.\…`, `\\?\…`), `C:x.vx`, `\x.vx`, and any other
  `:`.
- The path is resolved fully, through symlinks and `..`, and the file it
  resolves to must be inside the root, compared by identity (device and file
  number), not by spelling: `` `../x.vx` is outside the root `…` ``;
  `` `link.vx` resolves outside the root `…` `` (a link's target is not
  named). A path outside the root gets that answer whether it exists or not,
  and whether it can be read or not: only a path inside the root is
  reported as missing or unreadable. The file is checked again once
  opened. Then [§14.6](#146-limits-and-safety) applies as to a file
  argument.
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
  cancelled call. It writes nothing, unless it had started writing: then the
  write completes, still without a response, so a client that cancelled a
  writing call reads the file to know whether it was written.
- `--timeout` and cancellation act between evaluation steps: a call blocked
  reading a file (a network share, a cloud file being downloaded) isn't
  interrupted.
- When stdin closes, the calls received are answered for at most one
  `--timeout` in total; then the server cancels the rest and exits 0, without
  waiting for a call blocked reading a file. A call received before stdin
  closed may therefore write after the client is gone; when stdout is
  closed, nothing more runs.

### 15.7 Agent instructions

`vinex agent-instructions` prints this snippet for `CLAUDE.md`, `AGENTS.md`,
system prompts and skill files (with `--json`, as `instructions`). It is also
the server's `instructions`.

```markdown
(§1.4's snippet, verbatim, from "## Calculations" to "the hint holds corrected code.")
```

### 15.8 Client configuration

Every configuration pins a version and names the root
(`npx -y @vinexhq/vinex@<version> mcp --root <dir>`). Applications started from a
desktop (Claude Desktop, Cursor, VS Code) don't inherit the shell's `PATH`:
give the vinex binary, and the root, as absolute paths, in the
application's user-level configuration (an absolute path from one machine
doesn't belong in a file committed to a project). The README lists
configurations for Claude Code, Claude Desktop, Cursor and VS Code.
````

The old table's `vinex_explain`, `vinex_query`, `vinex_add_row`, `vinex_delete_row` and
`vinex_import` go: M6, M9 and 0.2 add tools with their commands.

### 10.2 Other sections

- **§14 intro:** "Every command accepts `--json`" gains "(`vinex mcp` accepts it and
  ignores it: its refusals are always text on stderr, [§15.1](#151-starting-the-server))".
- **§14.1 table:** the `vinex mcp` row becomes `vinex mcp --root <dir> [--max-output
  SIZE]` | "Serve the commands as MCP tools on stdio ([§15](#15-mcp-server-and-agent-integration))";
  new row `vinex agent-instructions` | "Print the instructions for agents
  ([§15.7](#157-agent-instructions))".
- **§14.3:** the envelope table gains `instructions` | `agent-instructions` | the text;
  "`$defs` hold the envelope of each command" lists `agent-instructions`.
- **§14.6, first bullet (N13):** "the current directory when reading from stdin (`-`), or
  `--root` when given. The MCP server takes `--root` and refuses paths outside it"
  becomes "or the current directory when reading from stdin (`-`). For `vinex mcp`, the
  project root is its `--root`, and paths outside it are refused
  ([§15.5](#155-files))". The CLI has no `--root` (`src/main.rs`), so the old wording
  named a flag that doesn't exist.
- **§14.6, resource table (N13):** the time row becomes "Wall-clock time, for the whole
  command (for `vinex mcp`, per call) | none (`vinex mcp`: `30s`) | `--timeout
  DURATION` …"; the steps row's "per file" gains "(per call for `vinex mcp`)"; a new
  row "Size of an MCP result's JSON | `4M` | `--max-output SIZE` (`vinex mcp` only)".
- **§14.6, Writing**, after "a file swapped for a symlink or another file while vinex works
  is refused and not written": "So is a file whose content changed since vinex read it,
  checked just before writing (another program saved it): `` `model.vx` changed since
  vinex read it; nothing was written ``, exit 2. An edit saved in the instant between
  that check and the write is still lost." (D7, N18)
- **§12.1 request-level table:** `usage` gains "an MCP tool's arguments that don't match
  its schema ([§15.4](#154-results))"; `path` gains "outside the MCP root, or a root
  `vinex mcp` refuses ([§15.1](#151-starting-the-server), [§15.5](#155-files)), or a file
  changed since it was read"; `resource` gains "or the size of an MCP result
  (`--max-output`)".
- **§14.3:** the optional `<list>_omitted` members of MCP results (D15) are listed next to
  `cause_omitted`, as appearing only in `vinex mcp` results, and only when above 0.
- **§14.4, exit 1 row (R5):** "all of them in JSON `errors`, each with its `names`"
  gains "(in `vinex mcp` results, at most 1,000 errors and 1,000 `names` each, with
  `errors_omitted` and `names_omitted` counting the rest,
  [§15.4](#154-results))".
- Nothing else: file semantics, display, exit codes and existing JSON shapes don't change.

## 11. E2E acceptance test

`tests/mcp.rs`, through the binary. `tests/common/mod.rs` gains `Mcp` (the one place that
runs the binary stays `common`, as `tests/contract.rs` checks): spawns `vinex mcp` with
piped stdin, stdout and stderr in a scratch directory, a reader thread per stream feeding
a channel; `call(request) -> Json` waits up to 10 s (or a given time) for the response
with that `id`; `send_raw(bytes)`; `notify(json)`; `silent_for(ms)` asserts no line
arrives; `close() -> Out` closes stdin and waits up to 5 s for the exit. Every line the
server writes is validated against MCP's published JSON schema for the revision that
served it (`tests/mcp/schema-2025-06-18.json`, `schema-2025-11-25.json`,
`schema-2026-07-28.json`, vendored from `modelcontextprotocol/modelcontextprotocol`, test
data, not shipped, licence recorded; N3), an error without `id` against
`JSONRPCErrorResponse` of 2025-11-25 and 2026-07-28, and every `structuredContent`
against the closed `schema/v1.json` overlay, as CLI JSON already is. Each test gets a
scratch root holding a copy of `examples/pricing.vx` as `pricing.vx` (the roadmap's
`tests/fixtures/pricing.vx` is this file; §17) and `outside.vx` beside the root, and a
scratch `HOME`/`USERPROFILE` (tdd.md: tests never touch the developer's machine).

`PENDING` lists cases not yet delivered; the test asserts each still fails and fails when
one passes (design-and-planning.md). The **P** column is the phase that takes a case out
of `PENDING` (S9): phase 1 delivers 1–4b, 5a, 6a, 7, 7a, 8, 21–23; phase 3 10–13, 16, 17,
23a; phase 4 5b, 6b, 9, 14, 15, 17a, 18–20c, 23b, 24–26; phase 5 5c, 6c, 27, and
`PENDING` is empty at the end of phase 5.

| # | P | Input | Expected |
|---|---|---|---|
| 1 | 1 | `vinex mcp`, cwd `/` (roadmap) | exit 2; stderr exactly the §1.1 two lines; stdout empty |
| 2 | 1 | `--root /`; with `HOME` (Windows: `USERPROFILE`) set to `<scratch>/home/alice`: `--root <scratch>/home/alice`, `--root <scratch>/home`; Unix: `--root <scratch>/alias` where `<scratch>/alias` is a symlink to `<scratch>/home` (another path to a refused directory); `--root <scratch>/nosuch`; Windows: `--root C:\`. Served: `--root <scratch>/workspaces/repo` (a devcontainer's shape). Unit tests of `root::refused_set` with an injected home, mount table and `statfs` result (R4): macOS (`M` = `/System/Volumes/Data`) → `/System/Volumes/Data`, `/System/Volumes`, `/System` refused, `/System/Volumes/Data/Users/alice/p` served; Linux devcontainer (`M` = `/`, `/workspaces/repo` a bind mount) → `/workspaces/repo` served; WSL with `C:` as `9p` `aname=drvfs` at `/mnt/c` → `/mnt`, `/mnt/c`, `/mnt/c/Users`, `/mnt/c/Users/alice` refused, `/mnt/c/Users/alice/p` served; the same at `/c` (`[automount] root = /`) → `/c/Users/alice` refused | exit 2, `error[path]`, the §1.1 messages; the served one prints its `serving` line |
| 3 | 1 | `vinex mcp --json`; `vinex mcp --json --root /` | exit 2; **stdout empty**; stderr the text refusals of §1.1 (N6) |
| 4 | 1 | `--root <scratch>/root`, then close stdin | stderr `vinex mcp: serving <root> (vinex <version>)`; exit 0 within 5 s |
| 4a | 1 | one write of `initialize`, a `vinex_eval` `{"expr":"1 + 1"}` call, then stdin closed at once (S4) | both responses, in order, the call's `display` `2`; exit 0 |
| 4b | 1 | the client closes its end of the server's stdout, then sends `ping` (N7) | exit 0 within 5 s; stderr only the `serving` line (no panic) |
| 5a | 1 | §1.2's `initialize`, `notifications/initialized`, `tools/list` (roadmap) | the `initialize` result exactly; no response to the notification; `vinex_eval` listed with §3.2's schema and §3.1's annotations |
| 5b | 4 | the same | **exactly six tools**, names in §3.1's order, annotations as §3.1 (`vinex_calc` `destructiveHint: true`) |
| 5c | 5 | the same | `instructions` equal `vinex agent-instructions`' stdout; each `inputSchema` equal to SPEC §15.3's block |
| 6a | 1 | §1.2's `server/discover`; `tools/list` and a `vinex_eval` call with `2026-07-28` `_meta` | exactly §1.2's results: `ttlMs` `3600000`, `cacheScope` `"public"` on both, `resultType` and `_meta.serverInfo` on all three (B2, N2) |
| 6b | 4 | 2026 `tools/list` | the six tools |
| 6c | 5 | `server/discover` | `instructions` equal `vinex agent-instructions`' stdout |
| 7 | 1 | `initialize` asking `2024-11-05`; `2025-03-26`; `2025-06-18` | `protocolVersion` `2025-11-25`; `2025-11-25`; `2025-06-18` |
| 7a | 1 | §2.2's era table, one request per row (S1): `tools/call` without `_meta` before `initialize`; after `initialize` at 2025-11-25, a `vinex_eval` call with 2026 `_meta`, then one without; `ping` with 2026 `_meta`; `ping` before `initialize`; `_meta` version `20260728` (a number); `server/discover` without `_meta`; `initialize` with 2026 `_meta` | `-32602`; a result with `resultType`, then one without; `-32601`; `{}`; `-32602`; `-32602`; `-32601` |
| 8 | 1 | `vinex_eval` `{"expr": "29 USD + 7%"}` (roadmap) | `isError: true`; `structuredContent` byte-equal to §1.2's (code `unit-mismatch`, hint `to increase by 7%, write  29 USD * (1 + 7%)`); `content[0].text` parses to it |
| 9 | 4 | `vinex_set` `{"file": "pricing.vx", "assignments": {"churn": "3%/month"}, "get": ["ltv"]}` (roadmap) | `isError: false`; `values.ltv.value.display` `966.67 USD`, `values.ltv.was.display` `725 USD`, `written: false`; `pricing.vx` byte-identical |
| 10 | 3 | `vinex_get` with `file` `../outside.vx` (roadmap); `<scratch>/outside.vx` absolute; `../missing.vx` and `<scratch>/missing.vx` (S5); Unix: `../locked.vx`, mode 000 | each `isError: true`, code `path`, message `` `<file as given>` is outside the root `<root>` ``, the same form whether the file exists, is missing or is unreadable; `outside.vx`'s marker in no output |
| 11 | 3 | `vinex_get` on `in/link.vx` → `../../outside.vx` (Unix), on `dirlink/x.vx` and on `dirlink/missing.vx` with `dirlink` → `<scratch>`; with `outdir` → `<scratch>/away` (a directory beside the root): `outdir/../outside.vx` (exists) and `outdir/../missing.vx` (doesn't) (R3) | `path`, `` `in/link.vx` resolves outside the root `<root>` `` (likewise the others, the missing ones included: the two `outdir/..` requests get the same message form); the target not named |
| 12 | 3 | `vinex_get` on `sub/../pricing.vx` and on `PRICING.VX` (macOS, Windows); a hard link `in/hard.vx` to `pricing.vx` read after `cat` of the original (N10, macOS) | values as for `pricing.vx`; `file` as given |
| 13 | 3 | `vinex_get` `file` `-`; on Windows `\\localhost\c$\x.vx`, `C:x.vx`, `pricing.vx:s.vx`, and a missing file by its absolute path; a `file` with U+202E | `path`; on Windows no message holds `\\?\` (N8); the U+202E shown as `\u{202e}` in `message`, exact in `file` |
| 14 | 4 | `vinex_calc` `{"file": "pricing.vx"}` after `vinex_set` with `write: true` | `set`: `written: true`; `calc`: `files[0].changes` the annotations; a second `calc`: `changes` `[]`; `vinex_check` → `ok: true` |
| 15 | 4 | `vinex_calc` `check: true` on a stale file; `vinex_calc` on `in/link-in.vx` → `pricing.vx` | `isError: false`, `changes` non-empty, file unchanged; then `path` "refusing to write through the symlink" |
| 16 | 3 | `--max-steps 100`, `vinex_eval` `{"expr": "SUM([1, 2, …, 300])"}` | `isError: true`, `resource`, message ends `restart vinex mcp with a higher --max-steps` |
| 17 | 3 | `--max-output 1K`, `vinex_get` `big` (a table) | `resource`, the output message of §4.4 |
| 17a | 4 | a generated 100,000-row table with a computed column, `vinex_set` `write: true` of its input, then `vinex_calc` (S7, D15) | `isError: false`; `files[0].changes` 1,000 items, `changes_omitted` `99000`; the response under 64 KB; then CLI `vinex calc --check` exits 0 (every row was written) |
| 18 | 4 | `--timeout 200ms`, `vinex_calc` on a generated 200,000-row `prev()` model | `resource` within 2 s; file unchanged |
| 19 | 4 | server `--timeout 60s`; 20 `vinex_calc` calls on a 50,000-row model in one write (N16) | 3 or 4 `-32603` at once (4 if the worker hadn't taken call 1 off the queue when call 20 arrived); every other call answered, in arrival order; the helper waits up to 120 s |
| 20 | 4 | server `--timeout 60s`: `vinex_calc` on the 200,000-row model, `notifications/cancelled` for it after 100 ms; then `ping` | no response for the call within 5 s; `ping` answered; file unchanged |
| 20b | 4 | server `--timeout 3s`: `vinex_calc` on the 200,000-row model, then close stdin (S4) | exit 0 within 6 s; at most one response (`resource`); file byte-identical or fully rewritten (`calc --check` exit 0), never partial |
| 20c | 4 | `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=500` (case 25's hook): `vinex_calc` on a stale `pricing.vx`, `notifications/cancelled` during the pause (N4) | no response for the call; the file written (`calc --check` exit 0) |
| 21 | 1 | `{"jsonrpc":"2.0","id":1,"method":` (truncated); bytes `ff fe` | `-32700`, **no `id` member** (B1); the server keeps serving |
| 22 | 1 | a batch; `"jsonrpc":"1.0"`; `"id": 1.5`; `"id": null`; `"id": true`; `{"write":false,"write":true}` inside arguments; `"id":1,"id":2`; a 2 MiB line | `-32600` each; with `id` for `1.0` and the repeated `write`; without an `id` member for the others |
| 23 | 1 | `resources/list`; `tools/call` with `vinex_explain`; with `arguments: []`; a 2026 request without `clientCapabilities`; `_meta` version `2099-01-01` | `-32601`; `-32602` ×3; `-32022` with `data` `{"supported":["2026-07-28"],"requested":"2099-01-01"}` |
| 23a | 3 | (S2, S3) `tools/call` `vinex_calc` on a stale `pricing.vx` **without `id`**; `{"jsonrpc":"2.0","id":5,"result":{}}`; `{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"\ud800"}}}`; a last `ping` without `\n` before end of input; after `initialize` at `2025-06-18`, bytes `ff fe` then `ping` | no response, `pricing.vx` byte-identical; no response, one stderr line; `-32700` without `id`; the `ping` answered; no response to `ff fe` (a stderr line), the `ping` answered |
| 23b | 4 | (S3, R7) call `1` (a slow `vinex_calc`) running: `notifications/cancelled` naming `"1"`; a `tools/call` with `id` `1` | call `1` still answered, exactly one response with `id` `1`; one stderr line for the duplicate, which isn't run |
| 24 | 4 | §3.4's five argument errors | `isError: true`, `usage`, those messages |
| 25 | 4 | a write while another process changes the file between read and write (a hook compiled only with `debug_assertions`: `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` pauses after the last cancellation check and before `files::save`, and the test rewrites the file meanwhile; it executes nothing) — CLI `calc` and `vinex_calc` | `path`, `` changed since vinex read it ``; the other process's content kept |
| 26 | 4 | for cases 8, 9, 14: the CLI equivalent with `--json` | `structuredContent` byte-equal to its stdout (MCP-worded hints excepted, none in these cases). Case 10 has no CLI equivalent: the CLI has no root (S9) |
| 27 | 5 | README | every `@vinexhq/vinex@<v>` equals `CARGO_PKG_VERSION` (`0.1.0-alpha.2` from phase 5); every `mcpServers` block and `claude mcp add` line contains `--root`; Claude Code's block has `--root .` and its `claude mcp add` line runs the same command (§18, 2026-12-17); no absolute path in a block the README says to commit |

Roadmap acceptance: its five bullets are cases 1, 5a and 5b, 8, 9 and 10.

## 12. Phases

Every phase: strict TDD, the full gate per commit (`git rebase --exec`), `git commit -s`,
SPEC updated in the same phase, adversarial review. **From phase 2 on, the branch is a
draft pull request** (as M4 D1): every phase pushes when its review is resolved, and its
Handover records the CI run's URL. Every new CI check is seen red once, for its own
reason, on a pushed-then-dropped commit (force-push with a lease); when one step or job
runs several checks, each is made red on its own (phases.md; S17). The table under each
phase names them.

**Phase 1 — The thinnest path: start, handshake, `vinex_eval`.** (1) Move `eval` and the
helpers every command shares into `src/commands.rs` behind `Output` and `Surface`,
behaviour unchanged; the other commands move in the phases that expose them (N19). (2)
`vinex mcp --root` with §4.1's refusals (stderr only), end of input and `EPIPE`. (3)
`src/mcp.rs`: framing, the era table of §2.2 (both eras: no client connects without one
of them, U1), `initialize`/`server/discover`/`ping`/`tools/list`, the error table's rows
of cases 21–23; the three vendored MCP schemas. Calls run inline on the reader (no worker
yet), which already answers every call received before end of input. (4) `vinex_eval`
without `file`, results and `isError`; `tests/mcp.rs` red with `PENDING`; SPEC §15.1,
§15.2, §15.4 for what exists. Acceptance: the phase-1 cases of §11; 1,000 `vinex_eval`
calls < 2 s. Author's check: `claude mcp list` in a scratch project shows the server
connected (no model call), recorded with the era Claude Code used (U1). No CI change, no
push.

**Phase 2 — npm.** `scripts/npm-packages.sh` (+ `--release`), `scripts/npm-publish.sh`
(+ `--expect`, injectable wait) with offline tests against a stub `npm`
(`tests/scripts.rs`: order, skip on equal integrity, fail on different, fail on any
error, give up after the tries without publishing `@vinexhq/vinex`, `--expect` refusing a
different tarball, the three metadata fields on every package); the seven tarballs as
release assets in `global`, attested, in `verify-assets.sh`; `npm-check` (×6) with the
pinned Verdaccio; `scripts/mcp-smoke.py`; the launcher's §1.5 message; `npm-pack-alpha1`
and `npm-check-alpha1` (§8.2). Opens the draft PR. Acceptance: `npm-check` (five steps)
green on six runners for the branch's build, and `npm-check-alpha1` (four steps, no
smoke: alpha.1 has no `mcp`) green on six runners for the `npm-v0.1.0-alpha.1` artifact;
the Handover records the run and the artifact's `integrities.txt` (S11, R1, R2). Then
**H2** (D9) may run.

| New check | Made red by (pushed, then dropped) |
|---|---|
| `npm-check` `--version` step | the launcher printing a wrong version |
| `npm-check` `eval` step | the launcher writing a byte to stdout before the binary runs |
| `npm-check` smoke step | `mcp-smoke.py` expecting a tool named `vinex_nosuch` |
| `npm-check` `install -g` step | the `bin` field removed from `vinex`'s `package.json` |
| `npm-check` `--omit=optional` step | the expected hint text changed by a word |
| Verdaccio missing | `npm ci` of `packaging/verdaccio` skipped: the job fails, never skips |
| `npm-pack-alpha1` | `gh attestation verify` given a wrong `--signer-workflow` |
| `npm-check-alpha1` (each of its four steps) | the same plants as `npm-check`'s, on the artifact's launcher |
| `verify-assets.sh` with tarballs | one tarball left out of the release assets |

**Phase 3 — Reading tools and paths.** Move `get`, `check` and `inputs` into
`src/commands.rs`; `src/root.rs`'s request paths (§4.2, Unix and Windows,
lexical-then-identity containment, display without `\\?\`; the root checks of §4.1,
D6's whole refused set included, are phase 1's); `vinex_eval` with
`file`, `vinex_get`, `vinex_check`, `vinex_inputs`; §3.5's wording; `--max-output`;
D15's caps for `errors`, `warnings`, `names` (never `inputs` or `overrides`); §2.2's wire rows
that need no worker (notifications not run, client responses ignored, lone surrogates,
the last line without `\n`, the 2025-06-18 no-response rule). Acceptance: the phase-3
cases; SPEC §15.5. Push; CI run recorded. No new CI check.

**Phase 4 — Writing tools, limits, cancellation.** Move `set` and `calc`; `vinex_set`,
`vinex_calc`; §4.3 (re-resolution, built-before-write, D7's changed-since-read check for
CLI and MCP with SPEC §14.6); D15's `changes` cap; the worker thread, queue, duplicate
in-flight ids, cancellation (no response after a cancelled write), end of input within
one `--timeout`; `publish.yml`'s `publish-npm` and `verify-npm`, their logic in
`npm-publish.sh` and the new `scripts/verify-npm.sh`, both tested offline. Acceptance:
the phase-4 cases; SPEC §15.6. Push; CI run recorded. `publish-npm` and `verify-npm` run
only at a human gate, so they can't be seen red before it: the offline stub tests stand
in, as design-and-planning.md requires, and the Handover says so.

**Phase 5 — Agents' side, and the version.** `vinex agent-instructions` (+ `--json`,
schema v1 def); `src/tools.rs`'s instructions and §5's drift tests; SPEC §15.3 schema
blocks, §15.7, §15.8, §14, §14.3, §14.6, §12.1; the `mcp` fuzz target, dictionary and
seeds; README "Agents (MCP)" with §1.3's configs (only verified variable forms, U3) and
npm install; **the version `0.1.0-alpha.2` and its CHANGELOG section** (moved here from
phase 6 so the README's `@vinexhq/vinex@0.1.0-alpha.2` is true when case 27 checks it, S9).
Acceptance: §5 tests 1–5, the phase-5 cases (`PENDING` empty), the fuzz job green with
the new target, `calc --check SPEC.md`. Push. Then **H3** (client checks) with a binary
built from the branch.

| New check | Made red by (pushed, then dropped) |
|---|---|
| the fuzz job's `mcp` target | a planted `panic!` in `handle_line` on a dictionary token (`"vinex_inputs"`) |

**Phase 6 — Homebrew.** `scripts/homebrew-formula.sh` (+ offline test, both URL modes),
`vinex.rb` as an attested release asset, `brew-check` (macOS, Linux);
`packaging/homebrew-tap/` (README, `update.yml`, `test.yml`, `update.sh` tested offline
with stub `gh`, `brew`, `git`); CONTRIBUTING "Releasing" gains npm and the tap.
Acceptance: `brew-check` green; the release run's asset list is 18 + 7 tarballs +
`vinex.rb` = 26, all attested, in a release run on the PR; `scripts/verify-assets.sh`
covers them. The tap's `update.yml` runs first at H6: its logic is `update.sh`'s, tested
offline.

| New check | Made red by (pushed, then dropped) |
|---|---|
| `brew-check` install | one `sha256` in the generated formula altered |
| `brew-check` test | the `test do` block expecting `vinex 0.0.0` |
| `brew-check` audit | a planted `brew audit --strict` offence (a `desc` ending in a period) |
| `brew-check` URL equivalence (S14) | the local mode adding a `version` line the release mode lacks |
| `verify-assets.sh` with `vinex.rb` | `vinex.rb` left out of the release assets |

After phase 6: rebase on `main`, gates, mark the PR ready, CI green, stop. Then §16's
gates.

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
| U1 | Which revision each client speaks (Claude Code, Claude Desktop, Cursor, VS Code) | Doesn't change the design (D1 serves both). Recorded: phase 1 by `claude mcp list` in a scratch project; the others at H3 **H3 (2026-12-17):** Claude Desktop (macOS, launched from the Dock) uses the legacy era: `initialize`, `notifications/initialized`, then `tools/list` (its server log); Claude Code uses 2026-07-28 (phase 1). Cursor and VS Code weren't checked. |
| U2 | ~~The exact 2026-07-28 result fields~~ | **Closed in draft 2** (B2): read from the published `schema.json` of all three revisions. `DiscoverResult` and `ListToolsResult` require `ttlMs` and `cacheScope`; every 2026 `Result` requires `resultType`; `serverInfo` goes in `_meta` of every result (SHOULD); `JSONRPCErrorResponse.id` is optional and never `null` (2025-06-18's `JSONRPCError` requires it). §1.2, §2.2–2.3 and SPEC §15.2 follow; phase 1 vendors the three schemas and validates every message against them |
| U3 | Each client's working directory for a stdio server and its variable forms (`${CLAUDE_PROJECT_DIR:-.}`, `${workspaceFolder}`) | Claude Code: phase 5, `claude mcp list` with each form. Cursor, VS Code: H3. The README shows only forms seen working; otherwise absolute paths. **Claude Code 2.1.339 (phase 5):** the server's working directory is the one Claude Code started in, and `CLAUDE_PROJECT_DIR` isn't set for MCP servers (in `claude mcp list` or an interactive session), so `${CLAUDE_PROJECT_DIR:-.}` is `.`: from a subdirectory, the subdirectory. Both forms connected; the README kept `${CLAUDE_PROJECT_DIR:-.}` and said what it resolves to, until the human chose plain `--root .` on 2026-12-17 (§18) **H3 (2026-12-17):** Cursor and VS Code not checked (optional); their README setups stay unverified. |
| U4 | Whether npmjs sets `latest` on a package's first `--tag alpha` publish | Seen at H2; nothing depends on it (configs pin) |
| U5 | Windows GUI clients and `npx` (`npx.cmd`) | D13 avoids it (the `.exe` by path); H3 records it if the human checks on Windows **H3 (2026-12-17):** not checked; Windows' Claude Desktop remains unverified. |
| U6 | Homebrew on GitHub's `ubuntu-22.04` image | Phase 6 CI; fallback: install Homebrew in the job from its pinned installer, or macOS only |
| U7 | `npm trust github` for seven packages with an environment | H2's command follows npm-trust's page (CLI ≥ 11.15.0, `--allow-publish`, 2FA on; S12); the first `publish-npm` run (alpha.2 at H6 under D9 (a); alpha.3 under (b)) proves it |

### 14.3 Risks

| Risk | Mitigation |
|---|---|
| MCP keeps changing (2026-07-28 removed the handshake) | Dual-era (D1); both revisions pinned by vendored schemas and the handshake tests; a new revision is a reviewed change |
| The unscoped `vinex` npm name is taken before the first publish (free on 2026-12-11) | D9 (a): the human can publish alpha.1's real packages after phase 2. *Happened another way (2026-12-17): npm refused the free name as too similar to others; the main package is `@vinexhq/vinex` (D8, §18).* |
| A partial npm publish breaks installs that npx then caches | §8.3's order and verification; tested offline and in `npm-check` |
| GUI clients can't find `npx`/`node` | Absolute binary paths in every GUI config (D13); README explains `command -v vinex` |
| Agents write files the user didn't intend | Only two tools write, one only on `write: true`; annotations let clients ask; root confinement; atomic writes; D7 protects concurrent edits; files are in git |
| Prompt injection through file text in results | Stated in SPEC §15.5; vinex escapes controls; clients' concern |
| Huge results flood a model | Report lists capped at 1,000 (D15); `--max-output` 4M for values; hints point to narrower requests |
| A registry mirror or `.npmrc` leaves a broken install in npx's cache | The launcher's hint names `--include=optional` and deleting `_npx` in npm's cache (§1.5, S13; phase 2 review S1: `npm cache npx rm` fails on every npm version) |
| One maintainer, two more channels | One release drives all: npm and the tap publish the release's attested assets; drop a channel rather than let it rot (roadmap §13) |

## 15. Decisions for the human

| # | Decision | Options | Recommendation |
|---|---|---|---|
| D1 | MCP revisions | (a) dual-era: `2026-07-28` per request, plus `initialize` at `2025-11-25`/`2025-06-18`; (b) `2026-07-28` only; (c) `2025-11-25` only | **(a)**: works with every client whatever it speaks (§2.1); (b) fails clients still on the handshake; (c) fails clients that dropped it |
| D2 | Implementation | (a) hand-written on `serde_json`, std threads; (b) `rmcp` + tokio | **(a)**: no new crate against 55 (§13 Q3); the surface is small and pinned by the official schemas |
| D3 | `content` of a result | (a) the same JSON as `structuredContent`; (b) the CLI's text output (`ltv = 966.67 USD    (was 725 USD)`, compiler-style errors), JSON only in `structuredContent` | **(a)**: MCP says SHOULD; one rendering; the model sees `display`, `code`, `hint` and the exact `fraction`. M11 measures tokens and accuracy; (b) can be revisited only in 0.2 (result shapes are contract) |
| D4 | `outputSchema` | (a) the small open envelope (§3.2); (b) none; (c) the full v1 envelope per tool, bundled | **(a)**: honest, tiny; (c) adds ~60 KB to every `tools/list`, which some clients pass to the model |
| D5 | Resource limits | (a) server flags only, applied per call; (b) also per-request arguments that can only lower them | **(a)**: least contract; a request can't loosen what the person set |
| D6 | Roots refused (redefined in draft 2, S6, and again in draft 3, R4) | (a) a path with no parent (`/`, drive and share roots); by identity, the home directory, its ancestors, the mount point of the file system holding it and that mount point's ancestors; under WSL each Windows drive's mount point, its ancestors, its `Users` and every directory in it; everything else served; (b) (a) plus **every mount point**; (c) exactly roadmap §7's list | **(a)**: one rule that follows where home actually lives, so it covers macOS's `/System/Volumes/Data` and its parents, a Docker bind of `/home`, the Windows home under WSL wherever drives are mounted, without listing layouts; devcontainers' `/workspaces/<repo>` stays served, which (b) breaks; (c) misses all of these (§4.1); amendment §17 |
| D7 | A file changed between read and write | (a) refused, for the CLI and MCP (SPEC §14.6); (b) MCP only; (c) last writer wins | **(a)**: an agent's `calc` would otherwise revert an edit saved meanwhile; the CLI has the same race, smaller |
| D8 | npm layout | (a) `vinex` + six `@vinexhq/vinex-<os>-<cpu>` optional dependencies, launcher, no scripts; (b) a postinstall download; (c) all under `@vinexhq/vinex` | **(a)**: §13 Q1; unscoped `vinex` gives `npx -y vinex@…`; (c) makes every config longer. *Amended 2026-12-17 (§18): npm refused the unscoped `vinex` at publish time, so (a) with the main package `@vinexhq/vinex`: configs read `npx -y @vinexhq/vinex@…`.* |
| D9 | npm's first versions | (a) after phase 2, the human publishes **`0.1.0-alpha.1`**'s seven packages by hand (built once in CI by `npm-packages.sh` from the attested alpha.1 archives, downloaded as the run's artifact, `npm-publish.sh --expect`, 2FA), reserving the names with the real alpha; then configures trusted publishing; from alpha.2, `publish.yml`; (b) the same with alpha.2, after M5 merges; (c) a token in the `npm` environment for the first publish | **(a)**: the names are reserved weeks earlier, by a real release (roadmap D3: no placeholders); trusted publishing needs the packages to exist; no token is ever stored. The tarballs H2 publishes are the files `npm-check-alpha1` ran in phase 2, downloaded, not rebuilt, and checked by integrity (`--expect`, S11, R2). **Gap, stated:** alpha.1 on npm has no provenance, against roadmap §3/§10's "npm published with provenance" (amended in §17); alpha.1's npm packages have no MCP command (README says alpha.2) |
| D10 | npm tarballs and `vinex.rb` | (a) built in the release run, attested release assets, published byte for byte; (b) rebuilt at publish time from the archives | **(a)**: the npm tarballs `npm-check` ran are the bytes published (M4's rule). For `vinex.rb` the formula `brew-check` installs differs from the published one in its URL prefix only (checked by `brew-check`'s equivalence step), and the published file itself is installed and tested by the tap's `update.yml` before it is committed (S14); the release gains 8 assets |
| D11 | Homebrew formula | (a) our generator from `sha256.sum`, with a `test do` block; (b) dist's `homebrew` installer | **(a)**: dist's has no test block and aliases for unbuilt targets (§13 Q2); ours is 40 lines, tested offline |
| D12 | Updating the tap | (a) the tap's own workflow, dispatched by the human, fetches and verifies the attested `vinex.rb`; (b) `publish.yml` pushes with a token for the tap in a `homebrew` environment | **(a)**: no credential crosses repositories; one click per release |
| D13 | Configs for GUI apps | (a) the vinex binary by absolute path (installer or Homebrew), npx with `env.PATH` as the alternative; (b) `npx` everywhere | **(a)**: §13 Q1 (8); terminal clients (Claude Code) use `npx` |
| D14 | Version | `0.1.0-alpha.2` for M5, bumped in phase 5 (with the README configs that name it) | **yes** |
| D15 | Long report lists in MCP results (new in draft 2, S7; narrowed in draft 3, R5) | (a) by-product lists (`changes`, `errors`, `warnings`, a diagnostic's `names`) keep their first 1,000 items plus `<list>_omitted` (only when above 0); what the call asks for (values, `vinex_inputs`' `inputs`, `vinex_check`'s `overrides`) never cut; (b) exempt `changes` from `--max-output`, nothing capped; (c) a `vinex_calc` argument to leave `changes` out | **(a)**: a 100,000-row `calc` works over MCP at about 50 KB instead of failing at 4M; nothing an agent asked for is silently cut; additive under schema 1; (b) floods the client with 4.5 MB; (c) adds contract and the agent must know to use it |

### Settled (done as described unless you object)

- stdio only; one call at a time; 16 waiting; 1 MiB lines; repeated keys refused.
- The era table (§2.2); notifications other than `cancelled`/`initialized` never run;
  errors without a readable `id` carry none; `-32022` lists only `2026-07-28` (§2.1).
- `vinex_calc` and `vinex_set` `destructiveHint: true` (S8).
- No response after a cancelled call, even one whose write completed (N4); end of input
  answers the calls received within one `--timeout` (S4); `EPIPE` exits 0.
- `vinex mcp` refusals are text on stderr, `--json` or not (N6).
- Paths outside the root get the same answer whether they exist or not, `..` after a
  symlink included (S5, R3).
- A `tools/call` reusing an in-progress `id` is ignored, not answered (R7).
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
| H1 | ~~now~~ **done 2026-12-12** | Sign off this design (D1–D15). |
| H2 | after phase 2, under D9 (a) | Prerequisites: 2FA on for the npm account, npm ≥ 11.15.0, no granular token with bypass-2FA. On your machine, from a checkout of the branch: `gh run download <phase 2's run> -n npm-v0.1.0-alpha.1 -D out/` (the tarballs CI built and checked; nothing is rebuilt), `npm login`, `diff packaging/npm/alpha1-integrities.txt out/integrities.txt` (the committed list, not the download, is the anchor: phase 2 review S3), `scripts/npm-publish.sh --expect packaging/npm/alpha1-integrities.txt out 0.1.0-alpha.1 alpha` (refuses any tarball other than those `npm-check-alpha1` ran, and publishes nothing if `@vinexhq/vinex` exists and isn't yours: review S5; 2FA prompts). The exact steps are in `plans/m5-agents-mcp/phase-02-npm.md`, "HUMAN GATE H2". Then for each of the seven packages `npm trust github <pkg> --repo vinexhq/vinex --file publish.yml --env npm --allow-publish` (or its web page). Create the GitHub environment **`npm`**: required reviewer you, admins can't bypass, deployment refs `main` and tags `v*`, no secrets. Record U4. |
| H3 | after phase 5 | Client checks with a binary built from the branch (`cargo build --release`, absolute path): **Claude Desktop launched from the Dock** (roadmap): the six tools listed, `vinex_eval` of `29 USD + 7%` shows the error and hint, a `vinex_get` outside the root refused. Optionally Cursor and VS Code with §1.3's configs (U3). Report what you saw. **Done 2026-12-17** (Claude Desktop on macOS): the six tools listed; the error and hint, then `31.03 USD`; `../README.md` refused naming the root; `vinex_set` gave `966.67 USD`, file unchanged. Results in `phase-05-agents-side.md`'s Handover. |
| H4 | before phase 6 ends | Create the public repository `vinexhq/homebrew-tap` and push `packaging/homebrew-tap/`'s files to it yourself (agents never push to a repository's default branch); Actions permissions: `contents: write` for its workflows. |
| H5 | after phase 6 | Add `npm-check` and `brew-check` to `main`'s required checks; review and merge the PR. |
| H6 | after H5 | Release `0.1.0-alpha.2` as M4's H7 (dispatch `release.yml`, publish the draft, approve `crates-io`); approve **`npm`** (with D9 (b): publish by hand instead, then H2's trust steps); dispatch the tap's `update.yml` with `0.1.0-alpha.2`. |

## 17. Roadmap amendments (applied 2026-12-12)

- **§7, Project root, MCP:** "the resolved root is a filesystem or drive root, or the
  user's home directory" gains "or a directory holding it, the mount point of the file
  system holding it or a directory holding that, or under WSL a Windows drive, a
  directory holding one, its `Users` or a profile in it (M5 design D6)".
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

## 18. Deviations (recorded at the end of the feature)

Deviations from this signed-off design, found while building it. The user-visible ones
were put to the human at the end of their phase. The internal ones, listed in full in
each phase file's Handover, are not repeated here.

**Phase 1** (`phase-01-thin-path.md`):
- An `id` the reader can't hold (`1e400`) makes the line `-32700` without `id`, not R6's
  `-32600`. A number beyond binary64 anywhere in a request does the same (SPEC §15.2).
- `vinex mcp --markdown` is a usage error: ``--markdown applies to stdin (`-`) only;
  vinex mcp reads no file from stdin``.
- `--timeout`'s help reads ``[default: none; for each call of `vinex mcp`: 30s]``.
- A `HOME` (`USERPROFILE`) that isn't a directory refuses to start (`error[path]`, exit
  2). Its hint, after phase 2's N5: "set HOME to an existing directory: your home
  directory, or any directory for a user without one".
- A number argument's hint quotes the number only when it is an exact integer.
- A closed stdout ends the server at its next response (SPEC §15.1).
- Dependencies: `serde_core` became a direct dependency, and serde_json's
  `unbounded_depth` moved to the normal dependency. No new crate.

**Phase 2** (`phase-02-npm.md`):
- The launcher's missing-package hint works on npm 10, 11 and 12 (review S1).
- alpha.1's npm description and README say the MCP server arrives in 0.1.0-alpha.2 (D9's
  intent; review S2).
- `npm-publish.sh` checks that the unscoped `vinex` is free or ours before it publishes
  anything (review S5). In phase 4 this became `--owners-from`, because `npm whoami` has
  no login under trusted publishing.
- `draft-release` also needs `npm-check`.

**Phase 3** (`phase-03-reading-tools.md`):
- §4.2 amended: request paths are walked from the root, each directory held open (review
  B1/B2). Some paths step 4 served are now refused:
  - a path that leaves the root and comes back;
  - an absolute path through outside directories, or through another spelling of the
    root;
  - an absolute symlink target that doesn't start with the root.
- A file followed by `/`, `/.` or `/../` is "Not a directory", as on the CLI.
- On Windows, `a:b.vx` is drive-relative and gets the drive message.
- Wording:
  - The first of several unknown arguments is named in key order.
  - A list item of the wrong type reads `` `names` must be a list of text, not a list
    holding a number ``.
  - `true`/`false` are named as code.
- `vinex_get`'s `unknown-name` error has `file` `null`, as the CLI's does.
- A request path longer than `realpath` takes is served once the walk completes.
- `--max-output`:
  - It is found out as the result is made, without first taking the memory the rest
    would need.
  - It never cuts a call's own `usage` or `path` error.

**Phase 4** (`phase-04-writing-tools.md`):
- Wording:
  - `vinex_set`'s hint lists the inputs typed, in the schema's order.
  - A text given where another type is wanted reads "not a text".
- The CLI's `set --write` saves before it prints (a refused write prints nothing), and
  `set` out of time or memory is `error[resource]`. Both are CHANGELOG entries.
- A failing `tools/call` that reuses a running call's id gets no response.
- Case 17a's response is about 86 KB, not under 64 KB. The cap is unchanged.
- Node 24 in the npm jobs, not 22: Node 22's npm 10 is refused.

**Phase 5** (`phase-05-agents-side.md`):
- `--timeout` reads the clock after every charge of 1,024 steps or more: a fix found by
  the fuzz target's timing (CHANGELOG "Fixed").
- README client setups:
  - VS Code uses `~/.copilot/mcp-config.json` with `"type": "stdio"`.
  - Cursor has its own block with `"type": "stdio"`.
  - Claude Code's root is the directory it started in, since `CLAUDE_PROJECT_DIR` isn't
    expanded in `args`.
  - **2026-12-17, the human's decision:** Claude Code's configuration uses plain
    `--root .`, in the README's `.mcp.json` block and its `claude mcp add` line, and
    in §1.3. `${CLAUDE_PROJECT_DIR:-.}` is always `.` there, so it only looked as if it
    could be the project's directory. The README keeps its one-line explanation: the
    root is the directory Claude Code was started in. Case 27 checks the block's root
    is `.` and that `claude mcp add` runs the same command.
  - The VS Code and Cursor setups are unverified (H3, optional).
- `initialize`'s and `server/discover`'s `instructions` have no final newline.
- §6: the fuzz target's calls get 10⁵ steps, not 10⁶, and its seeds are committed in
  `fuzz/seeds/mcp/`.

**Phase 6** (`phase-06-homebrew.md`):
- The README's Homebrew section:
  - gives the full uninstall: `brew uninstall vinex`, which also drops the formula's
    trust (seen on Homebrew 7), then `brew untap vinexhq/tap`;
  - says Homebrew 6 and later need the trust;
  - says that on Linux, Homebrew may install its own `glibc` and `gcc`, since the
    formula has no bottles (seen on Ubuntu 22.04), and points to the shell installer.
- The tap's `update.yml` refuses a version older than the tap's formula, and a run from
  a branch other than `main`.
- `brew-check` and the tap's workflows install the formula on four runners, one per
  branch (macOS and Linux, arm64 and x86_64), not the design's two.
- §16's H4 row is superseded:
  - The tap's files are created and later updated with CONTRIBUTING's "The Homebrew
    tap's files".
  - The workflow permissions may stay read-only: `commit` asks for `contents: write`
    itself.
  - `main` must not require pull requests or checks that GitHub Actions can't bypass.
  - H4 comes after phase 6's review fixes.
  - H5's required checks include the four `brew-check` legs.
- `verify-assets.sh` also checks each npm tarball's version, and `vinex.rb`'s URLs.
- `draft-release` also needs `brew-check`.

**2026-12-17, the npm name (the human's decision):**
- At H2, npm refused the unscoped `vinex`: "403 Package name too similar to existing
  packages vinyl, viem, vite, knex, vuex". The name was free; npm's similarity filter
  blocks it. The six `@vinexhq/vinex-<os>-<cpu>@0.1.0-alpha.1` were already published,
  from run 49062639914's artifact, and match its integrities.
- **(user-visible)** D8: the main package is `@vinexhq/vinex`. Every configuration reads
  `npx -y @vinexhq/vinex@<version> mcp --root …`; the launcher's hint is `npm install
  @vinexhq/vinex@<version> --include=optional; …`. The release asset names don't change
  (`npm-vinex.tgz`).
- `npm-publish.sh`'s step 0 asks whether `@vinexhq/vinex` is free or ours (with
  `--owners-from`, whether it shares an owner with a platform package).
- From alpha.2 the platform packages name `@vinexhq/vinex`. alpha.1's six keep their
  published text (naming `vinex`), so they stay byte for byte what npm holds; only
  alpha.1's `npm-vinex.tgz` is rebuilt, and its line in
  `packaging/npm/alpha1-integrities.txt` changes.
