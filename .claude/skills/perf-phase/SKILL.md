---
name: perf-phase
description: Profile the whole desktop, optimize each area and verify gains against paired noise.
---

# Performance phase

Each owner profiles real interactions independently in a private sandbox per [workflow](../../../docs/coding-guidance.md#workflow).
Use [performance rules](../../../docs/coding-guidance.md#performance), [benchmarks](../../../docs/benchmarks/README.md), Stage 2 in [roadmap](../../../docs/roadmap.md) and [lead workflow](../../../docs/lead.md).

1. Rank game/input latency, missed frames at both sizes, peer losses, then CPU, RAM and wakes. Refresh stale cost rankings. Prioritize VM correctness while listed in Next.
2. Staff the highest-ranked independent workloads that the available quiet benchmark slots can support. Honor owner staffing requests. Cover RAM, CPU, latency, GPU, pacing, startup and wakes through the ranking. Give each active cost one owner, worktree, base, metric and guardrails. Order dependent patches on the same path before collecting paired baselines.
3. Before editing, capture `WM_PROFILE` on the reported interaction and consult owner traces. Record the owned span, denominator, sample coverage, expected removable cost and noise floor. Target attributable spans ≥10% of cost. Separate waiting time from service time and avoid adding overlapping spans. When ownership is unclear, run one focused attribution probe; park the question if it still lacks a measurable target.
4. Research primary sources and choose changes that test the measured mechanism. Preflight both arms with the exact binaries, fixtures, geometry, sample joins and pixel checks before reserving a quiet slot. Smoke the primary metric and highest-risk guard. Isolate a failing mechanism or reject the batch before expanding. For RAM, verify lossless representation, peak and resident memory and access cost.
5. For viable candidates use the paired workflow and all applicable correctness, latency, resource and renderer guards. Use `--area` and `--list-areas` for stage2/gate/round and bench-ab, and `--full` for expanded capture. Isolate unexplained rows for ≥8 pairs. Retain the source links, workload, CPU setup, gains, rejects and hardware limits.
6. Reserve merge order and reuse one matching combined-tip gate. Refresh affected measurements when integration changes the measured path. Close a round after a verified gain, a decisive rejection or an attribution limit. The lead opens another wave only for a named ranked cost with capacity. Honor the owner's stop boundary. Summarize gains, diagnostic findings, tokens, queue/run time and avoidable reruns once per wave.
