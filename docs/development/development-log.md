# Development log

Follow [documentation maintenance](documentation.md). Git retains history.

## 2026-12-15 — Resource use

The compositor checks tearing intent before fullscreen lookup, defers battery reads and borrows HDR output names. Quiet hidden surfaces skip empty feedback drains and unchanged configure writes. Tests cover inhibition, output changes and feedback.

Wayland arms the pointer timer only for motion held at batch end. Tests cover missing frames, errors and existing timers. Full-width unrotated 1:1 viewport rows reuse source storage. SHM avoids redundant full copies and compares packed rows in place. Vulkan imports only covered pages and stages overlapping rebinds. Tests check pitch, fallback and rebinding.

Supervised commands wait for exit while the watchdog retains the process group. Files rejects ASCII search candidates by their final byte and shares on-demand watches. Tests cover cancellation, Unicode folding and nested edits.

Files borrows listing names, reuses ordered indexes and skips refiltering unchanged sizes. Reclamation compacts names in place and releases oversized indexes. Task Manager resolves uniform backdrop colors once per repaint. MIME rules store one pattern and match Unicode scalars directly. Tests cover metadata, blending and pattern precedence.

Files submits up to eight separate damage regions per frame. Full-width bands use a single write. Tests check coordinates, callback pacing, scaling and padding. GPU transfers combine matching bands without copying gaps. Inactive filters skip ordered traversal and retire cached backdrops.

Screenshot blur uses one scratch line. Pixelation samples before filling each block. Marked previews and export reuse canvas storage. Tests cover overlap, alpha and cropping.

Files and Image Viewer keep only the latest decode reply. Hidden overlays release scratch buffers. Labels release unused mask rows and share identical prefixes. Font shaping and rasterization share file reads. Icon painting and readiness share one lookup. Tests check dismissal, retained storage and pixels.

## 2026-12-15 — Profiling and investigation

[Hotspots](../reference/profiler-rules.md#finding-expensive-paths) rank elapsed work and waits. Reports distinguish dispatch activity, pointer sends, wake tokens, inclusive samples, queued bytes and paired storage peaks. Recording appends session segments directly to snapshots. Tests cover nested spans, ambiguous evidence and disk backlog.

The [performance guide](performance.md) defines continuous assignments, independent audits and handoffs.
