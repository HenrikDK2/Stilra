# Worker

## Rules
- Stay at assigned base/owned paths. Delegated workers contact only lead; no integration or delegation. Obtain design approval via owner/lead; UI: [design principles](../architecture/design-language.md#principles): `design.core` + required groups.
- Reproduce, trace callers, reuse native mechanisms/widgets; [coding constraints](../architecture/coding-guidance.md). Freeze failing-first tests, run assigned [verification](verification.md); report missing gates.
- Commit scoped paths (`git commit -- <paths>`), evidence and `roadmap:`; preserve lockfiles. Rewrite only own unpushed commits; push as assigned.
- [Task routing](task-routing.md): assigned contracts and affected source only. Cloud rules apply only to delegated workers.

## Plan before editing
Assignment = plan. Compare risky/new designs and test unknowns; escalate scope/risk/approval conflicts. Load contracts; `ctx find`, `ctx impact`, `read FILE:A-B ...`.

## Single-agent handoff
- Owner request = assignment: implement, verify, commit, tick finished task in same commit; continue by dependency. No delegation or extra confirmation for authorized work.
- Read current task/gates from [handoff](handoff.md), next after commit, never whole queue. Integrate only as assigned and gated; preserve unfinished items, report blockers.

## Cloud worker
- Copy acceptance to `.target/worker/brief`; Stop needs handoff. Long job: PID in `.target/worker/waiting`, foreground `timeout 590 tail --pid=PID -f /dev/null`; never end with own job running.
- Iterate `just verdict`; assigned gates or `just gate --changed`. Private `just session run <cmd>` only (lavapipe); logs `.target/logs/`.
- Push assigned branch (`git push -u origin HEAD`) within 20 min, at milestones/end; no other branch/tag. Silent except blocked/waiting lead message (≤600 B). Waiting turn ends only `waiting`; handoff: `waiting: <question sent>`.

## Handoff
Last commit body: cause (file:line), fix, red/green/break-check, requested numbers, gates, out-of-scope paths, leftovers. Delegated trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`. Restart from pushed checkpoint; no destructive reset. Profiler: [improvement report](../performance/profiling.md#improvement-report).
