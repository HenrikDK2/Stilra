# Worker

## Rules
- Stay on assigned base/owned paths. Delegated workers contact lead only; no delegation/integration. Get design approval via owner/lead. UI: [principles](../architecture/design-language.md#principles), `design.core` + required groups.
- Reproduce, trace callers, reuse native APIs/widgets ([coding](../architecture/coding-guidance.md)). Freeze failing-first tests; run assigned [gates](verification.md), report missing gates.
- Scoped `git commit -- <paths>`, evidence and `roadmap:`. Keep lockfiles; rewrite only own unpushed commits.
- [Routing](task-routing.md): assigned contracts + affected code.

## Plan before editing
Assignment = plan. Compare risky/new designs, test unknowns, escalate scope/risk/approval conflicts.

## Single-agent handoff
Implement, verify, commit owner assignment; tick done task in same commit. Follow [handoff](handoff.md) dependencies/gates; next task after commit, not full queue. No delegation/extra approval for authorized work. Integrate only as assigned and gated; leave unfinished tasks, report blockers.

## Cloud worker
Delegated only:
- Copy acceptance to `.target/worker/brief`; Stop needs handoff. Long job: PID in `.target/worker/waiting`, foreground `timeout 590 tail --pid=PID -f /dev/null`. Never end with own job running.
- `just verdict`; assigned gates or `just gate --changed`. Private `just session run <cmd>` (lavapipe); logs `.target/logs/`.
- `git push -u origin HEAD` within 20 min, milestones/end; assigned branch only, no tags. Message lead only blocked/waiting, target ≤600 B with evidence/decisions. Waiting turn ends only `waiting`; handoff `waiting: <question sent>`.
- Trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`.

## Handoff
Last commit body: cause (file:line), fix, red/green/break-check, requested numbers, gates, out-of-scope paths, leftovers. Restart pushed checkpoint; no destructive reset. [Profiler report](../performance/profiling.md#improvement-report).
