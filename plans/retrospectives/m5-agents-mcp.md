# Retrospective — M5: agents (MCP)

- **Date:** 2026-12-13
- **Design:** `plans/m5-agents-mcp.md`, signed off 2026-12-12 (draft 3; D1–D15). The
  deviations are in its §18.
- **Phases:**
  1. the thin path (`vinex mcp --root`, the handshake, `vinex_eval`)
  2. npm
  3. the reading tools
  4. the writing tools, limits and cancellation
  5. the agents' side (instructions, client setups, the `mcp` fuzz target)
  6. Homebrew
- **Pull request:** #10, "M5: agents (MCP)".
- **Outcome:**
  - `vinex mcp --root <dir>`: an MCP server on stdio with six tools. It serves MCP
    2026-07-28 per request, and the `initialize` handshake at 2025-11-25 and 2025-06-18.
  - Each call is bounded in steps, time, memory and output, and can be cancelled. Every
    path is walked from the root, each directory held open.
  - `vinex agent-instructions`.
  - npm packages, checked on six runners against a local registry.
  - A Homebrew formula: a 26th attested release asset, installed and tested on four
    runners, one per branch. Its tap updates only after the same checks pass.
  - **928 tests** pass (768 before M5).
  - The release itself, alpha.2, is the human's H6.

## Numbers

- **Tests:** 768 at the start. After each phase:

  | Phase | Tests |
  |---|---|
  | 1 | 805 |
  | 2 | 841 |
  | 3 | 854 |
  | 4 | 880 |
  | 5 | 892 |
  | 6 | 928 (921 before its review) |

- **Fuzz, `mcp` target:**
  - 3 committed seeds, 1–1.1 KB each.
  - CI's fuzz job grows them to a corpus of 761 inputs (686 KB) in its run, at 94 exec/s.
  - Locally, 120 s found nothing (32,784 runs at 10⁶ steps; 29,567 at 10⁵).
  - The costliest input found, 116 bytes, exposed the `--timeout` bug fixed in phase 5.
- **N × M shapes** (debug unless marked release):

  | Phase | Shape | CLI | MCP | Target |
  |---|---|---|---|---|
  | 1 | 100 `vinex_eval` calls of a 100,000-item list | 2.14–2.19 s each | 2.35 s a call (+8.6%) | CLI + 10% |
  | 1 | 1,000 small calls | | 0.90 s | < 2 s |
  | 1 | one 64 MiB line | | 0.18 s, +1.3 MB RSS | < 2 s |
  | 3 | 1,000 `vinex_get` calls, 64 levels deep | | 1.84 s (1.23× the flat file) | ≤ 1.5× |
  | 3 | `check` on 100,000 stale annotations | | 1.094× the CLI | ≤ 1.10× |
  | 3 | `vinex_get` of a 1,000,000-row column under `--max-output 4M` | | 23.45 s | ≤ 26 s |
  | 4 (release) | 1,000 `set --write` | 14.38 s | 13.00 s in one session | CLI + 10% |
  | 4 (release) | 100,000 changes in one `calc` | 0.397 s | 0.287 s | CLI + 10% |
  | 4 (release) | the 200,000-row `calc --check` with the cancel flag | | +0.1% | +3% |
  | 6 | `homebrew-formula.sh` | | 24 ms | 100 ms |

- **`npm-check` durations:**

  | Runner | Time |
  |---|---|
  | ubuntu-22.04 | 31 s |
  | ubuntu-22.04-arm | 21 s |
  | macos-15 | 48 s |
  | macos-15-intel | 89 s |
  | windows-2022 | 64 s |
  | windows-11-arm | 88 s |

  Target: under 10 min each.
- **`brew-check` durations:**

  | Runner | Time |
  |---|---|
  | macos-15 | 65 s |
  | macos-15-intel | 149 s |
  | ubuntu-22.04 | 98 s |
  | ubuntu-22.04-arm | 83 s |

  Target: under 15 min each.
- **Reviews:**

  | Review | Blockers | Should-fix | Nits |
  |---|---|---|---|
  | Design | 2 | 17 | 22 |
  | Design re-review | 0 | 5 | 4 |
  | Phase 1 | 0 | 3 | 5 |
  | Phase 2 | 0 | 5 | 5 |
  | Phase 3 | 2 | 3 | 5, then a sixth |
  | Phase 4 | 0 | 3 | 5 |
  | Phase 5 | 0 | 3 | 7 |
  | Phase 6 | 0 | 3 | 6 |

## What went well

- **Adversarial reviews found what tests didn't.**
  - Phase 3's two blockers were both about the root boundary:
    - B1: a request path leaked whether files outside the root exist.
    - B2: a directory swapped between resolving and opening defeated the identity
      check.
    - They turned the design's resolve-then-check into a walk from the root, with each
      directory held open. That is the main security property of the server.
  - The design review's B1 and B2 fixed responses the MCP schemas would have rejected.
- **Real clients and real registries, not only the spec.**
  - U1 ran Claude Code against the server.
  - `npm-check` runs npx, `install -g` and `--omit=optional` against a pinned local
    Verdaccio on six runners.
  - `brew-check` installs, tests and audits the formula with the runners' own Homebrew.
    It found that the runners have Homebrew 7, with tap trust.
  - Each run checked a claim the docs could only assert.
- **The fuzz target's timing found a product bug.** The costliest input it found showed
  that `--timeout` read the clock only every 1,024 checks, whatever each one charged.
  One call could run many times over its limit, on the CLI too. This was fixed in
  phase 5.
- **Logic that runs only at a human gate is tested offline.** The tests use stubs: `gh`,
  `brew`, `npm` and a local bare git origin. This covers `npm-publish.sh`,
  `npm-release.sh`, `homebrew-formula.sh`, `brew-check.sh` and the tap's `update.sh`.
  The jobs first run at H6, or in another repository, and their logic is exercised on
  every pull request.
- **Each new CI check was seen red once, for its own reason:**
  - phase 2: `npm-check`'s steps;
  - phase 5: the fuzz target;
  - phase 6: `brew-check`'s install, test, audit and equivalence steps, the release's
    26-file list, the Intel leg and the trust clean-up.

## What went wrong

- **Distribution docs claimed more than was checked.**
  - Phase 5's review S1–S3: the README's VS Code and Cursor setups followed formats
    those clients have deprecated or don't accept, and its Claude Code root rationale
    contradicted Claude Code's docs.
  - Phase 6's S2: the README promised Linux needed no glibc, one paragraph before a
    Homebrew install that pulls in glibc and gcc. The author had seen it in CI and
    asked the human instead of fixing the README.
- **Workflows that publish were checked for what they accept, not what they refuse.**
  - Phase 2's S5: nothing checked the npm name was free before six versions were burnt.
  - Phase 4's finding: `npm whoami` has no login under trusted publishing, so every
    release after the first would have failed.
  - Phase 6's S1 and N1: the tap's update committed an older version, and committed
    from any branch.
  - In each case the happy path was tested and the mistaken dispatch wasn't.
- **Files kept in another repository had no update path.** Phase 6's S3: the tap's
  files were designed as a one-time copy (H4). Any later fix to `update.sh`, including
  this review's own, had no procedure and no check that the tap ran the tested bytes.
- **Timing-sensitive tests flaked under load.**
  - `running_out_of_a_resource_stops_the_work_at_once` failed once, at load average 12.
  - `calc_keeps_acls_and_extended_attributes` failed in several gates; it is known.
  - Phase 4's ping-while-a-call-runs bound was too tight on CI.
  - Each cost a re-run and a Handover note.
- **Plans assumed runner facts that weren't checked.**
  - Homebrew 6 on runners (it was 7).
  - `brew --prefix vinex` resolving to the right tap.
  - `git diff --quiet` seeing a first, untracked formula.
  - Two runners being enough to install a four-branch formula (N2).
  - `ubuntu-22.04-arm` having no Homebrew: it does, as a probe showed.
  - `brew untrust` being needed after `brew uninstall`: it isn't. The first fix for N6
    added a trust check that could never fail. A probe printing the trust store showed
    uninstall already drops it.

## How to avoid it

- **A dispatch input gets a refusal test.** For every workflow input a person types
  (a version, a tag, a branch), the offline tests include the plausible wrong value:
  - an older version;
  - the example pasted from the docs;
  - another branch.
  A proposed rule change says so (below).
- **A file copied to another repository gets its update procedure in the same phase.**
  CONTRIBUTING gives commands that work the first time and on every re-run, and a
  byte-for-byte check against the tested files. The gate that creates the copy is
  scheduled after the phase's review fixes.
- **A runner observation contradicting the docs is a finding, not a question.** Fix the
  doc in the same phase, and tell the human what changed.
- **A matrix covers each branch of what it tests, or says why not.** For a formula or
  installer with per-OS and per-CPU branches, each branch is run on a runner that can
  fail on it (for macOS, an Intel runner, since Rosetta hides a swapped arm64 block).
  A branch left out is recorded with the reason.
- **Before writing a plan, run the external tools it names.** One command each, on a
  runner or locally: `brew --version`, `brew --prefix <qualified name>`, an empty-repo
  `git diff`. Plan from the observed behaviour. A runner image's documentation is a
  hint; a probe job is the evidence.
- **A check inside a step that tolerates failure isn't a check.** Before adding one,
  see it red. A plant that leaves the step green shows the check proves nothing.

## Process changes proposed

These are for the human to accept: agents don't edit the rule files on their own here.

- **A value a person types into a gated job is tested with a plausible wrong value.**
  Adopted 2026-12-17.
  `.claude/rules/design-and-planning.md`, "Phases are vertical slices", already says a
  job that runs only at a human gate lives in a tested script. It now adds: "and a
  value a person types into it (a version, a tag, a branch) is tested with a plausible
  wrong one".
- **A copy in another repository comes with its update path.** Adopted 2026-12-17.
  The same section now adds: "files kept in another repository come with an update procedure that re-runs
  harmlessly, and a byte-for-byte check against the tested files".

Everything else (one owner per check, red-once, offline stubs) worked as written.
