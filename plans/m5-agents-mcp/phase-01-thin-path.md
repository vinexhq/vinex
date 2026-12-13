# Phase 1: The thinnest path — `vinex mcp --root`, the handshake, `vinex_eval`

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), makes vinex usable by
agents: `vinex mcp --root <dir>` serves the six CLI commands as tools of the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP) over stdio, returning
the same JSON report each command prints with `--json` (SPEC §14.3, schema 1). A request
can't reach outside its root; every call is bounded. The signed-off design is
`plans/m5-agents-mcp.md` (signed off 2026-12-12, draft 3, every recommendation taken).
**This file holds everything phase 1 needs**; you don't need the design or the other
phase files.

Phase 1 is the thinnest end-to-end path: an MCP client can start vinex, connect with
either protocol era, list one tool, `vinex_eval`, and call it.

- `eval` and the helpers every command shares move from `src/main.rs` into the library
  (`src/commands.rs`), writing to an `Output` (the CLI's streams, or a buffer for MCP),
  with CLI behaviour unchanged. The other commands move in the phases that expose them
  (`get`, `check`, `inputs` in phase 3; `set`, `calc` in phase 4).
- `vinex mcp --root <dir>` starts, with **every** root refusal of design D6 (below).
- `src/mcp.rs`: line framing, JSON reading that refuses repeated keys and counts depth,
  both protocol eras (2026-07-28 per request, and the 2025 `initialize` handshake),
  `initialize`, `server/discover`, `ping`, `tools/list`, `tools/call`, and the JSON-RPC
  error rows of cases 21–23. Calls run **inline on the reader thread** (the worker
  thread, queue and cancellation are phase 4's).
- `src/tools.rs`: the tool table (one tool, `vinex_eval`, without `file` support yet),
  argument checking, and the agent instructions text.
- `tests/mcp.rs`: the feature's whole E2E acceptance test, written now, with the cases
  later phases deliver in a `PENDING` list asserted to still fail.
- SPEC §15 (rewritten for what exists), §14, §14.1, §14.6 and §12.1 updates.

**Depends on:** design sign-off (H1, done 2026-12-12). **Base:** the commit that adds
the phase plans on `feat/mcp-server`. **No push, no CI change** in this phase: the
branch stays local until phase 2 opens the draft pull request (design §12). Windows-only
code is compiled locally with the Windows clippy target; it first *runs* in CI at
phase 2's push (say so in the Handover).

**Human gates:** none in phase 1 (H1 is done). The others, for orientation: H2 after
phase 2 (npm alpha.1 publish and trusted publishing), H3 after phase 5 (client checks),
H4 before phase 6 ends (the tap repository), H5 and H6 after the pull request (required
checks, merge, release). Agents only prepare for them.

The crate version stays `0.1.0-alpha.1` in this phase (the bump to `0.1.0-alpha.2` is
phase 5's). Every `<version>` below is `env!("CARGO_PKG_VERSION")`.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. **Strict TDD**, one test at a time: each
  behaviour is a failing test seen failing for the right reason before the code.
- **Every commit is signed off:** `git commit -s`. Message `<type>(<scope>): <description>`,
  configured identity (Vinicius Dacal), body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (the `-s` line follows it).
  Never bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Save it as a script outside the repository and see it exit
  non-zero once with a step made to fail before relying on it:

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

  Commit with `<gate> && git commit -s …`. Never pipe the gate through `tail`/`head`.
  Before review, check every commit of the phase with
  `git rebase --exec '<gate>' <phase base>`.
- **Tests never touch the developer's machine:** every test that starts `vinex mcp` gives
  it a scratch `HOME` (Windows: `USERPROFILE`) and a scratch working directory.
- **Dependencies:** no new crate. `serde` becomes a *direct* dependency if the JSON
  reader is written as a `serde::de::Visitor` (it is already in `Cargo.lock` through
  `serde_json`, so the dependency graph and `cargo deny` don't change; give the reason in
  the commit body). `windows-sys` may gain the feature `Win32_UI_Shell` (and
  `Win32_System_Com` for `CoTaskMemFree`) for the home-directory fallback; no new crate.
- No panics on user input; no unbounded recursion; no quadratic paths (policies.md).
  Each task's timing target is measured before review and recorded in the Handover.
- List user-visible deviations from this plan at the end of the phase.

## Reference material (inline)

### R1. Starting the server, and refusals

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
vinex mcp: serving /Users/alice/projects/pricing (vinex <version>)
```

- The last line is **stderr**; stdout then carries only protocol messages.
- **Refusals are always text on stderr, exit 2, `--json` or not**, and stdout stays
  empty: stdout belongs to the protocol (MCP stdio: the server "MUST NOT write anything
  to its stdout that is not a valid MCP message"). This includes clap's own errors for
  `vinex mcp` (an unknown option: `error[usage]: …` as text). `vinex mcp --markdown` is a
  usage error (text).
- A refused path is shown **resolved** (`/Users/alice` for `~`); one that can't be
  resolved is shown **as given** (`./nosuch`). A path that exists but isn't a directory:
  `` cannot serve `x.vx`: not a directory ``.
- Refusals by mount point (R2) use the home message ("not the home directory or one
  that holds it"); refusals of WSL Windows drives and profiles:
  `` refusing to serve `/mnt/c/Users/alice`: the root must be a project's directory, not a Windows drive, a user profile or one that holds them ``,
  hint `vinex mcp --root <home>/path/to/project`. Message wording is not contract
  (roadmap §2); codes and exit status are.
- **Windows display:** paths are shown without the `\\?\` prefix `canonicalize` adds:
  `\\?\C:\Users\alice\p` as `C:\Users\alice\p`, `\\?\UNC\server\share\p` as
  `\\server\share\p`.
- The server exits 0 when stdin closes (in this phase every call is answered inline
  before the next line is read, so all calls received are answered), and exits 0 when a
  write to stdout fails (the client closed it): no panic, nothing on stderr.

### R2. The root (design §4.1, D6)

`--root` is resolved once, at start, with `std::fs::canonicalize`, and its **identity**
is kept: `(st_dev, st_ino)` on Unix; on Windows the volume serial number and the 128-bit
file id of `FILE_ID_INFO` (`GetFileInformationByHandleEx(…, FileIdInfo, …)`; the 64-bit
`nFileIndex` isn't unique on ReFS, which Dev Drives use). Both functions are in
`windows-sys`' `Win32_Storage_FileSystem`, already enabled.

Refused at start, exit 2, each test **by identity, never by spelling** (so
`/Users/Alice` on a case-insensitive disk, or a symlink to a refused directory, is
refused too):

1. missing `--root` → `usage`; a path that doesn't exist, isn't a directory or can't be
   read → `path`;
2. **a filesystem, drive or share root**: the resolved path has no parent (`/`, `C:\`,
   `\\server\share\`) → `path` ("not a filesystem root");
3. **the refused set**, built once at start from the home directory `H` (resolved):
   - `H` and each of its ancestors (`/Users/alice`, `/Users`, `/`);
   - the mount point `M` of the file system holding `H`, and each of *its* ancestors.
     `M` is `statfs(H).f_mntonname` on macOS and the BSDs (`libc`, already a Unix
     dependency); on Linux the longest mount point in `/proc/self/mountinfo` that is a
     component-wise prefix of `H`'s resolved path; on Windows `GetVolumePathNameW(H)`;
   - **under WSL** — `/proc/self/mountinfo` lists Windows drives: file system type
     `drvfs`, or `9p` whose super-options contain `aname=drvfs` — each such mount point
     `D`, its ancestors, `D/Users`, and every directory directly in `D/Users` (the
     Windows home and every other profile), wherever `[automount] root` puts the drives
     (`/mnt/c`, or `/c` with `root = /`).

   On macOS `M` is `/System/Volumes/Data`, so `/System/Volumes/Data`, `/System/Volumes`
   and `/System` are refused, and `/System/Volumes/Data/Users` has `/Users`' identity. In
   a devcontainer or Codespace `H` (`/home/vscode`) is on the container's root file
   system, so `M` is `/`, and `/workspaces/<repo>` (a bind mount) is **served**.
   `/mnt/c/Users/alice/projects/p` under WSL is served. A disk at `/Volumes/USB` is served.
   Nothing else is refused.

**The home directory** `H`: `HOME` on Unix, `USERPROFILE` on Windows, read from the
environment (so tests redirect it); if unset or empty, the OS's (`getpwuid_r` on Unix;
`SHGetKnownFolderPath(FOLDERID_Profile)` on Windows); if neither, the home and mount
parts of the refused set are skipped and the server says so on stderr
(`vinex mcp: no home directory known; not checking the root against it`). If `M` can't be
found (no `/proc`, an error), only that part is skipped, also said on stderr.

`/proc/self/mountinfo` line format (Linux): `id parent major:minor root mount-point
mount-options [optional-fields…] - fstype source super-options`; mount points escape
space, tab, newline and backslash as octal (`\040`, `\011`, `\012`, `\134`). Example
WSL lines:

```
85 60 0:61 / /mnt/c rw,noatime - 9p C:\134 rw,aname=drvfs;path=C:\;uid=1000;gid=1000
86 60 0:62 / /c rw,noatime - drvfs D:\134 rw
```

In this phase `--root` is only checked at start; request paths (`file`) and the
"root moved or replaced" check come in phase 3.

### R3. Framing and reading lines

- One message per line, UTF-8, ending in `\n`; a `\r` before it is dropped; blank lines
  are skipped; a last line without `\n` before end of input is read like any other.
- A line is read up to **1 MiB** (1,048,576 bytes, without the `\n`); a longer one is
  discarded **as it streams in** (never buffered whole) and answered with `-32600`
  without `id` ("the line is longer than 1 MiB").
- Everything vinex writes is one line, `\n`-terminated, flushed after each message, and
  holds no raw line break or control character: response text goes through the same
  escaping as `JsonOut` (`vinex::text::is_json_escaped` characters as `\uXXXX`,
  surrogate pairs above U+FFFF).
- **JSON reading** (`src/mcp.rs`): a hand-written reader (a `serde::de::Visitor` over
  `serde_json::Deserializer`, or an equivalent single pass) that:
  - builds the message as a `serde_json::Value`;
  - **refuses a key repeated in any object**, compared after unescaping
    (`{"write":false,"\u0077rite":true}` repeats `write`), but finishes reading the line
    and remembers it, so the response can still carry a readable `id` (a repeated `id`
    key itself makes the `id` unreadable);
  - **counts nesting depth itself**, limit **128** (arrays and objects), so the limit
    doesn't depend on `serde_json`'s recursion limit or its `unbounded_depth` feature
    (which the test builds enable); deeper → `-32700`;
  - a text holding a lone surrogate (`"\ud800"`) is refused by `serde_json` → `-32700`
    without `id` (the `id` isn't recovered: a half-reading second parser is a second
    thing to fuzz).
  - a number beyond binary64's range (`1e400`) anywhere in the line is refused by
    `serde_json` the same way → `-32700` without `id` (review finding 3);
- **Ids** are a text or an integer (a JSON number that is an `i64` or `u64`); anything
  else (`1.5`, `1.0`, `-0`, `null`, `true`, an object) is an invalid id (`1e400` makes the
  whole line `-32700`, above). Ids are compared by
  type and value (`"1"` ≠ `1`). A response echoes the id exactly as read.
- A message with **no `id` member** is a notification: never answered, even when
  malformed; only `notifications/initialized` and `notifications/cancelled` have a name
  the server knows, and **in this phase neither has an effect**. Any other, `tools/call`
  included, is **ignored: never run**.

### R4. Which revision serves a request (the era table)

*Modern `_meta`*: `params._meta` is an object with the key
`io.modelcontextprotocol/protocolVersion`. *Initialized*: this process has answered an
`initialize`. Decided per request, **first matching row**:

| Request | Served |
|---|---|
| `params._meta` present but not an object | `-32602` |
| modern `_meta`, version not a text, or `io.modelcontextprotocol/clientCapabilities` missing or not an object | `-32602` |
| modern `_meta`, a version other than `2026-07-28` | `-32022`, `data` `{"supported":["2026-07-28"],"requested":<it>}` |
| method not known at all (`resources/list`) | `-32601` |
| modern `_meta` `2026-07-28`, method `initialize` or `ping` (not methods of 2026-07-28) | `-32601` |
| modern `_meta` `2026-07-28`, `server/discover`, `tools/list`, `tools/call` | by 2026-07-28, initialized or not |
| `initialize` | negotiated (R5); the process is now initialized at that version; a second `initialize` negotiates again |
| `ping` | `{}`, initialized or not |
| `server/discover` | `-32602`: it needs modern `_meta` |
| `tools/list`, `tools/call`, initialized | by the negotiated 2025 revision: no `resultType`, no `_meta` |
| `tools/list`, `tools/call`, not initialized | `-32602`: `send initialize first, or give io.modelcontextprotocol/protocolVersion in _meta` |

Framing checks (R6's `-32700`/`-32600` rows) come before this table; `params` not an
object (when present) is `-32602` before it.

**2026-07-28 framing:** every result has `"resultType":"complete"` (first key) and
`"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"<version>"}}`
(last key); `server/discover` and `tools/list` also have `"ttlMs":3600000` and
`"cacheScope":"public"` (required by the 2026-07-28 schema's `DiscoverResult` and
`ListToolsResult`). **2025 framing:** none of these.

`-32022`'s `supported` lists only `2026-07-28`: per-request versions exist only in
2026-07-28; the 2025 revisions are reached through `initialize`.

### R5. Methods and exact results

`initialize` (2025): `params` an object with a text `protocolVersion` (else `-32602`).
The answer is the version asked for if it is `2025-11-25` or `2025-06-18`, else
`2025-11-25` (2024-11-05 and 2025-03-26 clients get `2025-11-25`: 2025-03-26 allows
batches; 2024-11-05 has no `structuredContent` or tool `title`).

```
→ {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"e2e","version":"1"}}}
← {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"vinex","version":"<version>"},"instructions":"<R8>"}}
→ {"jsonrpc":"2.0","method":"notifications/initialized"}
   (no response)
→ {"jsonrpc":"2.0","id":2,"method":"tools/list"}
← {"jsonrpc":"2.0","id":2,"result":{"tools":[<R7's vinex_eval>]}}
```

2026-07-28:

```
→ {"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
← {"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"instructions":"<R8>","ttlMs":3600000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"<version>"}}}}
→ {"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
← {"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[<R7's vinex_eval>],"ttlMs":3600000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"vinex","version":"<version>"}}}}
```

`ping` (2025): `← {"jsonrpc":"2.0","id":7,"result":{}}`.

`tools/call` (2025 era; a 2026-07-28 call adds `_meta` to `params`, and
`"resultType":"complete"` first and `_meta.serverInfo` last to `result`):

```
→ {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"29 USD + 7%"}}}
← (wrapped here only) {"jsonrpc":"2.0","id":3,"result":{
    "content":[{"type":"text","text":"<the report, as a JSON string>"}],
    "structuredContent":{"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"unit-mismatch","col":1,"file":null,"hint":"to increase by 7%, write  29 USD * (1 + 7%)","line":1,"message":"cannot add USD and a dimensionless percent","names":["29 USD + 7%"],"severity":"error"}],"warnings":[],"value":{"display":"!unit-mismatch","error":{"code":"unit-mismatch","col":1,"file":null,"hint":"to increase by 7%, write  29 USD * (1 + 7%)","line":1,"message":"cannot add USD and a dimensionless percent"},"type":"error"}},
    "isError":true}}
```

- The report is produced by the same code as `vinex eval "29 USD + 7%" --json`: its
  stdout, without the final `\n`, is **spliced in unchanged** as `structuredContent`
  (raw text, not re-serialised through `serde_json::Value`, so key order and bytes are
  the CLI's), and JSON-string-encoded as `content[0].text`.
- `isError` is `true` exactly when the report's `ok` is `false`: an error in a value
  (exit 1 on the CLI) or a request-level error (exit 2: `usage`, `path`, `limit`,
  `resource`, `internal`).
- A panic inside a tool (none on user input is the rule) is caught
  (`std::panic::catch_unwind`) and answered as an `internal` tool result
  (`internal error: <panic message>; nothing was written (please report this)`); the
  server goes on serving.

### R6. JSON-RPC errors (phase 1's rows)

Unknown tools and malformed requests are JSON-RPC errors; everything about a call's
content (arguments that don't match the schema, an error in the expression, a resource
limit) is a tool result (R5, R7).

| Code | When (phase 1) | `id` |
|---|---|---|
| `-32700` | not UTF-8; not JSON (truncated, malformed); a lone surrogate; nesting deeper than 128; a number beyond binary64 anywhere | none |
| `-32600` | not an object (`batches are not supported; send one message per line` for an array) | none for an array or a non-object |
| `-32600` | `jsonrpc` not `"2.0"`; `method` missing or not a text; a key repeated in any object | the request's, if readable and valid |
| `-32600` | `id` present but neither a text nor an integer; the `id` key repeated; a line over 1 MiB | none |
| `-32601` | a method not in R5 (`resources/list`); `initialize`/`ping` with modern `_meta` | the request's |
| `-32602` | `params` not an object; `tools/call` without a text `name`; a `name` that is no vinex tool (`unknown tool \`vinex_explain\`; the tools are vinex_eval` — the list is the tool table's names, joined with `, `); `arguments` not an object (absent means `{}`); R4's `-32602` rows | the request's |
| `-32022` | R4's version row | the request's |
| `-32603` | a vinex bug caught outside a tool | the request's, if any |

An error **without `id` has no `id` member** — never `"id": null` (MCP's
`JSONRPCErrorResponse.id` is optional in 2025-11-25 and 2026-07-28, and a `RequestId` is
never `null`). Example: `{"jsonrpc":"2.0","error":{"code":-32600,"message":"batches are not supported; send one message per line"}}`.

Messages are wording; codes and `id` presence are contract. Suggested messages:
`the line is not UTF-8`, `the line is not JSON: <serde_json's reason>`,
`the line nests deeper than 128`, `` `jsonrpc` must be "2.0" ``,
`` `method` must be a text ``, `` the key `write` appears twice in one object ``,
`` `id` must be a text or an integer ``, `` unknown method `resources/list` ``,
`` `ping` is not a method of 2026-07-28 ``, `` `params` must be an object ``,
`` tools/call needs a text `name` ``, `` `arguments` must be an object ``,
`` io.modelcontextprotocol/protocolVersion must be a text ``,
`` _meta needs io.modelcontextprotocol/clientCapabilities, an object ``,
`server/discover needs io.modelcontextprotocol/protocolVersion in _meta`,
`` unsupported protocol version `2099-01-01`; this server serves 2026-07-28 per request, and 2025-11-25 and 2025-06-18 through initialize ``.

**Deferred rows** (the design schedules them for later phases; phase 1 must not
implement them, or their pending cases would pass early):
- *Phase 3:* a message without `method` that has `result` or `error` (a response from the
  client) is **ignored** with a stderr line. **In phase 1** it is `-32600`
  (`` `method` must be a text ``), with its id if valid.
- *Phase 3:* in a process initialized at `2025-06-18` (whose schema requires `id` on
  every error), an error that would have no `id` is **not sent**, only logged on stderr.
  **In phase 1** it is sent without `id`.
- *Phase 4:* `-32603` for 16 waiting calls; a `tools/call` reusing the id of a call in
  progress is ignored. In phase 1 calls run inline, so neither can happen.

### R7. The tool `vinex_eval`

`tools/list` entry (key order not contract; `title` and `description` are wording):

```json
{"name": "vinex_eval",
 "title": "Evaluate an expression",
 "description": "Evaluate a vinex expression exactly: arithmetic, units, currencies, percentages and dates. Give `file` to use the names of a .vx or Markdown file under the root. Returns vinex's JSON report (schema 1).",
 "inputSchema": {
   "type": "object",
   "properties": {
     "expr": {"type": "string", "description": "A vinex expression: \"1250 * 1.07^12\", \"(42 km/h * 3 h) to mi\""},
     "file": {"type": "string", "description": "A .vx or Markdown file under the root whose names the expression may use"}
   },
   "required": ["expr"],
   "additionalProperties": false},
 "outputSchema": {"type": "object",
   "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
   "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                  "errors": {"type": "array"}, "warnings": {"type": "array"}},
   "required": ["schema", "ok", "errors", "warnings"]},
 "annotations": {"readOnlyHint": true, "openWorldHint": false}}
```

The `inputSchema` is contract (exact, JSON Schema 2020-12). It runs `vinex eval <expr>`.

**Arguments** are checked before anything runs; a mismatch is a `usage` **tool result**
(`isError: true`): the request-error report
`{"schema":1,"ok":false,"errors":[<diagnostic>],"warnings":[]}` whose diagnostic is
`{"severity":"error","code":"usage","message":…,"hint":…,"file":null,"line":null,"col":null,"names":[],"cause":[],"cause_omitted":0}`
(the CLI's `usage_error` JSON):

| Arguments | `message` | `hint` |
|---|---|---|
| `{}` | `` vinex_eval needs `expr` `` | `its arguments are expr (text) and file (text)` |
| `{"expr":"1","wrte":true}` | `` vinex_eval has no argument `wrte` `` | `its arguments are expr and file` |
| `{"expr":12}` | `` `expr` must be text, not a number `` | `write it as text: "12"` |
| `{"expr":true}` / `[]` / `{}` / `null` | `` `expr` must be text, not true `` (`a list`, `an object`, `null`) | `its arguments are expr (text) and file (text)` |
| `{"expr":"1","file":"p.vx"}` | `` `file` is not supported yet `` (**temporary**, branch-only; phase 3 replaces it with path resolution under the root) | — |

Values are text: a JSON number where a text is expected is refused (binary floating
point would change it before vinex saw it).

**Limits per call.** Before each call, `vinex::limits::set(Limits { steps, memory,
timeout: Some(t) })` with the server's flags: `--max-steps` (default 10,000,000,000),
`--max-memory` (default 2G, the process's memory in use), `--timeout` (**default 30s for
`vinex mcp`**, per call). Running out is the command's own `resource` result, CLI-worded
in this phase (`raise the limit with --max-steps`); the MCP wording (`restart vinex mcp
with a higher --max-steps`) and `--max-output` are phase 3's.

### R8. The instructions text

The `instructions` of `initialize` and `server/discover`, a constant
`vinex::tools::INSTRUCTIONS` (exactly these lines, `\n`-separated, ending with `\n`):

```markdown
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

It names tools later phases add; `vinex agent-instructions` and the drift tests between
this text, the tool table and SPEC are phase 5's.

### R9. Interfaces later phases build on

Names and shapes are fixed here; later phase files rely on them.

```rust
// src/commands.rs — the commands, in the library (eval in phase 1; get, check,
// inputs in phase 3; set, calc in phase 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface { Cli, Mcp }            // read by §3.5's wording from phase 3 on

pub enum Output {
    /// The CLI: stdout and stderr, written as produced (streamed, as today).
    Streams,
    /// MCP: stdout's bytes collected, at most `limit` bytes; stderr text dropped
    /// (MCP always runs with `json = true`).
    Buffer { json: Vec<u8>, limit: usize, overflowed: bool },
}
impl Output {
    pub fn cli() -> Output;
    pub fn buffer(limit: usize) -> Output;
    pub fn overflowed(&self) -> bool;
    pub fn into_json(self) -> Vec<u8>;    // the report bytes, without the final '\n'
}
/// `vinex eval <expr> [-f file]`; returns the exit code (0–3, §14.4).
pub fn eval(out: &mut Output, surface: Surface, expr: &str, file: Option<&Path>, json: bool) -> u8;
// Shared helpers moved with it, now writing to `out`: print_envelope, JsonOut,
// usage_error, diagnostic, file_error, load_failed, load, main_doc, ran_out,
// resource_json, esc*, Locator, value_json(_text), eval_text, show_value,
// stale_warnings, request_warnings, shown_errors, errors_json, errors_text,
// relabel, list_text; and the `--markdown` stdin flag (`set_stdin_markdown`).

// src/root.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId { /* Unix: dev, ino. Windows: volume serial, 128-bit id */ }
pub fn file_id(path: &Path) -> std::io::Result<FileId>;
pub struct Root { /* canonical path, FileId */ }
impl Root {
    pub fn path(&self) -> &Path;          // canonical
    pub fn id(&self) -> FileId;
    pub fn display(&self) -> String;      // without `\\?\` on Windows
}
pub struct Refusal { pub code: &'static str /* "usage" | "path" */, pub message: String, pub hint: Option<String> }
/// R2, with the real environment, file system and mount table.
pub fn open_root(given: Option<&Path>) -> Result<Root, Refusal>;
/// The pieces, injectable for unit tests:
pub struct Mount { pub point: PathBuf, pub fstype: String, pub super_options: String }
pub fn parse_mountinfo(text: &str) -> Vec<Mount>;
pub fn mount_point_of(resolved: &Path, mounts: &[Mount]) -> Option<PathBuf>; // Linux rule
pub fn windows_drives(mounts: &[Mount]) -> Vec<PathBuf>;                     // WSL rule
pub trait Fs { fn id(&self, p: &Path) -> Option<FileId>; fn children(&self, p: &Path) -> Vec<PathBuf>; }
pub fn refused_set(home: &Path, home_mount: Option<&Path>, drives: &[PathBuf], fs: &impl Fs) -> Vec<(FileId, Why)>;
pub enum Why { Home, Windows }            // picks R1's message
pub fn display_path(p: &Path) -> String;  // strips `\\?\` / `\\?\UNC\`

// src/tools.rs
pub const INSTRUCTIONS: &str;
pub struct Tool { pub name: &'static str, pub title: &'static str, pub description: &'static str,
                  pub input_schema: &'static str /* JSON literal */, pub read_only: bool,
                  pub destructive: bool, pub idempotent: bool }
pub const TOOLS: &[Tool];                 // phase 1: vinex_eval only; order = §3.1's
pub fn tools_list_json() -> serde_json::Value;
/// Checks the arguments and runs the tool; the report bytes and whether `ok` is false.
pub fn call(name: &str, args: &serde_json::Map<String, serde_json::Value>, surface: Surface, out_limit: usize) -> Option<(Vec<u8>, bool)>; // None: no such tool

// src/mcp.rs
pub struct Config { pub root: Root, pub limits: vinex::limits::Limits, pub max_output: usize }
pub struct Server { /* config, negotiated: Option<&'static str>, log: Vec<String> */ }
impl Server {
    pub fn new(config: Config) -> Server;
    /// One line (without '\n'); the response lines to write, in order (0 or 1 in phase 1).
    pub fn handle_line(&mut self, line: &[u8]) -> Vec<String>;
    /// The `-32600` for a line over 1 MiB the reader discarded.
    pub fn line_too_long(&mut self) -> Vec<String>;
    /// Lines for stderr since the last call (ignored messages and the like).
    pub fn take_log(&mut self) -> Vec<String>;
}
/// The loop over any streams (unit-testable): reads lines (R3), writes responses,
/// writes the log to `log`; Ok at end of input, Ok when `output` fails.
pub fn serve(server: &mut Server, input: impl std::io::Read, output: impl std::io::Write, log: impl std::io::Write) -> std::io::Result<()>;
/// `vinex mcp`: stdin, stdout, stderr; returns the exit code (0).
pub fn serve_stdio(server: Server) -> u8;
```

`handle_line` is synchronous and runs calls inline: the fuzz target (phase 5) drives it
directly. Phase 4 adds the worker thread around it without changing its signature.

### R10. SPEC text this phase writes

Replace SPEC §15's current intro, tool table and §15.1 ("Agent instructions") with the
following (sections §15.5 Files and §15.6 Calls are written by phases 3 and 4; §15.7's
number is final). The console examples are not `vinex` blocks (`calc --check SPEC.md`
doesn't read them).

````markdown
## 15. MCP server and agent integration

`vinex mcp --root <dir>` serves vinex's commands to agents as tools of the
[Model Context Protocol](https://modelcontextprotocol.io) (MCP), over stdio.
Each tool runs one command and returns the JSON report that command prints
with `--json` ([§14.3](#143-json-output)).

### 15.1 Starting the server

```
vinex mcp --root <dir> [--max-steps N] [--max-memory SIZE] [--timeout DURATION]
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

When stdin closes, the server answers the calls it has received and exits 0:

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
| `tools/list` | all | the tools of [§15.3](#153-tools), in its order, in one page; under 2026-07-28 also `ttlMs` `3600000`, `cacheScope` `"public"` |
| `tools/call` | all | [§15.4](#154-results) |
| `notifications/cancelled` | all | none |

A message without an `id` is a notification. Only the two above have an
effect; any other, `tools/call` included, is ignored: never run, never
answered. Ids are a text or an integer and are compared with their type:
`"1"` is not `1`. **Protocol errors** are JSON-RPC errors; a notification
never gets a response. When the request's `id` can't be read or isn't a text
or an integer, the error has no `id`. Everything about a call's content,
including arguments that don't match a tool's schema, is a tool result
([§15.4](#154-results)).

| Code | When |
|------|------|
| `-32700` | A line that isn't JSON: not UTF-8, malformed, a text with a lone surrogate (`"\ud800"`), or nested deeper than 128; or a line holding, anywhere, a number beyond binary64's range (`1e400`). No `id`. |
| `-32600` | Not a JSON object (batches aren't supported), `jsonrpc` not `"2.0"`, `method` not a text, an `id` that is neither a text nor an integer, a key repeated in any object, or a line over 1 MiB. |
| `-32601` | A method not in the table above, or not in the request's revision. |
| `-32602` | `params` not an object; `tools/call` without a text `name`, with a name that isn't a vinex tool, or with `arguments` that aren't an object (absent means `{}`); the revision rows above. |
| `-32022` | Modern `_meta` names a revision other than `2026-07-28`; `data` is `{"supported": ["2026-07-28"], "requested": …}`: the earlier revisions have no per-request version and are reached through `initialize`. |
| `-32603` | An internal error outside a tool. |

### 15.3 Tools

| Tool | Runs | Writes |
|------|------|--------|
| `vinex_eval` | `vinex eval <expr> [-f <file>]` | never |

Annotations: `vinex_eval` is `readOnlyHint: true`; every tool is
`openWorldHint: false`. Each tool's `outputSchema` is the report envelope
(`schema`, `ok`, `errors`, `warnings`).

Values are text: a JSON number where a text is expected is refused, so no
value passes through binary floating point.

### 15.4 Results

- `structuredContent` is the command's JSON report ([§14.3](#143-json-output)),
  the same as `vinex <command> … --json` prints for the same arguments.
- `content` is one `text` item holding the same JSON.
- `isError` is `true` exactly when `ok` is `false`: an error in a value asked
  for (exit 1 on the command line), or a request-level error (exit 2):
  `usage`, `path`, `limit`, `resource` or `internal` ([§12.1](#121-codes)).
- Arguments that don't match the schema (a missing, unknown or mistyped
  argument) are a `usage` error, `file` `null`, checked before anything is
  read.

### 15.7 Agent instructions

`vinex mcp` gives this snippet as its `instructions`; it is also written for
`CLAUDE.md`, `AGENTS.md`, system prompts and skill files.

```markdown
<R8's text, verbatim>
```
````

Other sections (each exact):

- **§14, intro:** "Every command accepts `--json`" becomes "Every command accepts
  `--json` (`vinex mcp` accepts it and ignores it: its refusals are always text on
  stderr, [§15.1](#151-starting-the-server))".
- **§14.1 table:** the row `` `vinex mcp [--root dir]` `` | … becomes
  `` `vinex mcp --root <dir>` `` | "Serve the commands as MCP tools on stdio
  ([§15](#15-mcp-server-and-agent-integration))."
- **§14.6, first bullet:** "the current directory when reading from stdin (`-`), or
  `--root` when given. The MCP server takes `--root` and refuses paths outside it."
  becomes "or the current directory when reading from stdin (`-`). For `vinex mcp`, the
  project root is its `--root` ([§15.1](#151-starting-the-server))." (The CLI has no
  `--root` flag.)
- **§14.6, resource table:** "Evaluation steps, per file" becomes "Evaluation steps, per
  file (per call for `vinex mcp`)"; the time row becomes
  "Wall-clock time, for the whole command (for `vinex mcp`, per call) | none
  (`vinex mcp`: `30s`) | `--timeout DURATION` (`30s`, `500ms`, `2m`)".
- **§12.1, `usage` row:** append "; an MCP tool's arguments that don't match its schema
  ([§15.4](#154-results))". **`path` row:** append "; or a root `vinex mcp` refuses
  ([§15.1](#151-starting-the-server))".

## E2E acceptance test (`tests/mcp.rs`)

The feature's whole acceptance test is written in this phase, through the binary, on
the pattern of `tests/contract.rs`: a table of `Case { id, run }`; a `PENDING` list;
every delivered case must pass and every pending case must **still fail** (a pending case
that passes fails the test: "case X now passes — remove it from PENDING"); a crash fails
either way; pending cases run with a short limit (10 s) and, if they time out, once more
with the full one. Every pending case is written so it **can't pass vacuously** (e.g.
case 27 requires at least one `mcpServers` block in the README before checking them).

**`tests/common/mod.rs` gains `Mcp`** (only `tests/common/mod.rs` may run the binary:
`tests/contract.rs` case 1a checks it):

```rust
pub struct Mcp { /* child; stdin; reader threads per stream feeding channels;
                    lines received but not yet claimed; the negotiated revision */ }
impl Mcp {
    /// Spawns `vinex mcp <args>` in `dir` with piped stdin/stdout/stderr, a scratch
    /// HOME and USERPROFILE (`<dir>/home/alice`, created) unless `env` overrides them.
    pub fn start(dir: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Mcp;
    /// The same, but stdout is not read; `close_stdout` drops it (case 4b).
    pub fn start_unread(dir: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Mcp;
    pub fn close_stdout(&mut self);
    /// Sends `request` (one line) and waits up to 10 s for the response with its id.
    pub fn call(&mut self, request: Json) -> Json;
    pub fn call_within(&mut self, request: Json, wait: Duration) -> Json;
    pub fn send_raw(&mut self, bytes: &[u8]);     // exactly these bytes
    pub fn notify(&mut self, message: Json);
    pub fn next_line(&mut self, wait: Duration) -> Option<Json>; // any response
    pub fn silent_for(&mut self, ms: u64);        // asserts no stdout line arrives
    pub fn stderr_lines(&mut self) -> Vec<String>;
    /// Closes stdin and waits up to 5 s for the exit.
    pub fn close(self) -> Out;
}
```

**Every line the server writes is validated** against MCP's published JSON schema for
the revision that served it: vendored `tests/mcp/schema-2025-06-18.json`,
`schema-2025-11-25.json` and `schema-2026-07-28.json`, downloaded from
`modelcontextprotocol/modelcontextprotocol`'s `schema/<rev>/schema.json` (test data, not
shipped: `Cargo.toml`'s `include` leaves `tests/` out; record the commit and the
licence in the commit body). A response to a request with modern `_meta` is checked as
2026-07-28; one in a session initialized at a 2025 revision as that revision; others as
2025-11-25. A result is checked as `JSONRPCResultResponse` (2025-06-18:
`JSONRPCResponse`) with `result` against the method's result definition
(`InitializeResult`, `ListToolsResult`, `CallToolResult`, `DiscoverResult`,
`EmptyResult`); an error as `JSONRPCErrorResponse` (2025-06-18: `JSONRPCError`). Every
`structuredContent` is validated against the closed `schema/v1.json` overlay
(`common::schema`), as CLI JSON is. `boon` (already a dev-dependency) compiles the
schemas; 2025-06-18's uses `definitions`, the others `$defs`.

`common::validate` (the `--json` check on every `common::vinex` run) skips the `mcp`
subcommand: its stdout is the protocol, checked by `Mcp`, and its refusals are text.

Each case gets a scratch directory `<case>` with `root/` holding a copy of
`examples/pricing.vx` as `pricing.vx`, `outside.vx` beside `root/` (a file holding the
marker `SENTINEL_6b1f`), and `home/alice/` as HOME; the server runs with
`--root <case>/root` unless the case says otherwise. `<root>` below is the resolved root,
`<version>` the crate's version.

### The cases (the whole feature; **P** = the phase that delivers each)

Phase 1 delivers **1, 2, 3, 4, 4a, 4b, 5a, 6a, 7, 7a, 8, 21, 22, 23**.

**`PENDING` at the end of phase 1** (exactly these 25 ids):
`5b 5c 6b 6c 9 10 11 12 13 14 15 16 17 17a 18 19 20 20b 20c 23a 23b 24 25 26 27`
— phase 3 takes out 10–13, 16, 17, 23a; phase 4 takes out 5b, 6b, 9, 14, 15, 17a,
18–20c, 23b, 24–26; phase 5 takes out 5c, 6c, 27, and `PENDING` is then empty.

| # | P | Input | Expected |
|---|---|---|---|
| 1 | 1 | `vinex mcp`, cwd `/` (roadmap) | exit 2; stderr exactly R1's two lines; stdout empty |
| 2 | 1 | `--root /`; with `HOME` (Windows: `USERPROFILE`) set to `<scratch>/home/alice`: `--root <scratch>/home/alice`, `--root <scratch>/home`; Unix: `--root <scratch>/alias` where `<scratch>/alias` is a symlink to `<scratch>/home` (another path to a refused directory); `--root <scratch>/nosuch`; Windows: `--root C:\`. Served: `--root <scratch>/workspaces/repo` (a devcontainer's shape). Unit tests of `root::refused_set` with an injected home, mount table and `statfs` result (below, task 2) | exit 2, `error[path]`, R1's messages (`/` → "not a filesystem root"; home and its parent → "not the home directory or one that holds it", with the resolved path; `nosuch` → `cannot serve`, as given); the served one prints its `serving` line |
| 3 | 1 | `vinex mcp --json`; `vinex mcp --json --root /` | exit 2; **stdout empty**; stderr R1's text refusals |
| 4 | 1 | `--root <scratch>/root`, then close stdin | stderr exactly `vinex mcp: serving <root> (vinex <version>)`; exit 0 within 5 s |
| 4a | 1 | one write of an `initialize` line and a `vinex_eval` `{"expr":"1 + 1"}` call line, then stdin closed at once | both responses, in order, the call's `structuredContent.value.display` `2`; exit 0 |
| 4b | 1 | `start_unread`, read the `serving` line, `close_stdout`, then send `{"jsonrpc":"2.0","id":1,"method":"ping"}` | exit 0 within 5 s; stderr only the `serving` line (no panic) |
| 5a | 1 | R5's `initialize`, `notifications/initialized`, `tools/list` (roadmap) | the `initialize` result exactly (instructions equal `vinex::tools::INSTRUCTIONS`); no response to the notification (`silent_for(300)`); `vinex_eval` listed with R7's `inputSchema` exactly and annotations `readOnlyHint: true`, `openWorldHint: false` |
| 5b | 4 | the same | **exactly six tools**, names in order `vinex_eval`, `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`, `vinex_inputs`; annotations: eval/get/check/inputs `readOnlyHint: true`; set and calc `readOnlyHint: false`, `destructiveHint: true`, `idempotentHint: true`; all `openWorldHint: false` |
| 5c | 5 | the same | `instructions` equal `vinex agent-instructions`' stdout; each `inputSchema` equal to SPEC §15.3's block for that tool |
| 6a | 1 | R5's `server/discover`; `tools/list` and a `vinex_eval` `{"expr":"1 + 1"}` call with `2026-07-28` `_meta` | the discover result exactly as R5; `ttlMs` `3600000` and `cacheScope` `"public"` on discover and list; `resultType` `"complete"` and `_meta["io.modelcontextprotocol/serverInfo"]` `{"name":"vinex","version":"<version>"}` on all three |
| 6b | 4 | 2026 `tools/list` | the six tools |
| 6c | 5 | `server/discover` | `instructions` equal `vinex agent-instructions`' stdout |
| 7 | 1 | `initialize` asking `2024-11-05`; `2025-03-26`; `2025-06-18` (three servers) | `protocolVersion` `2025-11-25`; `2025-11-25`; `2025-06-18` |
| 7a | 1 | R4's table, one request per row: (fresh server) `tools/call` `vinex_eval` without `_meta` before `initialize`; `ping` before `initialize`; then `initialize` at `2025-11-25`; a `vinex_eval` call with 2026 `_meta`, then one without; `ping` with 2026 `_meta`; `tools/list` with `_meta` version `20260728` (a number); `server/discover` without `_meta`; `initialize` with 2026 `_meta` | `-32602`; `{}`; (initialized); a result with `resultType`, then one without; `-32601`; `-32602`; `-32602`; `-32601` |
| 8 | 1 | `vinex_eval` `{"expr": "29 USD + 7%"}` (roadmap) | `isError: true`; `content[0].text` equals the stdout of `vinex eval "29 USD + 7%" --json` (through `common::vinex`) without its final `\n`, byte for byte; `structuredContent` equals it parsed, and the raw response line contains that text unchanged; code `unit-mismatch`, hint `to increase by 7%, write  29 USD * (1 + 7%)` |
| 9 | 4 | `vinex_set` `{"file": "pricing.vx", "assignments": {"churn": "3%/month"}, "get": ["ltv"]}` (roadmap) | `isError: false`; `values.ltv.value.display` `966.67 USD`, `values.ltv.was.display` `725 USD`, `written: false`; `pricing.vx` byte-identical |
| 10 | 3 | `vinex_get` with `file` `../outside.vx` (roadmap); `<scratch>/outside.vx` absolute; `../missing.vx` and `<scratch>/missing.vx`; Unix: `../locked.vx`, mode 000 | each `isError: true`, code `path`, message `` `<file as given>` is outside the root `<root>` ``, the same form whether the file exists, is missing or is unreadable; `SENTINEL_6b1f` in no output |
| 11 | 3 | `vinex_get` on `in/link.vx` → `../../outside.vx` (Unix), on `dirlink/x.vx` and on `dirlink/missing.vx` with `dirlink` → `<scratch>`; with `outdir` → `<scratch>/away` (a directory beside the root): `outdir/../outside.vx` (exists) and `outdir/../missing.vx` (doesn't) | `path`, `` `in/link.vx` resolves outside the root `<root>` `` (likewise the others, the missing ones included: the two `outdir/..` requests get the same message form); the target not named |
| 12 | 3 | `vinex_get` on `sub/../pricing.vx` and on `PRICING.VX` (macOS, Windows); a hard link `in/hard.vx` to `pricing.vx` read after `cat` of the original (macOS) | values as for `pricing.vx`; `file` as given |
| 13 | 3 | `vinex_get` `file` `-`; on Windows `\\localhost\c$\x.vx`, `C:x.vx`, `pricing.vx:s.vx`, and a missing file by its absolute path; a `file` with U+202E | `path`; on Windows no message holds `\\?\`; the U+202E shown as `\u{202e}` in `message`, exact in `file` |
| 14 | 4 | `vinex_calc` `{"file": "pricing.vx"}` after `vinex_set` with `write: true` | `set`: `written: true`; `calc`: `files[0].changes` the annotations; a second `calc`: `changes` `[]`; `vinex_check` → `ok: true` |
| 15 | 4 | `vinex_calc` `check: true` on a stale file; `vinex_calc` on `in/link-in.vx` → `pricing.vx` | `isError: false`, `changes` non-empty, file unchanged; then `path` "refusing to write through the symlink" |
| 16 | 3 | `--max-steps 100`, `vinex_eval` `{"expr": "SUM([1, 2, …, 300])"}` | `isError: true`, `resource`, message ends `restart vinex mcp with a higher --max-steps` |
| 17 | 3 | `--max-output 1K`, `vinex_get` `big` (a table) | `resource`, the output-limit message (`the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output`) |
| 17a | 4 | a generated 100,000-row table with a computed column, `vinex_set` `write: true` of its input, then `vinex_calc` | `isError: false`; `files[0].changes` 1,000 items, `changes_omitted` `99000`; the response under 64 KB; then CLI `vinex calc --check` exits 0 |
| 18 | 4 | `--timeout 200ms`, `vinex_calc` on a generated 200,000-row `prev()` model | `resource` within 2 s; file unchanged |
| 19 | 4 | server `--timeout 60s`; 20 `vinex_calc` calls on a 50,000-row model in one write | 3 or 4 `-32603` at once; every other call answered, in arrival order; waits up to 120 s |
| 20 | 4 | server `--timeout 60s`: `vinex_calc` on the 200,000-row model, `notifications/cancelled` for it after 100 ms; then `ping` | no response for the call within 5 s; `ping` answered; file unchanged |
| 20b | 4 | server `--timeout 3s`: `vinex_calc` on the 200,000-row model, then close stdin | exit 0 within 6 s; at most one response (`resource`); file byte-identical or fully rewritten (`calc --check` exit 0), never partial |
| 20c | 4 | `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=500`: `vinex_calc` on a stale `pricing.vx`, `notifications/cancelled` during the pause | no response for the call; the file written (`calc --check` exit 0) |
| 21 | 1 | `{"jsonrpc":"2.0","id":1,"method":` (truncated) then `\n`; bytes `ff fe 0a` | `-32700` each, **no `id` member**; then a `ping` is answered |
| 22 | 1 | after `initialize`: `[{"jsonrpc":"2.0","id":7,"method":"ping"}]`; `{"jsonrpc":"1.0","id":2,"method":"ping"}`; `{"jsonrpc":"2.0","id":1.5,"method":"ping"}`; `{"jsonrpc":"2.0","id":null,"method":"ping"}`; `{"jsonrpc":"2.0","id":true,"method":"ping"}`; `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_set","arguments":{"write":false,"write":true}}}`; `{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}`; a 2 MiB line `{"jsonrpc":"2.0","id":4,"method":"ping","params":{"pad":"xx…x"}}` | `-32600` each; with `id` `2` for `"1.0"` and `id` `3` for the repeated `write`; **no `id` member** for the others; the batch's message is `batches are not supported; send one message per line`; then a `ping` is answered |
| 23 | 1 | after `initialize` at `2025-11-25`: `{"jsonrpc":"2.0","id":1,"method":"resources/list"}`; `tools/call` `{"name":"vinex_explain","arguments":{}}`; `tools/call` `{"name":"vinex_eval","arguments":[]}`; `{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}`; `tools/list` with `_meta` version `2099-01-01` and `clientCapabilities` `{}` | `-32601`; `-32602` (message starts `` unknown tool `vinex_explain`; the tools are vinex_eval ``); `-32602`; `-32602`; `-32022` with `data` `{"supported":["2026-07-28"],"requested":"2099-01-01"}` |
| 23a | 3 | `tools/call` `vinex_calc` on a stale `pricing.vx` **without `id`**; `{"jsonrpc":"2.0","id":5,"result":{}}`; `{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"\ud800"}}}`; a last `ping` without `\n` before end of input; after `initialize` at `2025-06-18`, bytes `ff fe` then `ping` | no response, `pricing.vx` byte-identical; no response, one stderr line; `-32700` without `id`; the `ping` answered; no response to `ff fe` (a stderr line), the `ping` answered |
| 23b | 4 | call `1` (a slow `vinex_calc`) running: `notifications/cancelled` naming `"1"`; a `tools/call` with `id` `1` | call `1` still answered, exactly one response with `id` `1`; one stderr line for the duplicate, which isn't run |
| 24 | 4 | the five argument errors: `vinex_get` `{"names":["x"]}`; `vinex_set` `{"file":"p.vx","assignments":{"churn":"3%"},"wrte":true}`; `vinex_set` `{"file":"p.vx","assignments":{"seats":14}}`; `vinex_get` `{"file":"p.vx","names":[]}`; `vinex_set` `{"file":"p.vx"}` | `isError: true`, `usage`, messages `` vinex_get needs `file` ``; `` vinex_set has no argument `wrte` ``; `` `assignments.seats` must be text, not a number ``; `` `names` is empty ``; `nothing to set: give assignments or rates` |
| 25 | 4 | a write while another process changes the file between read and write (`VINEX_TEST_PAUSE_BEFORE_SAVE_MS`, a `debug_assertions`-only pause before `files::save`; the test rewrites the file meanwhile) — CLI `calc` and `vinex_calc` | `path`, `` changed since vinex read it ``; the other process's content kept |
| 26 | 4 | for cases 8, 9, 14: the CLI equivalent with `--json` | `structuredContent` byte-equal to its stdout |
| 27 | 5 | README | at least one `mcpServers` block; every `vinex@<v>` equals `CARGO_PKG_VERSION`; every `mcpServers` block and `claude mcp add` line contains `--root`; no absolute path in a block the README says to commit |

Roadmap acceptance: its five bullets are cases 1, 5a and 5b, 8, 9 and 10.

## Tasks

### Task 1: `eval` and the shared helpers move into `src/commands.rs`

**Files:**
- `src/commands.rs` (new)
- `src/main.rs` (modified)
- `src/lib.rs` (modified)
- `CLAUDE.md` (modified: layout row)

**What to implement:** create `vinex::commands` with `Surface`, `Output` and `eval` as in
R9. Move `cmd_eval` and every helper it and the other commands share (R9's list) from
`src/main.rs`, unchanged in behaviour, now writing through `&mut Output`: `JsonOut`
writes its parts to the `Output` (`Streams`: a `BufWriter` on the stdout lock, as today;
`Buffer`: appended to `json` until `limit` would be passed, then `overflowed = true` and
nothing more is kept); `eprint!`/`print!` text goes to the stream for `Streams` and is
dropped for `Buffer`. The `--markdown` stdin flag moves with `load`. `get`, `set`,
`check`, `calc` and `inputs` stay in `src/main.rs` and call the moved helpers with
`&mut Output::cli()`. `_surface` is accepted but unread until phase 3. Add the layout
row `| src/commands.rs | the commands as library functions writing to an Output (CLI streams or an MCP buffer) |`.
This is a refactor: the existing suite is the test; one new unit test pins `Buffer`'s
limit.

**Acceptance criteria:**
- [x] The whole existing suite passes unchanged (no test edited).
- [x] `vinex eval "29 USD + 7%" --json` stdout is byte-identical to before the move
  (captured before, compared after); likewise `vinex eval "1 + 1"` text and a
  `vinex eval x -f examples/pricing.vx` error case.
- [x] Unit test: `Output::buffer(10)` given a 25-byte report keeps ≤ 10 bytes and
  `overflowed()` is `true`; `Output::buffer(100)` keeps all 25 and `false`.
- [x] Timing (N×M: the streamed JSON path, unchanged walk): `vinex get --json` of the
  100,000-row table used by the perf cases and `vinex eval -f <that model> --json "t"`:
  time and peak memory within 10% of before the move; numbers in the Handover.

### Task 2: `src/root.rs` — the root and the refused set

**Files:**
- `src/root.rs` (new)
- `src/lib.rs` (modified)
- `Cargo.toml` (modified, only if the Windows profile fallback needs `windows-sys`
  features `Win32_UI_Shell`, `Win32_System_Com`)
- `CLAUDE.md` (modified: layout row)

**What to implement:** R2 and R9's `root` API: `file_id` (Unix `dev`/`ino`; Windows
volume serial and `FileIdInfo`), `Root`, `display_path` (strip `\\?\` and
`\\?\UNC\` → `\\`), the home lookup (env first, then OS), `parse_mountinfo` (with octal
unescaping), `mount_point_of` (longest component-wise prefix), `windows_drives`
(`drvfs`, or `9p` with `aname=drvfs`), `refused_set`, and `open_root` combining them
(macOS/BSD: `statfs` for `M`; Linux: `/proc/self/mountinfo`; Windows:
`GetVolumePathNameW`; WSL only where `/proc/self/mountinfo` lists drives). Refusals carry
R1's codes and messages. Unit tests with a fake `Fs` (ids by a table, children by a
table). Layout row: `| src/root.rs | vinex mcp's root: identity, the refused set (D6), path display; request paths from phase 3 |`.

**Acceptance criteria:**
- [x] `parse_mountinfo` reads R2's two example lines: points `/mnt/c` and `/c`, types
  `9p` and `drvfs`, `aname=drvfs` in the first's super-options; `\040` becomes a space.
- [x] `mount_point_of("/home/vscode", [/, /workspaces/repo, /proc])` is `/`;
  `mount_point_of("/tmpx/a", [/, /tmp])` is `/` (component-wise, not string prefix).
- [x] `windows_drives` returns `/mnt/c` for a `9p … aname=drvfs` line and `/c` for a
  `drvfs` line, and nothing for a `9p` line without `aname=drvfs`.
- [x] `refused_set`, macOS shape (`H` = `/Users/alice`, `M` = `/System/Volumes/Data`,
  `/System/Volumes/Data/Users` with `/Users`' id): `/System/Volumes/Data`,
  `/System/Volumes`, `/System`, `/Users`, `/Users/alice`, `/` refused;
  `/System/Volumes/Data/Users/alice/p` served.
- [x] Devcontainer shape (`H` = `/home/vscode`, `M` = `/`, `/workspaces/repo` its own
  mount): `/workspaces/repo` served; `/home`, `/` refused.
- [x] WSL shape (`C:` as `9p aname=drvfs` at `/mnt/c`, `D/Users` children `alice`,
  `Public`): `/mnt`, `/mnt/c`, `/mnt/c/Users`, `/mnt/c/Users/alice`,
  `/mnt/c/Users/Public` refused (Windows message); `/mnt/c/Users/alice/p` served. The
  same drive at `/c`: `/c/Users/alice` refused.
- [x] `display_path(r"\\?\C:\Users\a")` is `C:\Users\a`; `r"\\?\UNC\srv\sh\p"` is
  `\\srv\sh\p`; a Unix path is unchanged.
- [x] No home known (fake env with neither variable and a failing OS lookup): only the
  no-parent rule applies, and `open_root` reports the stderr note.
- [x] Windows code compiles under the gate's Windows clippy; its behaviour first runs in
  CI at phase 2 (Handover says so).
- [x] Timing (N×M: one start × a mount table of M lines, and a `Users` directory of P
  profiles): `parse_mountinfo` + `mount_point_of` on a 10,000-line table < 50 ms debug;
  `refused_set` with 1,000 WSL profiles < 100 ms debug; recorded in the Handover.

### Task 3: `vinex mcp` starts, refuses, serves until end of input; the E2E test, red

**Files:**
- `src/mcp.rs` (new: `Config`, `Server` stub, `serve`, `serve_stdio`)
- `src/main.rs` (modified: the `mcp` subcommand)
- `src/lib.rs` (modified)
- `tests/mcp.rs` (new: the whole case table and `PENDING`)
- `tests/common/mod.rs` (modified: `Mcp` without schema validation yet; `validate` skips `mcp`)

**What to implement:** clap gains `Mcp { #[arg(long)] root: Option<PathBuf> }`. In
`run()`, when the subcommand is `mcp` (the first argument that isn't an option or a
global option's value), clap errors and refusals are text whatever `--json` says;
`--markdown` is `error[usage]` (text). `open_root` (task 2) → refusals on stderr, exit 2;
else the `serving` line on stderr and `serve_stdio`. Limits for the server: R7 (timeout
default 30 s). `serve` reads lines per R3 (1 MiB cap streaming, `\r`, blank lines, last
line without `\n`) and, in this task, answers nothing; exits 0 at end of input and when a
write fails. Write the **whole** E2E table of this file into `tests/mcp.rs` with
`PENDING` listing every case not delivered by this task (cases 1–4 delivered here; 4a,
4b, 5a, 6a, 7, 7a, 8, 21–23 stay pending until tasks 5–6, plus the 25 ids above).

**Acceptance criteria:**
- [x] Case 1: `vinex mcp` in `/` → exit 2, stderr exactly
  `error[usage]: vinex mcp needs --root <dir>, the directory whose files its tools may read and write\n  hint: vinex mcp --root /path/to/project\n`, stdout empty.
- [x] Case 2 passes on macOS (and compiles for Windows; its Windows rows run in CI from
  phase 2).
- [x] Case 3: `vinex mcp --json` and `vinex mcp --json --root /` → exit 2, stdout empty,
  text refusals on stderr. `vinex mcp --bogus --json` → exit 2, `error[usage]` as text.
- [x] Case 4: stderr exactly `vinex mcp: serving <root> (vinex <version>)\n`, exit 0
  within 5 s of closing stdin.
- [x] `tests/contract.rs` case 1a still passes (only `tests/common/mod.rs` names the
  binary).
- [x] The E2E test is green with `PENDING` holding exactly the not-yet-delivered ids;
  removing one pending id from `PENDING` makes it fail (checked once, by hand).
- [x] Timing (N×M: one 64 MiB line × the streaming reader): discarded in < 2 s debug with
  the process's peak RSS growing < 8 MiB; recorded.

### Task 4: The MCP schemas, vendored, and every line validated

**Files:**
- `tests/mcp/schema-2025-06-18.json` (new)
- `tests/mcp/schema-2025-11-25.json` (new)
- `tests/mcp/schema-2026-07-28.json` (new)
- `tests/common/mod.rs` (modified: `Mcp` validates every line)
- `tests/mcp.rs` (modified: the validator's own test)

**What to implement:** download the three `schema/<rev>/schema.json` files from
`modelcontextprotocol/modelcontextprotocol` (record the commit SHA and the repository's
licence in the commit body), and have `Mcp` validate each stdout line as described above
(revision chosen per response; `boon`). A failing validation fails the calling test with
the line and boon's error.

**Acceptance criteria:**
- [x] A test in `tests/mcp.rs` (`mcp_validator_rejects_a_null_id`): the validator
  rejects `{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"x"}}` and
  accepts `{"jsonrpc":"2.0","error":{"code":-32600,"message":"x"}}` under 2025-11-25 and
  2026-07-28; it rejects a 2026-07-28 `DiscoverResult` without `ttlMs`; under
  2025-06-18 it rejects an error without `id`.
- [x] The three files are byte-identical to upstream at the recorded commit (SHA-256 of
  each in the Handover).

### Task 5: Framing, both eras, and the protocol methods

**Files:**
- `src/mcp.rs` (modified)
- `src/tools.rs` (new: the table with `vinex_eval`, `INSTRUCTIONS`, `tools_list_json`)
- `src/lib.rs` (modified)
- `tests/mcp.rs` (modified: `PENDING`)
- `CLAUDE.md` (modified: layout rows for `src/mcp.rs`, `src/tools.rs`, `tests/mcp.rs`)

**What to implement:** R3's JSON reading (repeated keys, depth 128, lone surrogates,
ids), R4's era table, R5's `initialize`, `server/discover`, `ping`, `tools/list` with
exact results, notifications (never answered, never run), and R6's errors — without the
deferred rows. `tools/call` dispatch checks `name`/`arguments` (`-32602` rows) and, for
`vinex_eval`, answers a placeholder until task 6 (no `vinex_eval` run yet). Response
lines are built as text with R3's escaping; `serve` writes each `handle_line` result and
the `take_log` lines. Layout rows:
`| src/mcp.rs | the MCP server: JSON-RPC lines, protocol eras, dispatch, the stdio loop |`,
`| src/tools.rs | the MCP tool table, argument checking, the agent instructions |`,
`| tests/mcp.rs | M5 acceptance test: the MCP server through the binary |`.

**Acceptance criteria:**
- [x] Cases 4b, 5a, 7, 21, 22 and 23 pass and leave `PENDING`; case 6a's discover and
  list parts and case 7a's non-call rows pass in unit tests of `Server::handle_line`.
- [x] Unit tests (in `src/mcp.rs`): `{"a":1,"\u0061":2}` → `-32600`; 129 nested arrays →
  `-32700` and 128 → read; `"\ud800"` → `-32700`; ids `"1"` and `1` are echoed with
  their types; `{"jsonrpc":"2.0","id":1,"id":2,"method":"ping"}` → error with no `id`
  member; a notification `tools/call` returns no lines.
- [x] No response line contains `"id":null` (asserted in the `Mcp` helper for every line).
- [x] Timing (N×M: 100 requests × 1 MiB each — a `ping` whose `params` holds a 1 MiB
  text — through the binary): < 5 s debug; one object of 50,000 distinct keys (≈ 1 MiB):
  < 200 ms debug in a unit test of the reader; 4,000 sibling arrays 128 deep in one
  line: < 500 ms debug. Recorded.

### Task 6: `vinex_eval` over MCP

**Files:**
- `src/tools.rs` (modified: argument checking, `call`)
- `src/mcp.rs` (modified: `tools/call` runs the tool inline, per-call limits, panic backstop)
- `src/commands.rs` (modified: anything `eval` needs for the `Buffer` path)
- `tests/mcp.rs` (modified: `PENDING`)

**What to implement:** R7: argument checks (the table, including the temporary `file`
refusal), `limits::set` per call, `commands::eval(&mut Output::buffer(max_output),
Surface::Mcp, expr, None, true)` (in this phase `max_output` is `usize::MAX`: the flag,
the 4M default and its `resource` result are phase 3's), the result per R5 with the
report spliced raw into `structuredContent` and string-encoded into `content`, `isError`
from `ok`, 2026 framing when the request had modern `_meta`, and `catch_unwind` →
`internal` result.

**Acceptance criteria:**
- [x] Cases 4a, 6a, 7a and 8 pass and leave `PENDING`; `PENDING` now holds exactly the
  25 ids listed above.
- [x] Unit tests (in `src/tools.rs`): R7's five argument rows give those messages and
  hints, `isError: true`, `file` `null`.
- [x] `vinex_eval` `{"expr":"1 + 1"}` → `isError: false`, `structuredContent.value.display`
  `"2"`, `content[0].text` parses to `structuredContent`.
- [x] A call with `--max-steps 100` and `SUM` of 300 items → `isError: true`,
  `resource`, message ending `raise the limit with --max-steps` (the CLI's wording; case
  16, still pending, expects phase 3's).
- [x] Timing (N×M: 1,000 sequential calls × a trivial expression; 100 calls × a
  100,000-item value): 1,000 `vinex_eval` `"1 + 1"` calls through the binary in < 2 s
  debug; 100 calls of `SEQUENCE(100000)` each within the CLI's
  `vinex eval "SEQUENCE(100000)" --json` time + 10%. Recorded.
- [x] **Author's check (U1, not a gate):** in a scratch project,
  `claude mcp add --scope project vinex -- <abs path to target/debug/vinex> mcp --root .`
  then `claude mcp list` shows `vinex` connected (no model call); record which era Claude
  Code used (from a `VINEX_MCP_TRACE`-free stderr capture: run the server under a wrapper
  script that tees stdin to a scratch file) in the Handover. Remove the scratch project
  afterwards.

### Task 7: SPEC

**Files:**
- `SPEC.md` (modified)

**What to implement:** R10, exactly: §15 replaced (intro, §15.1–15.4, §15.7 with R8's
text), §14 intro, §14.1 row, §14.6 first bullet and resource table, §12.1 `usage` and
`path` rows.

**Acceptance criteria:**
- [x] `cargo run -q -- calc --check SPEC.md` passes; the spec conformance tests pass.
- [x] SPEC §15.7's snippet equals `vinex::tools::INSTRUCTIONS` (checked by eye now; phase
  5 adds the test).
- [x] `grep -n 'vinex_explain\|vinex_query\|vinex_add_row\|vinex_delete_row\|vinex_import' SPEC.md`
  finds nothing in §15.

## Phase acceptance

- [x] Every task's criteria ticked; cases 1, 2, 3, 4, 4a, 4b, 5a, 6a, 7, 7a, 8, 21, 22,
  23 pass; `PENDING` holds exactly
  `5b 5c 6b 6c 9 10 11 12 13 14 15 16 17 17a 18 19 20 20b 20c 23a 23b 24 25 26 27`.
- [x] Every commit green on its own: `git rebase --exec '<gate>' <phase base>`.
- [x] SPEC updated (task 7); `calc --check SPEC.md` passes.
- [x] Timings recorded (tasks 1, 2, 3, 5, 6).
- [x] **New CI checks: none.** No push in this phase; the draft pull request opens in
  phase 2, where these tests first run on Linux and Windows.
- [x] Adversarial review in `reviews/m5-agents-mcp/phase-01-thin-path.md` (a fresh
  reviewer, given `git diff <first>^..<last>`, this file and SPEC §12.1, §14, §15); all
  blockers and should-fix findings resolved; fix re-review if there were blockers.
- [x] User-visible deviations from this plan listed for the human.

## Handover

### Commits

`5e84035..911e328` on `feat/mcp-server` (base `5e84035`, the plans):

| Commit | Task |
|---|---|
| `9a9daeb` refactor(commands): move eval and the shared helpers into the library | 1 |
| `ea3f37a` feat(mcp): the root and the refused set | 2 |
| `014c7ab` feat(mcp): vinex mcp starts, refuses roots and reads lines; the E2E test | 3 |
| `0987051` test(mcp): validate every server line against MCP's published schemas | 4 |
| `7e9394d` feat(mcp): framing, both protocol eras and the protocol methods | 5 |
| `bddaf6c` feat(mcp): vinex_eval over MCP | 6 |
| `911e328` docs(spec): §15, the MCP server as phase 1 serves it | 7 |

No push (phase 2 opens the draft pull request). New CI checks: none.

### Gate (per commit)

`git rebase --exec /private/tmp/m5p1/gate.sh 5e84035`: PASS on all 7 commits. The gate:
`set -euo pipefail`; `cargo nextest run && cargo clippy --all-targets -- -D warnings &&
cargo fmt --all -- --check && cargo run -q -- calc --check SPEC.md && python3 -I
scripts/oracle.py --check tests/builtins/ && cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings && echo PASS`, logged to a file per commit.

The Windows code (`FILE_ID_INFO` identity, `GetVolumePathNameW`, the
`SHGetKnownFolderPath` profile fallback, case 2's Windows rows) only compiles here
(the Windows clippy); it first runs in CI at phase 2.

### Tests

`cargo nextest run`: 768 at the base, then 768, 776, 778, 779, 791, 800, 800 after each
commit; all pass. `tests/mcp.rs`: `m5_acceptance` (cases 1, 2, 3, 4, 4a, 4b, 5a, 6a, 7,
7a, 8, 21, 22, 23 pass; `PENDING` = `5b 5c 6b 6c 9 10 11 12 13 14 15 16 17 17a 18 19 20
20b 20c 23a 23b 24 25 26 27`, each asserted to still fail), `mcp_validator_rejects_a_null_id`,
`a_crash_fails_the_test_even_in_a_pending_case`. Putting `4a` back in `PENDING` fails
the test with `case 4a now passes — remove it from PENDING` (checked by hand).
The E2E passed 60 runs in a row after case 4b's fix (Deviations).

Vendored schemas (`tests/mcp/`, `schema/<rev>/schema.json` of
modelcontextprotocol/modelcontextprotocol at `f440e1ea5997b8d47a736435652f99ccb7b5eeed`,
unchanged), SHA-256:
- `schema-2025-06-18.json`: `af845e7e5b9d27107d1690f0936022546177a1403e63ffb11470135b296a2e01`
- `schema-2025-11-25.json`: `268a5f82ba70fd7e4b6dc4aa1e64f116f74b4d0edcb69dc046829c79dd4e97e7`
- `schema-2026-07-28.json`: `2e3a8972df2154523045cd33e388f8856b3505cbcd7d38d048f3cd3cf6c5d937`

### Timings

All debug builds, macOS (Apple silicon), wall-clock.

| Task | Shape | Result | Target |
|---|---|---|---|
| 1 | `get share.vx t --json`, 100,000-row table, 5 runs | before 7.18–7.25 s, 235–238 MB; after 7.12–7.15 s (one cold 7.83 s), 236 MB | ±10% |
| 1 | `eval -f share.vx t --json`, 5 runs | before 7.18–7.19 s, 236 MB; after 7.12–7.14 s, 236 MB | ±10% |
| 1 | `eval "29 USD + 7%" --json`, `eval "1 + 1"`, `eval x -f examples/pricing.vx` | byte-identical stdout and stderr to the base | identical |
| 2 | `parse_mountinfo` + `mount_point_of`, 10,000-line table | 14–23 ms | < 50 ms |
| 2 | `refused_set`, 1,000 WSL profiles | 0.5–1.0 ms | < 100 ms |
| 3 | one 64 MiB line (stdin) | 0.18–0.19 s; peak RSS 6.5 MB vs 5.2 MB for empty stdin (+1.3 MB) | < 2 s, < +8 MiB |
| 5 | 100 `ping`s, each line exactly 1 MiB, after `initialize` | 0.76–0.77 s (1.90 s cold) | < 5 s |
| 5 | reader, one object of 50,000 keys (1.0 MB) | 98–101 ms (unit test `a_line_of_50000_keys_is_read_quickly`) | < 200 ms |
| 5 | reader, 4,000 sibling arrays 128 deep (1.0 MB) | 99–111 ms (unit test `a_line_of_4000_arrays_128_deep_is_read_quickly`) | < 500 ms |
| 6 | 1,000 `vinex_eval` `"1 + 1"` calls | 0.90 s piped; 0.92 s waiting for each answer | < 2 s |
| 6 | 100 `vinex_eval` calls of a 100,000-item list (12 MB report each), stdout to `/dev/null` | 234.6 s = 2.35 s a call; CLI `vinex eval <same> --json` 2.14–2.19 s: +8.6% | CLI + 10% |

Task 6's large call, measured: the evaluation and report take what the CLI takes
(2.07 s); encoding the report as a JSON string took 220 ms with `str::replace` and
`serde_json` in a debug build, 100 ms with the plain loop now in `string_body`. The
response line is no longer escaped a second time (the report already is). Peak RSS of
the 100-call run: 352 MB, against 58 MB for the CLI: a call holds the report, its string
encoding and the line (about 26 MB) at once, plus the allocator's retention. Phase 3's
`--max-output` (4M by default) bounds this. Every one of the 100 answers' `content[0].text`
equalled the CLI's stdout.

### Author's check (U1)

Claude Code 2.1.339. In a scratch project under `/private/tmp` with a scratch
`CLAUDE_CONFIG_DIR`: `claude mcp add --scope project vinex -- <wrapper> --root .`, where
the wrapper runs `target/debug/vinex mcp` and tees its stdin, stdout and stderr to scratch
files. `claude mcp list` first showed `⏸ Pending approval`; with the scratch project
trusted and `vinex` enabled in the scratch config (`hasTrustDialogAccepted`,
`enabledMcpjsonServers`), it showed `vinex: … - ✔ Connected`. No model call (the scratch
config holds no credentials).

**Era: 2026-07-28.** Claude Code sent `server/discover` (id `"server-discover-probe-1"`)
with `_meta` `io.modelcontextprotocol/protocolVersion` `"2026-07-28"`,
`clientInfo` and `clientCapabilities` `{"roots":{"listChanged":true},"elicitation":{…}}`,
then `tools/list` with the same `_meta` (id `0`); no `initialize`. The server answered
both in the 2026 framing; stderr held only the serving line. The scratch project and
config were removed.

### Deviations

User-visible:
1. **An `id` the reader can't hold** (`1e400`, out of `f64`'s range) makes the line
   `-32700` without `id` (serde_json refuses the number), not R6's `-32600`.
2. **`vinex mcp --markdown`** says ``--markdown applies to stdin (`-`) only; vinex mcp
   reads no file from stdin`` (a text `error[usage]`, exit 2).
3. **`--timeout`'s help** reads ``[default: none; for each call of `vinex mcp`: 30s]``.

Internal:
4. **`SEQUENCE` isn't a built-in**: task 6's large-value timing used a 100,000-item
   list literal (`[1, 2, …, 100000]`, a 688,895-byte expression) under the same CLI
   comparison; the `--max-steps 100` check used `SUM` of a 300-item literal (`resource`,
   `the expression needs more than 100 evaluation steps; raise the limit with --max-steps`).
5. **Dependencies:** `serde_core` (already in the graph, under serde_json) is a direct
   dependency for the reader's `Visitor`; serde_json's `unbounded_depth` moved from the
   dev-dependency to the normal one (the reader counts depth to 128 itself; serde_json's
   own limit is 127). No new crate; `Cargo.lock` gains only the edge.
6. **`tools.rs` has a test-only switch** (`#[cfg(test)] PANIC_NEXT_CALL`) so the panic
   backstop is tested through `handle_line`.
7. **Case 4b pings until the server exits** (up to 50 pings, 100 ms apart) instead of one
   ping: about one run in fifteen the first answer was written while the closed pipe's
   read end was still held (the server, sampled, was back reading stdin with its stdout
   peerless). Serialising the test's spawns didn't stop it; the cause is not proven. The
   case still fails when the server ignores a failed write (checked by breaking it).
8. **U1 ran through a wrapper** and a scratch Claude config in which the scratch project
   was trusted and the server enabled (a project-scope server is otherwise only "Pending
   approval", not started).

### Review

`reviews/m5-agents-mcp/phase-01-thin-path.md`: 0 blockers, 3 should-fix, 5 nits. All
fixed or worded in `fd0a558` (gate PASS, 805 tests) and the docs commit after it; no
re-review (no blockers). User-visible changes from the fixes:
- a `HOME` (`USERPROFILE`) that isn't a directory now refuses to start (`error[path]`,
  exit 2);
- a number argument's hint quotes it only when it is an exact integer, otherwise
  `write the number as text, in quotes`;
- SPEC §15.1/§15.2 now say: a closed stdout ends the server at its next response; ids
  are written without a fraction or an exponent; a number beyond binary64 anywhere makes
  the line `-32700`.
