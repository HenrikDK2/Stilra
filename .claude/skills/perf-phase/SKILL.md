---
name: perf-phase
description: Rank compositor costs, optimize each area and verify gains against paired noise.
---

# Performance phase

Every area owner can independently explore real interactions in a private sandbox. Follow the [profiling workflow](../../../docs/performance.md#workflow) from discovery through verification.
Use [performance rules](../../../docs/performance.md), [benchmarks](../../../docs/benchmarks/README.md), Stage 2 in [roadmap](../../../docs/roadmap.md) and [lead workflow](../../../docs/lead.md).

1. Rank game/input latency, missed frames at both sizes, peer losses, then CPU, RAM and wakes. Refresh stale cost rankings. Prioritize VM correctness while listed in Next.
2. Use the owner's agent count or ask up to the number of free pairs. Assign one area and fixed main SHA per `s2-<area>` worktree. Give baseline, earlier trials, entry points, metric and pixel/idle guardrails.
3. Each round, capture `WM_PROFILE` and consult available owner traces. Target measured spans ≥10% of cost. Improve missing attribution or move to the next cost. Research primary sources; test at least three distinct evidence-backed candidates together. For RAM, consider narrower fields, bit packing, sharing and lossless encoding. Verify exact round trips, boundaries, peak/resident memory and access cost.
4. Smoke edited cases. Use `--area` on stage2/gate/round and bench-ab, `--list-areas` for names and `--full` for expanded capture. Follow paired measurements in performance.md. Record CPU/thread setup, source links, span shares, wins and rejected trials with results. Hold unexplained rows for ≥8 isolated pairs. Size never scores; ask above +16 KB growth.
5. Keep reproducible gains with intact guardrails. Continue until candidates across ranked components fall within paired noise, then claim the next unowned area automatically. Record hardware floors and upstream blockers in Next.
6. Merge per lead workflow. Update roadmap once per wave with key numbers and size. Keep agent on queue.
