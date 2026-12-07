---
name: tooling-speed
description: Reduce measured development wait while preserving coverage.
---

# Tooling speed

Rank wall time × actual daily use across gates, lint, journeys, builds, benchmarks, helpers and hooks. With stale data, time each entry point ≥5 times warm and cold and use session logs for frequency. Split setup from execution.

Use the requested agent count or ask. Assign disjoint tool areas, CPU pairs and `tool-<area>` branches per [lead workflow](../../../docs/lead.md). Brief the largest recoverable wait, normal entry points and baseline.

- Research each round. Try ≥3 distinct candidates such as eliminating duplicate work, caching by content, reusing fixtures or parallelizing independent checks. Keep tooling in Python stdlib, just and Nix.
- Compare changed stages on a fixed SHA, ≥3 alternating pairs, matching CPU affinity, job counts and cache state. Record wall p50/max, CPU and peak RSS. Reuse matching baseline logs.
- Preserve timeouts, assertions, lint rules and test/journey counts. Demonstrate a deliberately broken input still fails. Never trade coverage for speed.
- Record numbers and rejected trials in commits or benchmark evidence. Continue while improvements exceed measured noise, then take the next ranked area. Merge per lead workflow and update roadmap with before/after times.
