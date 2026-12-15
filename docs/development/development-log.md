# Development log

Follow [documentation maintenance](documentation.md). Git retains history.

## 2026-12-15 — Resource use

The compositor checks tearing intent before fullscreen lookup, defers battery reads and borrows HDR output names. Hidden surfaces skip empty feedback drains and unchanged configure writes. Tests cover inhibition, output changes and feedback.

Wayland arms the pointer timer only for motion held at batch end. Clean dispatches skip redundant probes. Tests cover missing frames, disconnects and role loss. Full-width unrotated 1:1 viewport rows reuse source storage. SHM avoids redundant full copies and compares packed rows in place. Vulkan imports only covered pages and stages overlapping rebinds. Tests check pitch, fallback and rebinding.

Supervised commands wait for exit while the watchdog retains the process group. Files shares on-demand watches. Tests cover cancellation and nested edits.

Files borrows listing names, reuses ordered indexes and skips refiltering unchanged sizes. Reclamation compacts names in place and releases oversized indexes. Filename comparisons skip redundant scans. MIME rules store one pattern. Tests cover metadata, Unicode, padding and precedence.

Files and Task Manager resolve uniform backdrops before painting. Files submits sparse damage, writes packed bands once and aligns opaque XRGB scrolling bands to rows. GPU transfers combine matching bands without copying gaps. Inactive filters retire cached backdrops. Tests check coordinates, callback pacing, glass silhouettes and scaled pixels.

Screenshot blur uses one scratch line. Marked previews and export reuse canvas storage. Files and Image Viewer keep one decode reply. JPEG and WebP pack samples directly into EXIF display positions. Tests cover overlap, rotation and mirroring.

Labels release unused rows and share identical prefixes. Font shaping and rasterization share file reads. Large rings retain corner coverage. Icon painting and readiness share one lookup. Tests check pixels and retained storage.

## 2026-12-15 — Profiling and investigation

[Hotspots](../reference/profiler-rules.md#finding-expensive-paths) rank elapsed work and waits. Reports distinguish dispatch activity, pointer sends, wake tokens, inclusive samples, queued bytes and paired storage peaks. Reports separate SHM requests from commit writes. Zero heap samples leave retention unknown. Recording appends segments directly to snapshots. Tests cover nested spans, ambiguous evidence and disk backlog.

The [performance guide](performance.md) defines continuous assignments, independent audits and handoffs.
