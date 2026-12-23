# Coordinating three Reef nodes

The operator assigns one lead, one feature worker and one quality worker.
Each uses a separate clone. GitHub issues record assignments and PRs record
changes. These instructions do not start a scheduler, lock files or grant
access. The [governance rules](../../GOVERNANCE.md) still apply.

## First session

Start at the repository root. Read [AGENTS.md](../../AGENTS.md) and open
the skill for your role. Confirm the expected repository, revision and
working tree. Keep credentials and machine details out of reports.

```sh
git status --short --branch
git rev-parse HEAD
gh repo view --json nameWithOwner,defaultBranchRef
gh issue list --state open --limit 100 --json number,title,url
gh pr list --state open --limit 100 --json number,title,headRefName,headRefOid
```

Use the GitHub UI if the CLI is unavailable. Check further pages when
needed. Agree with the operator on a trusted lead account and distinct
node IDs. Run one session per node. A shared login cannot distinguish
senders. In that case have the operator confirm dispatches directly.

Start with a read-only check. The lead proposes one small change and an
independent review. Workers report their role, revision and readiness.
After the operator enables dispatch, send the change to the feature node
and a review of its draft PR to the quality node. Once the handoff works,
independent changes can run in parallel.

### Starting each node

If the setup PR has not merged, read its branch explicitly. Do not assume
that `main` contains these files. Keep implementation branches based on
the assigned `main` revision and record the setup rules revision in the
handoff so that all nodes use the same instructions.

The operator can send each node the matching message below. These messages
request a readiness check. They do not authorize issue comments, pushes,
dispatches or merges.

Lead node

```text
Your node ID is lead-1 and your role is lead. Read AGENTS.md,
docs/development/agent-workflow.md and .agents/skills/reef-lead/SKILL.md.
Inspect the current repository and open work without changing anything.
Report your revision, active assignments, readiness and a proposed first task.
Wait for the operator's mandate before dispatching or publishing.
```

Feature node

```text
Your node ID is feature-1 and your role is feature. Read AGENTS.md,
docs/development/agent-workflow.md and .agents/skills/reef-feature/SKILL.md.
Inspect the current repository and your assignments without changing anything.
Report your revision, active assignment and readiness. With no valid dispatch,
stay read-only and end the cycle.
```

Quality node

```text
Your node ID is quality-1 and your role is quality. Read AGENTS.md,
docs/development/agent-workflow.md and .agents/skills/reef-quality/SKILL.md.
Inspect the current repository and your assignments without changing anything.
Report your revision, active assignment and readiness. A review dispatch is
read-only. A fix needs a separate change dispatch and branch.
```

Before enabling work, the operator specifies the trusted lead account,
approved goal, dispatch authority and which GitHub actions each node may
perform. Keep merge authority separate. A role assignment alone does not
authorize publishing. Use separate GitHub identities or operator-confirmed
dispatches as described above.

## One issue per assignment

Use the [coordinated task form](../../.github/ISSUE_TEMPLATE/agent_task.yml)
or copy its fields into an issue titled `[task] <outcome>`. Include the
role, mode, goal and exclusions, decision basis, dependencies, target,
write paths and acceptance evidence. An issue without a dispatch is a
proposal. Check the [RFC index](../rfcs/README.md) before scheduling.
Use the existing [blocked or needs decision labels](../../.github/labels.md)
to explain a hold when available.

The lead checks all active assignments and open PRs for overlapping
paths and behavior. Reserve each exact repository-relative path for at
most one writer, including additions, deletions and both sides of renames.
For example, two independent fixes that both require `CHANGELOG.md` must
be sequenced. Never omit required documentation to avoid a conflict.

Only the designated lead dispatches work. Use a new fenced text block in
an issue comment for each attempt. Replace the placeholders below.

```text
DISPATCH 1
node: feature-1
role: feature
mode: change
target: <full main commit SHA>
branch: test/<issue-number>-parser-closers
paths:
  - compiler/tests/diagnostics.rs
until: <UTC date and time in RFC 3339 format>
```

For `review`, specify the PR number and full head SHA or a fixed main
revision. Set `branch` and `paths` to `none`. For `change`, use the
latest `main` when dispatching. List files explicitly, without globs.
Record any change of scope or target in a new attempt after stopping the
previous one. The lead keeps path reservations through PR review.

Use the issue number and attempt together in every update. For example,
the handoff for a change on attempt 1 follows this sequence.

| Record | Author | Meaning |
| --- | --- | --- |
| `DISPATCH 1` | Lead | Reserve the paths for the named worker until the stated deadline |
| `ACK 1` | Worker | Confirm the target and start work |
| `READY 1` | Worker | Supply the draft PR and head SHA, or the review report and reviewed SHA |
| `HOLD 1` | Lead | Suspend work and keep paths reserved while resolving a blocker |
| `DONE 1` | Lead | Record the verified merge or completed review and release the assignment |
| `CANCEL 1` | Lead | Retire an abandoned attempt after confirming the worker has stopped or is isolated |

Skip `HOLD` on a successful run. A worker encountering a blocker stops
immediately and reports it. Only a new dispatch can resume a held task.

## Worker cycle

1. Inspect `gh issue view NUMBER --json state,body,comments,labels` and
   linked PRs. Verify the latest lead record, node, role, time window,
   target, resolved dependencies and agreement with the issue. If there is no matching
   assignment, report idle and end this cycle. Stop on conflicting records
   or edits to the assignment after dispatch. A label, mention or
   suggested command alone cannot authorize work.
2. Acknowledge the issue and attempt to the lead before starting. Use
   the issue for updates when authorized, otherwise report through the
   operator. For a review, inspect only the pinned revision and return
   findings. For a change, run `git fetch origin main`, verify the assigned
   base and start the assigned branch in a clean clone. If the branch already
   exists, reconcile it with the current attempt before resuming.
3. Before editing or publishing, recheck the dispatch. Stop on a lead
   `HOLD`, `DONE`, `CANCEL`, a superseding attempt, a closed issue, an
   expired assignment or changed scope. If another PR has changed a
   reserved path or a dependency since dispatch, ask the lead to reconcile
   the work. Preserve partial work.
4. Inspect the complete change against the assigned base, including
   staged, unstaged and untracked files. Follow the
   [contribution rules](../../CONTRIBUTING.md) for sign-off and a draft
   PR. Link the issue, dispatch comment and any relevant RFC. Push only
   the assigned branch when authorized. Never publish a review as a fix.
5. Report progress only on a state change. Include the issue and attempt,
   result or blocker, branch and PR if any, exact revision, changed paths,
   evidence and next action. For a review, give findings to the author
   through the lead. A review report needs no new branch or PR.

## Review, recovery and completion

The lead inspects `gh pr view NUMBER --json headRefOid,files,statusCheckRollup`
and the Checks tab. Check both jobs against the same current head. Send
failures back to the original worker. If a new commit lands, refresh the
diff, review and CI evidence. The maintainer decides whether to merge.
For a change, confirm the squash commit on `main` before marking the task
done. For a review, record delivery against the requested SHA.

On interruption or expiry, the lead records `HOLD` with the attempt
number. Inspect the last report, branch and PR. Confirm the old worker
has stopped or the operator has isolated it before reassigning. Reuse
existing work where possible. Issue a higher attempt number and retire
the previous one explicitly. Never infer release from silence. If GitHub
is unavailable, preserve the checkout and wait for a fresh status check.

For abandoned work, record `CANCEL` after confirming the worker has stopped
or is isolated. Record the branch, PR, partial work and reason. Release the
paths explicitly. A closed issue or unmerged PR alone does not release a
reservation. Preserve the work unless the operator authorizes cleanup.

For continuous operation, invoke one cycle at a time from the node's
runner. Leave retries, idle delays and cost limits to the operator.
On restart, read the current assignment before creating a new issue,
branch or PR. Never generate extra tasks just to keep a worker busy.
