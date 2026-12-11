# Policies (pre-v1)

## Breaking changes are fine

- No external users yet. Adopt the better design.
- No backward-compat shims, deprecated aliases or migration guides — in the code **or** the
  language. If the spec improves, old `.vx` files may break; update the examples and tests.
- Consolidate aggressively: merge modules, move functions, rename freely.
- Delete dead code and unused scaffolding rather than letting it accumulate.

## Versioning

- The crate stays at `0.1.x` until the 0.1.0 release. Features the roadmap defers to
  0.2.0 (Excel import and export) may be referred to as 0.2; otherwise refer to future work
  as `0.1.x` unless the human says otherwise.
- The format version in the pragma (`# vinex 0.1`) changes only by explicit decision.
- **After the 0.1 contract is frozen** (roadmap §2), "breaking changes are fine" no longer
  applies to it: file semantics change only under a new pragma, and the CLI, JSON schema
  and MCP tools change only in a new minor release, announced in the CHANGELOG.

## Dependencies

- Minimal. Prefer the standard library and the crates already in use (`num-*`, `clap`,
  `serde_json`). A new dependency needs a reason in the PR description.
- No network access in evaluation, ever (SPEC §14.6). Only explicitly networked commands
  (`vinex fx update`) may use it.

## Rust

- `cargo clippy --all-targets -- -D warnings` — all warnings are errors.
- `cargo fmt --all` — rustfmt defaults.
- No `#[allow(clippy::…)]` without a comment explaining why.
- No `unsafe` without a `// SAFETY:` comment explaining the invariant.
- No panics on user input: malformed files, values or arguments produce vinex errors
  (SPEC §12) or CLI usage errors (exit 2), never a crash.
- Evaluation must stay safe on large inputs: no unbounded recursion, no quadratic paths.
  Any new code that walks a collection gets timed on the N × M shape: many readers of
  one large value (10,000 cells reading a 1,000,000-item list or a whole column), not
  only one large value read once. Per-item work counts towards `--max-steps`.
  Phase files make it an acceptance criterion: each task whose code walks a collection
  names its N × M shape and target time, and the implementer times it before review.

## Secrets

- Never commit keys, tokens or credentials. Live FX-rate providers or other services take
  credentials from the environment.
