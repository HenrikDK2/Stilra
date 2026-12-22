# Measuring rendering and thumbnails

Work counts and tests behind the rendering and thumbnail experiments. See [stress loop](stress-loop.md).

## Rendering

CPU YUV imports decode damaged rows once. Beyond 64 rectangles, `damage-neighbors` checks 63 adjacent pairs when insertion wastes more than the added area. At 4K, 64 spaced 16×16 squares plus a distant corner drop from 3,955,968 to 16,896 pixels before coalescing.

SHM retains ≤8 empty pending lists and ≤1 completed vector, each capped at 64 records. Staging budgets remain separate.

`vk-clip-viewport` sets one viewport per SDR, HDR encode or downscale batch. 32 clips require 65 viewport, scissor and draw calls.

`vk-backdrop-fill` skips one draw behind [fully covering opaque wallpaper](../../packages/stilra-wm/main/src/render/gpu/propagation/tests/pixels/wallpaper.rs). `vk-backdrop-reuse` retains one empty map (capacity ≤64) while filtering. [Tests](../../packages/stilra-wm/main/src/render/gpu/effects/tests.rs) count growth across 100 frames.

`hdr-damage-area` rounds partial encode bounds outward to Vulkan granularity for initialized offscreen PQ images without overlays. Direct encoding and swapchains retain full bounds. Aligned 128×128 patches declare 16,384 pixels.

Run `cargo test -p wm-core damage`. Verify clips, capture and ICC on hardware.

## Files previews

For non-interlaced PNG downscales, `image-png-rows` keeps one packed row and four 64-bit sums per output column. Adam7, enlargements and unprofitable scratch sizes use the full decoder. Run `cargo test -p stilra-image --test png_thumbnail_alloc -- --nocapture` for one and four workers.

The thumbnail LRU uses `tile-bulk-trim` on resizes that lower the count cap to at least eight below occupancy. Sorting one recency list preserves exact victims, reducing occupied entries scanned from 123,072 to 512 when shrinking 512 entries to 128. This adds temporary key storage and sorting work.

With `files-thumb-read`, image and video workers read tile payloads outside the shared loader lock. The owner and record version must still match before recency advances. Program extraction, trim and publication remain serialized.

With `files-thumb-cancel`, a scroll keeps requested tiles running. Obsolete slots stay occupied until their workers reply. Each reply must match its slot and request number. File reads check cancellation every 64 KiB and sequential PNG reductions every 16 rows.

Run `cargo test -p files-ops --lib thumb` and `cargo test -p stilra-files --bin stilra-files thumbnails`. Check cold, warm and overlapping PNG windows separately.
