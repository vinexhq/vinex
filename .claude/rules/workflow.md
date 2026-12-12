# Development Workflow

## Autonomous development loop

When assigned a feature with an approved design and phase plans:

- Execute **all phases in order without waiting for input** — each phase:
  implement → gates → commit → adversarial review → fix → gates → next phase
  (see [phases.md](./phases.md)).
- After the last phase: rebase on `main` → gates → push → open the PR → make sure it's green
  → **then stop** and tell the human it's ready.
- **The human sees the finished PR, already reviewed.** Don't ask for input between phases.
- Ask only when genuinely blocked: an ambiguous requirement, a design conflict, or a
  user-visible deviation from the approved design.
- **Stop at the human gates.** Agents never publish (GitHub Releases, crates.io, npm,
  Homebrew, VS Code Marketplace), never create accounts or hold their credentials, and
  never perform checks that need a person (a GUI app, the announcement). Prepare everything,
  then ask. The current list is in the active roadmap.
- Packaging for registries is tested locally first (e.g. a local npm registry or packed
  tarballs) — never by publishing a real version to see what happens.
- **Every feature adds its user-visible changes** under `## [Unreleased]` in
  `CHANGELOG.md` (`Added`, `Changed`, `Fixed`, `Security`), in the same pull request.
- **Releasing** follows CONTRIBUTING.md's "Releasing". Agents never dispatch a workflow,
  approve an environment, push a tag or publish a release: the human does each of these,
  even though agents act with the human's GitHub identity, which could.

## After all phases

1. `git fetch origin main && git rebase origin/main`
2. Run the full quality gates again after the rebase.
3. Push the feature branch.
4. Open one PR to `main` with:
   - **User-visible changes** — syntax, CLI, output, errors (mandatory)
   - Spec changes (sections touched)
   - Summary of each phase and its review findings / resolutions
   - E2E acceptance test status
5. If GitHub CI exists, watch it (`gh pr checks <n> --watch`); on failure, fix locally, push,
   repeat until green. If `main` moves, rebase, re-run gates, force-push.
6. Stop when the PR is green and ready; the human reviews and merges.

## Branch naming

| Type | Pattern | Example |
|------|---------|---------|
| Feature | `feat/<name>` | `feat/mcp-server` |
| Bug fix | `fix/<name>` | `fix/prev-stack-overflow` |
| Chore | `chore/<name>` | `chore/ci` |
| POC | `poc/<name>` | `poc/xlsx-reader` |

## Commits

- Format: `<type>(<scope>): <description>` — e.g. `feat(cli): add vinex explain`,
  `fix(eval): evaluate computed columns top to bottom`.
- Commit as the repository's configured git identity (Vinicius Dacal). Never a bot identity.
- End the body with the `Co-Authored-By:` line for the model doing the work; `git
  commit -s` then adds the `Signed-off-by:` line after it, as the last line.
- **Sign every commit off: `git commit -s`** (the Developer Certificate of Origin; the
  human's standing instruction, M4 design D9). The `Signed-off-by` is the configured
  identity's, matching the commit's author; the `dco` CI job fails a pull request with
  any non-merge commit that lacks it (`scripts/dco-check.sh`). Fix one with
  `git rebase --signoff <base>`.
- Never commit or push to `main` directly.

## Quality gates (before every commit and push)

```bash
cargo nextest run && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check
```

Never push code that fails any of them. Run them as in [phases.md](./phases.md): a script
with `set -euo pipefail`, steps chained with `&&`, output never piped through `tail`/`head`,
and the commit only after them (`<gates> && git commit`). A commit touching only `reviews/`,
`plans/`, `.claude/` or `CLAUDE.md` needs no gate, and each check has one owner: see
[phases.md](./phases.md#one-owner-per-check).

## Verify real behaviour

- Passing tests aren't the whole proof: run the actual command on a real file and look at
  the output and the file afterwards. Say plainly what was run and what was seen.
- For performance-sensitive paths (evaluation, parsing), try a large input (tens of
  thousands of rows/cells) before calling it done.
- Report outcomes faithfully — if something is untested or skipped, say so.

## Parallel work

- Multiple agents on the repo → each in its own git worktree.
- Never work in a directory another agent is using.
