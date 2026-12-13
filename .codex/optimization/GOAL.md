# Autonomous Performance Optimization Goal

Create a persistent goal workflow and **verify that it is saved and resumable across sessions.**

## Scope and handoff

**Optimization agents must focus only on product performance optimizations.** Use benchmarks, stress tests, profiling and research to identify and verify product gains. Leave benchmark repairs, tooling, environment setup and unrelated defects to separate repair agents.

Write these issues directly in [the handoff](../../docs/workflow/handoff.md). Do not report them to the lead or fix them yourself. Continue with the next unblocked optimization.

After each specialist's round, the lead checks the handoff and delegates outstanding fixes to separate agents. Keep the three optimization specialists on product work throughout. Repairs never count as optimization wins or failed rounds.

## Agent Specializations

Deploy three collaborative optimization agents:

- **Agent 1 — CPU & RAM:** Optimize CPU time, memory allocations, threading, synchronization, scheduling, and RAM usage.
- **Agent 2 — GPU & VRAM:** Optimize rendering, GPU utilization, buffer management, texture handling, compositing, and VRAM usage.
- **Agent 3 — Latency & Frame Pacing:** Optimize input-to-display latency (input to first visible frame), frame scheduling, presentation, synchronization, and frame consistency.

## Optimization Workflow

Each agent must independently:

1. Stress-test, benchmark, and profile the project to identify bottlenecks.
2. Conduct online research into optimization techniques, documentation, academic papers, and competing implementations (e.g., Sway, KWin, Mutter, Hyprland).
3. Rank opportunities by expected impact, complexity, and likelihood of success.
4. Select a bottleneck, develop a detailed optimization plan, implement changes, and benchmark against the current baseline.
5. Spend a maximum of 20 minutes per optimization area. Switch areas earlier when further improvements become negligible.
6. Explore both architectural improvements and micro-optimizations.
7. Retain verified improvements and revert unsuccessful experiments.

## Benchmarking & Validation

- Establish reproducible benchmarks covering idle, normal, heavy, and extreme workloads.
- Measure CPU time, GPU usage, RAM/VRAM usage, throughput, frame pacing, and latency (average, P95, P99, and worst-case).
- Use repeated measurements to distinguish genuine improvements from benchmark noise.
- Establish meaningful improvement thresholds based on measured variance.
- Update the shared baseline after every accepted optimization.
- Validate all performance metrics to detect cross-metric regressions.
- Require independent reproduction of significant improvements by another agent.
- Never achieve improvements by reducing quality, functionality, stability, correctness, or changing benchmark conditions.
- Use isolated Git worktrees and exclusive benchmarking access to prevent interference.
- Revalidate changes against the latest integrated code before merging.

## Shared Optimization Knowledge Base

Maintain a persistent, shared knowledge base containing:

- Research sources and competitor implementation findings.
- Identified bottlenecks and profiling evidence.
- Optimization hypotheses and attempted techniques, categorized by area.
- Implementation details and benchmark comparisons.
- Successful and failed experiments, including reasons for their outcomes.
- A prioritized backlog of unexplored opportunities.

Agents must consult this knowledge base before selecting an optimization.

**Never repeat an already attempted optimization within the same area during the current goal cycle.** Build upon existing findings instead.

Agents must share opportunities outside their specialization, coordinate overlapping work, and avoid duplicate research and conflicting changes.

## Agent Lifecycle

- Each agent maintains an independent consecutive failed-round counter.
- A completed optimization round without a meaningful, verified improvement increments the counter.
- A successful optimization resets the counter.
- Three consecutive failed rounds remove the agent from the team.
- Persist all research, experiments, counters, and progress, including those of removed agents.

## Supervisor & Continuous Improvement

Once all three agents are removed, spawn a supervisor agent that:

1. Reviews all previous agent sessions, research, profiling data, benchmarks, and experiments.
2. Investigates why agents stopped producing meaningful improvements.
3. Identifies overlooked opportunities, architectural limitations, and methodological shortcomings.
4. Develops and implements an improved optimization strategy.
5. Refines agent responsibilities, research strategies, benchmarking methodologies, tooling, and prioritization.
6. Archives the previous cycle's knowledge base, resets the active experiment log and counters, and restarts the goal with three fresh agents.

Previously failed optimizations may be revisited in subsequent cycles only when justified by new research, code changes, or improved methodology.

If multiple consecutive cycles produce negligible improvements, initiate a deeper architectural investigation rather than repeating the same strategy.

The supervisor may refine workflow parameters within the established time and failure limits, but must never weaken validation requirements.

## Persistence & Execution

- Save the goal, workflow, knowledge base, agent states, benchmarks, and checkpoints.
- Resume interrupted sessions without losing progress or repeating experiments.
- Maintain a complete, auditable history of all accepted and rejected changes.
- Ensure every cycle builds upon accumulated knowledge.

**Execute autonomously, continuously improve the optimization process itself, and repeat the goal cycle.**