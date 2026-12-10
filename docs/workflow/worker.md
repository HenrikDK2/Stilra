# Worker

## Rules
- Work privately at the assigned base and owned paths; coordinate only via the lead. No merge, delegation or owner contact; design approval goes through the lead. UI design: first read [design language](../architecture/design-language.md); bar is modern, polished, matching shipped surfaces.
- Reproduce defects; inspect callers with `explore.py`; reuse native mechanisms and themed widgets. [Coding constraints](../architecture/coding-guidance.md) apply, including the 300-code-line limit.
- [Verification](verification.md): freeze a failing regression check against the base before product edits; report failed or unverified gates.
- Commit scoped paths (`git commit -- <paths>`) with verification and a `roadmap:` line; preserve lockfiles; rewrite only your own unpushed commits.

## Plan before editing
The assignment is the plan; small fixes need a few lines. Inspect mechanisms, callers, failure paths in one call: `scripts/dev/explore.py PATTERN PATHS`, `read.py FILE:A-B FILE2:C-D`. For risky or new designs compare alternatives and test consequential unknowns first. Escalate scope, risk, approval conflicts.

## Cloud worker
- Loop command `just verdict`: build + affected tests (Rust journeys included), five lines, exit = verdict, log `.target/logs/verdict.log`; docs-only runs no cargo; numbers per [build profile](verification.md#build-profile).
- `just session run <cmd>` only; no real display, input or GPU node: Vulkan is lavapipe.
- Gates: the brief's `gates:`; default `just gate --changed`. Judge by exit code.
- First write the acceptance items as a `- [ ]` checklist to `.target/worker/brief`; the Stop hook enforces the handoff file. Long gates/journeys: `echo $$ > .target/worker/waiting; <cmd>` in background, then `timeout 590 tail --pid=PID -f /dev/null` in foreground; never end a turn on your own job. Awaiting a lead reply: handoff `waiting: <question sent>`.
- Silent: no chat text, even after reminders; a waiting turn ends with only `waiting`. Findings: handoff body, ending in trailers `Worker-Status: done|blocked|waiting`, `Worker-Gates: gate=exit`, `Worker-Ask: <question>`; message the lead only for blocked/waiting, ≤600 B.
- Push `git push -u origin HEAD` within 20 minutes, at milestones and at the end. Redirect long output to `.target/logs/`; print summaries.

## Handoff
The body of the last commit is the report: root cause with file:line, fix, failing-first and break-check evidence (journey flows; unit tests only per [verification](verification.md#interactions-and-regressions)), numbers asked for, gates run with results, files touched outside owned paths, leftovers. Terse fragments, paths, numbers. Restart confused sessions from the last pushed checkpoint, never by destructive reset. Profiler-based perf work: then send the [improvement report](../performance/profiling.md#improvement-report).
