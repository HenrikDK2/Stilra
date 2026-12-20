# Measuring rendering and thumbnails

Use the [stress loop](stress-loop.md) for timings. Fixtures count work, without predicting GPU traffic.

## Rendering

CPU YUV imports decode the union of damaged rows. Beyond 64 rectangles, if the cheapest insertion wastes more than the added area, `damage-neighbors` checks 63 adjacent pairs. For 64 spaced 16×16 squares and a distant corner at 4K, stored area drops from 3,955,968 to 16,896 pixels before paint coalescing.

SHM uploads retain eight empty pending lists and one completed vector at most, each capped at 64 records. Staging keeps separate byte and time limits.

`vk-clip-viewport` sets one viewport per SDR, HDR encode or downscale batch and validates each scissor. Recording 32 clips takes 65 viewport, scissor and draw calls.

`vk-backdrop-fill` skips one desktop draw when an opaque wallpaper blit covers the entire blur source. The [Vulkan test](../../packages/stilra-wm/main/src/render/gpu/propagation/tests/pixels/wallpaper.rs) checks clipped pixels, gaps, alpha, opacity and HDR fallback.

`hdr-damage-area` rounds partial encode bounds outward to Vulkan granularity for initialized offscreen PQ images without overlays. Direct encoding and swapchains retain full bounds. An aligned 128×128 patch declares 16,384 pixels.

Run `cargo test -p wm-core damage`. Verify gaps, capture, clipping and ICC profiles on hardware.

## Files previews

`image-png-rows` keeps one packed row and four 64-bit sums per output column. Adam7, enlargements and excessive scratch sizes use full decoding. Test one and four workers with `cargo test -p stilra-image --test png_thumbnail_alloc -- --nocapture`.

When capacity shrinks at least eight below occupancy, `tile-bulk-trim` sorts temporary recency keys. Shrinking 512 entries to 128 scans 512 entries instead of 123,072 and evicts identical LRU victims.

`files-thumb-read` reads image and video tiles outside the loader lock. Recency requires matching owner and version. Extraction, trim and publication stay serialized.

`files-thumb-cancel` keeps requested tiles running through scrolls. Workers retain obsolete slots until a matching request and slot reply. Cancellation checks run every 64 KiB read and 16 sequential PNG rows.

Run `cargo test -p files-ops --lib thumb` and `cargo test -p stilra-files --bin stilra-files thumbnails`. Separate cold, warm and overlapping PNG windows.
