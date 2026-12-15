# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-15 — Resource use

The compositor checks tearing intent before looking up fullscreen windows, defers battery reads until needed and borrows HDR output names between switches. Tests cover idle inhibition and output changes.
Quiet hidden surfaces skip empty feedback drains and unchanged configure writes. Protocol tests distinguish captured, pending and discardable feedback.

Supervised commands wait for exit while the watchdog retains the process group. Files rejects ASCII search candidates by their final byte. Tests cover cancellation and Unicode folding.
Files shares on-demand watches and reports attachment failures. Tests cover reopening, stale readiness and nested edits.

Files submits up to eight separate damage regions per frame. Protocol tests check physical coordinates, older surfaces’ logical fallback and callback pacing. GPU transfers combine matching bands without copying gaps. Software rendering cannot establish hardware savings.
When no visible surface needs a filter, the renderer skips ordered traversal. Tests check that disabling filters retires cached backdrops.

Screenshot blur uses one scratch line. Pixelation samples before filling each block. Marked previews and export reuse canvas storage. Tests cover overlap, alpha, cropping and repaint.

Files and Image Viewer keep only the latest decode reply. The worker releases superseded pixels before decoding. Tests cover deferred replies, readiness and dismissal.
Hidden Files overlays release large scratch buffers. Tests check retention at 1× and 2×.

Labels release unused trailing mask rows and share cache entries for identical shaped prefixes. Tests compare clipped pixels and retained storage.
Icon painting and readiness share one lookup. Tests cover hits, misses and queued loads.

## 2026-12-15 — Profile reports

[Hotspots](../reference/profiler-rules.md#finding-expensive-paths) rank main-thread work, waits and surface costs by elapsed self time. Memory reports group surface storage by measurement basis and state. Tests cover nested spans, phase boundaries and incomplete evidence.

## 2026-12-15 — Compositor correctness

[WM pixel checks](wm-pixels.md) compare retained and fresh frames, including held workspace shifts, scaled content and translucent outlines. Tests encode evidence with the existing image library. Direct presentation preserves pending client damage and normalizes RGBA copies to BGRA. Fullscreen changes retain texture-only alpha data.
