# Known fuzz findings

Findings whose fix needs a later milestone (usually M1b's evaluator rewrite). Each one also
has a skip predicate in the harness that recognises its cause, so libFuzzer doesn't keep
rediscovering it; the owning milestone fixes the cause and removes the predicate and the row.
Everything else found by fuzzing is fixed in M1a.

| Finding | Cause | Input | Owner milestone | Why it needs that milestone | Skip predicate |
|---------|-------|-------|-----------------|-----------------------------|----------------|

None open. (Long operator chains, which overflowed the stack, were fixed by M1b's arena AST
and explicit-stack evaluation.)

## Known issues found outside fuzzing

- **A very wide table row parses in quadratic time, and the parse can't be
  interrupted.** One row of 128,000 `=sum(1)` cells (2.4 MB, release build, M1 Pro):
  `check` takes 21.0 s and `fmt --check` 41.1 s; with `--timeout 2s`, `check` stops at
  20.8 s and `fmt --check` at 20.4 s, because the limits are first checked after the
  document's parse. A file of a few MB with one such row can therefore hold one
  `vinex mcp` call past its 30 s default. The inputs the fuzz targets get (at most
  4,096 bytes) are too small to show it. Found by M6 phase 4's review (`fmt` no longer
  adds a quadratic term of its own: 10 rows of 32,000 cells take 3.0 s). **To fix
  before the 0.1 contract freezes** (roadmap §13): charge the parse a step per cell, or
  bound its cost per cell, so the limits stop it.

## Not fuzzed yet

- **`set --write`.** The `calc` target covers the write engine, row completion and cell
  encoding for `calc`; `set`'s own path (classifying a typed value, building the cell,
  completing the row) is covered by CLI tests and, at run time, by `set`'s read-back,
  which refuses to save unless every value of the edited file equals what `set` computed.
  A `set` round-trip target (assign a fuzzed value to a cell from the input, `--write`,
  compare every value) is left for a later milestone.

## Corpora and dictionaries

- **Corpora are not in git** (`fuzz/corpus/` is ignored). CI caches them between runs
  (`actions/cache`, restored by prefix), so a cold cache starts from empty inputs. A local
  run seeds its own; to seed the `markdown` target, copy Markdown files (e.g. the blocks of
  `SPEC.md`) into `fuzz/corpus/markdown/`.
- **Seeds** that must survive a cold cache are committed in `fuzz/seeds/<target>/`; CI
  passes that directory as a second corpus, which libFuzzer reads but never writes. The
  `mcp` target's three seeds are one session each: 2025-11-25, 2026-07-28, and errors.
  The `fmt` target's seeds are the layouts its rules have to get right: a messy file,
  `pricing.vx`, an annotation on a continuation line, a confusable name, no version line,
  CRLF endings (`crlf.vx`, kept as CRLF by `.gitattributes`), a byte order mark, an
  indented Markdown fence, wide characters, widths just over the limits, a blank line
  inside a declaration, and a table with no separator.
- **Dictionaries** live next to the targets as `fuzz/<target>.dict` and CI passes them with
  `-dict=`. `markdown.dict` holds fence, container and vinex tokens so a cold corpus reaches
  vinex blocks quickly; `mcp.dict` holds the protocol's methods, keys and revisions, the
  tools and their arguments, and the fuzz world's paths; `fmt.dict` holds table, annotation
  and operator tokens, CRLF, a tab, a wide character, a byte order mark, and a cell and a
  lead just over their width limits.

## The `mcp` target

It drives `vinex::mcp::Server::handle_line` (calls run inline) on the input's lines, with
a budget of 16 calls (`Server::set_call_budget`; past it a call gets the full-queue
`-32603`) and per call 100,000 steps, 256 MB and 200 ms. Its world, made once per process
in the temporary directory as `vinex-fuzz-mcp-<pid>/`, is restored by content after every
input and is not removed at exit; a process whose id was used before replaces the
directory left with it. Remove the leftovers with `rm -rf "$TMPDIR"/vinex-fuzz-mcp-*`
when no fuzzing runs.
