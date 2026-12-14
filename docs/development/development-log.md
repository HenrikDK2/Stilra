# Development log

Record internal changes here when no behavior, API or configuration guide needs revision. Name the purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — Realtime scheduling safety

The shared D-Bus priority helper now defaults to normal scheduling; the compositor explicitly opts into realtime via its launch environment. The platform scheduler records rejected SIGXCPU demotions. An isolated privileged regression test exercises kernel-generated SIGXCPU without lowering the parent process's limits. Build and privileged test verification remain pending.

## 2026-12-14 — RAM profiling verification

Added [phase memory evidence](memory-profiling.md) and preserved existing report fields. Parser, identity, timing, missing-data and owner-observation tests cover its contracts. CI exercises datagram replies, live Vulkan allocation accounting and evidence inside a real stress ZIP. The offline guest uses realized shell closures, explicit KVM priority and serial release compilation after observed derivation and memory-budget failures. Standalone Vulkan checks supply the loader's required startup setting.

## 2026-12-14 — WM resource use

Used the supplied stress capture to target SHM row hashing, redundant damage, blur setup and profiler snapshot allocations. Preserved hash fingerprints and sequential reads while removing aligned-tail copies; cached exact Gaussian coefficients in bounded canvas storage; pruned covered damage and backdrop invalidations; retained stale-vector capacity. Snapshot copies reserve retained events without geometric growth. Extracted arrangement finalization and corrected existing test lint issues. Dedicated test modules preserve ignored real-time kernel microbenchmarks; targeted tests and clock checks pass.

Reference hashes, guarded tails, damage coverage, snapshot ordering/allocation tests and software Vulkan pixel comparisons cover the changes. Full WM tests encounter the same 11 sandbox access failures on the branch and its unchanged baseline. Physical CPU/GPU and resident-memory gains require another hardware capture.

## 2026-12-14 — AI instruction location

Moved shared and role policies and launcher guidance into one discoverable directory. Root native entrypoints remain; context routes, links and policy tests follow the new location. Applied the pinned formatter's CI corrections; CI records verification.

## 2026-12-14 — Documentation structure

Grouped docs into usage, development and reference; consolidated overlapping guides. Updated scoped agent routes, source/test links and reference consumers. Added mandatory documentation guidance and a 350-word guide limit to `check-docs`. Reference data remains checked by its consumers. Tooling, routing, size-limit and reference tests cover the change; CI records results.
