# Measuring rendering and thumbnails

Run the [stress loop](stress-loop.md) for runtime comparisons. These fixtures count work, without predicting elapsed time or GPU traffic.

## Rendering

CPU YUV imports decode the union of damaged rows. When damage overflows 64 rectangles and the cheapest insertion wastes more than the added area, `damage-neighbors` checks the 63 adjacent pairs for a cheaper merge. In a 4K fixture of 64 spaced 16 × 16 squares and a distant corner, the stored rectangles cover 16,896 pixels instead of 3,955,968 before paint coalescing.

SHM uploads retain up to eight empty pending lists and one completed in-flight vector with capacities of at most 64 records each. Staging buffers still follow their separate byte and time budgets.

In SDR, HDR encode and downscale batches, `vk-clip-viewport` sets the fixed viewport once and validates each scissor. For 32 clips this records 65 viewport, scissor and draw calls in total.

For an initialized offscreen PQ image without display overlays, `hdr-damage-area` rounds partial encode bounds outward to Vulkan render-area granularity. Direct encoding and swapchain targets keep full bounds. A 128 × 128 aligned patch declares 16,384 pixels. This measures the pass extent only.

Test damage with `cargo test -p wm-core damage`. Compare output pixels on hardware, including gaps, capture, edge clips and ICC profiles.

## Files previews

For non-interlaced PNG downscales, `image-png-rows` keeps one packed row and four 64-bit sums per output column. Adam7, enlargements and unprofitable scratch sizes use the full decoder. Run `cargo test -p stilra-image --test png_thumbnail_alloc -- --nocapture` for one and four workers.

The thumbnail LRU uses `tile-bulk-trim` on resizes that lower the count cap to at least eight below occupancy. Sorting one recency list preserves exact victims, reducing occupied entries scanned from 123,072 to 512 when shrinking 512 entries to 128. This adds temporary key storage and sorting work.

With `files-thumb-read`, image and video workers read tile payloads outside the shared loader lock. The owner and record version must still match before recency advances. Program extraction, trim and publication remain serialized.

With `files-thumb-cancel`, a scroll keeps requested tiles running. Obsolete slots stay occupied until their workers reply. Each reply must match its slot and request number. File reads check cancellation every 64 KiB and sequential PNG reductions every 16 rows.

Run `cargo test -p files-ops --lib thumb` and `cargo test -p stilra-files --bin stilra-files thumbnails`. Check cold, warm and overlapping PNG windows separately.
