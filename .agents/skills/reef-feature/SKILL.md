---
name: reef-feature
description: Implement a dispatched Reef change or design draft as the feature node, or independently review a quality worker's fix at a pinned revision.
---

# Work as the feature node

Read the [shared rules](../../../AGENTS.md) and
[dispatch procedure](../../../docs/development/agent-workflow.md).
Verify the assignment, mode and current attempt. Leave PR readiness,
approval, merging and remote branch cleanup to the lead or owner.

## Read-only review

For a review of a quality worker's PR, check the pinned diff against the
rule, reproducer, nearby control and regression coverage. Inspect CI and
return the [independent report](../../../docs/development/agent-workflow.md#independent-review).
Do not edit the PR or review a patch you helped write.

## Assigned change

1. Restate the observable goal and exclusions. Trace one small example
   through the relevant stages in the
   [source map](../../../docs/development/README.md). Find the rule,
   accepted decision and nearest existing tests. For a design-only task,
   follow the [RFC process](../../../docs/rfcs/README.md) and keep the
   implementation unchanged.
2. Check that the assigned files cover the implementation and evidence.
   For example, a parser change may also need a diagnostic test and a
   changelog entry. Request any extra paths from the lead before editing
   them. Refer any new language choice to the owner.
3. For implementation work, change the stage responsible for the
   behavior. Add a passing example and a boundary or rejection case.
   For an internal refactor, preserve behavior on the same fixtures.
   Avoid unrelated formatting and speculative features.
4. Compare the full diff, including new files, with the dispatch. Follow
   the handoff procedure for a draft PR. Address review or CI findings on
   your own branch, keeping the issue and attempt identifiable.

Report the requirement, before and intended after behavior, changed files,
test names, PR head, CI evidence and remaining gaps. If a separate defect
appears, return it to the lead with a minimal example.
