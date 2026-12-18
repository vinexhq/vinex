# Phase 3: Reading tools and paths

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), runs `vinex mcp --root
<dir>`: a [Model Context Protocol](https://modelcontextprotocol.io) server on stdio. It
serves six tools that do what the six CLI commands do and return the same JSON
(`--json`, schema 1). A request can't reach outside its project root. The human signed
off the design, `plans/m5-agents-mcp.md`, on 2026-12-12 (draft 3, `fa2b2e3`), with every
recommendation. This file holds everything phase 3 needs; you don't have to read the
design or the other phase files.

Phase 3 makes the server useful for **reading** a project:
- three new tools, `vinex_get`, `vinex_check` and `vinex_inputs`, and `vinex_eval` with a
  `file`;
- the **request-path rules**: every `file` a request names resolves to a file inside the
  root, compared by file identity. Nothing outside the root is read, and the answer
  never tells whether a path outside the root exists;
- the MCP wording of the hints that name CLI syntax;
- `--max-output` (default `4M`) and D15's caps on long report lists;
- the wire rules that need no worker thread (notifications never run, client responses
  ignored, and the rest of the "Wire rows" below).

Writing tools (`vinex_set`, `vinex_calc`), the worker thread, cancellation and the
changed-since-read check are phase 4's work.

**Depends on:** phases 1 and 2, with their reviews resolved.

### What exists when this phase starts

Phases 1 and 2 left the branch `feat/mcp-server` in this state, with a **draft pull
request** open (phase 2). If the code differs in a name, use what is there and note the
difference in the Handover.

- **`src/commands.rs`**. `eval` and the helpers every command shares were moved out of
  `src/main.rs` into it. They write to an `Output`: stdout/stderr streams for the CLI
  (behaviour unchanged, still streamed), or for MCP a buffer capped at a byte limit. A
  `Surface` (`Cli` or `Mcp`) is passed to the commands for wording.
  - `get`, `check`, `inputs`, `set` and `calc` are **still in `src/main.rs`**.
- **`src/mcp.rs`**. It holds `Server::handle_line(&mut self, &[u8]) -> Vec<String>`, the
  synchronous core, and `serve_stdio`, which wraps it. Calls run inline on the reader
  thread; there is no worker yet. It also has:
  - framing;
  - both revisions: `2026-07-28` per request, and `initialize` at `2025-11-25` or
    `2025-06-18`;
  - `initialize`, `server/discover`, `ping` and `tools/list`;
  - the JSON-RPC error table;
  - one tool, `vinex_eval`, without `file`.
- **`src/root.rs`**. It holds the root checks run at start, including D6's whole refused
  set, and the root's resolved path and identity:
  - Unix: device and inode;
  - Windows: the volume serial and the 128-bit `FileIdInfo` from
    `GetFileInformationByHandleEx`.

  A request's `file` is not yet handled, because `vinex_eval` has no `file`.
- **Tool table.** It is in `src/tools.rs` if phase 1 created that file, otherwise in
  `src/mcp.rs`. Task 2 settles this.
- **`tests/mcp.rs`**. It is the feature's E2E test, with a `PENDING` list: the test
  asserts that every case in `PENDING` still fails, and it fails when one passes.
- **`tests/common/mod.rs`**. It gains `Mcp`, which spawns `vinex mcp` with piped stdio in
  a scratch directory and gives:
  - `call(request) -> Json`, which waits up to 10 s, or a given time, for the response
    with that `id`;
  - `send_raw(bytes)`;
  - `notify(json)`;
  - `silent_for(ms)`, which asserts that no line arrives;
  - `close() -> Out`, which closes stdin, waits up to 5 s for the exit, and returns the
    exit code, stdout and stderr.

  Every line the server writes is validated against MCP's vendored JSON schema for the
  revision that served it (`tests/mcp/schema-*.json`). Every `structuredContent` is
  validated against the closed overlay of `schema/v1.json`.

**Base:** the last commit of phase 2 on `feat/mcp-server`, after its review was resolved.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Use strict TDD, one test at a time; each test
  is seen failing, for the right reason, before it passes.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>`, the
  configured identity (Vinicius Dacal), trailer `Co-Authored-By: Claude Opus 5.5
  <noreply@anthropic.com>` (the `-s` sign-off goes after it). Never use a bare
  `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`.
  Save it as a script outside the repository. Before relying on it, see it exit
  non-zero with one step made to fail. Its output goes to the log, never through
  `tail`/`head`:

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

  Commit with `<gate> && git commit -s …`. Before the review, check every commit of the
  phase with `git rebase --exec '<gate>' <phase base>`.
- **Windows-only code.** The Windows tests (`#[cfg(windows)]`) run only on CI's Windows
  gates job. Write a test like that first. Push it on a temporary commit to the draft PR,
  see it fail there, drop the commit (force-push with a lease), and record the run URL in
  the Handover. Wherever possible, make the logic a pure function that takes the
  platform as a parameter, so it can be unit-tested on every OS: the step-1 refusals and
  the `\\?\` display below are pure string logic.
- **No new crate.** Every Windows call used here (`GetFinalPathNameByHandleW`,
  `GetFileInformationByHandleEx`) is in `windows-sys`'s `Win32_Storage_FileSystem`,
  which is already enabled.
- **No panics on user input** (policies.md). Malformed arguments, paths and lines give
  vinex errors or JSON-RPC errors.
- **Performance** (policies.md, N × M): every task whose code walks a collection names
  its shape and target time below. The implementer times it before review and records
  the numbers in the Handover. Debug builds, best of 3.
- **SPEC in the same phase.** Task 7 writes the SPEC text for what this phase delivers.
- **CI.** This phase adds **no new CI check**. When the review is resolved, push to the
  draft PR, read the run (`gh run view <id>`), and record the run URL and per-job
  results in the Handover. All three OS gates jobs and the fuzz job must be green.
- **Human gates:** none in this phase. H2 (npm's first publish, after phase 2) may still
  be pending; it doesn't block this phase. H3 (client checks) comes after phase 5.
  Agents never publish, dispatch a workflow, approve an environment or hold a
  credential.
- At the end of the phase, list user-visible deviations from this plan for the human,
  in one short message.

## Reference material (inline)

### The tools this phase adds

| Tool | Runs | Writes | `title` (wording, not contract) |
|---|---|---|---|
| `vinex_eval` (now with `file`) | `vinex eval <expr> [-f <file>]` | never | Evaluate an expression |
| `vinex_get` | `vinex get <file> <name>…` | never | Read values from a file |
| `vinex_check` | `vinex check <file> [--overrides]` | never | Check a file |
| `vinex_inputs` | `vinex inputs <file>` | never | List a file's inputs |

All four tools have these annotations: `"readOnlyHint": true`,
`"openWorldHint": false`. Their `outputSchema` is the open envelope:

```json
{"type": "object",
 "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
 "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                "errors": {"type": "array"}, "warnings": {"type": "array"}},
 "required": ["schema", "ok", "errors", "warnings"]}
```

`tools/list` lists the tools in this order: `vinex_eval`, `vinex_get`, then
`vinex_check`, `vinex_inputs`. Phase 4 inserts `vinex_set` after `vinex_get` and
`vinex_calc` after `vinex_check`, so the final order is `vinex_eval`, `vinex_get`,
`vinex_set`, `vinex_check`, `vinex_calc`, `vinex_inputs`.

The exact `inputSchema`s follow (JSON Schema 2020-12). The `description`s of properties
are wording, not contract:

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
{"name": "vinex_check", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "overrides": {"type": "boolean", "default": false, "description": "Also list every per-row override"}
  },
  "required": ["file"],
  "additionalProperties": false}}
{"name": "vinex_inputs", "inputSchema": {
  "type": "object",
  "properties": {"file": {"type": "string", "description": "A .vx or Markdown file under the root"}},
  "required": ["file"],
  "additionalProperties": false}}
```

Choices behind these schemas:
- **`file` is singular.** On the CLI, `check` takes several files. Over MCP one call is
  one file, but the result keeps the CLI's shape: `files: [ … ]` with one entry.
- **Values are text, never JSON numbers.** A JSON number goes through binary floating
  point in most clients.
- **`additionalProperties: false`:** a typo (`"overides": true`) is refused, never
  ignored.
- **No `-`** (stdin carries the protocol), no `--markdown`, and no limit arguments:
  limits are server flags only (D5).

### Results

- **`structuredContent`** is exactly the report the command prints with `--json` (SPEC
  §14.3), for the same file and arguments, with two exceptions: the wording of the
  "MCP wording" table below, and the capped lists. The file is named **as given** in
  the request.
- **`content`** is one item, `{"type": "text", "text": "<the same JSON>"}`; the text
  parses to `structuredContent`.
- **`isError`** is `true` exactly when `ok` is `false`. That covers:
  - an error in the file or in a value asked for (exit 1 on the CLI);
  - a request-level error (exit 2): `usage`, `path`, `limit`, `resource` or `internal`.

  The error's `code` and `hint` are in `structuredContent.errors[]`.
- **Long report lists are capped (D15).** A by-product list longer than **1,000** items
  keeps its first 1,000, in the CLI's order. The object holding it gains
  `<list>_omitted`, the number left out, **only when that number is above 0**. (This is
  unlike `cause_omitted`, which is always present.) So a result whose lists are short is
  byte-equal to the CLI's JSON. The capped lists are:
  - `errors` and `warnings` in the envelope (`errors_omitted`, `warnings_omitted`);
  - a diagnostic's `names` (`names_omitted`);
  - `changes` in a file entry (`changes_omitted`). `vinex_check` emits `files[0].changes`,
    one entry per stale annotation, so the cap applies to it in this phase. Phase 4
    applies the same cap to `vinex_calc`.

  `errors_omitted` follows `errors` and `warnings_omitted` follows `warnings` in the
  envelope. Inside a diagnostic and a file entry, keys stay sorted as today, so
  `names_omitted` follows `names` and `changes_omitted` follows `changes`.
- **What the call asks for is never cut:** a value, a list, a table or a column;
  `vinex_inputs`' `inputs`; and `vinex_check`'s `overrides` with `overrides: true`. Such
  a result is either whole or refused by `--max-output` with `error[resource]`.
- The CLI never caps.

Today's shapes, through the CLI at `477a053`. Over MCP, `file` is the path as given:

```
$ vinex get examples/pricing.vx ltv --json
{"schema":1,"ok":true,"errors":[],"warnings":[],"values":{"ltv":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}}
$ vinex check examples/pricing.vx --json
{"schema":1,"ok":true,"errors":[],"warnings":[],"files":[{"changes":[],"file":"examples/pricing.vx","ok":true,"written":false}]}
$ vinex inputs examples/pricing.vx --json      (first entry)
{"schema":1,"ok":true,"errors":[],"warnings":[],"inputs":[{"col":1,"description":null,"file":"examples/pricing.vx","line":6,"name":"price","section":"Assumptions","value":{…}}, …]}
```

How the caps look today, on generated files:
- A table whose computed column errs in every row (`| v | e = v / 0 |`, N rows) gives
  **one** error whose `names` has N cells.
- N declarations `x<i> = 1 / 0` give N errors, each with one name.
- N stale annotations give N `stale-annotation` warnings and N entries in
  `files[0].changes`.

### Argument errors

Arguments are checked before anything is read, in this order:
1. an unknown argument (the first one in the object's order);
2. a missing required argument (in the schema's order);
3. a wrong type (in the object's order);
4. an empty `names`.

The first failure is the result: a `usage` request-error, `isError: true`, with `file`
`null` in the diagnostic. Its shape:

```json
{"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"usage","col":null,"file":null,"hint":"its arguments are file (text) and names (a list of text)","line":null,"message":"vinex_get needs `file`","names":[],"severity":"error"}],"warnings":[]}
```

| Arguments | `message` | `hint` |
|---|---|---|
| `vinex_get` `{"names":["x"]}` | ``vinex_get needs `file` `` | `its arguments are file (text) and names (a list of text)` |
| `vinex_get` `{"file":"p.vx","names":[]}` | `` `names` is empty `` | `give at least one name or expression` |
| `vinex_get` `{"file":"p.vx","names":"ltv"}` | `` `names` must be a list of text, not a text `` | `its arguments are file (text) and names (a list of text)` |
| `vinex_eval` `{}` | ``vinex_eval needs `expr` `` | `its arguments are expr (text) and file (text)` |
| `vinex_check` `{"file":"p.vx","overides":true}` | ``vinex_check has no argument `overides` `` | `its arguments are file (text) and overrides (true or false)` |
| `vinex_check` `{"file":"p.vx","overrides":"yes"}` | `` `overrides` must be true or false, not a text `` | `its arguments are file (text) and overrides (true or false)` |
| `vinex_inputs` `{"file":7}` | `` `file` must be text, not a number `` | `write it as text: "7"` |

The JSON type names used in messages are: `a number`, `a text`, `true or false`,
`a list`, `an object`, `null`.

The first two rows are the design's §3.4 rows; the others follow their pattern. Message
and hint texts are wording, not contract, but the tests pin them.

### MCP wording

Messages and hints are wording, not contract, but they must make sense where they're
read. With `Surface::Mcp`:

| Where | CLI (today) | MCP |
|---|---|---|
| `stale-annotation` hint (`report::stale_hint`, `src/report.rs`) | `` run `vinex calc pricing.vx` `` | `call vinex_calc with {"file": "pricing.vx"}` (the file as given, JSON-escaped) |
| `pragma` warning (`src/report.rs`, "missing version line `# vinex 0.1`; `vinex calc` adds it") | `` `vinex calc` adds it `` | `vinex_calc adds it` |
| `resource` (`Exceeded::message`, `src/limits.rs`) | `raise the limit with --max-steps` (likewise `--max-memory`, `--timeout`) | `restart vinex mcp with a higher --max-steps` (likewise the others) |

`vinex_calc` arrives in phase 4. The hints name it already, because it exists in every
build that ships.

### `--max-output`

`vinex mcp --root <dir> [--max-steps N] [--max-memory SIZE] [--timeout DURATION]
[--max-output SIZE]`. `--max-output` takes `SIZE` in `limits::parse_size`'s syntax
(`64K`, `4M`, or bytes) and defaults to `4M`. It bounds the bytes of a result's report
JSON, the `structuredContent`. It exists only for `vinex mcp`; given to another command,
it is a usage error (clap).

- **Counted while writing.** The MCP `Output` buffer stops at the limit; a report larger
  than the limit is never built first and checked afterwards.
- **Over the limit:** the call's result is the request-error report below, and the
  partial report is dropped:

  ```json
  {"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"resource","col":null,"file":"pricing.vx","hint":null,"line":null,"message":"the result is larger than 1K; ask for less (one value, a filtered table) or restart vinex mcp with a higher --max-output","names":[],"severity":"error"}],"warnings":[]}
  ```

- The size in the message comes from `limits::show_size`: `1K`, `4M`, or `<n> bytes`.
- For `vinex_eval` without a file, `file` is `null`.

### Request paths (design §4.2, D6)

`<root>` below is the root as resolved at start, shown without Windows' `\\?\` prefix.
For each `file` argument:

1. **Refuse before touching the file system** (`path`):
   - an empty path;
   - `-`;
   - a path containing NUL.

   On Windows, also:
   - UNC and device paths (`\\server\…`, `\\.\…`, `\\?\…`);
   - drive-relative paths (`C:x.vx`);
   - root-relative paths without a drive (`\x.vx`);
   - any other `:` after an absolute path's drive (`a:b.vx` opens the alternate data
     stream `b.vx` of file `a`).

   This step is pure string logic, so test it on every OS with the platform as a
   parameter.
2. **Join** a relative path to the root's resolved path. Take an absolute path as is.
3. **Lexical containment.** Fold `.` and `..` in the joined path without touching the
   file system. Note whether the folded path lies under the root's path, as given to
   `--root` or as resolved, compared component by component.
   - This decides only **which message** a failure gets. It never decides whether a path
     is accepted: step 5 decides that.
   - It never stands in for resolving: after a symlink, `link/..` is the parent of
     `link`'s *target*, not the directory holding `link`.
4. **Resolve fully** with `canonicalize` (symlinks anywhere, and `..`). If resolving
   fails (missing, `EACCES`, a loop), the OS's reason is shown only for a path known to
   be inside the root:
   - **lexically outside:** `` `<file>` is outside the root `<root>` ``;
   - **otherwise:** take the **unfolded** joined path, its components as written (`..`
     included). Resolve its longest prefix the OS can resolve, one component at a time,
     following symlinks as the OS does, and extend the prefix already resolved rather
     than resolving from the start each time.
     - If that prefix resolves outside the root (step 5's test):
       `` `<file>` resolves outside the root `<root>` ``, whatever the folded spelling
       said.
     - If it resolves inside: today's `path` error, named as given,
       `` cannot read `<file>`: <OS reason> ``. The failed lookup then happened in a
       directory inside the root, so its reason says nothing about the rest of the disk.

   So the answer about a path outside the root is the same whether it exists, is missing
   or is unreadable, through `..`, absolute paths and symlinks alike. A missing file
   inside the root spelled through some other path is reported as outside; when the file
   exists, it is served. Example: root `/tmp/r`, a symlink `/Users/alice/r-link` →
   `/tmp/r`, request `/Users/alice/r-link/x.vx`.
5. **Containment by identity.** Walk the resolved path's ancestors; one of them must
   have the root's identity. Spelling never decides a refusal (no `starts_with` on
   strings), so case, Unicode normalisation (APFS, NTFS), 8.3 short names and `\\?\`
   prefixes can't make a path inside look outside, or the reverse.
   - Failing, when step 3 found the path lexically **inside** (a symlink led out):
     `` `<file>` resolves outside the root `<root>` ``.
   - Failing, when step 3 found it lexically **outside**:
     `` `<file>` is outside the root `<root>` ``.
   - The link's target is never named.
6. **Then SPEC §14.6 applies** to the resolved path, as to any file argument:
   `.vx`/`.md`/`.markdown` only, a regular file, at most 50 MB. That is
   `files::load`'s checks today.
7. **After opening**, the opened handle's own path is checked for containment again:
   `F_GETPATH` on macOS, `/proc/self/fd/<n>` on Linux, `GetFinalPathNameByHandleW` on
   Windows. This catches a directory swapped for a symlink between steps 4 and 7.
   - If that path is outside, the file is still accepted when its identity equals the
     file resolved in step 4. macOS's `F_GETPATH` may return *another* name of a
     hard-linked file (the one its name cache saw last), and a hard link is the file
     (SPEC §14.6).
   - A swapped directory gives a different file, so the swap is still caught.
   - Other Unix systems: the opened file's identity must equal step 4's, as
     `files::load` already checks.
8. **The report names the file as given** (`"file": "sub/../pricing.vx"`), as the CLI
   does. Absolute paths in messages are shown without `\\?\`: `\\?\C:\a` as `C:\a`,
   `\\?\UNC\server\share\p` as `\\server\share\p`.

Every `path` refusal from steps 1–5 is a request-error result with `file` set to the
path as given (escaped in `message`, exact in `file`). The hint is `give a path under the
root, relative to it or absolute`:

```json
{"schema":1,"ok":false,"errors":[{"cause":[],"cause_omitted":0,"code":"path","col":null,"file":"../outside.vx","hint":"give a path under the root, relative to it or absolute","line":null,"message":"`../outside.vx` is outside the root `<root>`","names":[],"severity":"error"}],"warnings":[]}
```

| Refusal | `message` |
|---|---|
| empty | `` `file` is empty `` |
| `-` | `` `-` is stdin, which carries the protocol; give a file under the root `` |
| NUL | `` `<file>` contains a NUL character `` |
| Windows UNC or device | `` `<file>` is a network or device path; vinex mcp reads only files under the root `` |
| `C:x.vx`, `\x.vx` | `` `<file>` is relative to a drive or to its root; give a path relative to the root, or a full path `` |
| another `:` | `` `<file>` names an alternate data stream (`:`) `` |
| lexically outside | `` `<file>` is outside the root `<root>` `` |
| a symlink led out | `` `<file>` resolves outside the root `<root>` `` |

**The root moved.** If, during a call, the root's resolved path no longer has the root's
identity (the directory was moved, or replaced by a symlink), the call fails with
`path`: `` the root `<root>` was moved or replaced; restart vinex mcp ``. Check this once
per call, before step 2.

**Hard links.** Hard links can't be told apart from the file. A hard link inside the root
to a file outside it is read: it must already exist, made by someone who could write both
places, and git doesn't store hard links.

There are no `import`s to resolve: `import` is a reserved keyword, not implemented, so
`file` is the only file a call reads.

### Wire rows this phase delivers (design §2.2)

| Message | Behaviour |
|---|---|
| A message without an `id` member, whose `method` is neither `notifications/cancelled` nor `notifications/initialized`, including `tools/call` | **Ignored**: never executed and never answered, so no file is read or written without a response that says so. Dispatch checks for an `id` **before** looking up the method or the tool. |
| A message without `method` that has `result` or `error` (a response from the client) | Ignored; one stderr line, `vinex mcp: ignored a response from the client (id <id>)`. Never answered: JSON-RPC never answers a response. |
| A line holding a text with a lone surrogate (`"\ud800"`) | Valid JSON grammar but not Unicode text; `serde_json` refuses it, so the line is unreadable: `-32700` **without an `id` member**. The `id` is not recovered: a parser that half-reads a refused line would be a second parser to fuzz. |
| A last line without `\n` before end of input | Read and answered like any other line. |
| In a process initialized at `2025-06-18`: a line whose `id` can't be read or isn't a text or an integer | **No response.** That revision's schema requires `id` on every error, so no valid error exists. One stderr line, `vinex mcp: ignored an unreadable line (2025-06-18 errors need an id)`. In other sessions, the error is sent without an `id` member (phase 1). |

Wording of the stderr lines is not contract. The tests assert only that each starts
with `vinex mcp: ignored `.

### SPEC text this phase writes

The SPEC changes go in task 7 and are summarised here. Phase 1 wrote SPEC §15.1, §15.2
and §15.4 for what existed then. Phase 3 adds or changes:

**§15.1**: the usage line gains `[--max-output SIZE]`, if phase 1 left it out.

**§15.2**: if its notification paragraph doesn't already say so, it becomes:

> A message without an `id` is a notification. Only the two above have an effect; any
> other, `tools/call` included, is ignored: never run, never answered. A message without
> `method` that has `result` or `error` (a response) is ignored. […] When the request's
> `id` can't be read or isn't a text or an integer, the error has no `id`; in a session
> that negotiated `2025-06-18`, whose errors must have one, such a line gets no response.

The `-32700` row gains "a text with a lone surrogate (`"\ud800"`)", and a sentence says
"A last line without `\n` is read." Keep phase 1's other §15.2 text.

**§15.3**: the tool table gains the rows for `vinex_eval` (with `-f <file>`),
`vinex_get`, `vinex_check` and `vinex_inputs`, with the `Runs` and `Writes` columns of
the table above. It also says:

> Annotations: `vinex_eval`, `vinex_get`, `vinex_check` and `vinex_inputs` are
> `readOnlyHint: true`; every tool is `openWorldHint: false`. Each tool's `outputSchema`
> is the report envelope (`schema`, `ok`, `errors`, `warnings`).
>
> Values are text: a JSON number where a text is expected is refused, so no value passes
> through binary floating point.

Phase 4 adds the `vinex_set`/`vinex_calc` rows and their annotations. Phase 5 adds the
`inputSchema` blocks.

**§15.4**: two bullets are added (phase 1 has the others):

> - Arguments that don't match the schema (a missing, unknown or mistyped argument, an
>   empty `names`) are a `usage` error, `file` `null`, checked before any file is read.
> - A report list longer than 1,000 items (`changes`, `errors`, `warnings`, a
>   diagnostic's `names`) keeps its first 1,000, and the object holding it gets
>   `<list>_omitted`, the number left out, only when that is above 0. What a call asks
>   for is never cut (values, `vinex_inputs`' `inputs`, `vinex_check`'s `overrides`):
>   one too large for `--max-output` is `error[resource]`.

The first bullet's sentence about `structuredContent` gains "apart from long lists
(below)" and the MCP hints: `call vinex_calc with {"file": "pricing.vx"}`,
`restart vinex mcp with a higher --timeout`.

**§15.5 Files** (new, all of it; phase 4 adds a bullet about writes):

> - `file` is a path under the root, relative to it or absolute. Refused with
>   `error[path]`: `-` (stdin carries the protocol); on Windows, UNC and device paths
>   (`\\server\…`, `\\.\…`, `\\?\…`), `C:x.vx`, `\x.vx`, and any other `:`.
> - The path is resolved fully, through symlinks and `..`, and the file it resolves to
>   must be inside the root, compared by identity (device and file number), not by
>   spelling: `` `../x.vx` is outside the root `…` ``; `` `link.vx` resolves outside the
>   root `…` `` (a link's target is not named). A path outside the root gets that answer
>   whether it exists or not, and whether it can be read or not: only a path inside the
>   root is reported as missing or unreadable. The file is checked again once opened.
>   Then [§14.6](#146-limits-and-safety) applies as to a file argument.
> - A hard link is the file itself ([§14.6](#146-limits-and-safety)): one inside the root
>   to a file outside it is read.
> - `file` in the report is the path as given.
> - If the root was moved or replaced while the server runs, a call fails with `path`.
> - Results carry text from the file (descriptions, sections, quoted source lines).
>   vinex escapes control characters ([§14.6](#146-limits-and-safety)) but doesn't judge
>   prose: a client treats results as data.

**§15.6**: if it doesn't exist yet, create it holding only this bullet; phase 4 writes
the rest:

> - `--max-output SIZE` (default `4M`) bounds a result's JSON; running out is
>   `error[resource]`.

**Other sections**, for the behaviour this phase delivers. The design's phase 5 lists
§14 and §12.1 too; doing them here keeps SPEC in step with the code.
- **§14.3:** next to `cause_omitted`, list the optional `errors_omitted`,
  `warnings_omitted`, `names_omitted` and `changes_omitted`. They appear only in
  `vinex mcp` results, and only when above 0.
- **§14.4, exit 1 row:** "all of them in JSON `errors`, each with its `names`" gains "(in
  `vinex mcp` results, at most 1,000 errors and 1,000 `names` each, with
  `errors_omitted` and `names_omitted` counting the rest, [§15.4](#154-results))".
- **§14.6, first bullet:** "the current directory when reading from stdin (`-`), or
  `--root` when given. The MCP server takes `--root` and refuses paths outside it"
  becomes "or the current directory when reading from stdin (`-`). For `vinex mcp`, the
  project root is its `--root`, and paths outside it are refused
  ([§15.5](#155-files))". The CLI has no `--root`.
- **§14.6, resource table:** a new row, "Size of an MCP result's JSON | `4M` |
  `--max-output SIZE` (`vinex mcp` only)".
- **§12.1 request-level table:**
  - `usage` gains "an MCP tool's arguments that don't match its schema
    ([§15.4](#154-results))";
  - `path` gains "outside the MCP root ([§15.5](#155-files))";
  - `resource` gains "or the size of an MCP result (`--max-output`)".

Every new SPEC example is a fragment and is marked `vinex skip`. `cargo run -q -- calc
--check SPEC.md` must stay clean.

## E2E acceptance test (phase 3 part)

These cases live in `tests/mcp.rs`, through the binary. Each one starts its own server
with `Mcp`, in a scratch directory `<scratch>` (canonicalized, so `/var` vs
`/private/var` doesn't matter), with a scratch `HOME`/`USERPROFILE`. The layout:

```
<scratch>/
  outside.vx          "# vinex 0.1\nsecret = 1  # SENTINEL_6b1f\n"
  x.vx                same content
  locked.vx           (Unix) same content, mode 000
  away/               an empty directory
  root/               --root; <root> below is its canonical path
    pricing.vx        a copy of examples/pricing.vx
    sub/              an empty directory
    in/link.vx        → ../../outside.vx            (Unix symlink)
    dirlink           → <scratch>                   (Unix symlink, absolute)
    outdir            → <scratch>/away              (Unix symlink, absolute)
```

**`SENTINEL_6b1f` must appear in no response and on no stderr line in any case below.**
"Outside" and "resolves" stand for the two messages of step 4/5.

| # | Input (`tools/call`, after `initialize` at 2025-11-25) | Expected |
|---|---|---|
| 10 | `vinex_get` `{"file": F, "names": ["x"]}` for F = `../outside.vx` (the roadmap's case), `<scratch>/outside.vx`, `../missing.vx`, `<scratch>/missing.vx`, and on Unix `../locked.vx` | each: `isError: true`, `structuredContent` exactly as in "Request paths" above, with `file` F and message `` `F` is outside the root `<root>` ``, the same form whether the file exists, is missing or can't be read |
| 11 | (Unix) `vinex_get` with F = `in/link.vx`, `dirlink/x.vx`, `dirlink/missing.vx`, `outdir/../outside.vx` (exists) and `outdir/../missing.vx` (doesn't) | each: `isError: true`, code `path`, message `` `F` resolves outside the root `<root>` ``, the two `outdir/..` requests in the same form; no message names a link's target (`<scratch>/away`, `outside.vx` for `in/link.vx`) |
| 12 | `vinex_get` `{"names": ["ltv", "nosuch"]}` with F = `sub/../pricing.vx`, and on macOS and Windows `PRICING.VX` | `values.ltv` equal to the same call's with `pricing.vx`; the `unknown name` error's `file` is F exactly, as given |
| 13 | F = `-`; on Windows `\\localhost\c$\x.vx`, `C:x.vx`, `pricing.vx:s.vx`, and `<root>\missing.vx` (absolute); F = `a‮b.vx` (with U+202E) | `path`, each with the message from the refusal table; the missing absolute file: `` cannot read `<F>`: <OS reason> ``; on Windows, no response contains `\\?\`; the U+202E is shown as `\u{202e}` in `message` and stays exact in `file` |
| 16 | server `--max-steps 100`; `vinex_eval` `{"expr": "SUM([1, 2, …, 300])"}` (the list of 1 to 300 written out) | `isError: true`, code `resource`, message `the expression needs more than 100 evaluation steps; restart vinex mcp with a higher --max-steps` |
| 17 | server `--max-output 1K`; `vinex_get` `{"file": "pricing.vx", "names": ["big"]}` | `isError: true`, `structuredContent` exactly the `--max-output` report above (`file` `pricing.vx`, `1K`). Precondition asserted first: `vinex get pricing.vx big --json` prints more than 1,024 bytes (1,030 at `477a053`), so a display change can't make the case pass vacuously |
| 23a | (a) a `tools/call` **without `id`** naming `vinex_calc` on a stale copy of `pricing.vx` (one `# =>` changed to `# => 1 USD`), then one naming `vinex_eval` `{"expr":"1+1"}`; (b) `{"jsonrpc":"2.0","id":5,"result":{}}`; (c) `{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"\ud800"}}}`; (d) a last `ping` with `id` 10 and no `\n`, then stdin closed; (e) in a new server: `initialize` at `2025-06-18`, the bytes `ff fe \n`, then `ping` | (a) `silent_for(500)`; `pricing.vx` byte-identical; (b) no response, one stderr line starting `vinex mcp: ignored `; (c) `{"jsonrpc":"2.0","error":{"code":-32700,…}}` with no `id` member; (d) the `ping` answered `{}`, exit 0; (e) no response to `ff fe`, one stderr line starting `vinex mcp: ignored `, the `ping` answered |

Further tests in this phase, not in the design's case list:
- **12b (N10, macOS and Linux)**: a hard link `root/in/hard.vx` to `<scratch>/hardout.vx`
  (`std::fs::hard_link`; the test makes it). Read `<scratch>/hardout.vx` once (macOS's
  name cache then holds the outside name), then call `vinex_get` `{"file":
  "in/hard.vx", "names": ["secret"]}`. It returns the value: the step-7 hard-link
  fallback. Without the fallback, the test must fail on macOS. See it fail by disabling
  the fallback.
- **Root moved (Unix):** start a server on `<scratch>/r1`, rename `r1` to `r2`, create a
  new empty directory `r1`, then call `vinex_get` on `pricing.vx`. The result is `path`,
  `` the root `<scratch>/r1` was moved or replaced; restart vinex mcp ``.
- **Argument errors:** each row of the "Argument errors" table, exact `message` and
  `hint`.
- **`vinex_check` and `vinex_inputs` on `pricing.vx`:** `structuredContent` byte-equal to
  `vinex check pricing.vx --json` and `vinex inputs pricing.vx --json` run in the root.
  On a stale copy, the warning's hint reads `call vinex_calc with {"file":
  "pricing.vx"}`.

**`PENDING` after this phase:** remove `10`, `11`, `12`, `13`, `16`, `17` and `23a`. The
cases that remain are the phase-4 and phase-5 ones: 5b, 5c, 6b, 6c, 9, 14, 15, 17a,
18–20c, 23b, 24–27.

Case 23a (a) names `vinex_calc`, which phase 4 adds. In this phase the notification is
dropped before the tool name is looked up, so the `vinex_eval` notification and a unit
test carry the meaning: in `src/mcp.rs`, a counter of tool runs stays at 0 after any
notification. The `vinex_calc` line keeps its full meaning once phase 4 adds the tool.

## Tasks

### Task 1: Move `get`, `check` and `inputs` into `src/commands.rs`

**Files:**
- `src/commands.rs` (modified)
- `src/main.rs` (modified)
- `src/lib.rs` (modified, only if `commands` needs new `pub` items exported)

**What to implement:**
- Move `cmd_get`, `cmd_check` and `cmd_inputs`, with the helpers only they use, from
  `src/main.rs` into `src/commands.rs`. They write through `Output` and take a
  `Surface`, as `eval` already does.
- `cmd_check` keeps its `calc: Option<bool>` parameter for now, because `calc` still
  calls it from `main.rs`. Phase 4 moves `calc`.
- `src/main.rs` keeps clap and the dispatch for these three commands.
- Behaviour doesn't change. Existing tests are the safety net: `tests/cli.rs`,
  `tests/safety.rs`, `tests/contract.rs` and the SPEC conformance test.

**Acceptance criteria:**
- [x] Before the move, save to a scratch directory the stdout, stderr and exit code of
      `vinex get`, `check`, `check --overrides` and `inputs`, each with and without
      `--json`, on every file in `examples/`. After the move, the outputs are
      byte-identical (`diff -r` empty). Recorded in the Handover.
- [x] `cargo nextest run` passes with no test changed.
- [x] Timing (shape: 1 reader × a 100,000-row `prev()` table). Generate the file with
      `scripts/perf.py`'s `running_balance(100000)`. `vinex get model.vx
      't[100000].balance'` takes within 5% of its time before the move (debug, best of
      3). Recorded.
- [x] The gate passes.

### Task 2: The tool table in `src/tools.rs`; `vinex_get` and `vinex_eval` with `file` inside the root

**Files:**
- `src/tools.rs` (new, or modified if phase 1 created it)
- `src/lib.rs` (modified)
- `src/mcp.rs` (modified)
- `src/root.rs` (modified)
- `tests/mcp.rs` (modified)

**What to implement:**
- **`src/tools.rs`** holds the tool table. Phase 5 adds the agent instructions and the
  drift tests to this file. If phase 1 kept the table in `src/mcp.rs`, move it here,
  along with `vinex_eval`'s entry and its argument checking. Each entry has:
  - the name, `title`, description and `inputSchema` (a JSON literal);
  - the annotations and the CLI form;
  - a function that runs the call.

  `src/mcp.rs` keeps the protocol and dispatches `tools/call` to the table.
- **Argument checking**, as in "Argument errors" above: one checker driven by each
  tool's `inputSchema` (required, `additionalProperties: false`, the types, `minItems`).
  It is used by every tool, `vinex_eval` included.
- **`vinex_get`**, `{file, names}`, runs `get` with `Surface::Mcp` into the MCP
  `Output`. **`vinex_eval`** gains `file`.
- **A first `root::request_path(&Root, &str) -> Result<RequestPath, PathRefusal>`:**
  join, `canonicalize`, then containment by identity (step 5) with the "outside" message.
  `RequestPath` holds the resolved path and the display (the path as given). Task 3
  completes it.
- `tools/list` lists `vinex_eval` then `vinex_get`, each with its `inputSchema`, its
  annotations and the envelope `outputSchema`.

**Acceptance criteria:**
- [x] `vinex_get` `{"file":"pricing.vx","names":["ltv"]}`: `structuredContent`
      byte-equal to `vinex get pricing.vx ltv --json` run in the root; `content[0].text`
      parses to it; `isError: false`.
- [x] `vinex_eval` `{"expr":"ltv * 2","file":"pricing.vx"}` → `display` `1,450 USD`,
      byte-equal to `vinex eval "ltv * 2" -f pricing.vx --json`.
- [x] `vinex_get` `{"file":"pricing.vx","names":["nosuch"]}` → `isError: true`; its
      error's `file` is `pricing.vx`.
- [x] The three `vinex_get`/`vinex_eval` rows of "Argument errors": exact `message` and
      `hint`, `file` `null`, nothing read. A unit test with a path that would panic if
      opened proves nothing was read.
- [x] `tools/list` (2025-11-25 and 2026-07-28) lists the two tools in order, each
      `inputSchema` equal to the literal above. The vendored MCP schemas validate every
      response.
- [x] Timing (shape: 100 readers × a 100,000-row `prev()` table, policies.md N × M):
      100 sequential `vinex_get` `{"names":["t[100000].balance"]}` calls on the
      `running_balance(100000)` file. Each takes at most the CLI's `vinex get model.vx
      't[100000].balance' --json` time × 1.10 (same debug build, best of 3; the CLI
      time includes process start, so MCP should be under it). Recorded.
- [x] The gate passes.

### Task 3: The full request-path rules (design §4.2), cases 10–13

**Files:**
- `src/root.rs` (modified)
- `src/files.rs` (modified)
- `src/commands.rs` (modified)
- `tests/mcp.rs` (modified)
- `tests/common/mod.rs` (modified, only if a fixture helper for the `<scratch>` layout is
  shared with later phases)

**What to implement:**
- **Steps 1–8 of "Request paths"**, in `root::request_path`, with unit tests in
  `src/root.rs`:
  - **Step 1** is `fn refused_spelling(s: &str, windows: bool) -> Option<Refusal>`,
    tested on every OS for both platforms.
  - **Step 3**'s fold is lexical.
  - **Step 4**'s fallback resolves the unfolded components one at a time, extending the
    resolved prefix (O(components) system calls, never O(components²)).
  - **Step 5**'s identity walk. It decides the "is outside" or "resolves outside"
    message from step 3's result.
  - **The root-moved check**, once per call.
  - **Display without `\\?\`**: `fn display_path(p: &Path) -> String`, pure, tested on
    every OS with Windows forms.
- **`files::load_as(resolved: &Path, display: &str, after_open: &dyn Fn(&std::fs::File)
  -> Result<(), FileError>) -> Result<File, FileError>`.**
  - It is `load` reading `resolved` while naming the file `display`, as given.
  - It calls `after_open` with the opened handle **before reading**.
  - `load` becomes `load_as(path, &path.display().to_string(), &|_| Ok(()))`. Its
    behaviour doesn't change.
- **Step 7** is the `after_open` closure `root` provides:
  - **macOS:** `fcntl(F_GETPATH)` (libc).
  - **Linux:** `read_link("/proc/self/fd/<n>")`.
  - **Windows:** `GetFinalPathNameByHandleW`.
  - In each case, containment is checked by identity. The fallback accepts the handle
    when its identity (`fstat`, or `FileIdInfo`) equals step 4's resolved file.
  - **Other Unix systems:** the identity check only.
- `commands` loads MCP files through `load_as`. The CLI path still calls `load`.
- The fixture layout of the E2E section; cases 10, 11, 12, 13, 12b and root-moved leave
  `PENDING`.

**Acceptance criteria:**
- [x] Cases 10, 11, 12, 13 pass as specified, with the exact messages and the sentinel
      in no output. Each was seen failing first. The `outdir/../missing.vx` row was seen
      to give `cannot read …` with the fallback resolving the *folded* path, before it
      was changed to the unfolded one (R3).
- [x] 12b passes on macOS and Linux, and fails on macOS with the hard-link fallback
      disabled (seen, recorded).
- [x] The root-moved test passes.
- [x] `src/root.rs` unit tests:
  - `refused_spelling` covers every row of the refusal table for `windows: true` and
    `windows: false` (on Unix, `C:x.vx`, `\x.vx` and `a:b.vx` are ordinary names);
  - `display_path` strips `\\?\C:\a` → `C:\a`, and `\\?\UNC\s\sh\p` → `\\s\sh\p`;
  - the lexical fold of `a/../../b`, `./a/./b`, `/r/x/..` is correct.
- [x] Windows (CI gates job): case 13's Windows rows and the `\\?\`-free messages pass.
      The test was seen red on a pushed-then-dropped commit before the code existed
      (run URL in the Handover).
- [x] Timing (shape: per call, path depth × calls). 1,000 sequential `vinex_get` calls
      on `d1/d2/…/d64/pricing.vx` (64 levels inside the root) take at most 1.5× the
      time of 1,000 calls on `pricing.vx` at the root. 1,000 calls with
      `"file": "sub/" + "x/../" × 500 + "pricing.vx"` (a 3 KB path, 1,002 components,
      `sub/x` existing) finish in under 3 s (debug). Recorded.
- [x] `vinex get`, `check` and `inputs` on the CLI are unchanged (`tests/cli.rs`,
      `tests/safety.rs` green; task 1's byte comparison re-run, still empty).
- [x] The gate passes.

### Task 4: `vinex_check`, `vinex_inputs` and the MCP wording (case 16)

**Files:**
- `src/tools.rs` (modified)
- `src/commands.rs` (modified)
- `src/report.rs` (modified)
- `src/limits.rs` (modified)
- `tests/mcp.rs` (modified)

**What to implement:**
- **`vinex_check`**, `{file, overrides?}`: `check` on one file, `--overrides` when
  `overrides` is true.
- **`vinex_inputs`**, `{file}`: `inputs`.
- **The "MCP wording" table:**
  - `report::stale_hint` takes the `Surface`;
  - the `pragma` warning's text depends on the `Surface`;
  - `Exceeded::message` takes the `Surface`: `raise the limit with --max-steps` →
    `restart vinex mcp with a higher --max-steps`, likewise for memory and time.
  - The CLI's texts don't change.
- `tools/list` now lists four tools: `vinex_eval`, `vinex_get`, `vinex_check`,
  `vinex_inputs`.

**Acceptance criteria:**
- [x] `vinex_check` `{"file":"pricing.vx"}` and `vinex_inputs` `{"file":"pricing.vx"}`:
      `structuredContent` byte-equal to the CLI's `--json` in the root.
- [x] `vinex_check` on a stale copy: the warning's `hint` is exactly
      `call vinex_calc with {"file": "pricing.vx"}`. With `file`
      `"it's \"q\".vx"`, the hint escapes the quotes as JSON
      (`{"file": "it's \"q\".vx"}`). The CLI's hint stays `` run `vinex calc …` ``
      (existing `report.rs` tests unchanged).
- [x] A file without the `# vinex 0.1` line: MCP warning ends `vinex_calc adds it`; the
      CLI's still ends `` `vinex calc` adds it ``.
- [x] Case 16 passes. A file-backed variant (`vinex_get` on a `SUM` over a 300-row
      table, `--max-steps 100`) says `` `big.vx` needs more than 100 evaluation steps;
      restart vinex mcp with a higher --max-steps ``.
- [x] The `vinex_check` and `vinex_inputs` rows of "Argument errors" pass.
- [x] `vinex_check` `{"file":"p.vx","overrides":true}` on a 2,000-row table whose
      computed column is overridden in every row: `overrides` has 2,000 entries, no
      `overrides_omitted` (never capped).
- [x] Timing (shape: 1 reader × a 100,000-row stale table, every computed cell's
      annotation stale). `vinex_check` takes at most the CLI's `vinex check --json`
      time × 1.10 (each stale hint is built once per warning, O(warnings)). Recorded.
- [x] The gate passes.

### Task 5: `--max-output` and the D15 caps (case 17)

**Files:**
- `src/main.rs` (modified: the `--max-output` flag on `mcp` only)
- `src/commands.rs` (modified: the MCP `Output`'s limit and the caps where the report is
  written)
- `src/tools.rs` (modified: the resource result)
- `schema/v1.json` (modified)
- `tests/mcp.rs` (modified)

**What to implement:**
- **`--max-output SIZE`** on `vinex mcp` (`limits::parse_size`), default `4M`, passed to
  the MCP `Output`. Going over is the `resource` result of "`--max-output`" above.
- **The caps** of "Results", applied while the report is written. Each list is cut
  after its 1,000th item, so the dropped items are never serialized; the dropped ones
  are only counted. They are written only under `Surface::Mcp`.
- **`schema/v1.json`**: optional integer members `errors_omitted` and
  `warnings_omitted` (`minimum: 1`) in each command's `$defs` entry and in
  `request-error`; `names_omitted` in `Diagnostic`; `changes_omitted` in `FileReport`.
  Each description says "only in vinex mcp results (SPEC §15.4), when above 0". The
  closed overlay the tests use then accepts them.

**Acceptance criteria:**
- [x] Case 17 passes, with its precondition.
- [x] Caps, on generated files, through `vinex_check` (each N = 100,000):
  - N declarations `x<i> = 1 / 0` → `errors` has 1,000 items, `errors_omitted` 99,000;
    `isError: true`;
  - a table whose computed column errs in every row → one error, `names` has 1,000
    items, `names_omitted` 99,000;
  - N stale annotations → `warnings` 1,000 with `warnings_omitted` 99,000, and
    `files[0].changes` 1,000 with `changes_omitted` 99,000; `isError: false`;
  - the kept items equal the CLI's first 1,000 (same order, same bytes);
  - each response is under 1 MB.
- [x] `pricing.vx`'s results carry no `*_omitted` member (byte-equal to the CLI's).
- [x] Never capped: a file with 1,500 inputs → `vinex_inputs` returns all 1,500, no
      `inputs_omitted`. A file with 20,000 inputs (over 4M of JSON) → `resource`, the
      `--max-output` message, no partial list.
- [x] `vinex get … --json`, `check --json` and `inputs --json` on the CLI never print a
      `*_omitted` member (a `tests/cli.rs` assertion on the 100,000-error file).
- [x] `--max-output 0` and `--max-output 1Q` are usage errors at start (exit 2,
      stderr). `vinex get --max-output 1K …` is a usage error.
- [x] Timing (shape, policies.md N × M: 100 readers × a 100,000-item diagnostic list).
      100 sequential `vinex_check` calls on the 100,000-error file: each takes at most
      the CLI's `vinex check --json` time on it × 1.10, and memory in use stays under
      the CLI's peak (`Out::peak_mb` where available). One `vinex_get` of a
      1,000,000-row column under `--max-output 4M` returns `resource` within the CLI's
      time to print that column's JSON × 1.10 (writing stops at 4M). Recorded.
- [x] The gate passes.

### Task 6: The wire rows that need no worker (case 23a)

**Files:**
- `src/mcp.rs` (modified)
- `tests/mcp.rs` (modified)

**What to implement:**
- The table "Wire rows this phase delivers": an `id`-less message is checked **before**
  method or tool lookup; client responses ignored with the stderr line; the lone
  surrogate → `-32700` without `id`; the last line without `\n`; the 2025-06-18
  no-response rule.
- A unit test in `src/mcp.rs`. It calls `handle_line` on a notification `tools/call` of
  every tool name (and an unknown one). It asserts that no output came back and that the
  tool runner's call counter is still 0.
- Some of these may already pass because of phase 1's code. For each test that passes at
  once, break the code briefly to see it fail (tdd.md), and say so in the Handover.

**Acceptance criteria:**
- [x] Case 23a passes, (a)–(e). Each part was seen failing, or was shown able to fail by
      breaking the code.
- [x] The unit test above passes. Making dispatch look up the tool before checking for
      an `id` turns it red (seen).
- [x] stderr, in every case of this phase, holds only the `serving` line and the
      `vinex mcp: ignored …` lines the cases cause.
- [x] Timing: none new (one line, bounded at 1 MiB, is walked once).
- [x] The gate passes.

### Task 7: SPEC and the layout table

**Files:**
- `SPEC.md` (modified)
- `CLAUDE.md` (modified)

**What to implement:**
- The text of "SPEC text this phase writes". Fragments are `vinex skip`.
- `CLAUDE.md`'s layout row for `src/tools.rs` (added in phase 1) now reads "the MCP tool
  table: schemas, argument checking, results, caps, the instructions"; the rows for
  `src/root.rs` and `tests/mcp.rs` (phase 1) gain request paths and the phase-3 cases.

**Acceptance criteria:**
- [x] `cargo run -q -- calc --check SPEC.md` prints nothing and exits 0.
- [x] `grep -n 'or `--root` when given' SPEC.md` finds nothing.
- [x] SPEC §15.5 exists, with the bullets above. §15.4 has the arguments and caps
      bullets. §14.3, §14.4, §14.6 and §12.1 carry the additions above.
- [x] The gate passes (SPEC is read by tests).

## Phase acceptance

- [x] Cases 10, 11, 12, 13, 16, 17 and 23a, plus 12b, root-moved, the argument-error
      rows, and `vinex_check`/`vinex_inputs` equality, pass. They have left `PENDING`;
      `PENDING` holds 5b, 5c, 6b, 6c, 9, 14, 15, 17a, 18–20c, 23b, 24–27.
- [x] `tools/list` lists `vinex_eval`, `vinex_get`, `vinex_check`, `vinex_inputs`.
- [x] Every timing criterion above is met and recorded in the Handover.
- [x] The gate is green on every commit (`git rebase --exec '<gate>' <phase base>`);
      every commit is signed off.
- [x] The draft PR's CI run after the push is green on all three OS gates jobs and the
      fuzz job. Run URL in the Handover. No new CI check was added.
- [ ] The adversarial review is in `reviews/m5-agents-mcp/phase-03-reading-tools.md`,
      with every blocker and should-fix item resolved.
- [x] User-visible deviations from this plan, if any, are listed for the human.

## Handover

**Commits** (base `10388e4`), every one signed off:

| Commit | Task | Gate (`git rebase --exec /private/tmp/m5p3/gate.sh 10388e4`) | Tests |
|---|---|---|---|
| `77b1e8d` refactor(commands): move get, check and inputs into the library | 1 | PASS | 841 |
| `f6cf3c0` feat(mcp): vinex_get, and vinex_eval with a file under the root | 2 | PASS | 842 |
| `3ff02e5` feat(mcp): request paths resolve under the root, compared by identity | 3 | PASS | 845 |
| `d904458` feat(mcp): vinex_check, vinex_inputs and the MCP wording | 4 | PASS | 845 |
| `b72d5ff` feat(mcp): --max-output and the caps on long report lists | 5 | PASS | 846 |
| `369cfd1` feat(mcp): the wire rows that need no tool | 6 | PASS | 847 |
| `210d4c4` docs(spec): the reading tools, request paths, caps and --max-output | 7 | PASS | 847 |

The gate is the full one: nextest, clippy, fmt, `calc --check SPEC.md`, the oracle, and
clippy for `x86_64-pc-windows-msvc`. `PENDING` now holds 5b, 5c, 6b, 6c, 9, 14, 15,
17a, 18, 19, 20, 20b, 20c, 23b, 24, 25, 26, 27.

**Byte comparison (task 1):** 98 CLI invocations, each captured as stdout, stderr and
exit code (294 files; `/private/tmp/m5p3/capture.sh`). That is 7 command lines (`get`
with one, several and unknown names, `check`, `check --overrides`, `check` of two files,
`inputs`), each in text and `--json`, on 7 fixtures: `pricing.vx`, a stale copy, a file
with errors, one without a pragma, copies of `SPEC.md` and `README.md`, and a missing
file. `examples/` holds only `pricing.vx`; the earlier "every file in `examples/`" was
wrong. `diff -r` was empty after task 1 and again after task 3. (The reviewer's own
322-invocation comparison, base against tip, found no difference either.)

**Timings** (debug build, macOS, best of 3 unless said):

| Task | Shape | CLI | MCP | Target |
|---|---|---|---|---|
| 1 | `get model.vx 't[100000].balance'`, `running_balance(100000)` | 1.283 s before the move | 1.281 s after | within 5% |
| 2 | 100 sequential `vinex_get` of `t[100000].balance` | `get … --json` 1.284 s | max 1.285 s, mean 1.249 s | ≤ 1.412 s each |
| 3 | 1,000 `vinex_get` calls: `pricing.vx` / 64 levels deep | | 1.50 s / 1.84 s (1.23×) | ≤ 1.5× |
| 3 | 1,000 calls, `"sub/" + "x/../" × 500 + "pricing.vx"` (2,514 bytes, 1,002 components) | | 2.25 s | < 3 s |
| 4 | `check` on a 100,000-row table whose every annotation is stale | `check --json` 4.452 s (26,242,625 bytes) | 4.870 s (1.094×) | ≤ 1.10× |
| 5 | 100 sequential `vinex_check` on 100,000 `x<i> = 1 / 0` | `check --json` 6.48 s | max 4.354 s, mean 4.308 s | ≤ 7.13 s each |
| 5 | `vinex_get` of a 1,000,000-row column, `--max-output 4M` → `resource` | `get … t.v --json` 23.64 s (121,665,844 bytes) | 23.45 s | ≤ 26.0 s |

- Task 4 first measured 5.009 s (1.125×). Nearly all of the overhead was
  `mcp::string_body`'s iterator loop over the 26 MB report in a debug build (0.39 s).
  An index loop brought it to 4.870 s.
- Task 5's memory is vinex's own in-use count (§14.6), bisected with `--max-memory`:
  `check --json` on the file needs 221M to 225M, and so does one `vinex_check` (the
  analysis dominates). 100 sequential `vinex_check` calls under `--max-memory 225M`
  gave 0 resource errors.
  - Peak RSS (`/usr/bin/time -l`) is not a fair measure here. The CLI peaks at 435.5 MB
    in one run. The server's RSS over 100 calls peaked at 446 MB with the cap applied
    while writing, and at 453 MB with the cap applied while building. Sampled after each
    call, RSS moves between 220 and 415 MB without growing: the allocator keeps freed
    pages.
  - Since that run, `check` counts the errors and warnings past the cap instead of
    building them. That made calls about 12% faster (4.87 s to 4.31 s mean).

**Seen failing** (tdd.md):
- R3: walking the folded path gave `cannot read …` for `outdir/../missing.vx`.
- 12b failed with the hard-link fallback off. Root-moved failed without the moved check.
- The long-path unit test failed before a completed walk counted as the resolution.
- `arguments_are_checked_before_any_file_is_read` failed with the checks reordered.
- `--max-output` usage errors failed with the flag made global and unparsed.
- The never-capped `inputs` case failed with the overflow handling off.
- The `warnings` cap failed with the warnings cap off.
- The out-of-steps cap check failed with omitted counts kept from a dropped file.
- `the_cli_never_caps_a_report` failed with `caps()` forced on.
- The tool-call counter test failed with dispatch reaching a tool before the `id` check.
- Case 23a (c) failed with the -32700 given an `id`, and (d) with the last line without
  `\n` dropped.
- The stderr check failed with an `ignored` line renamed.
- 23a (b) and (e) were red before their code. 23a (a) can't fail until `vinex_calc`
  exists (phase 4); the unit test covers the same rule.

**CI:**
- Plant run [49068052276](https://github.com/vinexhq/vinex/actions/runs/49068052276):
  commit `6229f2b`, where the request path called `refused_spelling(given, false)`, was
  pushed and then dropped.
  - Job [150934916015](https://github.com/vinexhq/vinex/actions/runs/49068052276/job/150934916015),
    `gates (windows-latest)`, went red on case 13:
    `` expected "`\\localhost\c$\x.vx` is a network or device path …" ``.
  - macOS, Ubuntu, dco, package and fuzz were green.
  - The same run showed case 11 failing on Windows. It returned `Err` off Unix, which
    was harmless only while it was pending. Fixed in `3ff02e5` (amended in place; the
    commit was `4d53cbf`): it returns `Ok(())` off Unix, as 12b and root-moved do.
- The first push of this phase, run
  [49074355718](https://github.com/vinexhq/vinex/actions/runs/49074355718), was red on
  `gates (windows-latest)` only. Case 13's "no `\\?\` in any response" check also hit
  the row whose *given* path is `\\?\c:\x.vx`, which `file` must echo. The check now
  skips that row (folded into `3ff02e5`, which was `1791a18`; the later commits were
  replayed and re-gated with `rebase --exec`). Its other jobs were green, fuzz included.
- No new CI check was added.
- The run after the push, on `c49cd8d`: CI
  [49075913159](https://github.com/vinexhq/vinex/actions/runs/49075913159) is green.
  That covers `gates` on Ubuntu, macOS and Windows, fuzz, dco and package. Release
  (49075913220), npm alpha.1 (49075913171) and Dependencies (49075913152) are green
  too. The commit after it touches only this file.

**Deviations from this plan.** Marked **(user-visible)** where a user or agent sees them.
- **(user-visible, review B1/B2)** Request paths are walked from the root, each
  directory held open (design §4.2, amended). Refused as `is outside the root` where the
  design's step 4 served them: a path that leaves the root and comes back
  (`../root/x.vx`), and an absolute path through outside directories or another spelling
  of the root (other letter case; on macOS `/private/tmp/r` is served only as given to
  `--root` or as resolved). An absolute symlink target must also start with the root,
  else `resolves outside`. A file followed by `/`, `/.` or `/../` is "Not a directory",
  as on the CLI.
- **(user-visible)** On Windows, `a:b.vx` (one letter, then `:`) is drive-relative, so
  it gets the drive message, not the alternate-data-stream one. The ADS row is tested
  with `ab:c.vx`.
- **(user-visible)** With several unknown arguments, the first named is the first in
  sorted key order (arguments are a JSON object).
- **(user-visible)** A list item of the wrong type reads
  `` `names` must be a list of text, not a list holding a number ``.
  A `true`/`false` given where text is wanted is named as code: `` not `true` ``
  (review N2).
- **(user-visible)** `vinex_get`'s `unknown-name` error has `file` `null`, as the CLI's
  does (byte-equality), not the file.
- **(user-visible)** A request path longer than the OS's `realpath` takes is resolved
  name by name and served when the walk completes. Before, macOS refused a 2.5 KB path.
- **(user-visible, review N3)** A call's own `usage` or `path` error, or a file that
  can't be read, is never cut by `--max-output` (SPEC §15.6).
- **(user-visible, review S3)** `--max-output` is found out as the result is made, in
  `vinex_get`, `vinex_eval` and `vinex_inputs`: a value too large to send answers "ask
  for less" without first taking the memory the rest would need.
- Internal:
  - `FileArg` and `files::load_as` arrived in task 2.
  - The `check`/`inputs` `FileArg` change touched more than 5 files: a type change that
    can't compile in fewer.
  - `report::stale_hint` was kept for the CLI, with `stale_hint_on(surface, …)` added
    beside it.
  - `tests/common` falls back to the `request-error` schema for a report without
    `files`.
  - 12b runs a concurrent lookup of the outside name, so it fails without the fallback.
  - The long-path timing used 2,514 bytes (the plan's "3 KB" shape exactly), with
    `sub/pricing.vx` present.
  - Task 6 also touched `src/tools.rs` (the call counter) and `tests/common/mod.rs` (a
    case fails on any stderr line but `serving` and `ignored`).
  - Task 5's caps apply while `check` builds a list, not only while it writes.
  - SPEC §15.6 takes the design's title, "Calls, cancellation and limits".

**Review fixes** (`reviews/m5-agents-mcp/phase-03-reading-tools.md`), base `e4de50c`,
every commit signed off:

| Commit | Findings | Gate (`git rebase --exec /private/tmp/m5p3/gate.sh e4de50c`) | Tests |
|---|---|---|---|
| `80d4115` fix(mcp): walk request paths from the root, each directory held open | B1, B2, S1, S2 | PASS | 851 |
| `73ddb3c` fix(mcp): stop building a value's JSON once --max-output is passed | S3 | PASS | 851 |
| `556b491` fix(mcp): request errors are never cut, and booleans are named as code | N1, N2, N3 | PASS | 853 |

- **The race test** (`swap-race`, macOS and Linux) makes 5,000 `vinex_get` calls of
  `sub/a.vx`, while a thread swaps `root/sub` with `root/alt`, a link to an outside
  directory, using `renamex_np(RENAME_SWAP)` or `renameat2(RENAME_EXCHANGE)`. Responses
  are not schema-checked in the loop; one call before the loop is.
  - Before (the new test on `e4de50c`'s code, in a scratch worktree, since removed):
    the outside file was read on the 3rd call (`999`, after 1 served and 1 refused).
  - After: no leak in 5,000 calls, three runs: 1,074, 1,118 and 959 served, the rest
    refused. The case takes 2.4 s.
- **Seen failing:**
  - `no-existence-oracle` failed on `e4de50c`: `../secretdir/../root/pricing.vx` was
    served (`725 USD`).
  - Its `pricing.vx/` row failed before the trailing-`/` rule.
  - `a_link_on_the_way_out_is_refused` and case 11 and `swap-race` failed with
    `O_NOFOLLOW` taken off the directory opens.
  - `a_file_opened_elsewhere_is_refused` failed with `check_opened` made to always
    accept (S2).
  - `a_swap_after_the_walk_never_reads_outside` failed with `open`'s identity checks
    taken out.
  - `a_directory_that_cant_be_listed_is_walked` failed with directories opened for
    reading (`EACCES`). They are now opened for search only: `O_SEARCH` on macOS,
    `O_PATH` on Linux.
  - `max-output-before-memory` failed before S3's fix, for `vinex_get` and for
    `vinex_inputs`: the answer was "needs more than 64M" and "needs more than 40M".
  - `request_errors_are_never_capped` failed with `resource` in place of `path`.
  - The N2 tests failed on the old wording.
  - Case 23a's new `vinex_eval` notification failed with the server made to answer
    that tool's notifications.
- **Timings** (debug build, macOS; the drive script makes sequential calls):

  | Shape | Before | After | Target |
  |---|---|---|---|
  | 1,000 `vinex_get` of `pricing.vx` | 1.50 s | 1.49 s | |
  | 1,000 calls 64 levels deep | 1.84 s (1.23×) | 1.80 s (1.21×) | ≤ 1.5× |
  | 1,000 calls, `"sub/" + "x/../" × 500 + "pricing.vx"` | 2.25 s | 2.17 s | < 3 s |
  | `vinex_get` of a 1,000,000-row column, `--max-output 4M` → `resource` | 23.45 s | 8.1 s | ≤ 26.0 s |
  | `vinex_get` `t`, 200,000 rows, `--max-output 1K --max-memory 256M` | "needs more than 256M" | "ask for less", 2.73 s | |

  - The walk's first version took 2.67 s deep (1.77×) and 6.6 s for the long path. Two
    changes fixed that. A name with more names after it is opened as a directory first,
    and looked at only if that fails. A directory followed by `..` is not entered.
  - For the 50,000-row table in `max-output-before-memory`, evaluating needs 56M (vinex's
    own count, bisected). Listing `t` under `--max-output 1K` needed 80M before S3's fix
    and 60M after.
- **N5** (already on `main`; not fixed here, for a separate `fix/` branch):
  - `big.vx` is a 200,000-row table `| v | w = v * 2 |`.
  - `vinex get big.vx t --json --max-memory 128M` panics in a debug build at
    `src/value.rs:380`, "table cells used before reading", exit 2. It does at `10388e4`
    too.
  - Over MCP, the same call gives ``internal error: table cells used before reading;
    nothing was written (please report this)``.
  - Release builds skip the `debug_assert!`.
  - It shows whenever memory runs out while the table's cells load. The 50,000-row file
    under `--max-memory 56M` gives it over MCP too.
- **CI** on `556b491`: [49082103741](https://github.com/vinexhq/vinex/actions/runs/49082103741)
  is green. That covers `gates` on Ubuntu, macOS and Windows, fuzz, dco and package, so
  `swap-race` ran on Linux too. Release (49082103833), npm alpha.1 (49082103732) and
  Dependencies (49082103809) are green. No new CI check was added.

**Re-review** (scoped, of `e4de50c..556b491`): approved. B1, B2 and S1 are closed with
no regressions; one new nit, N6.
- `9a25719` fix(mcp): a swap during the walk reads as the file changing (N6). The gate
  passed on this commit, 854 tests. The unit test `walk_errors_read_as_the_open_does`
  failed before the fix.
  - The first gate run on it failed once, in `calc_keeps_acls_and_extended_attributes`
    (`tests/cli.rs`), which this change doesn't touch. `ls -le` showed the ACL entry
    calc had kept as a raw UUID, not `user:nobody`: macOS's user-name lookup failed
    under the suite's load. The test passed 5 times out of 5 on its own, and the rerun
    of the full gate passed. This is a flaky test already on the branch, noted here and
    not fixed.

