# Optimize resource use

Use this guide for performance work; agents select `--area performance`. [Profiling](profiling.md) owns collection commands and evidence limits.

Pursue efficiency while preserving correctness and responsiveness. Normal consumption and necessary functionality do not justify inefficient implementations. Existing architecture can be reconsidered using evidence. Consume resources for measurable benefit, not availability.

## Resource priorities

| Resource | Objective |
| --- | --- |
| CPU | Avoid unnecessary computation and wakeups. |
| GPU | Avoid unnecessary rendering and processing. |
| VRAM | Reduce unnecessary residency. |
| RAM | Avoid duplication and unbounded retention. |
| Latency | Preserve desktop responsiveness. |
| Power | Reduce idle and background activity. |
| Transfers | Avoid unnecessary copies and synchronization. |
| Caching | Justify retention with measured benefits. |

Evaluate tradeoffs together: less VRAM may increase CPU, power or workspace-switch latency. Do not accept a single improved metric without checking affected costs.

## Investigation cycle

1. Establish reproducible baselines with matching revisions, workload, hardware, driver, renderer, output, scale, instrumentation and final scene. Record noise and missing evidence; retrieve available captures before asking for more.
2. Trace costs to owners. Separate compositor, clients, shared buffers, physical residency, GTT, render targets and caches where evidence permits. Conventional behavior is a constraint to investigate, not a stopping condition.
3. Rank opportunities by impact, confidence, risk and dependencies; assign independent workstreams. For GPU work, examine residency, texture lifecycle, scheduling, damage/occlusion, color, effects, transfers/synchronization and measurement coverage. These are investigation candidates, not assumed ownership boundaries.
4. Implement verified opportunities, then compare equivalent measurements and check correctness, latency and resource regressions.
5. Reassess remaining costs and missed opportunities. Repeat while worthwhile work remains within authorized scope.

## Acceptance

One fix does not complete a broad optimization request. Cover the investigated scope and classify remaining costs as unavoidable with evidence, external, an accepted tradeoff or a documented future opportunity. Keep uninvestigated costs and blocked measurements explicit; they are not proven unavoidable. Record benefit, uncertainty, regression coverage and reasons for stopping. Never present software-renderer or fixture results as physical GPU improvements.
