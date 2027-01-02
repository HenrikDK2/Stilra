# Measuring rendering and thumbnails

How to check the rendering and thumbnail optimizations. See [stress loop](stress-loop.md) for switches.

## Rendering

Run `cargo test -p wm-core-api damage`; verify clips, capture and ICC on hardware.

- Scanline fills convert only written columns. Task Manager graph timers stay armed awaiting frame callbacks.
- CPU YUV imports decode damaged rows once. Beyond 64 rectangles, `damage-neighbors` checks 63 adjacent pairs when insertion wastes more than the added area.
- SHM keeps at most 8 empty pending lists and 1 completed vector, each capped at 64 records. Staging budgets are separate.
- `vk-clip-viewport` sets one viewport per SDR, HDR encode or downscale batch.
- `vk-backdrop-fill` skips a draw behind [fully covering opaque wallpaper](../../packages/stilra-wm/main/tests/unit/render/gpu/propagation/tests/pixels/wallpaper.rs). `vk-backdrop-reuse` keeps one empty map (capacity ≤64) while filtering; [tests](../../packages/stilra-wm/gpu-scene/src/effects/tests.rs) count growth.
- `hdr-damage-area` rounds partial encode bounds out to Vulkan granularity for initialized offscreen PQ images without overlays. Direct encoding and swapchains keep full bounds.

## Files previews

- `image-png-rows` (non-interlaced PNG downscales) keeps one packed row and four 64-bit sums per output column. Adam7, enlargements and unprofitable scratch sizes use the full decoder. Run `cargo test -p stilra-image --test png_thumbnail_alloc -- --nocapture` for one and four workers.
- `tile-bulk-trim` applies to resizes that lower the thumbnail LRU cap to at least eight below occupancy; it keeps exact victims at the cost of temporary key storage and sorting.
- `files-thumb-read`: workers read tile payloads outside the shared loader lock; owner and record version must still match before recency advances. Program extraction, trim and publication stay serialized.
- `files-thumb-cancel`: a scroll keeps requested tiles running; obsolete slots stay occupied until workers reply, matched by slot and request number. File reads check cancellation every 64 KiB, sequential PNG reductions every 16 rows.

Run `cargo test -p files-ops --lib thumb` and `cargo test -p stilra-files --bin stilra-files thumbnails`; check cold, warm and overlapping PNG windows separately.

## Panel drawer memory and damage

Run `just run cargo test -p stilra-panel --bin stilra-panel screen::rail::tests:: -- --nocapture`. Compare pixel capacity and mask bytes when the narrow rail returns after focus loss or an animated close. A drawer reopened before resize should reuse its buffer. Measure process PSS separately.

For rail hover and drawer motion use `screen::rail::glass_tests::`: compare damage bytes with full uploads and check shadow edges at fractional scales. A full frost paint can publish smaller changes; resize and theme changes still invalidate the whole surface.
