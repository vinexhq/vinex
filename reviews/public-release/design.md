# Design review: public release 0.1.0
- **Reviewer:** Claude (Opus 5.5), fresh adversarial reviewer agent
- **Date:** 2026-12-07

Material: `plans/public-release.md` (the plan), `SPEC.md`, `README.md`, `CLAUDE.md`,
`.claude/rules/*`, `src/`, `tests/cli.rs`. I built the prototype at `6fc70f6` (debug and
release builds) and ran it against the inputs described below. Throwaway inputs went in
`/tmp/vxr`. I didn't change any repo files except this one. `cargo test` passes:
17 tests (7 unit, 10 CLI), which matches the plan's count.

## Findings

### Blockers

**B1. The plan isn't the design doc the rules require, and it bundles features that each need their own design doc**
- **Where:** plan as a whole; `.claude/rules/design-and-planning.md` §"Design doc", §"Phases are vertical slices"
- **Scenario:** The rules list seven required sections. The plan has Non-goals and Phases.
  It has no **Surface** section: no MCP request or response JSON, no exact output for
  `vinex agent-instructions`, `explain`, `add`, `fmt`, `export` or the CSV import report.
  **Spec changes** is only a vague "mark deferred features, change status". There is no
  **Unknowns** section, although many exist: the 34-digit library, an MCP SDK (`rmcp`
  pulls in tokio) or a hand-rolled one, an xlsx writer crate, how to enforce the 256 MB
  memory limit (a counting global allocator?), cargo-dist's npm installer versus
  per-platform npm packages, the LibreOffice version, the benchmark's LLM provider and its
  cost. **POC results** are missing, and the 34-digit transcendentals and the npm
  packaging both clearly need a POC. There is no feature-level **E2E acceptance test**
  with an invalid input and its exact error. Phase 1 also doesn't write that test as a
  failing (red) test. Separately, the rules name "the MCP server", "import/export" and
  "a new command" as features that each get a design doc before implementation. The plan
  folds six of them into one roadmap, so the Phase 2 agent would build the MCP server
  with nothing approved about its JSON shapes, error mapping or path rules.
- **Fix:** Re-scope this document as a release **roadmap**: goals, release criteria,
  phases and dependencies, decisions, risks. Require a separate
  `plans/<feature>.md` with all seven sections, plus a design review, for each of: CI
  and release pipeline, MCP server, `import`, the new CLI commands (`fmt`, `explain`,
  `add`, `delete`, `query`), 34-digit precision, and export/CSV. Alternatively, add the
  missing sections here, but that would make the document very large.

**B2. The prototype crashes and hangs on realistic inputs. The plan doesn't know this, and the fix is an architectural rewrite hidden inside an "M" phase**
- **Where:** plan §3 "Robustness" row ("two stress tests fixed"), §2 performance criterion, Phase 4; `src/main.rs:106-110` (1 GB stack workaround); `src/eval.rs:14,403` (step limit)
- **Scenario:** Each of these is a process abort or a multi-minute hang:
  - `x = ((((…1…))))` with 200,000 parentheses: a 400 KB file. **Release** build: `thread has overflowed its stack / fatal runtime error`.
  - `v1 = 1`, `v{i} = v{i-1} + 1` for 500,000 lines: 10.8 MB, under the spec's 50 MB
    limit. **Release** build: stack overflow abort.
  - The same chain at 100,000 lines, and a 100,000-cell grid chain
    (`A{i}: = A{i-1} + 1`), abort in the **debug** build. Debug is the build that
    CLAUDE.md requires for the quality gates.
  - Some tables give every row a column-wide aggregate, such as
    `| a | s = SUM(t.a) |`. That is a "share of total" column, about the most common
    spreadsheet pattern. Evaluation time grows quadratically: 1,000 rows take 3.7 s,
    2,000 rows 15.6 s and 4,000 rows 66 s (debug). 2,000 rows take 1.4 s in release.
    20,000 rows ran for more than 5 minutes of CPU, and I killed the run. The
    10,000,000-step `limit` never fired.

  A stack overflow is an abort, not a panic, so it can't be caught. Inside a long-running
  `vinex mcp` process, one bad file kills the agent's server. The quadratic case blocks
  the server indefinitely. Fuzzing as planned won't find either problem: libFuzzer's
  default `max_len` is 4096 bytes. The §2 performance criterion doesn't say what the
  100k-row table looks like, so a trivial `b = a * 2` table passes it (0.6 s in release)
  while real models hang.
- **Fix:** Before sign-off, add these as named work. Make parsing and evaluation
  non-recursive, or bound their depth: add a nesting-depth limit to SPEC §14.6 with a
  `limit` error. Memoise column aggregates per table, not per row. Make the step counter
  count real work (cells visited, bigint operations). Add a wall-clock or step budget
  for each MCP request. Define the performance criterion as named fixtures: a prev()
  chain, a 100k-long dependency chain, a per-row `SUM(t.col)` share column, a 10 MB flat
  file, and deep nesting, each with a budget. Size the work honestly: it's at least as
  big as Phase 3's precision work, and it has to come before the performance budgets and
  before the MCP server ships.

**B3. The MCP and untrusted-file security model is unspecified, and the prototype already does unsafe things**
- **Where:** plan Phase 2, §7 risks; SPEC §1 "Safe to run", §14.6, §15; `src/main.rs:556,645` (`std::fs::write`)
- **Scenario:**
  - `vinex calc s.py`, where `s.py` is a Python file that fails to parse, still inserts
    `# vinex 0.1` as line 1 of the Python file (verified). Through MCP, an agent that
    passes the wrong path to `vinex_calc` corrupts source files inside the root.
  - `vinex check .env` echoes `API_KEY=sk-secret-123` and `postgres://u:p@h` in its
    diagnostics (verified). Through MCP, those secrets go to the model, the transcript
    and the logs.
  - SPEC §14.6 doesn't say what the root is when `vinex mcp` runs without `--root`.
    Desktop MCP hosts commonly launch servers with cwd `/` or `$HOME`, which would make
    the whole disk readable and writable through `vinex_set write` and
    `vinex_add_row`/`vinex_delete_row`.
  - Writes use `std::fs::write`, which follows symlinks and isn't atomic. If `model.vx`
    is a symlink to `~/.zshrc`, `calc` rewrites the target. A crash mid-write truncates
    the user's file.
  - A text value containing `ESC ]0;…BEL ESC [31m` is printed raw to the terminal by
    `vinex get` (verified with `od -c`): a terminal escape injection from a file the user
    was sent.
  - There's no request timeout or cancellation (MCP `notifications/cancelled`). See B2.

  Phase 2's only security acceptance test is "a path outside `--root` is refused".
- **Fix:** Write a threat model into the MCP design doc and SPEC §14.6/§15:
  - require `--root`, or default to a safe directory;
  - canonicalise paths before every read and write;
  - accept only `.vx` and `.md` files;
  - never insert a pragma into a file that has no vinex content;
  - write through a temp file plus rename;
  - strip or escape control characters in human-readable output;
  - set per-request limits and handle cancellation.

  Add acceptance tests for each case above, plus `..`, absolute paths, Windows
  `C:\`/UNC/`\\?\` paths, and case-insensitive file systems.

**B4. D4 freezes a contract the plan hasn't defined, contradicts the repo's policies, and is set in the wrong phase**
- **Where:** plan D4, §2 last criterion, Phase 3 "change status to 0.1"; SPEC header and §14.3; `.claude/rules/policies.md` §"Breaking changes are fine", §"Versioning"
- **Scenario:**
  - D4 covers only "files … evaluate the same". Agents depend on the JSON, the exit
    codes and the MCP tool shapes, and those aren't stable today. `eval --json` returns
    `{"ok","value"}`, `get --json` returns `{"values","errors","warnings"}` and
    `check --json` returns `{"files":[…]}`. `get --json` errors lack the
    `file`/`line`/`col`/`cause` fields that §14.3 requires. `check --json` reports
    `"name":"ltv, total"`, a comma-joined string. Warnings are bare strings in `get` and
    structured in `check`. The §12.2 cause chain ("caused by `churn` at model.vx:3") isn't
    implemented. An agent integration written against 0.1.0 JSON breaks in 0.1.1 and D4
    still counts as kept.
  - policies.md says "No backward-compat shims … old `.vx` files may break" and "never
    0.2". D4 promises compatibility and "tools warn on unknown versions", which implies
    a 0.2 binary that still evaluates `# vinex 0.1` files: a compatibility shim. The plan
    doesn't update policies.md.
  - The SPEC header still says "Everything here may change before 1.0".
  - The status flips to "0.1" in Phase 3, but Phases 4–5 then change behaviour:
    limits, the error audit, Windows input handling, export and CSV semantics.
  - Excel mode is frozen without the importer that validates it against Excel's cached
    values, and it's incomplete (see S1).
- **Fix:**
  - Extend D4 to a **versioned JSON schema** for each command and MCP tool, plus the
    exit codes. Put the schema in SPEC §14.3 with a schema test.
  - Decide explicitly what a 0.2 tool does with `# vinex 0.1`: refuse with a hint, or
    support it.
  - Update policies.md in the release plan.
  - Move the spec freeze to the last phase, after hardening and export.
  - Mark grids and `excel` tables as "unstable in 0.1" until import exists, or fully
    specify and test them.

### Should-fix

**S1. §3 "where the prototype stands" is wrong or incomplete, so the scope is underestimated**
- **Where:** plan §3; SPEC §9.4, §10.1, §10.2, §11.1, §12.2, §13.1, §14.1, §14.3
- **Scenario:** These gaps exist today and appear neither in §3 nor in any phase:
  - `vinex check --overrides` fails with `unexpected argument '--overrides'`, exit 2.
  - Whole-column and whole-row ranges: `SUM(A:A)` and `SUM(1:1)` give
    `error[parse]: expected ')', found ':'`. README lists this; the plan doesn't.
  - `FLOOR` and `CEILING` give `unknown function`, and are missing from §3's
    built-in gap list.
  - Excel mode is listed as done but isn't:
    - in a grid, `= A3 * 1` on a date gives `error[type]`, where §10.2 says it's a
      serial number;
    - `"x" & (1/3)` gives `"x0.333333"`, not Excel General `0.333333333333333`;
    - `= TRUE + 1` gives `unknown name TRUE`, and Excel formulas use uppercase.
  - `vinex inputs` doesn't report `stale-annotations`, which §11.1 requires.
  - The JSON error fields and the cause chain are missing (see B4).
  - A UTF-8 BOM gives `error[parse]: unexpected character` plus a missing-pragma
    warning. Some Windows editors and PowerShell 5 write a BOM by default.
  - `vinex --version` already prints `vinex 0.1.0`, though Phase 1 lists it as work.
- **Fix:** Redo §3 from an actual audit. Run it before design approval, not in Phase 1;
  see S8.

**S2. "Every documented behaviour tested" hides a test-retrofit effort that no phase schedules**
- **Where:** plan §1 goal, §2 built-ins criterion, Phase 3 "missing built-ins … each with tests"; `.claude/rules/tdd.md`
- **Scenario:** The prototype has 9,600 lines and 17 tests. Phase 3 tests only the
  *new* built-ins. The roughly 70 existing ones (`ROUND`, `MOD`, `WEEKDAY`, `TEXT`,
  `VALUE`, `XLOOKUP`, `PMT`…) have no unit tests beyond a few spec examples, and tdd.md
  says a test that was never seen failing proves nothing. Then "Every built-in in SPEC §13
  has at least one test" is met by one happy-path test each. Those tests won't catch
  Excel-semantics divergence, which SPEC §13.1 promises: "semantics match Excel".
  Examples are `MODE` vs `MODE.SNGL`, `PERCENTILE` interpolation, `RANK` ties and
  `WEEKDAY` return types.
- **Fix:** Add a characterisation-test task for existing behaviour. For each built-in,
  require reference values checked against Excel or LibreOffice, error cases and unit
  flow. Make "every documented behaviour tested" measurable: map spec sections to tests,
  or set a `cargo-mutants` survival threshold on `src/functions.rs`, `ops.rs` and
  `units.rs`.

**S3. Spec features that are neither scheduled nor deferred**
- **Where:** plan §4 "everything in SPEC except…"; SPEC §9.4, §10.1, §14.6, §15, §16.5, §17.1
- **Scenario:**
  - `check --overrides` and `A:A`/`1:1` ranges aren't in any phase (S1).
  - §14.6 says limits are "configurable", but not how (flags? environment? MCP
    arguments?), and no phase builds that.
  - §17.1 promises "a conformance test suite will define behaviour". §4 defers items 4–8
    and D5 resolves items 2–3, but item 1 and its conformance suite are in neither list.
    For a public *format*, that suite is what lets a second implementation exist.
  - Phase 2 adds `vinex agent-instructions`, which isn't in SPEC §14.1.
  - D5 adds a new "first use of month" note, but the spec has no warning code for it.
- **Fix:** For each item, either add it to a phase or add it to §4's deferred list.
  Deferring §17.1 means saying explicitly that the `SPEC.md` examples are the
  conformance suite for 0.1.

**S4. Spec changes needed before a public freeze that the plan doesn't mention**
- **Where:** SPEC header, §1, §4.1, §4.3, §8.1, §10.2, §11.2, §15, §16.5
- **Scenario:**
  - §1 Goals still promise "Excel round-trip. Any `.xlsx` can be imported".
  - §8.1 is inconsistent: `SQRT(4)` gives `exact: true, fraction "2/1"`, but `4^0.5` and
    `8^(1/3)` give `exact: false, fraction null`, although the result is rational. The
    `exact` and `fraction` fields are part of the JSON contract.
  - §11.2 has no rule for very large magnitudes: `vinex eval "10^400"` prints a
    401-digit comma-grouped number. Display rules are what annotations freeze.
  - §4.1 says nothing about a BOM or UTF-16 input.
  - §4.3 allows any XID identifier with no confusable check (see S16).
  - §10.2 uses `TRUE`/`FALSE`, but §4.3 reserves only lowercase `true`/`false`.
  - §15 has no tool input schemas, no output shape (text vs `structuredContent`), no
    `isError` mapping, no rules for what `file` is relative to, no `selector` grammar,
    and no statement that `vinex_calc` writes.
  - §16.5 CSV import is two sentences: no delimiter or quoting rules, no header
    detection, no encoding, nothing on locale decimals (`1.234,56`) or date formats, and
    no inference rules. Yet Phase 5 must implement it and Phase 5's acceptance tests
    depend on it.
- **Fix:** Add a "spec changes before freeze" list to the plan, assigned to phases, with
  each change made in the same phase as its code (design-and-planning.md
  §"Spec discipline").

**S5. The 34-digit criterion can't be measured, and cross-platform determinism isn't addressed**
- **Where:** plan §2 "irrational results meet the §8.1 34-digit promise", Phase 3 acceptance, §7 first risk; SPEC §8.1
- **Scenario:**
  - The spec doesn't say whether results are correctly rounded or within 1 ulp, so no
    test can fail "the promise".
  - Phase 3 checks a single value, `SQRT(2)`. `LN`, `EXP`, `LOG`, fractional `^`, and the
    `IRR`/`XIRR`/`RATE` solvers have no acceptance test, and neither do their
    convergence and `domain` behaviour.
  - Today irrational results come from platform libm through f64 (`f64::ln`,
    `src/functions.rs:577`). glibc, musl, macOS and MSVC can differ in the last ulp, so
    the same file can produce different JSON `value` strings on different OSes. That's a
    D4 problem once Windows and musl binaries ship.
  - The library choice is open. `rug`/GMP is LGPL, which affects static binaries under
    MIT/Apache distribution.
- **Fix:**
  - Define the contract in SPEC §8.1, e.g. "correctly rounded to 34 significant
    digits, half-even, identical on all platforms".
  - Test against an MPFR or mpmath-generated vector file covering every irrational
    function and solver, including hard rounding cases.
  - Run that file on all CI OSes.
  - Choose the library in a POC, under policies.md's dependency rule.

**S6. Release criteria that are contradictory, ambiguous or can't be checked in CI**
- **Where:** plan §2, Phases 1, 4 and 6
- **Scenario:**
  - **Fuzzing:**
    - §2 requires "zero crashes, panics or hangs", while the Phase 4 acceptance allows
      "or all findings fixed".
    - "24 cumulative CPU-hours across all targets" can be met by running 23 hours on
      the lexer.
    - "Hang" has no timeout.
    - cargo-fuzz needs nightly, and "fuzzing in CI on every PR afterwards" belongs to no
      phase.
  - **Docs:** §2 says docs pass `calc --check`, but Phase 6 says "CI runs `vinex check`
    on every page". `check` exits **0** on stale annotations (verified: `b = a * 3  # => 999`
    gives a warning, exit 0), so wrong numbers in the docs would ship.
  - **Console transcripts** (§14.2, README, the docs CLI reference) aren't checked by
    anything.
  - **Binaries:**
    - The list is ambiguous: is musl a sixth target, and for which architecture?
    - "Smoke-tested on each OS" leaves linux-arm64, musl and macOS x86_64 binaries
      unexecuted.
    - Windows arm64 isn't covered.
  - **Performance:**
    - "Under 1 s on a CI runner" is noisy and will flake.
    - The 10 MB file already takes 1.9 s in release on an Apple-silicon laptop.
    - CLAUDE.md says "Never use `--release` for quality gates", and the plan doesn't
      carve out an exception.
  - **Scope mismatch:** the VS Code extension is in Phase 6 but not in §2.
- **Fix:**
  - **Fuzzing:**
    - Give each target its own budget, e.g. 4 hours.
    - Set `-timeout` and `-rss_limit_mb`.
    - Choose either "zero" or "zero unfixed".
  - **Docs:** use `calc --check` everywhere, and add transcript tests for `console`
    blocks.
  - **Binaries:**
    - List the targets explicitly.
    - Run each binary in CI, under QEMU or on an arm runner.
  - **Performance:**
    - Compare against a baseline, or use a generous margin.
    - Run it as a separate job, and note the exception in CLAUDE.md.

**S7. Acceptance criteria that are vague, generic or false**
- **Where:** Phases 2–6 acceptance; `.claude/rules/tdd.md` §"Phase acceptance criteria"
- **Scenario:**
  - **Phase 2:**
    - "calls `vinex_set` on a fixture and gets the 'was' value" names no fixture,
      assignment or exact output.
    - "a path outside `--root` is refused" doesn't give the error code or JSON.
  - **Phase 3:**
    - "each new command has CLI tests for success, error and `--json`" is exactly the
      "add integration tests" pattern that tdd.md forbids.
    - Import, limits, warnings and solvers have no acceptance test at all.
  - **Phase 4:** the property "displayed numbers read back as the same value in data
    cells" is **false by design**. `1/3` displays as `0.333333`, which reads back as
    333333/1000000, not 1/3. The test fails on its first random rational.
  - **Phase 5:**
    - LibreOffice has no `LAMBDA`, which §16.6 uses for every `fn`.
    - Ubuntu 24.04's apt LibreOffice (24.2) predates `FILTER`, `SORTBY`, `CHOOSECOLS`
      and `TAKE`.
    - The "headless recalculation compared in CI" will therefore fail or test nothing.
    - Excel 365 functions also need `_xlfn.`/`_xlws.` prefixes in the file, or Excel
      shows `#NAME?`. That's hidden work.
    - "CSV round trip preserves column types" doesn't hold: CSV has no types, and units
      are dropped.
    - "Same values" has no tolerance; §16.4's tolerance would fit.
  - **Phase 6:** "fresh-machine walkthrough succeeds verbatim" is manual, on an
    unspecified OS.
- **Fix:**
  - **Phase 2:** give exact commands or tool calls and the expected JSON.
  - **Phase 3:** add import tests for: escape via `..` and symlinks; cycles; `unit` and
    `rate` propagation; `set` on an imported input.
  - **Phase 4:** restate the property as `display(read(display(x))) == display(x)`.
  - **Phase 5:**
    - Pin the LibreOffice version, e.g. a container with ≥ 24.8.
    - Run the comparison with `--no-lambda`.
    - Use the §16.4 tolerance.
  - **Phase 6:** automate the tutorial as a transcript test.

**S8. The phases break the vertical-slice and thinnest-first rules**
- **Where:** plan §5; `.claude/rules/design-and-planning.md` §"Phases are vertical slices"
- **Scenario:**
  - **Phase 1** isn't thin. It covers:
    - CI on three OSes;
    - cargo-dist for six targets;
    - two installers;
    - four policy documents;
    - a full adversarial audit of a 9.6k-line prototype;
    - a public alpha.

    The audit's findings would be "triaged into later phases" *after* design sign-off.
    By the rules, that's a design deviation that needs sign-off again. This review
    already found unplanned work: B2, B3, S1.
  - **Phase 3** ("L") is a grab bag of about eight independent features: import, five
    commands, two flags, the precision engine, about 45 built-ins, warnings, limits, and
    spec resolution.
  - **Phases 4 and 6** are horizontal layers (hardening; docs plus launch), not
    end-to-end slices.
- **Fix:**
  - Run the audit now and fold its results into §3 before sign-off.
  - Make Phase 1 one target, one installer and a red E2E test.
  - Split Phase 3 by user-visible capability. Possible slices:
    - `explain` plus the MCP tool;
    - `query`, `add`, `delete` plus the MCP tools;
    - `import`;
    - `fmt`;
    - precision.
  - Move hardening into each slice's acceptance tests, with a final fuzz soak.

**S9. Dependency and ordering mistakes**
- **Where:** plan §5 "Dependencies", Phase 2, D6, D8; `.claude/rules/phases.md`
- **Scenario:**
  - **Phase 2 can't deliver as written.** It ships "the tools in SPEC §15", which include
    `vinex_explain`, `vinex_query`, `vinex_add_row` and `vinex_delete_row`. Those
    commands are built in Phase 3. It also includes `vinex_import`, built in Phase 5
    (CSV) or 0.2 (xlsx).
  - **The overlap breaks the rules.** "Phases 3, 4 and 5 can overlap (separate
    worktrees)" contradicts phases.md: phases run in sequence on one branch, each
    reviewed before the next.
  - **Phase 4 depends on Phase 3:**
    - it fuzzes and property-tests `fmt`, which Phase 3 builds;
    - its error-code audit covers `import` and `limit`;
    - its performance budgets would be measured before the 34-digit rewrite changes
      performance.
  - **"Memory limit" is in both Phases 3 and 4.**
  - **D8 (repo home) and D6 (domain) come too late.** They are "decide before launch",
    but Phase 1 bakes in the install-script URLs, cargo-dist config, the Homebrew tap
    repo and the npm `repository` fields, and publishes an alpha.
  - **The starting point isn't merged.** "The prototype in PR #1": `main` contains only
    `334a1a5 Initial commit`, and the plan doesn't say PR #1 merges first.
- **Fix:**
  - Expose only the MCP tools whose commands exist in each phase, and add the rest
    with their commands.
  - Make Phases 3 → 4 → 5 sequential, or give them separate features and branches.
  - Decide D6 and D8 before Phase 1.
  - Add "merge PR #1" as a precondition.

**S10. Irreversible public actions and human-only steps sit inside the autonomous loop**
- **Where:** Phases 1, 2 and 6; `.claude/rules/workflow.md` §"Autonomous development loop", `phases.md` §intro, `policies.md` §"Secrets"
- **Scenario:** workflow.md says to run every phase "without waiting for input", with
  only the finished feature going to GitHub as one PR. Several plan steps conflict:
  - **Irreversible publishing mid-loop.** Phase 1 publishes a GitHub pre-release.
    Phase 2's acceptance (`npx -y vinex mcp` with no Rust toolchain) needs packages
    **published to npm**, where versions can never be reused and unpublishing is limited.
  - **Credentials an agent shouldn't hold.** Publishing needs npm, crates.io and Homebrew
    tokens.
  - **Manual steps with nobody to do them.** A human must check Claude Desktop by hand,
    open Excel by hand, set up code signing, create the VS Code publisher account and
    write the announcement.
  - **An unreviewable PR.** The whole release lands as one PR across six phases.
- **Fix:**
  - Split the release into separate features, each with its own PR.
  - List the human-in-the-loop gates explicitly.
  - Test the npm path against a local registry (Verdaccio) or `npm pack` tarballs
    before any real publish.

**S11. Supply chain and distribution risks are missing**
- **Where:** plan §2 binaries and installers, Phase 1, Phase 2 npm, D3, §7
- **Scenario:**
  - **Checksums:** they're served from the same GitHub Release as the binary, so they
    don't help if the release or account is compromised.
  - **Signing:** there's no code signing or notarisation. A macOS binary downloaded
    through a browser is blocked by Gatekeeper, and Windows SmartScreen flags an unsigned
    `vinex.exe`.
  - **Unpinned `npx`:** the copy-paste config `npx -y vinex mcp` fetches the *latest*
    version on every launch. One compromised npm publish then runs with the agent's file
    access on every user's machine.
  - **npm per-platform packages:**
    - A partial publish can leave `vinex@x` pointing at platform packages that don't
      exist.
    - Windows-on-ARM and Alpine (musl) users get no binary.
    - cargo-dist's built-in npm installer downloads the binary in `postinstall`. That
      isn't per-platform packages, and it breaks with `--ignore-scripts` or behind
      corporate proxies. The plan assumes one and the tool provides the other.
  - **Licences and audits:**
    - The binary releases don't bundle third-party licence notices, which the MIT and
      Apache licences of `clap` and `num-*` require.
    - There's no `cargo deny`/`cargo audit`.
    - Actions aren't pinned by SHA.
    - No trusted publishing or provenance (`npm publish --provenance`, GitHub artifact
      attestations).
- **Fix:**
  - Add a supply-chain section with: provenance and attestations, signed checksums
    (minisign or cosign), and macOS notarisation plus Windows signing (or a documented
    decision not to).
  - In the npm configs, use a pinned version (`npx -y vinex@0.1.0`), or document the
    trade-off.
  - Add `cargo-about` notices and `cargo deny` to CI.
  - POC the npm packaging choice.

**S12. The accuracy benchmark can't be reproduced, has no pass bar, and leaks into the launch story**
- **Where:** plan §2 "Accuracy benchmark published", Phase 6, §7 third risk, §1 launch story
- **Scenario:**
  - **Reproducibility:** LLM outputs aren't deterministic and models get retired, so
    "results reproducible from the published harness" can't hold for a third party
    without the same model snapshot and API keys. The harness also needs credentials
    that an autonomous agent mustn't commit (policies.md §Secrets).
  - **Ground truth:** if vinex computes the reference answers, the benchmark is circular.
  - **Currency tasks:** they're in scope, but no rates are built in and `fx update` is
    deferred. So "with vinex" means the model supplies the EUR/USD rate from memory: the
    head-maths problem the launch story claims to solve.
  - **No pass bar:** if the results show no improvement, nothing says whether 0.1.0
    blocks.
- **Fix:**
  - **Ground truth:** compute reference answers independently, by hand or with another
    tool.
  - **Currency tasks:** provide rates in the task prompts, and exclude rate recall.
  - **Reproducibility:** pin the model IDs and publish raw transcripts, and claim only
    that the published runs can be re-scored.
  - **Pass bar:** decide in advance whether a null result blocks the launch.

**S13. D5's mitigation for `month` doesn't reach the main agent surface**
- **Where:** plan D5; SPEC §8.3, §15.1
- **Scenario:** D5 says "`vinex check` notes its first use", but agents mostly use
  `eval`, and that path stays silent:
  - `vinex eval "3 months to days"` prints `91.3106 days`.
  - `eval --json "1 month to days"` returns `30.4369 days` with no warning.

  §15.1 tells agents to "quote vinex results verbatim". The agent then tells a user that
  3 months is 91.31 days, and nothing in the output marks this as a convention rather
  than calendar fact.
- **Fix:**
  - Emit the note as a JSON warning from `eval` and from every MCP tool.
  - Add one line about it to the §15.1 agent instructions.
  - Benchmark the case.

**S14. Name, trademark and contribution licensing aren't cleared**
- **Where:** plan D2, D3
- **Scenario:**
  - "All four names are free" checks registry availability, not trademarks. A rename
    after launch breaks every install URL, package name and config snippet, the same
    failure D8 warns about.
  - Per-platform npm packages need a scope (e.g. `@vinex/*`), and the plan doesn't check
    that it's free.
  - D2 calls this "open-core … paid products built on top", but there's no DCO or CLA
    decision before outside PRs arrive. Without one, relicensing or dual use later needs
    every contributor's consent.
  - The licence of the SPEC text itself isn't decided.
- **Fix:**
  - Add a trademark search to D3 and check the npm scope.
  - Decide between DCO and CLA in CONTRIBUTING before the repo goes public.
  - Choose a licence for the spec text.

**S15. Untrusted `.vx` files can show reviewers something other than what they compute**
- **Where:** plan §1 ("people can read in a pull request"), §7; SPEC §4.3
- **Scenario:** A file declaring `price = 1` and `prіce = 2` (Cyrillic `і`) passes
  `vinex check`, reports `ok` and prints no warning (verified). A malicious PR can change
  which "price" a formula uses while the diff looks identical. Bidi control characters in
  comments or strings allow Trojan Source tricks (CVE-2021-42574). The plan's case-only
  warning doesn't cover either.
- **Fix:**
  - Add warnings for mixed-script and confusable identifiers (UTS #39 skeletons, as in
    rustc's `confusable_idents` lint).
  - Reject bidi control characters outside strings, and warn on them inside strings.
- **Spec impact:** both belong in SPEC §4.3 before the freeze.

**S16. The risk table leaves out operational and maintenance risks**
- **Where:** plan §7
- **Scenario:**
  - **Release overhead:** the plan has one maintainer running six release surfaces:
    GitHub Releases, crates.io, npm (seven or more packages), a Homebrew tap, the VS Code
    Marketplace and a docs site. Every patch release touches all of them, and SECURITY.md
    promises response times that nobody backs up.
  - **Security risks:** B2, B3, S11 and S15 aren't in the risk table.
  - **Late bugs:** a 0.1.x fix after launch has no release process: no CHANGELOG
    automation, no MSRV policy for `cargo install`, no rule for yanking a bad version.
- **Fix:** Add rows for:
  - the maintenance burden (automate everything from one tag; cut channels if needed);
  - untrusted input and DoS;
  - supply chain;
  - name and trademark;
  - the release and yank process.

### Nits

**N1.** Plan §1 and §4 and D1 refer to "0.2.0". policies.md says "never `0.2`, unless the
human says otherwise". Have D1 say explicitly that it asks for that override.

**N2.** `REVIEW.md` (the spec review) is tracked at the repo root. It's a working file
and would be published with the release. Delete it, or move it out, before the repo goes
public. That matches phases.md's rule to delete review files.

**N3.** Publishing to crates.io also publishes the library. `src/lib.rs` exports all 14
modules as `pub mod`, which turns every `pub fn` into semver-bound API. Either document
the library as unstable or `#[doc(hidden)]`, or ship a binary-only crate.

**N4.** Copy-paste MCP configs with a bare `"command": "vinex"` or `"npx"` may fail on
macOS. GUI apps launched from the Dock don't inherit the shell's `PATH`, so Homebrew,
`~/.cargo/bin` and nvm-installed Node may be missing. Run the Phase 2 manual check from a
Dock-launched app, and document absolute paths.

**N5.** D3 says "Reserve them early". crates.io's usage policy forbids name-squatting
placeholders. Publishing the real alpha reserves the name properly.

**N6.** The text format of `get` errors (`total: error[div-zero] … --> line 4:7`, with no
filename) differs from the §12.3 layout that `check` uses. Fold this into the error audit
in Phase 4.

**N7.** GitHub won't syntax-highlight `.vx` files or ` ```vinex ` fences until Linguist
accepts the language, which needs widespread use. The "read in a pull request" story
starts out unhighlighted. Note it in the launch materials.

## Verdict

**CHANGES REQUESTED.** There are 4 blockers (B1–B4) and 16 should-fix items (S1–S16).

## Resolution

Author response, 2026-12-08. The plan was rewritten as `plans/roadmap-0.1.md` (draft 2).
Every finding is accepted; none rejected.

| Finding | Resolution in the roadmap |
|---------|---------------------------|
| B1 | Re-scoped as a roadmap (header, §8); each milestone gets its own design doc; `design-and-planning.md` gains a "roadmap" definition (§12) |
| B2 | Reproduced (share-of-total, 4,000 rows: 5.9 s release). M1 "Safe core" is a dedicated L milestone with named abort/hang tests; perf criteria name input shapes and use baselines + ceilings (§3) |
| B3 | Reproduced (`calc s.py` edits the file; `check .env` echoes it). Threat model §7; implemented and tested in M1 (files) and M4 (MCP) |
| B4 | Contract defined in §2 (file semantics, CLI, JSON schema v1, MCP); frozen at M11; policy change in §12 |
| S1 | §4 rebuilt from the review's verified list; full audit in M0 with re-sign-off if scope moves |
| S2 | Characterisation tests in M2 and M7; mutation-testing criterion in §3 |
| S3 | §5 lists each item as in-scope-with-spec-first or deferred; §17.1 resolved in M11 |
| S4 | §6 "spec changes before the freeze", each assigned to a milestone |
| S5 | §8.1 contract (correctly rounded, half-even, platform-identical); mpmath vectors on all OSes; pure Rust, no GMP (M7) |
| S6 | Per-target fuzz budgets with timeout and RSS limit, "zero unfixed"; docs use `calc --check` + transcript tests; six explicit targets each executed; perf as a separate release-build job with baselines (CLAUDE.md exception in §12); VS Code grammar in M9 |
| S7 | M4 acceptance gives exact calls and results; M5/M6 acceptance per command and per import case; property restated as `display(read(display(x))) == display(x)`; xlsx export (and its LibreOffice/LAMBDA problems) moved to 0.2 |
| S8 | Audit moved to M0; M3 phase 1 is one target + one installer + red E2E test; old Phase 3 split into M5 (phase per command), M6, M7; hardening folded into M1 and every milestone's gates |
| S9 | MCP exposes only existing commands, later milestones add tools; milestones are separate features (parallel ones on separate branches); D6/D8 before M3; merging PR #1 is M0 |
| S10 | §9 human gates; local npm registry testing; release split into milestones with their own PRs |
| S11 | §10 supply chain; D9 signing; pinned `npx` configs; npm packaging POC in M4 |
| S12 | M10 methodology: independent answers, rates in prompts, pinned models, transcripts, "re-scorable"; D10 null result doesn't block |
| S13 | D5: `convention` warning on every surface + agent instructions (M2) |
| S14 | D2 (spec licence, DCO), D3 (trademark search, npm scope) |
| S15 | §4.3 confusable and bidi rules in M1 with a named test |
| S16 | §13 risk table extended |
| N1 | D1 states the policy override; §12 updates `policies.md` |
| N2 | `REVIEW.md` removed in M0; `reviews/` removed before going public (§3) |
| N3 | D11 binary-only publication |
| N4 | M4 configs give absolute-path guidance; manual check from a Dock-launched app |
| N5 | D3: names reserved by publishing the real alpha |
| N6 | M2: error text identical to §12.3 everywhere |
| N7 | Noted for launch materials (M9/M11) |

## Re-review (2026-12-08)

- **Reviewer:** Claude (Opus 5.5), the same adversarial reviewer agent as the first review
- **Material:** `plans/roadmap-0.1.md` (draft 2), the author's Resolution table above,
  `SPEC.md`, `.claude/rules/`, and the prototype at `6fc70f6`. The rules and SPEC are
  unchanged on disk. The roadmap's §12 says the rule changes apply at sign-off.

Draft 2 is a large improvement. It is now a roadmap with a defined contract, named
performance shapes, a threat model, human gates and a supply-chain section. Most findings
are resolved. The rewrite left one of B3's original scenarios open and introduced new
contradictions, mainly around limits, determinism and milestone ordering.

### Status of the original findings

| Finding | Status | Reason |
|---------|--------|--------|
| B1 | **Resolved** | Now a roadmap (header, §8). Each milestone gets its own design doc, review and PR. The rule change is in §12. |
| B2 | **Partially resolved** | M1 gets bounded evaluation, work accounting and row-invariant caching, and the performance shapes are named. But the new "dependency-chain length is bounded" rule contradicts the 1M-row limit (R4). Honest work accounting makes ordinary per-row conditional aggregates fail (R5). Some acceptance checks need CI that doesn't exist yet (R6). The performance job doesn't measure the shipped musl binaries (R7). |
| B3 | **Partially resolved** | The file allowlist, atomic writes and output sanitising are good. But §7 keeps "for MCP, `--root` or the current directory", which is the exact scenario B3 reported (R1). The symlink rule as written breaks macOS temp paths (R8). The allowlist ignores stdin (R9). |
| B4 | **Partially resolved** | The contract is defined (§2) and freezes at M11, and the policy change is recorded. But the pragma can't version CLI, JSON or MCP changes (R2). Wall-clock and environment-variable limits make "what a file evaluates to" machine-dependent (R3). Excel mode still freezes without the importer that would validate it (R3). |
| S1 | **Resolved** | §4 matches what I verified. The M0 audit re-baselines it, with re-sign-off if scope moves. |
| S2 | **Resolved** (one caveat) | Characterisation tests are in M2 and M7, and the mutation criterion is in §3. Caveat: the criterion is measured before M7 rewrites the same files (R12). |
| S3 | **Resolved** | §5 lists each item. §17.1's conformance format is a nit (R-N6). |
| S4 | **Resolved** | The §6 table assigns each spec change to a milestone. One row contradicts §8.1 (R10). |
| S5 | **Partially resolved** | The contract, mpmath vectors and pure-Rust requirement are good. "Correctly rounded" isn't defined for solvers with several roots (R11). |
| S6 | **Partially resolved** | Fuzz budgets, `calc --check` on docs, explicit targets and perf baselines are fixed. Perf and fuzz now depend on CI that arrives later (R6), and perf runs on a different build than the one shipped (R7). |
| S7 | **Resolved** | M4 now gives exact calls and results. The property is restated correctly. The LibreOffice and `LAMBDA` problems are gone because xlsx is deferred. |
| S8 | **Resolved** (one nit) | Audit moved to M0, thin first phase in M3, old Phase 3 split up. M1 still bundles unrelated work on the critical path (R-N5). |
| S9 | **Partially resolved** | MCP tools now arrive with their commands, D6 and D8 come before M3, and PR #1 merges in M0. New ordering errors: CI in M3 but needed by M1 and M2 (R6); `--precision` in M5 before the precision engine in M7; docs not depending on M7 (R13). |
| S10 | **Resolved** | §9 lists the human gates, npm is tested against a local registry, and each milestone has its own PR. |
| S11 | **Resolved** (one nit) | §10 and D9 cover it, and `npx` is pinned. Residual gaps: R-N4. |
| S12 | **Resolved** | M10 uses independent answers, gives rates in the prompt, pins models, publishes transcripts and promises only "re-scorable". D10 says a null result doesn't block. Timing nit: R-N7. |
| S13 | **Partially resolved** | The warning now appears on every surface. But "when a result depends on it" fires on the spec's own loan example (R14). |
| S14 | **Resolved** | D2 sets the spec licence and DCO; D3 adds the trademark search and npm scope check. The search result is still pending. |
| S15 | **Resolved** | M1 has a named test with a `confusable-name` warning; bidi rules are in §6. |
| S16 | **Resolved** | The §13 risk table is extended. |
| N1 | **Resolved** | D1 states the policy override, and §12 updates policies.md. |
| N2 | **Resolved** | REVIEW.md goes in M0; `reviews/` goes before the repo is public. |
| N3 | **Partially resolved** | D11 contradicts itself (R-N1). |
| N4 | **Resolved** | M4 adds absolute-path guidance and a Dock-launched check. |
| N5 | **Resolved** | D3 reserves names by publishing the real alpha. |
| N6 | **Resolved** | M2 makes error text match §12.3 everywhere. |
| N7 | **Not resolved** | The table says "noted for launch materials (M9/M11)", but the roadmap never mentions Linguist or highlighting on GitHub (R-N3). |

### New findings

#### Blockers

**R1. The MCP root still defaults to the current directory, which is B3's original scenario**
- **Where:** roadmap §7 bullet 1 ("for MCP, `--root` or the current directory"), M4 configs; SPEC §14.6
- **Scenario:** A user pastes the M4 config `npx -y vinex@0.1.0 mcp` with no `--root`. A
  desktop host starts the server with cwd `/` or `$HOME`, so the root becomes the whole
  disk or the home directory. `.md` files are on the write allowlist, so `vinex_calc` and
  `vinex_set write` can rewrite any Markdown file the user owns. The read tools can read
  any `.vx` or `.md` file anywhere. The allowlist and symlink rules don't help, because
  everything is "inside the root".
- **Fix:** Make `--root` required for `vinex mcp`, or refuse to start when the resolved
  root is `/`, a drive root or `$HOME`. Every copy-paste config should include `--root`,
  and M4 should test it: start with cwd `/` and no `--root`, then expect exit 2 with a
  hint.

#### Should-fix

**R2. A new pragma can't version breaking changes to the CLI, JSON or MCP**
- **Where:** roadmap §2 ("A change that breaks 1–4 after release ships under a new pragma")
- **Scenario:** In 0.1.x, `get --json` must rename a field. The pragma lives in a `.vx`
  file. `vinex eval "1 + 1" --json` has no file, and neither does MCP `tools/list`, so no
  pragma exists to select the old shape. The `"schema": 1` field tells a client which shape
  it received, not how to ask for the old one. Contract items 2–4 have no versioning
  mechanism, so in practice any change breaks every integration.
- **Fix:** Keep the pragma for file semantics (item 1). For items 2–4, either use a
  request-side version (`--json=1`, an MCP tool argument or server capability), or state
  plainly that items 2–4 change only in a new minor release (0.2) with CHANGELOG notice.

**R3. Machine-dependent limits break the frozen file semantics, and Excel mode still freezes without validation**
- **Where:** roadmap §2 item 1, §5 ("limits configuration (flags, environment variables, MCP arguments)"), §7 ("wall-clock limits"), M2 "Excel-mode fixes"
- **Scenario:** A model sits just under the wall-clock limit. `vinex calc` on a laptop
  writes `# => 4,276 USD`. In CI on a slower runner, `vinex calc --check` evaluates it to
  `!limit` and exits 3. The same file gives different results on different machines,
  which contract item 1 forbids. The same happens if a user sets a limit through an
  environment variable: the file's annotations depend on someone's shell.

  B4 also asked for grids and `excel` tables to be marked unstable until the importer
  exists. The roadmap freezes them after "fixes" in M2. 0.2's verification against Excel's
  cached values, the only real check of Excel mode, may then force a `# vinex 0.2` pragma
  purely to fix import semantics.
- **Fix:**
  - Make wall-clock and output-size limits tool-level aborts (CLI exit 2, MCP `isError`)
    that are never written as `!limit` values.
  - Keep only deterministic limits (steps, depth, rows, file size) as `limit` values, at
    fixed values the file can rely on.
  - Mark grids and `table … excel` as "unstable in 0.1" in §2 and SPEC §10.

**R4. A dependency-chain length limit contradicts the spec's row limit and the roadmap's own performance case**
- **Where:** roadmap §3 Robustness ("dependency-chain length … bounded and report `limit` errors"), M1 ("or an explicit depth limit"), §3 performance case 2; SPEC §14.6 (1 million table rows), §9.5 `prev()`
- **Scenario:** SPEC allows 1,000,000 rows. A `balance = prev(balance) ?? opening + flow`
  column over 1,000,000 rows is a dependency chain one million long. If M1 picks "an
  explicit depth limit" of, say, 100,000, a valid file gives `!limit`. If the limit is
  below 100,000, the roadmap's own grid-chain performance case fails.
- **Fix:** Limit only syntactic nesting depth. Require that evaluation needs no stack
  proportional to chain length, so chains are bounded only by the row and step limits.
  Add a performance case for a 1M-row `prev()` chain.

**R5. Honest work accounting plus the 10M step default breaks common per-row conditional aggregates**
- **Where:** roadmap §3 Robustness and Performance, M1 "work accounting inside aggregates", M7 adds `SUMIFS`/`COUNTIF…`; SPEC §14.6 (10 million steps)
- **Scenario:** A typical row-dependent aggregate is
  `| customer | amount | customer_total = SUMIFS(t.amount, t.customer, customer) |`. It
  can't benefit from row-invariant caching, because the criterion changes on every row.
  Its work is rows², so about 3,200 rows already reach 10,000,000 steps. Once M1 counts
  work honestly, a 5,000-row ledger evaluates to `!limit`. No performance or limit case
  covers this shape.
- **Fix:** Add a row-dependent aggregate case (e.g. 100,000 rows of `SUMIFS` over the same
  table) to §3. Either index conditional aggregates (group by criterion value once per
  table), or size the default step budget against the named cases and record the result
  in SPEC §14.6.

**R6. M1 and M2 acceptance checks need CI, but CI isn't built until M3**
- **Where:** roadmap M1 ("fuzz targets … running in CI"; "the three performance cases … meet their ceilings", which §3 defines "on a GitHub-hosted runner"), M2 mutation testing, M3 "CI on Linux, macOS and Windows"
- **Scenario:** M1's PR can't show its performance acceptance, because the measuring job
  doesn't exist. M1 also adds Windows-sensitive code with no Windows CI:
  - atomic writes by temp file and rename (on Windows, renaming over an open or
    read-only target fails);
  - symlink and junction detection;
  - `canonicalize` returning `\\?\C:\…` paths, which then fail prefix checks against the
    root.

  These bugs surface only in M3, three milestones later.
- **Fix:** Move the CI skeleton (quality gates on three OSes, plus the perf and fuzz jobs)
  into M0 or the first phase of M1. Leave the release pipeline in M3.

**R7. The performance job measures a different build from the one users run on Linux**
- **Where:** roadmap §3 Performance ("release build, separate CI job") vs Distribution (Linux targets are musl only)
- **Scenario:** Every Linux binary vinex ships is musl. musl's default allocator is much
  slower for allocation-heavy work, and bigint rational arithmetic allocates constantly.
  The CI job builds `x86_64-unknown-linux-gnu` with `cargo build --release` and passes the
  2 s ceiling, while the shipped musl binary may take several times longer. That
  slowdown is an estimate; this review didn't measure musl.
- **Fix:** Run the performance job on the release artifacts themselves, or ship musl
  builds with a replacement allocator (e.g. mimalloc), decided in M3.

**R8. "No symlink writes" as written breaks macOS temp paths and the existing tests**
- **Where:** roadmap §7 ("follow a symlink when writing"), M1 acceptance ("`calc` through a symlink exits 2")
- **Scenario:** On macOS, `/tmp` → `/private/tmp` and `/var` → `/private/var` (checked on
  this machine). `tests/cli.rs:22` writes its fixtures under `std::env::temp_dir()`, which
  is `/var/folders/…`. If M1 implements the rule as "refuse when the canonical path
  differs from the given path", two tests start exiting 2 on macOS:
  `set_write_edits_only_the_target` and `calc_writes_annotations_and_is_idempotent`. So
  does any user running `vinex calc /tmp/model.vx`, and any monorepo with a symlinked
  directory.
- **Fix:** Specify the rule precisely in SPEC §14.6. For example: refuse only when the
  final path component is a symlink, or when the fully resolved path is outside the
  resolved root. Add test cases for a symlinked parent directory (allowed) and a
  symlinked file pointing outside the root (refused).

**R9. The extension allowlist ignores stdin and leaves reading rules unclear**
- **Where:** roadmap §7, M1 acceptance ("`vinex check .env` exits 2"); SPEC §14 ("File arguments accept `-` for stdin"), §14.6 (root for stdin)
- **Scenario:** `echo 'x = 2 * 3' | vinex get - x` works today and prints `6`. `-` has no
  `.vx` or `.md` extension. The M1 acceptance shows reading `.env` is refused (exit 2),
  but §7 restricts only writing and echoing, so an implementer can't tell whether reading
  `-`, `model.VX` on a case-insensitive file system, `notes.markdown` or an
  extension-less file is allowed.
- **Fix:** In SPEC §14.6, list exactly which inputs are accepted for reading and for
  writing: `-` is always readable and never written; extensions are case-insensitive; and
  decide `.markdown`. Add a stdin case to the M1 tests.

**R10. "`exact` is true whenever the result is rational" contradicts the spec's 1,000-digit rule**
- **Where:** roadmap §6 row "§8.1 … `exact` is true whenever the result is rational"; SPEC §8.1
- **Scenario:** `(1 + 1/3)^5000` is rational, but its numerator is over 1,000 digits, so
  SPEC §8.1 makes it an inexact 34-digit decimal. Today the prototype prints a 34-digit
  rounded value. Under the roadmap's wording it would carry `exact: true` and a
  `fraction` that was never computed.
- **Fix:** Reword the rule: "`exact` is true when the result is rational and within the
  1,000-digit bound; a rational power such as `4^0.5` is exact."

**R11. "Correctly rounded" isn't defined for solvers with several roots**
- **Where:** roadmap §3 Correctness, M7, §6 §8.1 row
- **Scenario:** The cash flows `[-100, 230, -132]` have two internal rates of return, 10%
  and 20%. "IRR correctly rounded to 34 digits" doesn't say which root. Excel returns
  whichever root its Newton iteration from `guess` reaches. Two correct implementations
  could return different answers, and the mpmath vector file can't encode an expected
  value.
- **Fix:** Define solver semantics in SPEC §8.1/§13.2. For example: the root nearest
  `guess` (default 10%) found by a specified bracketing method, a `domain` error when
  there's no sign change, and correct rounding applied to that root. Add multi-root
  vectors to the M7 file.

**R12. The mutation-testing criterion is measured in M2, but M7 then rewrites the same files**
- **Where:** roadmap §3 ("cargo-mutants on `functions.rs`, `ops.rs`, `units.rs`, `num.rs`: no surviving mutants"), M2 acceptance, M7 acceptance
- **Scenario:** M2 meets "no surviving mutants". M7, running in parallel, then replaces
  f64 with a 34-digit engine in `num.rs`/`functions.rs` and adds about 45 built-ins.
  M7's acceptance doesn't repeat mutation testing, so the §3 criterion is stale at M11.
  Separately, "zero survivors, with every equivalent mutant justified by hand" across
  roughly 3,000 lines means thousands of mutants. Each mutant runs the full suite,
  including the SPEC conformance test. The roadmap doesn't budget the runtime or the
  manual triage.
- **Fix:** Re-run mutation testing in M7 and M11, each time as a scheduled CI job with a
  recorded duration. Either keep "zero survivors" and size it explicitly, or set a
  threshold with all survivors listed.

**R13. Ordering mistakes in the dependency table**
- **Where:** roadmap §8 table and M5, M7, M9
- **Scenario:**
  - M5 builds `--precision N` and `--exact` while M7 (in parallel) is still replacing f64
    with the 34-digit engine. `vinex eval "SQRT(2)" --precision 30` would print f64 noise
    after the 16th digit until M7 lands, and then change behaviour.
  - M9 (docs and the five worked examples) doesn't depend on M7. The reference pages and
    transcript tests for `IRR`, `SUMIFS` and so on either wait for M7 or get rewritten
    after it.
  - M7 runs on its own branch alongside M5 and M6. All three touch `src/functions.rs`,
    `src/value.rs` and `src/main.rs`, which guarantees large rebases.
- **Fix:**
  - Move `--precision`/`--exact` into M7, or make M5 depend on M7.
  - Add M7 as a dependency of M9.
  - Either serialise M7 with M5 and M6, or name the module boundaries each may touch.

**R14. The `convention` warning as defined fires on the spec's own loan example**
- **Where:** roadmap D5 ("when a result depends on it"), §6 §8.3 row; SPEC §13.2, README
- **Scenario:** `PMT(6%/year to %/month, 30 years, 300_000 USD)` converts between `year`
  and `month`, and turns `30 years` into 360 periods. So under "depends on" the canonical
  mortgage example warns on every `eval`, `get` and MCP call. Yet month = 1/12 year is
  exactly the intended nominal convention here. Agents learn to ignore a warning that
  appears on the most common finance calculation. The warning is meant for cases like
  `3 months to days` (S13).
- **Fix:** Define the trigger narrowly in SPEC §8.3: a conversion between `month` or
  `year` and a fixed-length unit (`day`, `week`, `h`, …). Conversions between `month`
  and `year` don't warn. Add tests that the SPEC §13.2 example gives no warning and
  `3 months to days` does.

**R15. New untrusted-input surfaces have no fuzz targets**
- **Where:** roadmap M1 fuzz target list, §3 fuzz criterion, M4, M5, M8
- **Scenario:** The targets are the lexer, expression parser, document parser, evaluator
  and `calc` write-back. Not covered:
  - Markdown fence extraction, which was in draft 1 and is now dropped. `calc` rewrites
    `.md` files.
  - The MCP JSON-RPC request parser (M4), which takes input from any model.
  - The CSV reader (M8), which takes files from anywhere.
  - `fmt` (M5), which rewrites whole files.

  A malformed CSV with an unterminated quote and a 50 MB field, or a fence with no closing
  backticks, is exactly what fuzzing finds. §3's "each target runs 4 CPU-hours" passes
  without ever touching these parsers.
- **Fix:** Make adding a fuzz target part of each milestone's acceptance: Markdown in M1,
  MCP in M4, `fmt` idempotence in M5, CSV in M8. List the final target set in §3.

**R16. The M0 audit is written where the rules delete it**
- **Where:** roadmap M0 ("record it in `reviews/prototype/audit.md`"; acceptance "audit file exists"), §3 ("all `reviews/` files removed"); `.claude/rules/phases.md` ("delete `reviews/<feature>/` in the last commit before the PR is merged")
- **Scenario:** M0's PR deletes `reviews/prototype/` before it merges, as the rules
  require. The audit, which M1–M11 rely on to map findings to milestones, never reaches
  `main`. Agents working on M5 in a fresh worktree can't read it.
- **Fix:** Record the audit in `plans/prototype-audit.md` (plans are kept), or fold its
  mapping into §4 of the roadmap.

#### Nits

**R-N1.** D11 says both "binary-only on crates.io" and "library modules
`#[doc(hidden)]`". These conflict, and the M1 fuzz targets need the library crate to call
the lexer and parser. Say "library kept but `#[doc(hidden)]`, no API promise".

**R-N2.** M4 refuses a `file` outside the root with code `import`. SPEC §12.1 defines
`import` as a static error from an `import` declaration. Reusing it for a request-level
refusal makes MCP error handling ambiguous. Use a dedicated code (e.g. `path`) or a usage
error.

**R-N3.** N7 (Linguist highlighting) is claimed as handled in M9/M11, but the roadmap
never mentions it.

**R-N4.** S11 residuals:
- The minisign public key lives in the README of the same repo and account it is meant to
  protect against. Also publish it somewhere else, such as the docs domain or a keyserver.
- npm partial-publish ordering (platform packages before the main package) is left to the
  M4 POC without being named as a question that POC must answer.

**R-N5.** M1 (size L) bundles the evaluator rewrite with work that isn't core: UTS #39
confusables, which need Unicode data and probably a new dependency; bidi rules; BOM
handling. Everything from M2 to M11 waits on M1. Move the Unicode and identifier rules to
a milestone that can run in parallel.

**R-N6.** The §3 and §6 wording for §17.1 doesn't say the format of `tests/conformance/`.
If the cases are Rust tests, a second implementation can't use them, and that was §17.1's
purpose. Use data files (`.vx` input plus expected JSON).

**R-N7.** M10 benchmarks an M4-era build, in parallel with M5–M9. Tool descriptions,
`convention` warnings and the extra tools change afterwards. Re-run the benchmark, or at
least re-score it, on `0.1.0-rc.1` before publishing.

**R-N8.** §6 assigns "limit configuration … MCP arguments" to the M1 spec change, but MCP
doesn't exist until M4.

### Verdict

**CHANGES REQUESTED.** There is 1 blocker: R1 keeps the unsafe MCP root default that B3
reported. There are 15 should-fix items (R2–R16). Of the original findings, 18 are
resolved, 8 partially resolved and 1 not resolved (N7, a nit).

### Resolution (re-review)

Author response, 2026-12-08: roadmap draft 3. All findings accepted.

| Finding | Resolution |
|---------|------------|
| R1 | §7: `--root` required for `vinex mcp`; refuses filesystem/drive root and home; configs include `--root`; M5 acceptance test with cwd `/` |
| R2 | §2: pragma versions file semantics only; CLI/JSON/MCP change only in a new minor (0.2.0) |
| R3 | §2: deterministic limits fixed and non-configurable (part of file semantics); wall-clock/memory/output limits are tool-level `resource` failures that write nothing; grids and Excel mode "unstable in 0.1" |
| R4 | §3/M1: only syntactic nesting is limited; iterative evaluation; 1M-row `prev()` performance case |
| R5 | §3 per-row `SUMIFS` case; M8 indexes conditional aggregates per table; §13 risk row on limit calibration |
| R6 | M1 phase 1 is the CI skeleton (3 OSes, perf, fuzz); M4 keeps only the release pipeline; Windows read-only target test in M1 |
| R7 | Performance job measures the shipped release targets; musl allocator decided in M1 |
| R8 | §7: refuse only a symlinked final component or a resolved path outside the root; symlinked parents allowed; tests for both |
| R9 | §7 lists readable and writable inputs, `-` behaviour, case-insensitive extensions, `.markdown`; stdin test in M1 |
| R10 | §6 §8.1 row reworded with the 1,000-digit bound and examples |
| R11 | §6 solver semantics row; multi-root vectors in M8 |
| R12 | Mutation testing as a scheduled job at M3, M8 and M12; M12 criterion: survivors killed or listed |
| R13 | Milestones strictly sequential (M11 benchmark alone on its own branch); `--precision`/`--exact` moved to M8; docs (M10) after M8/M9 |
| R14 | §6 §8.3 row: warning only for month/year ↔ fixed-length units; M3 tests both cases |
| R15 | Fuzz target list in §3; each milestone adds its own (M1 Markdown, M5 MCP, M6 `fmt`, M9 CSV) |
| R16 | Audit recorded in `plans/prototype-audit.md` |
| R-N1 | D11 reworded: library kept, `#[doc(hidden)]`, no API promise |
| R-N2 | New request-level code `path` (and tool-level `resource`) in §6 M1 row |
| R-N3 | M10 mentions Linguist and launch materials |
| R-N4 | §10 minisign key also on the docs domain; M5 POC questions named |
| R-N5 | Unicode/text rules split into M2 "Text safety" |
| R-N6 | §3 conformance suite as `.vx` + expected `.json` data files |
| R-N7 | M11 re-run on `0.1.0-rc.1` |
| R-N8 | MCP resource-limit arguments moved to the M5 spec change |

## Re-review 2 (2026-12-08)

- **Reviewer:** Claude (Opus 5.5), the same adversarial reviewer agent as before
- **Material:** `plans/roadmap-0.1.md` (draft 3), the author's "Resolution (re-review)"
  table above, `SPEC.md` §4.1, §6.5, §8.1, §12.1, §13.2, §14.1, §14.6 and §16.5–16.6, and
  `.claude/rules/`.

Draft 3 resolves the blocker: the MCP server now requires `--root` and refuses `/`, a
drive root or the home directory, and M5 tests this. Most other R-findings are resolved
too. What remains is concentrated in the new limits model and the new input rules.

### Status of the re-review findings

| Finding | Status | Reason |
|---------|--------|--------|
| R1 | **Resolved** | §7 makes `--root` required, refuses filesystem/drive roots and home, and requires `--root` in every config. M5 has a test with cwd `/`. |
| R2 | **Resolved** | §2: the pragma versions file semantics only; items 2–4 change only in a new minor release. §12 updates policies.md to match. |
| R3 | **Partially resolved** | The split between deterministic limits and tool-level resource limits is right, and Excel mode is "unstable in 0.1". But the step limit is frozen as file semantics while how steps are counted is left to the implementation (T3). |
| R4 | **Resolved** | Evaluation is iterative with no stack proportional to chain length, and there's a 1M-row `prev()` case. Wording nit: T-N1. |
| R5 | **Partially resolved** | Equality-criterion `SUMIFS` is indexed. Per-row lookups (`XLOOKUP`/`MATCH` joins) and range criteria are still quadratic under the same step budget (T4). |
| R6 | **Resolved** | M1's first phase is the CI skeleton on three OSes plus the perf and fuzz jobs, and M1 includes a Windows read-only-target test. |
| R7 | **Resolved** (one nit) | Perf runs on release targets, and the musl allocator is decided in M1. Which artifacts and runners count is ambiguous (T-N2). |
| R8 | **Resolved** | Only a symlinked final component or a resolved path outside the root is refused. Both cases are tested. The new temp-file-and-rename write has its own problem (T2). |
| R9 | **Partially resolved** | stdin, case-insensitive extensions and `.markdown` are specified. But the allowlist now forbids the CSV files that M9 must read and write (T1). `--markdown` is a new flag that isn't in the spec-change table (T-N3). |
| R10 | **Resolved** | The §6 §8.1 row now names the 1,000-digit bound, with examples. |
| R11 | **Resolved** (one nit) | Bracketing from `guess`, `domain` without a sign change, and multi-root vectors per guess are all specified. Double roots: T-N4. |
| R12 | **Resolved** | Mutation testing is a scheduled job at M3, M8 and M12, and the M12 criterion is concrete. |
| R13 | **Resolved** | Milestones are strictly sequential. `--precision`/`--exact` moved to M8, and docs come after M8–M9. |
| R14 | **Resolved** | Only conversions between month/year and fixed-length units warn. M3 tests both the warning case and the `PMT` case with no warning. |
| R15 | **Resolved** | §3 lists nine fuzz targets, each assigned to its milestone. |
| R16 | **Resolved** | The audit goes to `plans/prototype-audit.md`. |
| R-N1 | **Resolved** | D11 reworded. |
| R-N2 | **Resolved** | New `path` and `resource` codes. |
| R-N3 | **Resolved** | M10 covers Linguist. |
| R-N4 | **Partially resolved** | The npm POC questions are named. But the "docs domain" copy of the minisign key is built from the same repository (T-N5). |
| R-N5 | **Resolved** | Text rules moved to M2. |
| R-N6 | **Resolved** | The conformance suite uses `.vx` plus `.json` data files. Excel-mode cases need tagging (T-N6). |
| R-N7 | **Resolved** | M11 is re-run on the release candidate. |
| R-N8 | **Resolved** | MCP resource-limit arguments are part of M5's spec change. |

### New findings

#### Should-fix

**T1. The input allowlist forbids the CSV import and export that M9 delivers**
- **Where:** roadmap §7 Inputs ("Readable: files ending in `.vx`, `.md` or `.markdown` … Anything else: exit 2 (`path`)"; "Writable: the same extensions"), M9; SPEC §14.1 (`vinex import <file.xlsx|csv>`, `vinex export <file> -o out.xlsx|csv`)
- **Scenario:** Under §7 as written, `vinex import data.csv` must exit 2 with `path`,
  because `.csv` isn't readable. `vinex export model.vx -o out.csv` must exit 2 too,
  because `.csv` isn't writable. M9's acceptance fixtures (quoting, `;` delimiters…) can't
  run. Since M1 implements §7 first, M9 has to break a frozen-by-then M1 rule. The same
  applies to the `out.vx` that `import` writes, which is allowed, and to the MCP import
  tool.
- **Fix:** Define allowed inputs per command:
  - `.csv` is readable by `import` only;
  - `.csv` is writable by `export` only, and only to the `-o` path;
  - every other command keeps `.vx`/`.md`/`.markdown`.

  Record this in the §6 M1 row (or the M9 row), with an M9 test that `vinex check data.csv`
  still exits 2.

**T2. Temp file plus rename changes the file's permissions and breaks hard links**
- **Where:** roadmap §7 Writing ("Write to a temporary file in the same directory, then rename over the target")
- **Scenario:**
  - A user keeps a private model with `chmod 600 salaries.vx`. `vinex calc salaries.vx`
    creates the temp file with the default mode (0666 & ~umask, usually 0644) and renames
    it over the original. The model is now world-readable, a disclosure caused by a
    security measure.
  - A hard-linked file is split from its other link.
  - On a shared directory, group ownership and ACLs are lost.
  - A writable file in a read-only directory used to update in place; now it fails,
    because the temp file can't be created.
- **Fix:** In SPEC §14.6 and M1:
  - copy the original's mode (and, where possible, its ownership and ACLs) to the temp
    file before the rename;
  - on Windows, `ReplaceFileW` already preserves attributes;
  - refuse files with more than one hard link (exit 2), or fall back to an in-place write
    for them;
  - add a test that a 0600 file stays 0600 after `calc`.

**T3. The step limit is frozen as file semantics, but how steps are counted is implementation-defined**
- **Where:** roadmap §2 ("Deterministic limits — … evaluation steps … are part of item 1"), §3 conformance suite ("usable by a second implementation"), §13 risk row on calibration; SPEC §14.6 (10 million steps, 1 million rows)
- **Scenario:** A user's model needs 9.8M steps in 0.1.0 and annotates normally. 0.1.1
  fixes a caching bug, so the M1 row-invariant cache now skips fewer subexpressions.
  The same file needs 10.2M steps and its annotations become `!limit`. The user's CI
  `calc --check` fails after the upgrade. Under §2, that change needed a new pragma, so
  any evaluator bug fix or optimisation after M12 is either a contract break or
  forbidden.

  A second implementation can't reproduce vinex's step count either, so a conformance
  case near the limit can't be passed independently. The limits also conflict with each
  other: SPEC allows 1M rows, but a 1M-row table with three or four computed columns
  likely exceeds 10M steps under per-cell accounting. So the row limit can't actually be
  reached by realistic files.
- **Fix:** Pick one of two:
  - make evaluation work a **resource** limit (tool-level, exit 2, nothing written), and
    keep only implementation-independent limits as `limit` values (nesting depth, rows,
    list size, file size); or
  - define step counting abstractly in SPEC §14.6 (e.g. one step per cell evaluated plus
    one per element an aggregate visits), independent of caching, and size it so
    1,000,000 rows × a stated number of computed columns fits.

**T4. Row-dependent lookups and range criteria are still quadratic, and they would hit the frozen limit**
- **Where:** roadmap §3 performance cases, M8 ("conditional aggregates indexed per table … per criterion column"), §13 risk row "Deterministic limits too tight"
- **Scenario:**
  - The most common spreadsheet join is
    `| sku | qty | price = XLOOKUP(sku, products.sku, products.price) |`. An `orders` table
    of 5,000 rows against 5,000 products costs 25M comparisons under M1's "work
    accounting inside aggregates and ranges". That is over 10M, so every `price` cell is
    `!limit`.
  - Ranking with `COUNTIF(t.score, ">" & score)` over 4,000 rows is 16M.

  M8's index covers only equality criteria on conditional aggregates. No §3 case covers
  lookups or range criteria, so the step limit is calibrated (and frozen at M12) without
  them.
- **Fix:**
  - Add §3 cases: a 100,000-row `XLOOKUP` exact-match join against a 100,000-row table,
    and a range-criterion `COUNTIF` on the same table.
  - Index exact-match `XLOOKUP`/`MATCH`/`VLOOKUP` the way M8 indexes `SUMIFS`.
  - Either sort-index range criteria, or document them as quadratic and size the limit
    with them in mind.

#### Nits

**T-N1.** §3 says "Only syntactic nesting depth is limited". §2 lists five deterministic
limits (nesting, steps, rows, list size, file size). §3 also says "within the default
deterministic limits", but §2 says those limits aren't configurable, so they have no
"default". Reword §3 as "Of the depth limits, only syntactic nesting is limited", and
drop "default".

**T-N2.** "Measured on the shipped release artifacts … on a GitHub-hosted runner" doesn't
say which of the six artifacts must meet the ceilings. A QEMU-executed artifact (§3
allows QEMU) runs 5–20× slower and fails a 2 s ceiling. Until M4 the artifacts come from
M1's own build, not cargo-dist's release profile. State: native runners only, and which
targets.

**T-N3.** `--markdown` (stdin read as Markdown) is a new CLI flag, which makes it part of
contract item 2. It isn't in SPEC §14.1 or in the §6 spec-change table.

**T-N4.** Bracketing finds only roots with a sign change. Cash flows `[-100, 200, -100]`
have a double root at 0%: NPV touches zero without crossing it. Bracketing returns
`domain`, while Excel's `IRR` returns 0%. That contradicts SPEC §13.1 ("semantics match
Excel") unless §13.2 calls out the difference. Add it as a stated case in the vector file.

**T-N5.** §10 says publishing the minisign key on the docs domain means "a compromised
repository alone can't swap it". But D6 builds the docs with mdBook on GitHub Pages from
the same repository and account. Whoever compromises the repository redeploys the docs
with a new key. Host the key somewhere the repo can't publish (a keyserver, a separate
account, or a DNS TXT record), or drop the claim.

**T-N6.** §3 includes every `vinex isolated` SPEC block in the conformance suite. SPEC
§10.1's grid example is Excel mode, which §2 now calls unstable. Tag unstable conformance
cases, so a second implementation (or 0.1.x itself) can change them without
"breaking conformance".

**T-N7.** §2 and §7 say a resource-limit failure "writes nothing". `vinex calc a.vx b.vx`
may already have written `a.vx` when `b.vx` hits the wall-clock limit. Say whether this
is per file or all-or-nothing.

### Verdict

**CHANGES REQUESTED.** There are no blockers. 4 should-fix items remain (T1–T4), plus 7
nits. Of the 24 re-review findings, 20 are resolved and 4 are partially resolved (R3, R5,
R9 and R-N4). All four fixes are local edits to roadmap §2, §3, §7 and §6.

### Resolution (re-review 2)

Pending author response

### Resolution (re-review 2)

Author response, 2026-12-08: roadmap draft 4. All findings accepted.

| Finding | Resolution |
|---------|------------|
| T1 | §7: `.csv` readable only by `import`, writable only as the `export -o` target |
| T2 | §7: permissions copied to the temporary file; hard-linked targets and unwritable directories written in place after full preparation; M1 tests for mode 600 and hard links |
| T3 | §2: steps moved to resource limits (tool-level, write nothing); structural limits are the only ones that produce `limit` values |
| T4 | §3 performance cases for per-row `XLOOKUP` joins and range criteria; M8 hash and sorted indexes |
| T-N1 | §2 and §3 now use the same structural / resource split |
| T-N2 | §3 names the three artifacts and matching runners |
| T-N3 | `--markdown` added to the M1 spec-change row |
| T-N4 | Solver semantics: an exact zero at a sample point is a root |
| T-N5 | minisign key published in two places outside the repository |
| T-N6 | Unstable conformance cases under `tests/conformance/unstable/` |
| T-N7 | §2: with several files, each is written only if its own evaluation completes |

No blockers remained after re-review 2, so per `design-and-planning.md` the design review
loop ends here; these edits were not re-reviewed.
