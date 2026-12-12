# H3 — GitHub settings for `vinexhq/vinex` (human checklist)

The human applies these **before M4's phase 1**. They put into practice design decisions
D11, D13 and D15 and §3.2 of `plans/m4-installable-alpha.md` (signed off 2026-12-11).
Agents don't change settings. After you're done, an agent runs the read-only **Verify**
block at the end and pastes the output into phase 1's Handover.

State on 2026-12-11, read with `gh api` (GET only):

| Setting | Before |
|---------|--------|
| immutable releases | `{"enabled":false,"enforced_by_owner":false}` |
| Actions default token | `{"default_workflow_permissions":"read","can_approve_pull_request_reviews":false}`: item 2 is already done |
| rulesets | `[]` |
| environments | none |
| private vulnerability reporting | `{"enabled":false}` |

Each item gives the UI path first, then an equivalent `gh api` command to run **yourself**
(it needs admin rights). Use one or the other. The `gh` commands assume
`R=repos/vinexhq/vinex`.

## 1. Immutable releases on

Published releases can no longer have their assets or tag changed. Drafts stay editable,
which is how `draft-release` works.

- **UI:** repository → **Settings** → **General** → section **Releases** → tick
  **Enable release immutability** → Save.
- **gh:**

  ```bash
  gh api -X PUT $R/immutable-releases
  ```

## 2. Actions: read-only default token (already set)

- **UI:** **Settings** → **Actions** → **General** → **Workflow permissions** → select
  **Read repository contents and packages permissions**; leave **Allow GitHub Actions to
  create and approve pull requests** unticked → Save.
- **gh:**

  ```bash
  gh api -X PUT $R/actions/permissions/workflow \
    -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
  ```

## 3. Ruleset on all tags: only Repository admin creates, moves or deletes tags (D15)

No workflow token can create a tag, so no workflow can publish a release. When you click
"Publish release" on a draft, the tag is created by you, as admin. This is also what lets
you delete a broken release's tag during recovery.

- **UI:** **Settings** → **Rules** → **Rulesets** → **New ruleset** → **New tag
  ruleset**:
  - **Ruleset name:** `tags`
  - **Enforcement status:** Active
  - **Bypass list** → Add bypass → **Repository admin** → mode **Always allow**
  - **Target tags** → Add target → **Include all tags**
  - **Rules:** tick **Restrict creations**, **Restrict updates**, **Restrict deletions**
  - **Create**
- **gh:**

  ```bash
  gh api -X POST $R/rulesets --input - <<'JSON'
  {
    "name": "tags",
    "target": "tag",
    "enforcement": "active",
    "conditions": { "ref_name": { "include": ["~ALL"], "exclude": [] } },
    "rules": [ { "type": "creation" }, { "type": "update" }, { "type": "deletion" } ],
    "bypass_actors": [
      { "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" }
    ]
  }
  JSON
  ```

  (`actor_id` 5 is the Repository admin role.)

Phase 1's task 5 then checks, from a pull-request workflow, that a workflow token can't
create a tag through the API (design U9).

## 4. Ruleset on `main`

- **UI:** **Settings** → **Rules** → **Rulesets** → **New ruleset** → **New branch
  ruleset**:
  - **Ruleset name:** `main`
  - **Enforcement status:** Active
  - **Bypass list:** empty
  - **Target branches** → Add target → **Include default branch**
  - **Rules:**
    - **Restrict deletions** ✓
    - **Block force pushes** ✓
    - **Require a pull request before merging** ✓, with:
      - **Required approvals:** 0 (agent pull requests are under your identity, and you
        can't approve your own);
      - **Allowed merge methods:** Squash only.
    - **Require status checks to pass** ✓, with:
      - **Require branches to be up to date before merging** ✓;
      - **Status checks**, now: `gates (ubuntu-latest)`, `gates (macos-latest)`,
        `gates (windows-latest)`, `fuzz`. Source: GitHub Actions.
  - **Create**

  The M4 pull request lists the other checks to add at H5: `dco`, `package`, `deny`,
  `notices`, and `release.yml`'s `build` ×6, `global`, `install-check` rows, `perf` ×3
  and `release-scripts`. Add them then, before merging.
- **gh:**

  ```bash
  gh api -X POST $R/rulesets --input - <<'JSON'
  {
    "name": "main",
    "target": "branch",
    "enforcement": "active",
    "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
    "bypass_actors": [],
    "rules": [
      { "type": "deletion" },
      { "type": "non_fast_forward" },
      { "type": "pull_request", "parameters": {
          "required_approving_review_count": 0,
          "dismiss_stale_reviews_on_push": false,
          "require_code_owner_review": false,
          "require_last_push_approval": false,
          "required_review_thread_resolution": false,
          "allowed_merge_methods": ["squash"] } },
      { "type": "required_status_checks", "parameters": {
          "strict_required_status_checks_policy": true,
          "do_not_enforce_on_create": false,
          "required_status_checks": [
            { "context": "gates (ubuntu-latest)", "integration_id": 15368 },
            { "context": "gates (macos-latest)", "integration_id": 15368 },
            { "context": "gates (windows-latest)", "integration_id": 15368 },
            { "context": "fuzz", "integration_id": 15368 } ] } }
    ]
  }
  JSON
  ```

  (`integration_id` 15368 is GitHub Actions.) If the API rejects
  `allowed_merge_methods`, drop that line and keep squash-only merging in **Settings** →
  **General** → **Pull Requests**.

## 5. Environment `crates-io`

Only the `publish-crates` job uses it. It waits for your approval, and crates.io's trusted
publisher (H6) accepts only this environment.

- **UI:** **Settings** → **Environments** → **New environment** → name `crates-io` →
  **Configure environment**:
  - **Required reviewers** ✓ → add yourself
  - **Prevent self-review:** unticked. You publish the release and approve the crate
    yourself.
  - **Allow administrators to bypass configured protection rules:** **unticked**
  - **Wait timer:** off
  - **Deployment branches and tags** → **Selected branches and tags** → **Add deployment
    branch or tag rule**: Ref type **Branch**, `main`; then again: Ref type **Tag**, `v*`
  - **Environment secrets / variables:** none
  - **Save protection rules**
- **gh:**

  ```bash
  ME=$(gh api user --jq .id)
  gh api -X PUT $R/environments/crates-io --input - <<JSON
  {
    "wait_timer": 0,
    "prevent_self_review": false,
    "can_admins_bypass": false,
    "reviewers": [ { "type": "User", "id": $ME } ],
    "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true }
  }
  JSON
  gh api -X POST $R/environments/crates-io/deployment-branch-policies -f name=main -f type=branch
  gh api -X POST $R/environments/crates-io/deployment-branch-policies -f name='v*' -f type=tag
  ```

## 6. Private vulnerability reporting on (D11)

- **UI:** **Settings** → **Advanced Security** (on some accounts **Code security**) →
  **Private vulnerability reporting** → **Enable**.
- **gh:**

  ```bash
  gh api -X PUT $R/private-vulnerability-reporting
  ```

## Optional — H4: a narrower token for agents

Not part of H3, but recommended before phase 1. Create a fine-grained token limited to
repository `vinexhq/vinex`, with:
- **Contents:** read and write;
- **Pull requests:** read and write;
- **Workflows:** read and write. Without it, pushing `.github/workflows/` is refused.
- **Metadata:** read.

Give it **no** Actions, Deployments, Environments or Administration permission. It can
push branches and open pull requests, but can't dispatch workflows or approve
deployments. It still acts as you (an admin), so it could push a tag or publish a draft;
only the agents' rules forbid that (design §5.3).

## Verify (read-only; an agent may run this)

```bash
R=repos/vinexhq/vinex
echo '== 1 immutable releases';  gh api $R/immutable-releases; echo
echo '== 2 workflow token';      gh api $R/actions/permissions/workflow; echo
echo '== 3-4 rulesets'
for id in $(gh api $R/rulesets --jq '.[].id'); do
  gh api $R/rulesets/$id --jq '{name, target, enforcement,
    include: .conditions.ref_name.include,
    rules: [.rules[].type],
    bypass: [.bypass_actors[] | {actor_id, actor_type, bypass_mode}],
    checks: [.rules[] | select(.type == "required_status_checks")
             | .parameters.required_status_checks[].context],
    strict: [.rules[] | select(.type == "required_status_checks")
             | .parameters.strict_required_status_checks_policy]}'
done
echo '== 5 environment crates-io'
gh api $R/environments/crates-io --jq '{name, can_admins_bypass,
  rules: [.protection_rules[] | {type, prevent_self_review,
          reviewers: [.reviewers[]?.reviewer.login]}],
  policy: .deployment_branch_policy}'
gh api $R/environments/crates-io/deployment-branch-policies --jq '[.branch_policies[] | {name, type}]'
gh api $R/environments/crates-io/secrets --jq '.total_count'
gh api $R/environments --jq '[.environments[].name]'
echo '== 6 private vulnerability reporting'; gh api $R/private-vulnerability-reporting; echo
```

Expected:
1. `{"enabled":true,…}`
2. `"default_workflow_permissions":"read"` and `"can_approve_pull_request_reviews":false`
3. ruleset `tags`:
   - target `tag`, enforcement `active`, include `["~ALL"]`;
   - rules `creation`, `update`, `deletion`;
   - bypass `[{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"always"}]`.
4. ruleset `main`:
   - target `branch`, include `["~DEFAULT_BRANCH"]`;
   - rules containing `deletion`, `non_fast_forward`, `pull_request` and
     `required_status_checks`;
   - checks: the four `gates`/`fuzz` names; strict `[true]`; bypass `[]`.
5. `crates-io`:
   - `can_admins_bypass: false`;
   - a `required_reviewers` rule naming you, with `prevent_self_review: false`;
   - `custom_branch_policies: true`;
   - policies `main` (branch) and `v*` (tag);
   - secrets `0`;
   - environments `["crates-io"]`.
6. `{"enabled":true}`

If a call returns 403 or 404 for an agent's token, the agent says so, and the human checks
that item in the UI.
