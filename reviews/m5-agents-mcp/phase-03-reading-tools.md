# Phase 3: Reading tools and paths

- **Reviewer:** Claude Opus 5.5 (fresh agent; not the author)
- **Commits:** 77b1e8d..e4de50c (base `10388e4`)
- **Date:** 2026-12-13

## Changes
- CLAUDE.md (modified)
- SPEC.md (modified: §12.1, §14.3, §14.4, §14.6, §15.1–§15.6)
- plans/m5-agents-mcp/phase-03-reading-tools.md (modified)
- schema/v1.json (modified)
- src/commands.rs (modified: `get`, `check` and `inputs` moved in; `FileArg`; output limit; caps)
- src/files.rs (modified: `load_as`, `read_file`)
- src/limits.rs (modified: `Exceeded::message` per surface)
- src/main.rs (modified: the moved commands, `--max-output`)
- src/mcp.rs (modified: wire rows, notification rule)
- src/report.rs (modified: MCP wording, `names` cap)
- src/root.rs (modified: `request_path`, `refused_spelling`, `fold`, `display_path`, step 7)
- src/tools.rs (modified: the tool table, argument checks, the four runners)
- tests/cli.rs, tests/common/mod.rs, tests/mcp.rs (modified)

## Gates
- Author's Handover: the gate passed on each of the 7 commits
  (`git rebase --exec /private/tmp/m5p3/gate.sh 10388e4`: nextest, clippy, fmt,
  `calc --check SPEC.md`, the oracle, Windows clippy). 847 tests at `210d4c4`. CI
  [49075913159](https://github.com/vinexhq/vinex/actions/runs/49075913159) is green on
  `c49cd8d`. (Not re-run by the reviewer.)
- The reviewer built once (debug) and drove `vinex mcp` over stdio with small Python
  scripts. It also built the phase base (`10388e4`) in a scratch worktree to compare
  the CLI before and after, and ran one mutation in another scratch worktree. Both
  worktrees were removed afterwards.

## Checklist
- [ ] Delivers what the phase file asks for: no. Request paths leak whether outside
      files exist (B1), and step 7 can be raced (B2).
- [ ] TDD compliance: no. Step 7's refusal has no test; disabling it entirely keeps every
      test green (S2).
- [x] Matches SPEC.md, apart from §15.5's non-disclosure sentence, which B1 falsifies.
      §15.6's sentence about `--max-output` holds, but the plan's "never built first"
      does not (S3).
- [x] Edge cases: blank, `-`, NUL, U+202E, NFC/NFD, case, 1 MiB paths, FIFO, device,
      loops, dangling links. All are handled apart from the findings below.
- [x] Errors: right code, location and hint. The argument-error table matches exactly.
- [x] No panics or quadratic paths in the new code. A 1 MiB path resolves in 0.2–0.33 s,
      linear. RSS is flat over 1,200 calls. One panic exists already on `main` (N5).

## Findings

### B1 (blocker): a request path leaks whether any file or directory outside the root exists
**Where:** `src/root.rs` `request_path` and `resolve_prefix`; SPEC §15.5 ("A path outside
the root gets that answer whether it exists or not").

A path that leaves the root and comes back through `..` folds to a path inside the root.
Whether it is then served or refused depends on whether the outside component exists:
`canonicalize`, or the name-by-name walk, has to look it up. So the agent gets an
existence oracle for any path on disk, with no symlink needed. Root `/private/tmp/rv3/s/root`,
`vinex_get` `{"names": ["ltv"]}`:

| `file` | Result |
|---|---|
| `../secretdir/../root/pricing.vx` (exists) | served, `725 USD` |
| `../nosuchdir/../root/pricing.vx` | `` `…` resolves outside the root `…` `` |
| `../secretfile.txt/../root/pricing.vx` (a file) | served |
| `../nosuchfile.txt/../root/pricing.vx` | resolves outside |
| `../locked.vx/../root/pricing.vx` (mode 000) | served |
| `/Users/<user>/.ssh/../../../private/tmp/rv3/s/root/pricing.vx` | served |
| `/Users/<user>/.nosuch_ssh_zz/../../../private/tmp/rv3/s/root/pricing.vx` | resolves outside |
| `../secretdir/../root/missing.vx` | `cannot read …: No such file or directory` |
| `../nosuchdir/../root/missing.vx` | resolves outside |

A prompt-injected agent can therefore test for `~/.ssh/id_ed25519`, `~/.aws/credentials`
and similar paths. The same leak works through a symlink loop that passes outside: with
`root/ping.vx` → `../ext/b.vx` and `ext/b.vx` → `../root/ping.vx`, the answer is
`cannot read: too many levels of symbolic links`. When `ext/b.vx` is missing, it is
`resolves outside`.

Part of this comes from the design's step 4 (resolve the unfolded path), and part from
the implementation: the walk also passes through regular files (S1).

**Fix:** never look up a name outside the root. Walk relative paths from the root, and
absolute paths from the part that matches one of the root's spellings. Refuse, with the
same message whatever exists, at the first step that would leave the root: a `..` at
the root, or a symlink whose target leads out. For other absolute paths, refuse one that
contains `..` before resolving it, so `canonicalize` can't be used to probe. Add the rows
above to case 10 or 11, each with an existing and a missing outside component, and
require byte-identical answers.

### B2 (blocker): step 7 is defeated by a directory swap between resolving and taking the file's identity
**Where:** `src/root.rs` `request_path`, which ends with `let id = file_id(&resolved)`,
and `RequestPath::check_opened`. Plan step 7: "This catches a directory swapped for a
symlink between steps 4 and 7."

`request_path` resolves the path with `canonicalize`, then checks containment with
`within`, then takes `id = file_id(&resolved)`, which follows symlinks in every
component. `within` passes no matter what `sub` is at that moment, because `root` is
always an ancestor of `resolved`. Suppose `root/sub` is swapped for a symlink to an
outside directory after `canonicalize` and before `file_id`. Then `id` is the outside
file's identity, the open reaches the outside file, `F_GETPATH` reports an outside path,
and the hard-link fallback `same_file` accepts it, because the handle's identity equals
that `id`.

Scenario (macOS):
- Layout: `race/root/sub/a.vx` holds `ltv = 1`; `race/ext/a.vx` holds
  `ltv = 999  # SENTINEL_6b1f`; `race/root/alt` is a symlink to `race/ext`.
- A loop calls `renamex_np("root/sub", "root/alt", RENAME_SWAP)` while a server on
  `race/root` gets 5,000 `vinex_get` `{"file":"sub/a.vx","names":["ltv"]}`.
- Result: `SERVED 1` 2,218 times, `resolves outside` 2,130, `changed while vinex was
  reading it` 47, and **`SERVED 999` 605 times**: the outside file's value. The expected
  result is never 999.

The swapper is a local process with write access to the root, which narrows the threat
model, but step 7 exists for exactly this case. Linux has the same code path
(`/proc/self/fd` plus the same fallback). This was not run on Linux.

**Fix:** don't take the fallback's identity through a path that can contain a swapped
symlink. Open `resolved`, which has no symlinks by construction, so that no component
may be a symlink: `O_NOFOLLOW_ANY` on macOS, `openat2` with `RESOLVE_NO_SYMLINKS` on
Linux, or an `openat(O_NOFOLLOW)` walk from a root descriptor. Take the identity from
that handle, or compare it with the identity from step 4 taken the same way. Pin it with
a deterministic unit test (S2).

### S1 (should-fix): the name-by-name walk passes through regular files, so MCP serves paths the CLI refuses
**Where:** `src/root.rs` `resolve_prefix`. A non-symlink name is pushed without checking
that a following name or `..` needs a directory.

Scenario: `vinex_get` `{"file":"pricing.vx/../pricing.vx","names":["ltv"]}` returns
`725 USD`. The CLI, `vinex get pricing.vx/../pricing.vx ltv --json` in the root, exits 2
with ``cannot read `pricing.vx/../pricing.vx`: Not a directory (os error 20)``. That
breaks "structuredContent is exactly what the CLI prints". It also extends B1's oracle
from directories to files (`../secretfile.txt/../…`). The cause is that `canonicalize`
fails with ENOTDIR, and the walk, meant for over-long paths, then completes.

**Fix:** in the walk, when a non-symlink is followed by another name or `..`, require
it to be a directory, and return ENOTDIR otherwise. Or take the walk's result only when
`canonicalize` failed with ENAMETOOLONG.

### S2 (should-fix): the refusal half of step 7 has no test
**Where:** `RequestPath::check_opened`, `src/root.rs:293`.

Mutation, in a scratch worktree: the first line of `check_opened` becomes
`if true { return Ok(()); }`. Then
`cargo nextest run -E 'binary(mcp) | test(root::) | test(files::)'` reports 30 run,
30 passed, `m5_acceptance` included. Step 7's only test, 12b, exercises acceptance. No
test shows a swapped-in outside file being refused, so B2 went unnoticed (tdd.md: a
behaviour needs a test seen failing).

**Fix:** a unit test that calls `check_opened` with a handle to an outside file and a
`RequestPath` whose identity is the inside file's: refused. Another that builds the B2
state deterministically: resolve, swap, then open. Each must be seen red with the check
removed.

### S3 (should-fix): `--max-output` builds the whole report before cutting it, so an over-limit read asks for more memory
**Where:** `src/commands.rs` `get`. `value_json_text` builds each value's full JSON text
before `print_envelope` writes through the capped buffer. `inputs`
(`Json::from(items).to_string()`) and `check` (`files`) do the same. Plan task 5:
"Counted while writing … a report larger than the limit is never built first and
checked afterwards."

Scenario: `big.vx` is a 200,000-row table `| v | w = v * 2 |`. Under
`vinex mcp --max-output 1K --max-memory 256M`:
- `vinex_get` `{"names":["t[200000].w"]}` is served in 2.9 s;
- `vinex_get` `{"names":["t"]}` gives `` `big.vx` needs more than 256M of memory;
  restart vinex mcp with a higher --max-memory ``.

The agent follows the hint. After a restart with `--max-memory 2G`, the same call says
`the result is larger than 1K; ask for less`, after 8.9 s. The first message is the
wrong advice. The Handover's own number agrees: the 1,000,000-row column under 4M took
23.45 s against the CLI's 23.64 s to print all 121 MB, so stopping at 4M saved nothing.

**Fix:** write each value's JSON through the bounded `JsonOut` as it is produced, or
give `value_json_text` a byte budget so it stops once the remaining output is used.
Then add a test with `--max-memory` set just above what evaluation needs.

### N1 (nit): case 23a (a) lacks the `vinex_eval` notification the plan asks for
**Where:** `tests/mcp.rs`, case `23a`. The plan's input is "a `tools/call` without `id`
naming `vinex_calc` …, then one naming `vinex_eval` `{"expr":"1+1"}`". The case sends
only the `vinex_calc` notification. That tool doesn't exist yet, so a server that ran
known tools' notifications silently would still pass the E2E case. The unit test
`a_tools_call_without_an_id_never_reaches_a_tool` covers the rule, so this is a gap in
the E2E case only. **Fix:** add the `vinex_eval` notification, then `silent_for`.

### N2 (nit): booleans named by value read as negation
`vinex_get` `{"file": true, "names": ["x"]}` gives ``` `file` must be text, not true ```,
and `{"names":[false]}` gives "… not a list holding false". "Must be text, not true"
reads as "it isn't true that it must be text". **Fix:** `` not `true` `` or
"not the value true".

### N3 (nit): under a small `--max-output`, a `usage` or `path` error turns into "ask for less"
With `--max-output 1K`:
- `vinex_get` `{"file": "x"×2000 + ".vx", …}` returns `resource` ("the result is larger
  than 1K; ask for less …"), not the missing-file `path` error;
- `{"zz"×1000: 1}` returns the same `resource`, not `vinex_get has no argument …`.

The replacement report also carries the 2 KB `file`, so it is larger than the limit it
reports. Only reachable with unusual limits. **Fix:** never cap a request-level error
report (they are short apart from the echoed `file`), or cap only command reports.

### N4 (nit): the Handover's byte-comparison evidence doesn't match the repository
The Handover reports "294 captures (…) on every file in `examples/`", but `examples/`
holds one file (`pricing.vx`). 294 can't come from 8 commands × 1 file. The reviewer
compared the base (`10388e4`) and tip binaries instead. That was 322 CLI invocations
(`get`, `check`, `check --overrides`, `inputs` and `eval -f`, text and `--json`) on
`tests/builtins/*.vx`, `SPEC.md`, `README.md`, `pricing.vx` and hostile files: stale,
no pragma, CRLF, a quote and an apostrophe in the name, U+202E in the name, Markdown
with isolated blocks, no shared blocks, empty, invalid UTF-8, missing, FIFO, device,
loop, directory, `--max-steps` 5. The comparison covered stdout, stderr and the exit
code, and **found no difference**. So the claim holds; only the record is off.
**Fix:** say what was captured.

### N5 (nit, already on `main`, outside this diff): `get` of a table under a low `--max-memory` hits a `debug_assert!`
`vinex get big.vx t --json --max-memory 128M` (the S3 file) panics in a debug build, at
`src/value.rs:380` ("table cells used before reading"), exit 2. That holds at `10388e4`
and at the tip. Over MCP, the same call becomes ``internal error: table cells used
before reading; nothing was written (please report this)``. Release builds skip the
assert. **Fix:** in a separate `fix/` branch, make display tolerate cells left unloaded
when a resource ran out, or check `limits::exceeded()` before building the value text.

### Tried and held (no finding)
- **Containment:** these all give the exact "is outside" or "resolves outside" message,
  with the sentinel nowhere in the output:
  - `..`, absolute paths, `/dev/null`, `/dev/zero`, `/dev/fd/0` and `/dev/stdin`;
  - missing, `000` and unreadable-directory variants;
  - symlink chains, a dangling link, a link to `/dev/zero`, and `outdir/../…`.
- **Spellings:** NFC, NFD and upper-case names are served. A FIFO named `.vx` is refused
  at once. A self-loop gives "too many levels of symbolic links".
- **Spellings of the root:** `/PRIVATE/TMP/…` and `/tmp/…` are served when the file
  exists and get "is outside" when it is missing, as §4.2 intends.
- **Timing:** each case, measured 2,000 times locally (medians):
  - outside paths: existing 93.5 µs, missing 87.0 µs, mode 000 93.3 µs;
  - deep outside paths: existing 98.8 µs, missing 94.6 µs.

  A missing path answers about 6 µs faster. That is measurable locally, but not through
  an MCP client and an LLM, and far weaker than B1. It is acceptable.
- **Windows rows:** by reading and by the unit tests, on every OS:
  - UNC, `\\.\`, `\\?\`, `//server`, `\x.vx`, `/x.vx`, `C:x.vx`, `c:`, ADS (`ab:c.vx`,
    `x.vx:$DATA`) and `display_path` are right;
  - `CON` and `NUL.vx` aren't refused by spelling, but the type check or identity check
    refuses them, so nothing can be read through them.
- **Argument checks:** every row of the plan's table matches exactly. So do `null` and
  list or object `file`, numbers inside `names`, a 22-digit number, and `arguments`
  given as `null`, `[]` or a text (`-32602`).
- **MCP results against the CLI:** 90 calls on the 18-file corpus. 68 are byte-equal;
  the other 22 differ only by the two MCP wordings (stale hint, pragma). `isError`
  equals `!ok` every time.
- **D15 caps** at 1,000 and 1,001 items:
  - `errors`, `warnings`, `names` and `changes` are cut, with `*_omitted` only above 0;
  - the kept prefix equals the CLI's;
  - the counts are right on a file with mixed errors and stale annotations;
  - `inputs` (3,000) and `get` `values` (3,000) are never cut;
  - the phase 2 nit's `changes` cap for `check` is applied.
- **`--max-output`:** exactly at the limit (182 bytes) the result is served; one byte
  under, it is refused. `0`, `1Q`, `1.5K`, an empty value and a huge number all exit 2.
- **The refactor:** the CLI output is unchanged (N4's 322-command diff).
- **Wire rows:**
  - a notification `tools/call` and a lone surrogate behave as specified;
  - a last line without `\n` is answered;
  - `id` `null` gets `-32600` without an `id`;
  - a response's `id` is escaped on stderr (`\u{202e}`, `\u001b`).
- **Memory:** 1,200 calls of `check`, `inputs`, `get` and refused paths under
  `--max-memory 48M` kept RSS at 30–31 MB, with no resource errors.

**CHANGES REQUESTED** (2 blockers, 3 should-fix, 5 nits).

## Resolution

Fix commits `80d4115..556b491` (base `e4de50c`). Each one was gated with
`git rebase --exec`; the details are in the phase file's Handover, under "Review fixes".

- **B1** (`80d4115`): `request_path` no longer uses `canonicalize`. It walks the path one
  name at a time from the opened root. A `..` at the root is refused as `is outside`,
  even if the path comes back. So is an absolute path that doesn't start with the root,
  compared component by component (case aside on Windows). A link's absolute target must
  also start with the root. Nothing outside the root is ever looked up.
  `no-existence-oracle` checks pairs of existing and missing outside names. It covers
  relative and absolute forms, a locked file, and links out of the root and back in.
  Each pair gets the same message, and the sentinel appears nowhere. It failed on
  `e4de50c`. This is a user-visible tightening of design §4.2's step 4: the design is
  amended, SPEC §15.5 is rewritten, and the phase file lists it as a deviation.
- **B2** (`80d4115`): each directory is held open as the walk goes:
  - Unix: `fstatat(AT_SYMLINK_NOFOLLOW)`, then `openat(O_NOFOLLOW)`. Directories are
    opened for search only, `O_SEARCH` on macOS and `O_PATH | O_DIRECTORY` on Linux.
  - Windows: directory handles opened without delete sharing, which can't be renamed or
    removed while held.

  The file is opened through the last directory held, without following a link, and
  must have the identity the walk saw; otherwise the call fails with `changed while vinex
  was reading it`. Step 7's check of the opened handle's own path stays as a second
  check. The `swap-race` case reproduces your scenario: 5,000 calls while `root/sub` is
  swapped with a link out. On `e4de50c` it read the outside file on the 3rd call. Now
  there is no leak in 5,000 calls, over three runs, in 2.4 s each. No new crates:
  `libc` (unix) and `windows-sys` were already dependencies.
- **S1** (`80d4115`): a name followed by another name, or by a trailing `/` or `/.`,
  must be a directory. Otherwise the call fails with "Not a directory", as the CLI says.
  `no-existence-oracle` checks `pricing.vx/../pricing.vx`, `pricing.vx/`, `pricing.vx/.`
  and `sub/..` against the CLI's report. On Windows, which folds `..` before looking,
  only the first is compared, and it is served there by both.
- **S2** (`80d4115`): `a_file_opened_elsewhere_is_refused` fails when `check_opened`
  always accepts. `a_swap_after_the_walk_never_reads_outside` covers two swaps after the
  walk. In the first, the directory is moved and a link to an outside one put in its
  place: the directory held is read, which is inside. In the second, the file is
  replaced by a link out, then by another file: both are `Changed`. It fails with
  `open`'s identity checks taken out.
- **S3** (`73ddb3c`): `value_json_text` and `json_text_at` take a byte budget, the room
  left under `--max-output`. Displays and JSON stop once it is passed. `get`, `eval` and
  `inputs` then mark the report as overflowed before the stale check runs. `inputs` now
  writes its items as text, with `value` spliced in last, as serde_json orders the keys.
  - `max-output-before-memory` failed before the fix, with `--max-memory` just above
    what evaluation needs: 64M for a 50,000-row table (evaluation needs 56M), and 40M
    for a 100,000-item list (it needs 32M).
  - Your 200,000-row scenario at 256M now answers "ask for less" in 2.73 s.
  - The 1,000,000-row column under 4M went from 23.45 s to 8.1 s.
  - `check` is unchanged: its lists are capped at 1,000 as they are built, and what it
    asks for (`overrides`) is one entry per annotation.
  - SPEC §15.6 says when the limit is found out (in `556b491`).
- **N1** (`556b491`): case 23a also sends a `vinex_eval` `{"expr":"1+1"}` notification
  before `silent_for`. It failed with the server made to answer that tool's
  notifications.
- **N2** (`556b491`): booleans are named as code, `` not `true` `` and
  `` not a list holding `false` ``. Two unit tests check this.
- **N3** (`556b491`): `usage_error`, `load_failed` and a path refusal lift the buffer's
  limit before writing (`Output::unbounded`). `request_errors_are_never_capped` checks a
  2 KB missing file, a 2 KB outside path and a 2 KB unknown argument under a 1K limit.
- **N4**: the Handover now says what was captured: 98 invocations on 7 fixtures, 294
  files. It notes your 322-invocation comparison too.
- **N5**: not fixed here, as asked. The exact reproduction is in the Handover's notes,
  including the 50,000-row file under 56M over MCP.

Also from the "tried and held" notes: `/PRIVATE/TMP/…` is now refused as outside (B1's
rule), where it was served.

CI on `556b491`: [49082103741](https://github.com/vinexhq/vinex/actions/runs/49082103741)
is green, Windows included. B1 and B2 await a scoped re-review of `80d4115`.

## Re-review (fixes)

- **Reviewer:** Claude Opus 5.5 (the same reviewer agent, a scoped re-review of
  `e4de50c..556b491`, mainly `80d4115`)
- **Date:** 2026-12-13
- **Built:** `abcd603` (debug), which differs from `556b491` only in docs. No gates or
  long timings were re-run; the author's Handover records them.

### B1 and B2: closed
- **B1:** every row of B1's table, the absolute `~/.ssh/../../…` pair, and the `/etc/…`
  pair now give the same answer: `` `…` is outside the root `…` ``, existing and
  missing alike. The links out (`in/link.vx`, `dirlink/…`, `outdir/../…`) and the loop
  through an outside link (`ping.vx`, which used to give "too many levels") all give
  `resolves outside`. The first-review containment script gives the same results as
  before, apart from S1's rows.
- **B2:** the `root/sub` ↔ `alt` (link out) `RENAME_SWAP` race was run twice, 5,000
  calls each:
  - run 1: `SERVED 1` 2,885, `resolves outside` 2,113, `Invalid argument` 2;
  - run 2: `SERVED 1` 2,943, `resolves outside` 2,056, `Invalid argument` 1.

  The outside value `999` was never served. On `e4de50c` it was served 605 times in
  5,000 calls.
- **S1:** `pricing.vx/../pricing.vx` and `pricing.vx/x` now give
  ``cannot read …: Not a directory (os error 20)``, as the CLI does.
- **S2, S3, N1–N4:** read in the diff and the Resolution. I accept them. S3's
  200,000-row scenario was not re-run; the Handover records it.

### Regressions looked for, none found
- **fd leaks:** 21,000 calls in a loop of the first-review files (deep, missing,
  outside, link out, loop, no-search directory, through a file). The server held 7
  descriptors (`lsof`) before and after.
- **`O_SEARCH` and permissions** (macOS):
  - a directory of mode `0300` (no read) is served;
  - one of mode `0100` (search only) is served;
  - one of mode `0600` (no search) gives ``cannot read `nosearch/pricing.vx`: Permission
    denied (os error 13)``, byte-equal to the CLI's message.
- **TOCTOU in the final open:** `RequestPath::open` takes `fstatat(AT_SYMLINK_NOFOLLOW)`
  and then `openat(O_NOFOLLOW | O_NONBLOCK)`, both on the held directory. It then
  compares the handle's identity with the walk's:
  - a link swapped in gives `ELOOP`, so `Changed`;
  - another file gives a different identity, so `Changed`;
  - a FIFO gives `NotRegular`, and never blocks.

  Nothing is resolved by path. Only `within(…)` in `check_opened` resolves by path, and
  it is a second check, never the only one.
- **The two speed shortcuts:**
  - `open_dir` is tried first on names that aren't last. It uses `O_NOFOLLOW` relative
    to the held directory, so a link fails and falls through to `entry`.
  - `x/..` with `x` a directory stays where the walk is. That needs only `fstatat` on
    the held directory.

  Neither looks up a name by path, so neither reopens the race. This matches the race
  results above.
- **Absolute link targets under another spelling of the root:** with the root
  resolved as `/private/tmp/rv3/s/root`:
  - `tmplink.vx` → `/tmp/rv3/s/root/pricing.vx` gives `resolves outside`;
  - `privlink.vx` → `/private/…` is served;
  - `/tmp/rv3/s/root/pricing.vx` given directly is `is outside`;
  - `in/backin.vx` → `../../root/pricing.vx` (out and back in) gives `resolves outside`.

  This is acceptable: anything else would need a lookup outside the root, which is B1.
  It is documented: SPEC §15.5 names the `/tmp` and `/private/tmp` spellings and
  "an absolute one only when it starts with the root". The design and the phase file
  list it as a user-visible deviation.
- **The Windows handle path** (read, not run):
  - directories are held without `FILE_SHARE_DELETE` and opened with
    `FILE_FLAG_OPEN_REPARSE_POINT`;
  - a junction counts as a symlink in std's `is_symlink` (a name surrogate);
  - lookups by `\\?\` path under held directories can't be renamed or removed, and
    they don't map `CON` or `NUL.vx` to devices;
  - `Walk::fold` refuses `up >= dirs.len()`.

  Only `a_file_opened_elsewhere_is_refused` and the E2E cases exercise the walk on
  Windows. The swap and link unit tests are `#[cfg(unix)]`. I found no Windows
  scenario that fails, so this is not a finding.

### Findings still open or new
- **N5 (nit, open as agreed):** the debug-build `debug_assert!` at `src/value.rs:380`
  is already on `main`. It is deferred to a `fix/` branch.
- **N6 (nit, new):** a swap during the walk can give a raw
  ``cannot read `sub/a.vx`: Invalid argument (os error 22)``. It did 3 times in the
  10,000 race calls above. The open after the walk maps EINVAL, through
  `files::read_error`, to ``changed while vinex was reading it``. The walk's errors
  (`PathRefusal::Unreadable`, `tools::resolve` → `FileError::Io`) skip that mapping. The
  same event therefore gets two wordings, and "Invalid argument" suggests the agent's
  argument was wrong. **Fix:** route the walk's I/O errors through the same EINVAL
  mapping, or count an EINVAL from `fstatat` or `openat` as a retry, as `open_dir`
  failures are.

**APPROVE** for the fixes: no blockers or should-fix items open; 2 nits (N5 deferred, N6
new).

### Resolution (re-review)
- **N6** (`9a25719`): `tools::resolve` sends the walk's I/O errors through
  `files::read_error`, the same mapping the open after the walk uses. An `EINVAL` there
  now reads ``changed while vinex was reading it``. The race gives it about 3 times in
  10,000 calls, too rarely for a reliable end-to-end test. Instead, the unit test
  `walk_errors_read_as_the_open_does` checks the mapping: `EINVAL` becomes the
  `changed` path error, and `NotFound` stays an I/O error. It failed before the fix.
- **N5**: deferred to a `fix/` branch, as agreed.

