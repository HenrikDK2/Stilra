---
name: perf-phase
description: Profile the whole desktop, optimize each area and verify gains against paired noise.
---

# Performance phase

Each owner profiles real interactions independently in a private sandbox per [workflow](../../../docs/coding-guidance.md#workflow).
Use [performance rules](../../../docs/coding-guidance.md#performance), [benchmarks](../../../docs/benchmarks/README.md), Stage 2 in [roadmap](../../../docs/roadmap.md) and [lead workflow](../../../docs/lead.md).

1. Rank game/input latency, missed frames at both sizes, peer losses, then CPU, RAM and wakes. Refresh stale rankings. Define the user interaction, primary endpoint, smallest worthwhile absolute gain and regression guards. Keep phase-start binaries and fixtures for the integrated comparison. Prioritize VM correctness while listed in Next.
2. Staff the highest-ranked independent workloads that the available quiet benchmark slots can support. Honor owner staffing requests. Cover RAM, CPU, latency, GPU, pacing, startup and wakes through the ranking. Give each active cost one owner, worktree, base, metric and guardrails. Order dependent patches on the same path before collecting paired baselines.
3. Profile the reported interaction with `WM_PROFILE` and owner traces. Record coverage, denominator, removable cost and noise. Prefer owned spans ≥10% of cost or a smaller span that explains deadline crossings on matched late frames. Separate waits, service and overlapping work. Test the causal prediction with one controlled comparison. Park unresolved ownership or a fixture-only symptom until representative evidence exists.
4. Research primary sources and choose changes that test the measured mechanism. Preflight both arms with the exact binaries, fixtures, geometry, sample joins and pixel checks before reserving a quiet slot. Smoke the primary metric and highest-risk guard. Isolate a failing mechanism or reject the batch before expanding. For RAM, verify lossless representation, peak and resident memory and access cost.
5. Confirm screened candidates with fresh paired runs and applicable correctness, latency, resource and renderer guards. Keep cold and warm paths separate. Report absolute endpoint and stage changes, paired variation, miss counts and joined samples. Use `--area` and `--list-areas` for stage2/gate/round and bench-ab, and `--full` for expanded capture. Isolate unexplained rows for ≥8 pairs. Retain sources, workload, CPU setup and hardware limits.
6. Reserve merge order and reuse one matching combined-tip gate. Refresh measurements when integration changes the path. Close on a verified gain, decisive rejection or attribution limit. Before assigning a follow-up after rejection, cite a trace showing that the next target could deliver the minimum endpoint gain. Give the previously failing guard first priority if it still applies. Open another wave within ranked capacity and the owner's stop boundary. Compare phase-start and integrated builds on the same priority interactions before claiming a net gain. Report endpoint gains, resource savings, diagnostics, rejects, tokens, queue/run time and avoidable reruns.
