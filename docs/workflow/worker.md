# Worker

## Rules
- Report milestones and results to the lead. Before UI work name shared widgets and gaps. Send early and revised previews showing stacked gaps after wrap/resize. Include checks and missing states. Flag render failures immediately.
- Report side issues briefly to the lead and continue the original task. Leave investigation and fixes to the lead to assign. If blocked, flag the blocker and continue any unblocked work.
- Keep assigned base/owned paths. Except for owner-authorized optimization pairs, delegated workers contact only the lead and do not integrate or delegate. Get design approval via owner/lead. UI: [design principles](../architecture/design-language.md#principles), `design.core` + required groups.
- Reproduce, trace callers, reuse native mechanisms/widgets ([coding constraints](../architecture/coding-guidance.md)). Freeze failing-first tests, run assigned [verification](verification.md), report missing gates.
- Commit only scoped paths (`git commit -- <paths>`), evidence and `roadmap:`. Keep lockfiles; rewrite only own unpushed commits.
- [Task routing](task-routing.md): assigned contracts and affected source only. Cloud rules: delegated workers only.

## Continuous optimization pairs
- The WM and idle desktop peers coordinate directly, cross-review and serialize authorized pushes. This applies to manual starts and scheduled restarts.
- Both signal readiness. The WM peer records the verified result and consecutive rounds without a gain once. Immediately start the next round together and confirm both targets before returning. Resume a stopped peer. The timer only recovers interrupted work.
- After two consecutive rounds without a verified gain, stop and delete the schedule or disable it if deletion is unavailable. Leave a checkpoint for a blocker. Never start overlapping rounds.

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
Last commit body: cause (file:line), fix, red/green/break-check, requested numbers, gates, out-of-scope paths, leftovers. Delegated trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`. Restart from pushed checkpoint; no destructive reset. [DE scope](../performance/performance.md), [report](../performance/profiling.md#improvement-report).
