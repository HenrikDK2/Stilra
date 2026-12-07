---
name: perf-phase
description: Profile the whole desktop, optimize each area and verify gains against paired noise.
---

# Performance phase

Each owner profiles real interactions independently in a private sandbox per [workflow](../../../docs/coding-guidance.md#workflow).
Use [performance rules](../../../docs/coding-guidance.md#performance), [benchmarks](../../../docs/benchmarks/README.md), Stage 2 in [roadmap](../../../docs/roadmap.md) and [lead workflow](../../../docs/lead.md).

1. Rank game/input latency, missed frames at both sizes, peer losses, then CPU, RAM and wakes. Refresh stale cost rankings. Prioritize VM correctness while listed in Next.
2. Staff each area with two agents unless the owner specifies otherwise: RAM/retention, active CPU, end-to-end latency, GPU, frame pacing, startup/I/O and idle wakes/power. Give each agent its own worktree, base SHA, metric, guardrails and partner contact. Cover apps, services, libraries and compositor. Stagger conflicting timed runs.
   Before each round or change of focus, partners exchange their proposed workload, component and target functions directly. Agree on distinct targets and check claims across pairs. If targets converge, one agent keeps the function and the other takes the next unclaimed cost.
3. Each round, capture `WM_PROFILE` and consult available owner traces. Target measured spans ≥10% of cost. Improve missing attribution or move to the next cost. Research primary sources; test at least three distinct evidence-backed candidates together. For RAM, consider narrower fields, bit packing, sharing and lossless encoding. Verify exact round trips, boundaries, peak/resident memory and access cost.
4. Smoke edited cases. Use `--area` on stage2/gate/round and bench-ab, `--list-areas` for names and `--full` for expanded capture. Record CPU/thread setup, sources, span shares, wins and rejects. Isolate unexplained rows for ≥8 pairs per the measurement rules.
5. Keep reproducible gains with intact guardrails. Continue until candidates across ranked components fall within paired noise, then claim the next unowned area automatically. Record hardware floors and upstream blockers in Next.
6. Hand off each verified gain that round. Lead merges it immediately, runs the combined gate and sends the verified local main SHA to every active performance agent. Each finishes its in-flight pair, rebases onto that SHA or newer local main and refreshes affected baselines before measuring again. Reconfirm queued gains if the measured path changed. Summarize measurements in the roadmap once per wave.
