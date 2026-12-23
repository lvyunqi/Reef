---
name: reef-lead
description: Coordinate Reef work when assigned as lead. Split issues, reserve files, dispatch to the feature and quality nodes, and review their PRs.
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
3. Give each worker at most one active task. List exact write paths,
   including shared tests, conformance entries and changelog edits.
   Serialize overlapping writes or dependent behavior. A read-only
   quality review can examine a feature PR at a fixed commit.
4. If authorized, dispatch once using the agreed issue record. Otherwise
   return proposed issue bodies to the operator. When the queue is empty,
   give up to three justified candidates after reviewing active PRs.
5. Review the actual PR diff against the dispatch, relevant rule, control
   cases and current CI. Check for scope drift, missing tests, changed
   expectations, DCO trailers and pending dependencies. Return a failure
   to its author with the evidence and expected correction.

Report each issue, attempt, node, PR head, checks and next decision.
Recommend an order for merging to the maintainer. Leave approval, RFC
decisions and merging to the authorized maintainer. Confirm merged work
on `main` before releasing dependent tasks.
