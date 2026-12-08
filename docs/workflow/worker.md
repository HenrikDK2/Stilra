# Worker

- Work privately at assigned base/ownership; coordinate only via lead. No merge, delegation or direct owner contact. Obtain design approval via lead.
- Follow [plan](agent-assignment.md#plan-before-editing), assigned contracts/gates and [routing](task-routing.md). Reproduce defects; inspect callers (`just review`); reuse native mechanisms/themed widgets. Follow [coding constraints](../architecture/coding-guidance.md), including 300-code-line limit and shrink-only exemptions.
- Follow [verification](verification.md); freeze required regression checkpoints before product edits. Report failed/unverified gates.
- Commit scoped paths (`git commit -- <paths>`); preserve lockfiles. Rebase at handoff/upstream conflict; rewrite only own unmerged commits.
- After local gates use `just handoff-ready` or review-only `just handoff-review <evidence-file>`; hold for acceptance/approval. [Compact handoff](agent-assignment.md#handoff-and-reset).
- At start write the brief's required outcomes and evidence as a checklist to `.target/worker/brief`. The Stop hook (`scripts/hooks/worker-stop-guard.py`) keeps you working until `.target/worker/handoff` reads `done <pushed HEAD sha>` with a clean tree and every checklist item `- [x]` (or `- [~] <reason>`), or `blocked: <external blocker, decision needed>`. A finished subset is not a handoff: continue to the next unchecked item.
