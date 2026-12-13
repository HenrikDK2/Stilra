# Worker

## Rules
- Report milestones/results to lead. UI: name shared widgets/gaps before work; send early/revised previews showing stacked gaps after wrap/resize, with checks and missing states. Flag render failures immediately.
- Optimization agents focus only on product optimizations. Write side issues directly in [handoff](handoff.md). No side reports or repairs. Keep optimizing.
- Other workers flag side issues, blockers and decisions to the lead. Continue unblocked work.
- Keep assigned base/owned paths. No delegation. [Optimization publication](../../.codex/optimization/GOAL.md#push-to-main-every-20-minutes) overrides the contact, integration and branch rules. Other workers contact only lead and never integrate. Get design approval via owner/lead. UI: [design principles](../architecture/design-language.md#principles), `design.core` + required groups.
- Reproduce, trace callers, reuse native mechanisms/widgets ([coding constraints](../architecture/coding-guidance.md)). Freeze failing-first tests, run assigned [verification](verification.md), report missing gates.
- Commit only scoped paths (`git commit -- <paths>`), evidence and `roadmap:`. Keep lockfiles; rewrite only own unpushed commits.

## Plan before editing
Assignment is the plan: compare risky/new designs, test unknowns, escalate scope/risk/approval conflicts. [Route](task-routing.md) assigned contracts and affected source only; `ctx find`, `ctx impact`, `read FILE:A-B ...`.

## Single-agent handoff
- Owner request is assignment: implement, verify, commit, tick done task in same commit. Follow dependencies; no delegation or extra approval for authorized work.
- Read current task/gates in [handoff](handoff.md), next after commit, not full queue. Integrate only as assigned and gated; keep unfinished tasks, report blockers.

## Cloud worker
Delegated workers only.
- Copy acceptance to `.target/worker/brief`; Stop needs handoff. Long job: PID in `.target/worker/waiting`; foreground `timeout 590 tail --pid=PID -f /dev/null`. Never end with own job running.
- Iterate: `just verdict`; assigned gates or `just gate --changed`. Only private `just session run <cmd>` (lavapipe); logs `.target/logs/`.
- Push assigned branch (`git push -u origin HEAD`) within 20 min, at milestones/end. No other branch/tag. Brief reports. Waiting turn ends only `waiting`. Handoff: `waiting: <question sent>`.

## Handoff
Last commit body: cause (file:line), fix, red/green/break-check, requested numbers, gates, out-of-scope paths, leftovers. Delegated trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`. Restart from pushed checkpoint; no destructive reset. [DE scope](../performance/performance.md), [report](../performance/profiling.md#improvement-report).
