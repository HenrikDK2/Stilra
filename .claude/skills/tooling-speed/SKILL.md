---
name: tooling-speed
description: Reduce measured development wait while preserving coverage.
---

# Tooling speed

Rank gates, lint, journeys, builds, helpers, hooks and benchmarks by wall time × daily use. For stale data, measure ≥5 cold and warm runs each; get frequency from session logs. Separate setup and execution.

Use the requested agent count or ask. Assign disjoint tool areas, CPU pairs and `tool-<area>` branches per [lead workflow](../../../docs/lead.md). Brief the largest recoverable wait, normal entry points and baseline.

- Research each round. Try ≥3 distinct candidates such as eliminating duplicate work, caching by content, reusing fixtures or parallelizing independent checks. Keep tooling in Python stdlib, just and Nix.
- Compare changed stages on a fixed SHA, ≥3 alternating pairs, matching CPU affinity, job counts and cache state. Record wall p50/max, CPU and peak RSS. Reuse matching baseline logs.
- Preserve timeouts, assertions, lint rules and test/journey counts. Prove broken input still fails.
- Record results and rejects in commits or benchmarks. Exhaust gains above noise, claim the next area and merge per lead workflow. Add before/after times to roadmap.
