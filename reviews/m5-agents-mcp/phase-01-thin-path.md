# Phase 1: The thinnest path — `vinex mcp --root`, the handshake, `vinex_eval`

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 9a9daeb..244158e (base 5e84035)
- **Date:** 2026-12-12

## Changes
- Cargo.toml, Cargo.lock (modified: `serde_core` direct, `unbounded_depth` moved to the normal dependency, `windows-sys` features)
- CLAUDE.md (modified: layout rows)
- SPEC.md (modified: §12.1, §14, §14.1, §14.6, §15)
- src/commands.rs (new), src/main.rs (modified), src/lib.rs (modified)
- src/root.rs, src/mcp.rs, src/tools.rs (new)
- tests/common/mod.rs (modified: `Mcp`, `mcp_schema`), tests/mcp.rs (new)
- tests/mcp/schema-2025-06-18.json, schema-2025-11-25.json, schema-2026-07-28.json (new)
- plans/m5-agents-mcp/phase-01-thin-path.md (Handover)

## Gates
- Author's Handover: `git rebase --exec` gate PASS on all 7 code commits (nextest, clippy,
  fmt, `calc --check SPEC.md`, oracle, Windows clippy); 800 tests at the tip; timings for
  tasks 1, 2, 3, 5, 6 recorded (not re-run by the reviewer).
- Reviewer ran only targeted things: one debug build of the tip and one of the base
  (for a CLI differential), its own wire scenarios against the binary,
  `cargo nextest run mcp tools` and `cargo nextest run m5_acceptance` on a mutated copy
  (in a scratch worktree, not on the branch).
- Vendored schemas: SHA-256 of the three files equal the Handover's, and equal
  `schema/<rev>/schema.json` fetched from upstream at `f440e1ea…`.

## Checklist
- [x] Delivers what the phase file asks for (cases 1–4b, 5a, 6a, 7, 7a, 8, 21–23; `PENDING` the 25 ids)
- [ ] TDD compliance — every behaviour has a test that was seen failing: **no** for the per-call limits (finding 1) and "never run" of notifications (finding 4)
- [ ] Matches SPEC.md — two SPEC statements don't hold (findings 2, 3)
- [x] Edge cases: blank, empty, zero, negative, huge, malformed, unicode
- [x] Errors: right code, location and hint (codes and `id` presence as R6; see nits 5, 6)
- [x] No panics on user input; no unbounded recursion or quadratic paths on large files

What was tried and held:
- **Eras.** No `initialize` and no `_meta` (`tools/list` → `-32602`; `ping` → `{}`;
  `server/discover` → `-32602`); modern requests before and after `initialize`; a 2025
  request after a modern one; `ping`/`initialize` with modern `_meta` → `-32601`;
  `_meta: []` → `-32602`; `_meta: {}` → treated as 2025; version `2099` without
  `clientCapabilities` → `-32602` (row 2 before row 3), with it → `-32022` and `data`;
  `notifications/initialized` sent *with* an id → `-32601`; `params: []` → `-32602`;
  `initialize` with a numeric `protocolVersion` → `-32602`. All as R4.
- **Ids.** `"1"` and `1` echoed with their types; `u64::MAX` and `i64::MIN` echoed;
  `2^64`, `1.5`, `1.0`, `-0`, `null`, `true`, `{}` → `-32600` without `id`; repeated
  `id` → `-32600` without `id`; a string id holding U+007F, U+0085, U+009F, U+2028,
  U+2029 echoed escaped; responses from the client (`result`/`error`, no `method`) →
  `-32600` with their id (phase 1's row of R6).
- **Framing.** A line of exactly 1 MiB and 1 MiB + `\r` answered; 1 MiB + 1 and
  1 MiB + `\r\r` → `-32600`; `\r\r\n` and whitespace-only lines skipped; a BOM, a NUL,
  trailing `{}` → `-32700`; `"\ud800"`, `"\udc00\ud800"`, CESU-8 bytes → `-32700`; nesting
  128 read, 129 refused, 900,000 `[` refused at once; a last line without `\n` answered.
- **Output.** Every line of every scenario parsed; none had `"id":null` or a raw
  control character (U+0000–U+001F, U+007F–U+009F, U+2028/9 checked). A 20,000-line
  mutation fuzz of valid requests through the binary: 19,654 responses, all JSON, no
  `"id":null`, no raw control character, no panic, exit 0.
- **`vinex_eval`.** The roadmap case gives `isError: true`, `unit-mismatch` and the hint
  `to increase by 7%, write  29 USD * (1 + 7%)`; `content[0].text` parses to
  `structuredContent` for 17 expressions (errors, dates, lists, U+2028, U+202E, 200-deep
  `SUM(`); every R7 argument row and its message/hint; unknown argument names with
  U+202E shown escaped.
- **Limits.** `--max-steps 100`, `--timeout 1ms`/`200ms`, `--max-memory 20M`/`1K`: each
  call that exceeds gets its own `resource` result and the next call succeeds.
- **Shutdown.** EPIPE (read end closed before the first answer): exit 0 at the first
  answer, stderr only the serving line (5 of 5); fd 1 closed at spawn and stdout on
  `/dev/null`: exit 0; end of input right after a 0.3 s call: both answers written,
  exit 0.
- **Roots (D6) on this Mac, real `HOME`.** Refused: `/System/Volumes/Data`,
  `/System/Volumes`, `/System`, `/Users`, `~`, `~/`, `~/.`,
  `/System/Volumes/Data/Users`, `/System/Volumes/Data/Users/<me>`, `/USERS`,
  `/users/<ME>`, symlinks to `~`, `/Users` and `/System/Volumes/Data`, `.` in `~`;
  `/` → "filesystem root". Served: `/Volumes`, `/private`, `/tmp`, `/dev`, `/Library`,
  `~/Library`. No `--root` from cwd `/` (with and without `--json`) → exit 2, R1's two
  lines, stdout empty. Unreadable directory, symlink loop, a name with a newline
  (shown `\u{a}`): `cannot serve`, exit 2. `HOME` unset or empty → the OS home
  (`getpwuid_r`) is used. The WSL, devcontainer and macOS shapes are unit-tested by
  identity with a fake file system (`/mnt/c`, `/c`, `Users/*`, `/workspaces/repo`).
- **Task 1 refactor.** 57 CLI invocations run with the base (5e84035) and tip binaries
  (eval text/JSON/`-f` .vx/.md/missing/stdin/`--markdown`, get, set, check, calc
  `--check` and `-`, inputs, clap errors, `--max-steps`, `--timeout 0ms`,
  `--max-memory 1K`, invalid UTF-8 on stdin, a BOM): exit code, stdout and stderr
  byte-identical, except `vinex` alone and `vinex --json`, whose subcommand lists now
  name `mcp` (expected).
- **E2E harness.** `verdict` is right in all four combinations (and unit-tested);
  delivered cases assert exact text, codes and `id` presence; every line is validated
  against the era's schema. Case 4b's change does not hide a server bug: the server exits
  at its first failed write when nothing else holds the pipe (above), and the case still
  fails if it never exits. The flake's likely cause is in the harness: all cases run on
  threads of one process, and on macOS a pipe created by one `Command::spawn` can be
  inherited by a child another thread spawns at the same moment (std sets `FD_CLOEXEC`
  after `pipe()` there), which then holds the read end. If that child lives longer than
  the 5 s of pings (pending cases run up to 10 s, and again with 120 s if they time out)
  4b can still fail; worth knowing if it flakes again, not a finding.

Deviations the author lists:
1. `1e400` → `-32700`: acceptable as behaviour, but SPEC doesn't say so (finding 3).
2. `--markdown` message: acceptable (text `error[usage]`, exit 2, as R1 asks).
3. `serde_core` direct and `unbounded_depth` normal: acceptable. `serde_core` 1.0.230
   is already in the graph through serde_json 1.0.157 (the lock gains only the edge);
   `unbounded_depth` only adds `disable_recursion_limit`, called only by `read_json`,
   which counts depth itself (900,000 `[` refused at once). Every other serde_json parse
   keeps its own limit.
4. `#[cfg(test)] PANIC_NEXT_CALL`: acceptable (compiled out of the binary,
   thread-local). Finding 4 suggests a second use for it.

## Findings

### 1. should-fix — the per-call limits have no test; two mutants survive

- **Where:** src/mcp.rs:481 (`crate::limits::set(self.config.limits)` in `tools_call`);
  src/main.rs `MCP_TIMEOUT`; task 6's criterion "A call with `--max-steps 100` and `SUM`
  of 300 items → `resource`…" is ticked, but no test asserts it (case 16, the only test
  that uses `--max-steps` on `vinex mcp`, is pending and fails on phase 3's wording).
- **Scenario:** in a scratch copy, move `limits::set` from `tools_call` into
  `Server::new` (the deadline then counts from the server's start, not the call's).
  `cargo nextest run mcp tools` (22 tests) and `cargo nextest run m5_acceptance` both
  pass. The mutant's binary, `vinex mcp --root r --timeout 1s`: `initialize`, wait
  1.5 s, `vinex_eval {"expr":"1 + 1"}` → `isError: true`,
  `the expression took longer than 1s; raise the limit with --timeout`; the tip answers
  `2`. Removing the call entirely (no limits at all, no 30 s default) also passes every
  test.
- **Fix:** a unit test of `handle_line` (or an E2E case delivered now) with a `Config`
  whose `limits.steps` is 100: a `SUM` of 300 items → `resource`, then `1 + 1` → `2`;
  and one with a short timeout, a call after more than that timeout has passed since
  `Server::new` → not `resource`. A test that `vinex mcp` without `--timeout` gets
  30 s (e.g. `Config` built by a function `main.rs` shares, or the help text).

### 2. should-fix — SPEC §15.1: "When stdout is closed, it exits 0 at once" is not what happens

- **Where:** SPEC.md:3047.
- **Scenario:** start `vinex mcp --root r` with its stdout's read end closed, send
  `{"jsonrpc":"2.0","method":"notifications/initialized"}`, keep stdin open: after 2 s
  it is still running; it exits 0 only when the next request
  (`{"jsonrpc":"2.0","id":1,"method":"ping"}`) is answered and the write fails. That is
  R1's rule ("exits 0 when a write to stdout fails"); the SPEC promises more.
- **Fix:** "When stdout is closed, it exits 0 at its next response." (Or make it true,
  e.g. by polling stdout for `POLLHUP`, which is more than phase 1 needs.)

### 3. should-fix — a number beyond binary64 anywhere in a request: `-32700` without `id`, which SPEC doesn't allow

- **Where:** SPEC.md:3102 (`-32700` row) and §15.3 ("a JSON number where a text is
  expected is refused"); src/mcp.rs `read_json`; Handover deviation 1.
- **Scenario:** after `initialize`,
  `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":1e400}}}`
  → `{"jsonrpc":"2.0","error":{"code":-32700,"message":"the line is not JSON: number out of range at line 1 column 101"}}`.
  The line is JSON (RFC 8259 sets no range), SPEC lists `-32700` only for non-JSON
  lines, and §15.3 makes a number where text is expected a `usage` tool result. Because
  the error has no `id`, the client's call 3 is never answered and waits for its own
  timeout. The deviation as recorded mentions only the `id`; it applies to any member
  (`arguments`, `_meta`, `params.pad`).
- **Fix:** accept the behaviour (no client that goes through binary64 can send it) but
  write it in SPEC's `-32700` row ("…, or holds a number beyond binary64's range") and
  in the design's R3/R6, so the spec and the code agree.

### 4. nit — `notifications_are_never_answered_or_run` can't see a notification being run

- **Where:** src/mcp.rs:871.
- **Scenario:** change `respond` so that a message without `id` is passed to
  `self.request(…)` and its result dropped: the test, and the whole MCP suite including
  `m5_acceptance`, still pass. "Never run" is untested until case 23a (phase 3).
- **Fix:** set `tools::PANIC_NEXT_CALL` before the `tools/call` notification and assert
  afterwards that it is still set (or that a following call is not `internal`).

### 5. nit — the hint for a number argument shows a rounded value

- **Where:** src/tools.rs:134.
- **Scenario:** `{"expr":0.30000000000000000001}` → hint `write it as text: "0.3"`;
  `{"expr":12345678901234567890123}` → `write it as text: "1.2345678901234568e+22"`.
  The INSTRUCTIONS tell agents the hint holds corrected code; copying it changes the
  value, which is what refusing numbers is meant to prevent.
- **Fix:** quote the number only when it is an `i64`/`u64` (where `{n}` is exact);
  otherwise a hint without a value (`write the number as text, in quotes`).

### 6. nit — integer ids written `-0` or `1.0` are refused as non-integers

- **Where:** src/mcp.rs:328.
- **Scenario:** `{"jsonrpc":"2.0","id":-0,"method":"ping"}` and
  `{"jsonrpc":"2.0","id":1.0,"method":"ping"}` → `-32600`, no `id`. MCP's `RequestId` is
  `["string","integer"]`, and JSON Schema's `integer` accepts both (zero fractional
  part). R3 defines "integer" as `i64`/`u64`, so this is the design's choice; no client
  is known to send these.
- **Fix:** none needed now; if kept, SPEC §15.2 could say "an integer written without a
  fraction or exponent".

### 7. nit — the `mcp` unit tests leave a directory in the temp dir per test process

- **Where:** src/mcp.rs:633 (`server()` creates `vinex-mcp-unit-<pid>` and never
  removes it).
- **Scenario:** after the author's and this review's runs, 147 `vinex-mcp-unit-*`
  directories are in `$TMPDIR` on this machine (nextest runs each test in its own
  process).
- **Fix:** remove it at the end of each test (a guard with `Drop`), as `root.rs`'s
  `scratch` does.

### 8. nit — a `HOME` that isn't a directory silently weakens the refusals

- **Where:** src/root.rs:281 (`home_from`), src/root.rs:340.
- **Scenario:** `HOME=/etc/hosts vinex mcp --root /Users` → served, with no note on
  stderr (ancestors of `/private/etc/hosts` are refused instead of `/Users/<me>`'s);
  `HOME=/nonexistent/x vinex mcp --root /Users` and `--root /System/Volumes/Data` →
  served, with a note that speaks only of the mount point. `HOME` unset or empty does
  fall back to `getpwuid_r`.
- **Fix:** treat a `HOME` that doesn't resolve to a directory like an unset one (fall
  back to the OS home), or at least say on stderr that the home check was skipped.

**CHANGES REQUESTED** (no blockers; three should-fix).

## Resolution

All in `fd0a558` (code, tests, SPEC) and the docs commit after it (design notes,
Handover). The gate passed on `fd0a558` (805 tests); `git rebase --exec` over the fix
commits passed.

1. **Fixed.** `mcp::tests::each_call_runs_under_the_servers_step_limit` (steps 100: a
   300-item `SUM` → `resource` ending `raise the limit with --max-steps`, then `1 + 1` →
   `2`), `each_call_has_its_own_timeout` (200 ms timeout; calls 300 ms and 600 ms after
   `Server::new` both answer), `a_call_has_30_seconds_unless_timeout_says_otherwise`
   (`mcp::call_limits`, now what `main.rs` uses; `MCP_TIMEOUT` is gone). Seen red: with
   `limits::set` moved into `Server::new` both call tests fail; with it removed the step
   test fails; before `call_limits` existed the default test didn't compile.
2. **Fixed (SPEC).** §15.1 now says a closed stdout ends the server at its next
   response, which can't be written (R1's rule; polling for `POLLHUP` is more than the
   phase needs). Same sentence in the design doc and the phase file's R10.
3. **Fixed (SPEC and design).** §15.2's `-32700` row: "or a line holding, anywhere, a
   number beyond binary64's range (`1e400`)". The design doc (§2's reading rules and its
   error table) and the phase file's R3/R6 say the same; the behaviour is kept.
4. **Fixed.** `notifications_are_never_answered_or_run` sets `tools::PANIC_NEXT_CALL`,
   sends a 2026-07-28 `tools/call` notification among the others, and asserts the switch
   is still set. Seen red with your mutant (a notification passed to `request`).
5. **Fixed.** The hint quotes the number only when it is an `i64`/`u64`; otherwise
   `write the number as text, in quotes`. Test
   `a_number_that_isnt_an_exact_integer_is_not_quoted_in_the_hint` (`0.300…01`,
   `12345678901234567890123`, `1.5`, `1e3`; `-7` still quoted), seen red first.
6. **Kept, SPEC worded.** §15.2: ids are "written without a fraction or an exponent:
   `1.0` and `-0` are not ids". Accepting them would mean echoing `1.0` or `-0.0`, which
   serde_json doesn't keep as written.
7. **Fixed.** The unit tests' server is a `TestServer` that removes its scratch root
   (unique per server) when dropped; the 147 left-over directories were removed and a
   run of the `mcp` tests leaves none.
8. **Fixed: refused, with a message.** A home (from `HOME`/`USERPROFILE`, or the system)
   that doesn't resolve to a directory makes `vinex mcp` refuse to start, exit 2:
   ``error[path]: cannot check the root against the home directory: HOME is `/etc/hosts`, not a directory``,
   hint `set HOME to your home directory`. Test
   `a_home_that_isnt_a_directory_is_refused_with_a_message` (a file, and a missing path),
   seen red first; SPEC §15.1 says so. With no home known at all the server still serves
   and notes it on stderr, as before. This is user-visible: in a container whose user's
   home is `/nonexistent` (Debian's `nobody`), `vinex mcp` now needs `HOME` set to a
   directory.

Case 4b (not a finding): a process-wide lock around every spawn of the test harness
(`Command::spawn` in `tests/common`) was tried before the ping loop: the case still
failed once in 32 runs, so the inherited-pipe explanation isn't confirmed and the lock
wasn't kept. The ping loop stays (60 consecutive passes); if 4b flakes again, the next
step is to have the harness create the pipes itself with `FD_CLOEXEC` (`libc::pipe` +
`fcntl` under the same lock) and pass them as `Stdio`.
