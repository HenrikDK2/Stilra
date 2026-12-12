# Worker

## Rules
- Report milestones and results directly to the lead. For UI work, send the first rendered preview as soon as ready and updated visuals after revisions. Include checks and missing states. If rendering fails, report why immediately.
- Report side issues briefly to the lead and continue the original task. Leave investigation and fixes to the lead to assign. If blocked, flag the blocker and continue any unblocked work.
- Keep assigned base/owned paths. Delegated workers contact only lead; no integration or delegation. Get design approval via owner/lead. UI: [design principles](../architecture/design-language.md#principles), `design.core` + required groups.
- Reproduce, trace callers, reuse native mechanisms/widgets ([coding constraints](../architecture/coding-guidance.md)). Freeze failing-first tests, run assigned [verification](verification.md), report missing gates.
- Commit only scoped paths (`git commit -- <paths>`), evidence and `roadmap:`. Keep lockfiles; rewrite only own unpushed commits.
- [Task routing](task-routing.md): assigned contracts and affected source only. Cloud rules: delegated workers only.

## Plan before editing
Assignment is the plan. Compare risky/new designs, test unknowns, escalate scope/risk/approval conflicts. Load contracts; `ctx find`, `ctx impact`, `read FILE:A-B ...`.

## Single-agent handoff
- Owner request is assignment: implement, verify, commit, tick done task in same commit. Follow dependencies; no delegation or extra approval for authorized work.
- Read current task/gates in [handoff](handoff.md); next after commit, not full queue. Integrate only as assigned and gated; keep unfinished tasks, report blockers.

## Cloud worker
- Copy acceptance to `.target/worker/brief`; Stop needs handoff. Long job: PID in `.target/worker/waiting`; run `timeout 590 tail --pid=PID -f /dev/null` in foreground. Never end with own job running.
- Iterate with `just verdict`; assigned gates or `just gate --changed`. Only private `just session run <cmd>` (lavapipe); logs `.target/logs/`.
- Push assigned branch (`git push -u origin HEAD`) within 20 min, at milestones/end. No other branch/tag. Keep reports brief. Escalate blockers and pending decisions. Waiting turn ends only `waiting`. Handoff: `waiting: <question sent>`.

## Handoff
For optimization assignments, follow the [desktop performance scope](../performance/performance.md) before choosing a target.

Last commit body: cause (file:line), fix, red/green/break-check, requested numbers, gates, out-of-scope paths, leftovers. Delegated trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`. Restart from pushed checkpoint; no destructive reset. Profiler: [improvement report](../performance/profiling.md#improvement-report).
