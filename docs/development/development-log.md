# Development log

Record internal changes here when no behavior, API or configuration guide needs revision. Name the purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — DE reliability audit

Audited desktop components outside WM.
Copy walkers verify opened inputs and strip special modes. Cleanup claims and
verifies entries, retaining failed recovery; moves preserve removable-media sync.
Scoped archive aborts permit retry; job cancellation stays final. Cancellation
advances with output; shutdown force-cancels helpers bound to their worker.
Keyring callbacks retain their exchange; drained buses disarm writes. Clipboard
transfers are cancellable and retry interrupted writes. Icon searches preserve
progress; linked theme and thumbnail indexes use bounded regular reads. Aligned
UI state and function boundaries with lint limits.

Repeated reviews cover identity and recovery. Corrected Seek's fallback handler
fixture. Focused regressions pass; full desktop and hardware validation remain separate.

## 2026-12-14 — WM stress optimization

Specialized opaque blits without changing sampled pixels; bounded oversized effect/staging reuse. Hidden textures with complete CPU sources can be discarded, destroyed imports respect remaining readers, and completed submissions release frame references. Abandoned queued SHM jobs release ownership before recycling destinations; running jobs remain protected. Guarded SHM copies recover through fresh views after faults.

Separated capture completion from output readback, preserving sources, timestamps, privacy and first-output initialization. HDR scratch retires after all output readers leave. Profiler stacks share addresses; heap snapshots reserve live stack capacity. Rebased diagnostics onto the upstream DRM implementation, retaining its categories, coverage and bounded storage ([trace contract](../reference/trace.md)). Descriptor discovery follows per-process sampling.

Added lifetime/recovery tests, capture journeys and paired native benchmark CI. Local CPU suites, independent recovery review and shader pixel comparisons pass; production Vulkan and hardware before/after validation remain pending. Benchmark method and capability limits: [profiling](profiling.md).

## 2026-12-14 — GTK portal regression coverage

Added typed Settings dispatch and regressions for [GTK font defaults](../usage/display.md#appearance), method agreement and namespace filters. [Focused CI](README.md#ci-verification) runs private D-Bus coverage.

## 2026-12-14 — Realtime scheduling safety

Default to normal priority; record rejected SIGXCPU demotions. Kernel execution remains pending. Dedicated test modules preserve real deadlines; corrected kernel/credential test lint without exemptions.
