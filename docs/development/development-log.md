# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-15 — Compositor correctness

[WM pixel checks](wm-pixels.md) compare retained and fresh frames, including held workspace shifts, scaled content and translucent outlines. Tests encode evidence with the existing image library. Direct presentation preserves pending client damage and normalizes RGBA copies to BGRA. Fullscreen changes retain texture-only alpha data.

## 2026-12-15 — CI performance

Local medians on a busy host do not establish hosted CI savings. Timings use three ABBA blocks unless stated.

Agent policy fetches the PR merge and both parents for explicit base comparisons. Policy and Agent VM execute one locked tool build directly. Grouping benchmark filters preserved all names and left timeout-sensitive collector tests isolated. Pinned debug harness times fell from 603 to 463 ms (59 tests) and 358 to 251 ms (15 tests), excluding Cargo.

Across 4,503 entries, median fixture cloning time fell from 210 to 98.5 ms (CPU 76.5 to 38.5 ms, ten ABBA blocks). All 29 clones share one 38.4 ms scan. Fixtures replace edited hardlinks and require fresh crate directories. Copying private writable graphs in one pass took 1.95 instead of 3.58 seconds.

WM pixel checks use the CI shell. Direct inputs fell from 51 to 39. Sixteen excluded outputs total 294,983,761 compressed bytes according to cache metadata. Actual transfers depend on existing store contents.

DE regression filters share four Cargo runs instead of ten. Archive fixtures batch identical rows while preserving child termination and reuse checks.

DE journeys reuse a locked launcher outside writable sandbox outputs. Warm sandbox usage checks took 0.043 instead of 1.491 seconds. Task Manager, Files, panel and greeter journeys save 23 observed frames directly. Eleven Task Manager frames alone avoid 45,056,000 readback bytes at 1280×800.

Frame comparisons skip identical rows and bound damage from row endpoints. Fixtures check RGB tolerance, alpha exclusion and clipping. For synthetic 1280×800 frames with 320×160 corner changes, median CPU time fell from 4.87 to 1.26 ms for maximum difference and 3.34 to 0.93 ms for damage bounds (Rust 1.100.1, flow settings, five ABBA blocks).
