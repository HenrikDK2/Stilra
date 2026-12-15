# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) for collection and evidence limits. Challenge conventional implementations and architecture with evidence. Preserve correctness and responsiveness.

## Desktop scope

Desktop (DE) optimization covers `wm`, `panel`, `launcher`, `notifications`, `on-screen-display`, `lock-screen`, `greeter`, `polkit-auth`, `screenshot` and the libraries they use. Tools (`file-manager`, `image-viewer`, `task-manager`) are excluded unless requested.

## Resource priorities

Reduce CPU computation and wakeups, GPU rendering, VRAM residency, RAM duplication and retention, idle power, copies and synchronization where unnecessary. Justify caches with measured benefits. Check tradeoffs together, including workspace-switch latency.

## Investigation cycle

1. Retrieve existing captures first. Record revisions and noise. Match workload, hardware, driver, renderer, output, scale, instrumentation and final scene.
2. Trace costs to owners. Distinguish compositor, clients, shared buffers, physical residency, GTT, render targets and caches where evidence permits.
3. Rank opportunities by impact, confidence, risk and dependencies. Assign independent investigations. Examine GPU residency, texture lifecycle, scheduling, damage, occlusion, color, effects, transfers, synchronization and measurement coverage.
4. Implement verified improvements. Compare equivalent measurements and check correctness, latency and resource regressions.
5. After each implementation, collect investigator feedback on missed costs and profiler gaps. Improve measurements, rotate independent reviewers and launch the next investigation within scope.

## Acceptance

Cover the requested scope. Record benefits, uncertainty, regression coverage and reasons for stopping. Classify remaining costs as unavoidable with evidence, external, accepted tradeoffs or documented future opportunities. Identify uninvestigated costs and blocked measurements. Never claim physical GPU gains from software rendering or fixtures.

## Continuous optimization

Keep explicit continuous requests active across status reports, checkpoints, completed cycles, worker submissions and passing tests. Partial or blocked audits cannot establish convergence. Continue independent work.

Convergence requires two consecutive complete independent audits of the same unchanged integrated target with no actionable findings. Reset the count on any actionable finding or target change. Convergence alone never ends an indefinite request. Seek meaningful new evidence without repeating checks for appearances.

Respect stop requests, scope and platform limits. If an external blocker prevents all useful work, report what would unblock it. Across pauses preserve the target, scope, evidence, audit count, unresolved issues and next steps.
