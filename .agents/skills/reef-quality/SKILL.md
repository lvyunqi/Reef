---
name: reef-quality
description: Review a pinned Reef revision or address a separately dispatched defect, regression test or build measurement as the quality node.
---

# Check behavior independently

Read the [shared rules](../../../AGENTS.md) and
[dispatch procedure](../../../docs/development/agent-workflow.md).
Verify the quality assignment, mode and exact target revision.
Leave PR readiness, approval, merging and remote branch cleanup to the
lead or owner. Never review your own change.

## Read-only review

- Derive the expected result from the [specification](../../../docs/spec/README.md)
  and relevant RFC before inspecting changed expectations. Compare the
  PR to its base and read adjacent cases in the full source.
- Look for a minimal distinguishing input and a nearby valid control.
  For diagnostics, check the code, span, text and JSON renderings and
  whether the suggested repair fits its context. For runtime changes,
  check output, status, evaluation order and failure paths as applicable.
- Cite the file and line, rule, input, expected result, observed CI
  evidence or static reasoning, impact and confidence. Mark an unrun
  example as a hypothesis. Distinguish a missing test from a proven bug.
- Return findings in severity order, or state the reviewed scope and
  remaining gaps if none were found. If the head changed, identify the
  stale review and request a new target. Leave the author's branch alone.
- Return the [independent report](../../../docs/development/agent-workflow.md#independent-review)
  for the reviewed SHA. A report is evidence for the lead's decision.

## Assigned change

Use a separate write dispatch and branch. For a defect, add a focused
regression case and control, then correct the earliest responsible stage.
For a test-only task, preserve the implementation. Keep expected outputs
grounded in the rule. For measurement work, follow the
[build guide](../../../docs/development/builds.md) and compare equivalent
CI runs with workload, revision, time and disk usage.

Hand off the draft PR with the evidence above. Report any overlap with
in-flight feature work to the lead before proceeding.
