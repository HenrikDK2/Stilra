# Assignment and handoff

## Plan before editing
Assignment is the plan; small fixes need only a few lines. Inspect existing mechanisms, ownership, callers and failure paths. Risky/new designs: compare alternatives, test consequential unknowns and phase by observable acceptance. Escalate unresolved scope/risk/approval conflicts. Lead validates before edits/dispatch; execute through verification. Launcher selects cheapest capable model; honor owner model requests.

## Assignment format
Task-specific facts only; existing tooling is authoritative.

```yaml
goal: <observable result>
base: <assigned SHA>
owned: [<paths>]
contracts: [<IDs or canonical section links>]
acceptance: [<observable assertions, relevant failure cases>]
gates: [<exact commands>]
```

Add `plan`, `reuse`, `unknowns`, `constraints` only for necessary decisions, evidence, unique constraints/approvals. Supply all protected automation fields separately; never relax its schema. No shared policy or lead transcript copies. Worker verifies base/ownership; escalate missing authority/contradictions.

## Handoff and reset
Retain SHA, base, goal/owned paths, remaining work, queued requests, gate outcomes/conditions, evidence paths, approvals, blockers in existing assignment workflow. IDs/hashes are lookup hints, not context; reload needed text after context loss. Checkpoint cohesive scoped commits; restart confused/exhausted sessions from verified checkpoints, preserving work/evidence (no destructive reset). Use role handoff commands, no parallel state store. Include one evidenced actionable lesson; route durable rule corrections through [session review](lead-operations.md#session-review-and-cleanup), not autonomous edits.
