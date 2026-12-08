# Known fuzz findings

Findings whose fix needs a later milestone (usually M1b's evaluator rewrite). Each one also
has a skip predicate in the harness that recognises its cause, so libFuzzer doesn't keep
rediscovering it; the owning milestone fixes the cause and removes the predicate and the row.
Everything else found by fuzzing is fixed in M1a.

| Finding | Cause | Input | Owner milestone | Why it needs that milestone | Skip predicate |
|---------|-------|-------|-----------------|-----------------------------|----------------|
| A long binary-operator chain aborts with a stack overflow | Parsing builds a left-deep tree and evaluation recurses once per operator: about 100,000 operators exhaust the 1 GB stack (60,000 work) | `vinex eval "1+1+…+1"` with 100,000 terms (200 KB) | M1b | The iterative evaluator (and an iterative or bounded parse of operator chains) is M1b's rewrite; the 256 nesting limit of SPEC §4.5 doesn't cover chains | None needed: 4,096-byte fuzz inputs hold at most ~2,000 operators |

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
- **Dictionaries** live next to the targets as `fuzz/<target>.dict` and CI passes them with
  `-dict=`. `markdown.dict` holds fence, container and vinex tokens so a cold corpus reaches
  vinex blocks quickly.
