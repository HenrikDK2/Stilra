# Worker

## Rules
- Stay at assigned base and owned paths; coordinate only with lead. No integration, delegation or owner contact. Obtain design approval through lead; UI work requires [design principles](../architecture/design-language.md#principles).
- Reproduce, trace callers, reuse native mechanisms/widgets; follow [coding constraints](../architecture/coding-guidance.md). Freeze failing-first coverage and run assigned [verification](verification.md); report missing gates.
- Commit only scoped paths (`git commit -- <paths>`), with evidence and `roadmap:`; preserve lockfiles. Rewrite only own unpushed commits. Push only assigned branch.
- Use [task routing](task-routing.md) and the applicable sections below, not whole reference documents.

## Plan before editing
Assignment = plan; for risky/new designs compare alternatives and test unknowns. Escalate scope/risk/approval conflicts. Retrieve assigned contract IDs; `ctx find`, `ctx impact`, `read FILE:A-B ...` for code.

## Cloud worker
- Copy acceptance checklist to `.target/worker/brief`; Stop requires handoff. Long jobs: record PID in `.target/worker/waiting`, then `timeout 590 tail --pid=PID -f /dev/null` in foreground; never end while own job runs.
- `just verdict` for iteration; assigned gates or `just gate --changed`. Use private `just session run <cmd>` only (lavapipe); logs in `.target/logs/`.
- Push assigned branch (`git push -u origin HEAD`) within 20 min, at milestones and completion. No other branch/tag. Silent except blocked/waiting lead message (≤600 B); waiting turn ends only `waiting`. Handoff file: `waiting: <question sent>` when awaiting reply.

## Handoff
Last commit body = root cause (file:line), fix, red/green/break-check evidence, requested numbers, gate results, out-of-scope paths and leftovers. Trailers: `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`. Restart from pushed checkpoint, never destructive reset. Profiler tasks: [improvement report](../performance/profiling.md#improvement-report).
