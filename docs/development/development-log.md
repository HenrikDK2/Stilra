# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-15 — Resource use

The compositor checks tearing intent before looking up fullscreen windows, defers battery reads until needed and borrows HDR output names between switches. Tests cover idle inhibition and output changes.

Supervised commands wait for exit while the watchdog retains the process group. Files rejects ASCII search candidates by their final byte. Tests cover cancellation and Unicode folding.

Files submits up to eight separate damage regions per frame. Protocol tests check physical coordinates, older surfaces’ logical fallback and callback pacing. GPU transfers combine matching bands without copying gaps. Software rendering cannot establish hardware savings.

Screenshot blur uses one scratch line. Pixelation samples before filling each block. Marked previews and export reuse canvas storage. Tests cover overlap, alpha, cropping and repaint.

## 2026-12-14 — WM work suppression

Blur propagation coalesces derived full-tile events and stops after every filtered tile has full dirty and stale-cache coverage. Counts stay lazy. History tracks stack prefixes, alpha, blur regions and visible outlines. Hidden content changes survive to composition; destruction and resets retire pending IDs. Regressions compare metadata and cached/fresh Vulkan pixels, including uncomposed hide/change/reveal.

Callback queries use sorted membership and count waiters once. Occlusion keys track geometry, opacity and paint order. Submission, clocks and capture preserve display-owned prefixes and later hidden requests.

CPU fixtures measure overlap, unique damage and callbacks; they establish neither display latency nor physical GPU gains. Native checks and original capture review remain separate requirements.

## 2026-12-15 — Compositor correctness

[WM pixel checks](wm-pixels.md) compare retained and fresh frames, including held workspace shifts, scaled content and translucent outlines. Tests encode evidence with the existing image library. Direct presentation preserves pending client damage and normalizes RGBA copies to BGRA. Fullscreen changes retain texture-only alpha data.

## 2026-12-14 — Shared implementation owners

Shared parsing retains caller diagnostics. Profiling preserves observation windows and evidence identity. D-Bus helpers retain reply ownership, malformed-input rejection and last-key precedence. Vulkan copies share descriptors and color ranges. Focused regressions and developer-tool tests passed, including incremental SHA-256 vectors and concurrent-fork EOF checks.
