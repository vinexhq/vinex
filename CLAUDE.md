# vinex

A plain-text, reactive calculation format that humans and LLMs can both read, write, diff
and trust — spreadsheets, the way Markdown does documents. Named values, exact arithmetic,
units and currencies, Markdown tables with computed columns, and a CLI built for agents.

**[SPEC.md](SPEC.md) is the source of truth.** Read the relevant sections before changing
language behaviour. Code that disagrees with the spec is a bug in one of them — decide which,
and fix the spec first if the spec is what changes.

## Stack

- Rust (2021 edition), single crate: library (`src/lib.rs`) + binary (`src/main.rs`)
- Exact arithmetic: `num-rational` / `num-bigint`; CLI: `clap`; JSON: `serde_json`
- Linter: clippy · Formatter: rustfmt · Tests: `cargo nextest run` locally (`cargo install cargo-nextest --locked`), `cargo test` in CI
- Python 3, standard library only, is a development requirement: `scripts/oracle.py`
  (the tests run it, through `python3` or else `python`) and `scripts/perf.py`
- `cargo-deny` and `cargo-about` are development tools for dependency changes (versions
  pinned in `.github/workflows/deny.yml`): `cargo deny check`, and regenerate the notices
  with `cargo about generate --frozen about.hbs -o THIRD-PARTY-NOTICES.txt`

## Layout

| Path | What |
|------|------|
| `src/lexer.rs`, `src/parser.rs`, `src/ast.rs` | expressions (SPEC §7, Appendix A) |
| `src/doc.rs` | file structure: declarations, tables, grids, annotations |
| `src/eval.rs`, `src/ops.rs`, `src/functions.rs` | lazy memoised evaluation, operators, built-ins |
| `src/explain.rs` | `explain`: a formula's references, the read recorder, the substituted text |
| `src/units.rs`, `src/num.rs`, `src/dates.rs`, `src/value.rs` | units and rates, rationals, dates, display/JSON |
| `src/report.rs`, `src/files.rs`, `src/main.rs` | `check`/`calc` analysis, safe file I/O and the write engine, CLI |
| `src/edit.rs` | what `add` and `delete` share: the before/after comparison (D4) and row edits |
| `src/fmt.rs` | `vinex fmt`'s canonical layout (SPEC §14.7): the rules, the size bound, the line map and the meaning check |
| `src/commands.rs` | the commands as library functions writing to an `Output` (CLI streams or an MCP buffer) |
| `src/root.rs` | `vinex mcp`'s root: identity, the refused set (D6), path display; request paths: spellings refused, resolved under the root by identity, checked again once opened (SPEC §15.5) |
| `src/mcp.rs` | the MCP server: JSON-RPC lines, protocol eras, dispatch, the stdio loop |
| `src/tools.rs` | the MCP tool table: schemas, argument checking, results, caps, the instructions |
| `src/markdown.rs` | `vinex` blocks in Markdown, found per CommonMark (`pulldown-cmark`) and mapped back to file bytes (SPEC §14.5) |
| `tests/cli.rs` | end-to-end tests through the binary |
| `tests/builtins.rs`, `tests/builtins/` | M3b acceptance test; the built-ins' characterisation files, whose `closed-form` references `scripts/oracle.py` recomputes |
| `tests/read_edit.rs` | M6 acceptance test: the read and edit commands through the binary (`PENDING` lists the cases not delivered yet) |
| `tests/fixtures/` | files the M6 acceptance test copies |
| `tests/safety.rs` | M1a acceptance test: every crash, hang and unsafe-write case, through the binary |
| `tests/mcp.rs` | M5 acceptance test: the MCP server through the binary (`PENDING` lists the cases not delivered yet; empty since M5 phase 5), and the drift tests that keep the tool table, the instructions, SPEC §15 and the README's client configurations in step |
| `packaging/` | files for other repositories and tools: the npm launcher (`npm/`), the pinned Verdaccio for npm-check (`verdaccio/`), and the Homebrew tap's files (`homebrew-tap/`), copied to `vinexhq/homebrew-tap` by the maintainer after each change (CONTRIBUTING, "The Homebrew tap's files") |
| `fuzz/` | `cargo-fuzz` targets (lexer, expr, document, calc, markdown, eval, mcp, fmt; run in CI), committed seeds in `fuzz/seeds/<target>/`, known findings in `fuzz/KNOWN.md` |
| `plans/` | roadmaps, design docs and phase plans (see rules); active roadmap: `plans/roadmap-0.1.md` |
| `reviews/` | adversarial reviews for the feature in progress |

## Commands

```bash
cargo build
cargo nextest run                            # unit + CLI tests (includes SPEC.md conformance), in parallel
cargo nextest run <filter>                   # just the tests whose name matches, for a TDD cycle
cargo nextest run --test builtins <filter>   # …within one test file (a filter matches test names, not files)
cargo test                                   # the same suite one binary at a time (CI; also runs doctests)
cargo clippy --all-targets -- -D warnings    # lint
cargo fmt --all -- --check                   # format check (cargo fmt --all to fix)
cargo run -q -- calc --check SPEC.md         # every spec example recomputes to what's written
python3 -I scripts/oracle.py --check tests/builtins/   # closed-form references recompute (CI: Linux)
```

Never use `--release` for quality gates — debug builds catch the same issues, faster. The
one exception is the performance job: `perf` in `release.yml` times the release archives
the build jobs made, the bytes that ship (`scripts/perf.py`).

## Quality gates (must all pass before every commit)

```bash
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check
```

Each check has one owner: the author runs the gates on every commit and records the result;
reviewers don't re-run them, and commits touching only `reviews/`, `plans/`, `.claude/` or
`CLAUDE.md` skip them ([phases.md](.claude/rules/phases.md#one-owner-per-check)).
Without cargo-nextest, `cargo test` is the same gate, slower. The crate has no doctests;
if one is added, run `cargo test --doc` too (nextest doesn't run them; CI's `cargo test` does).

## Git

- **Never commit or push directly to `main`.** Branch and open a PR.
- Sign every commit off: `git commit -s` (the DCO; see [CONTRIBUTING.md](CONTRIBUTING.md)).
- Branches, commits, phases and PRs: see [workflow.md](.claude/rules/workflow.md).

## Rules live in `.claude/rules/`

Read the relevant file before working in that area:

- [tdd.md](.claude/rules/tdd.md) — strict red → green → refactor, one test at a time
- [design-and-planning.md](.claude/rules/design-and-planning.md) — design docs, spec changes, definition of done
- [phases.md](.claude/rules/phases.md) — phase plans, phase loop, adversarial reviews
- [workflow.md](.claude/rules/workflow.md) — autonomous loop, branches, commits, PRs
- [policies.md](.claude/rules/policies.md) — pre-v1 posture, dependencies, Rust lint rules
