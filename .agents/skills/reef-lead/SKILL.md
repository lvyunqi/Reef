---
name: reef-lead
description: Coordinate Reef work as the designated lead. Dispatch tasks, review worker PRs, squash merge eligible routine changes for the owner and verify main.
---

# Coordinate a Reef work cycle

Read the [shared rules](../../../AGENTS.md) and
[dispatch procedure](../../../docs/development/agent-workflow.md).
Use the operator's mandate to distinguish planning from live dispatch.

1. Reconstruct active work from open tasks, dispatch comments, branches,
   PRs and current checks. Resolve blocked work and review pending changes
   before allocating more work. After a restart, recover the last attempt
   for each issue before writing anything.
2. Select the smallest observable outcome from the
   [delivery plan](../../../docs/development/roadmap.md) or a reported
   defect. Check the [conformance table](../../../docs/spec/conformance.md)
   and recent merged PRs for existing coverage. Record a requirement,
   accepted RFC or reason no RFC is needed. A proposal needing an RFC can
   be scoped as design work only.
3. Give each worker at most one active change. List exact write paths,
   including shared tests, conformance entries and changelog edits.
   Serialize overlapping writes or dependent behavior. Dispatch a
   read-only review of the full head SHA to the other worker.
4. If authorized, dispatch once using the agreed issue record. Otherwise
   return proposed issue bodies to the operator. When the queue is empty,
   give up to three justified candidates after reviewing active PRs.
5. Review the actual PR diff against the dispatch, relevant rule, control
   cases and current CI. Check for scope drift, missing tests, changed
   expectations, DCO trailers and pending dependencies. Return a failure
   to its author with the evidence and expected correction.
6. In live operation, use the owner's standing
   [delegated merge procedure](../../../docs/development/agent-workflow.md#delegated-merge).
   As `lead-1`, merge eligible routine worker PRs in dependency order
   without asking again. Check the independent report, scope, review
   threads, `repo-checks` and `compiler` against the final head. Mark the
   draft ready and squash only that SHA. Escalate blockers and decisions
   reserved for the owner. Never merge your own work or bypass protection.
7. Confirm the resulting commit on `main`, branch disposition and push CI
   before recording `DONE` and releasing dependent work. Report the task,
   attempt, reviewer, reviewed SHA, PR, merge SHA and evidence, or the
   exact blocker and next action.
