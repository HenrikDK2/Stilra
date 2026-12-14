# Development log

Record internal changes with purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — WM reliability

Validated security-context listeners and removed poll registrations on rejection, terminal errors and close. Preserved explicit acquire fences through descriptor failures and planes without fence support. Geometry inset and buffer placement arithmetic saturates after combining offsets. Virtual wheel events include their continuous axis and bounded discrete metadata.

Regressions cover these boundaries and [capture consent/revocation transitions](../usage/capture.md#screen-sharing). Focused tests pass locally; listener binding needs native CI. Rebased main has eleven sandbox failures; baselines are unchanged. Physical scanout remains unverified.

## 2026-12-14 — WM stress optimization

Specialized opaque blits without changing sampled pixels; bounded oversized effect/staging reuse. Hidden textures with complete CPU sources can be discarded, destroyed imports respect remaining readers, and completed submissions release frame references. Abandoned queued SHM jobs release ownership before recycling destinations; running jobs remain protected. Guarded SHM copies recover through fresh views after faults.

Separated capture completion from output readback, preserving sources, timestamps, privacy and first-output initialization. HDR scratch retires after all output readers leave. Profiler stacks share addresses; heap snapshots reserve live stack capacity. Rebased diagnostics onto the upstream DRM implementation, retaining its categories, coverage and bounded storage ([trace contract](../reference/trace.md)). Descriptor discovery follows per-process sampling.

Added lifetime/recovery tests, capture journeys and paired native benchmark CI. Local CPU suites, independent recovery review and shader pixel comparisons pass; production Vulkan and hardware before/after validation remain pending. Benchmark method and capability limits: [profiling](profiling.md).

## 2026-12-14 — GTK portal regression coverage

Added typed Settings dispatch and regressions for [GTK font defaults](../usage/display.md#appearance), method agreement and namespace filters. [Focused CI](README.md#ci-verification) runs private D-Bus coverage.

## 2026-12-14 — Realtime scheduling safety

Default to normal priority; record rejected SIGXCPU demotions. Kernel execution remains pending. Dedicated test modules preserve real deadlines; corrected kernel/credential test lint without exemptions.

## 2026-12-14 — RAM profiling verification

Added [phase memory evidence](memory-profiling.md), preserving report fields. Tests cover identity, timing, missing data and owners. CI exercises replies, Vulkan accounting and stress archives; guests use realized closures, KVM and serial compilation.
