# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-14 — WM work suppression

Blur propagation coalesces derived full-tile events and stops after every filtered tile has full dirty and stale-cache coverage. Counts stay lazy. History tracks stack prefixes, alpha, blur regions and visible outlines. Hidden content changes survive to composition; destruction and resets retire pending IDs. Regressions compare metadata and cached/fresh Vulkan pixels, including uncomposed hide/change/reveal.

Callback queries use sorted membership and count waiters once. Occlusion keys track geometry, opacity and paint order. Submission, clocks and capture preserve display-owned prefixes and later hidden requests.

CPU fixtures measure overlap, unique damage and callbacks; they establish neither display latency nor physical GPU gains. Native checks and original capture review remain separate requirements.

## 2026-12-14 — Shared implementation owners

Configuration, filename, executable, URI and Exec parsing reuse owners while retaining caller diagnostics and restrictions. Benchmark assets preserve bytes, ordering and failures; idle profiles share preparation with caller-owned cleanup.

Heap formatting preserves observation windows and limits. Descriptor passing shares Linux layouts; WM fixtures share nonblocking dispatch. Incremental SHA-256 passed independent vectors and prior implementations with bounded buffering and measured allocation reductions.

Profiler helpers preserve evidence identity, discovery and diagnostics. D-Bus helpers retain reply ownership, malformed-input rejection and last-key precedence. Tray/menu readers avoid temporary maps. Vulkan copies share descriptors and color ranges; imports retain region-only bounds, staging requires whole-texture backing, and callers retain lifetimes and capability policy.

Focused regressions, compiler checks and developer-tool tests passed. OpenVPN fixtures explicitly signal EOF, with regression coverage for concurrent-fork retention.

## 2026-12-14 — DE reliability audit

File operations preserve ownership, recovery, cancellation and removable-media sync. Keyring, clipboard, bus and asset fixes retain bounded progress. Hardware validation remains separate.

## 2026-12-14 — Developer launchers

Improved startup and cache correctness; [preparation and verification](launchers.md).

## 2026-12-14 — WM reliability

Input, transfers and teardown preserve ownership. Display resources retain retirement obligations. Renderer retries preserve content and pacing. Regressions cover [idle timing](../usage/session.md#idle-and-power) and [capture privacy](../usage/capture.md#screen-sharing); physical scanout remains unverified.
