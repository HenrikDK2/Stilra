# Bench-overfit audit: action report

## 1. Bench-only tricks to remove
- **`PeriodicClients::repeated`, `Stripe::unique_rows/finish`** (`packages/compositor/wm/wm/src/effects/tile.rs`, used in `effects/cache.rs` around lines 152-153). Commits: 0f8e845 "Blend one scanline period for repeating opaque clients and backdrops" and the client-period parts of ef37bb5. These only hit when an opaque client buffer equals itself shifted by 16 rows. In practice that means the all-zero bench client. Real apps never match, but they still pay for a HashMap per surface and the span bookkeeping. **Revert**, but keep ef37bb5's `sources.is_empty()` BACKGROUND tile. After the revert, a blank opaque translucent window goes back to blending every row. That case is rare, so this is acceptable.
- The just-rejected `PeriodicClients::changed_rows` must not come back.

## 2. Mixed: keep only if they win on realistic content
Test each one with `scripts/bench/bench-ab` on the realistic set in section 4. Drop any that shows no gain or a loss.
- **`Image::repeated_rows`**, the 1-row `Grid::tile`, and the above-tile clone (`effects/backdrop.rs`, `blur.rs`; commits f8d70ab, 446cef6). These help solid and horizontal-gradient wallpapers and cost little when they miss. Keep them. Optional change: cache by source `commit_generation` instead of resetting in `geometry()`. Treat 446cef6's 0.983->0.660 ms/MP as a best case only.
- **Sole-lower-window tile reuse** (`effects/cache.rs` `Key.sole`, 60093c2). Re-measure with a background client that keeps committing. The "0 tiles rebuilt" claim only holds on the bench.
- **HDR ARGB-over run split** (`render/hdr_pixels.rs` `output_row`, 2b2c9e3). On a textured backdrop the runs are about 1 px each, which is pathological. Add a kernel input that takes a per-pixel backdrop row, and use the run split only for runs of 64 px or more. Add a `frame_cost` case with a dense backdrop.
- **Wallpaper `flat_rows` / `fade_stripes` / slide skip** (`packages/shell/wm/wm-wallpaper/src/screen.rs`, 68ba5e3, 65b8155). Cheap, and real for solid slideshows. Keep, but rank only the per-pixel path.
- **ARGB `solid_rows`** (`handlers/shm.rs` `solid_color`, a662585, caf8eaf). Keep. Re-measure with a CSD-shadow-plus-text ARGB client, and correct the claimed gains: they come from a blank `foot cat`.

## 3. Legitimate: keep
- Frost one-period expansion and `Entry::periodic` (33b57b7). The noise is ours, so the period is exact by construction.
- `sources.is_empty()` uniform BACKGROUND tile (ef37bb5).
- `cold_wallpaper` (027db3a).
- `paint_exposed` (2cfa109).
- `solid_effect_row` and the other effects `solid_rows` paths.
- `convert_spans` (c2a1bc3). Stop citing its "flat" numbers as general gains.
- Focus kept out of the backdrop keys (279a406).
- Scale row cache (634cae6).
- JPEG zero-AC IDCT (603b093).

**Correctness bug to report to the render owner:** `render/hdr_surface.rs` `mirror()` sets `solid_rows` but leaves `pixels` stale, even when `!alpha`. Several paths read `pixels` without checking `solid_rows`: `Image::from_sources`, `sample`, `repeated_rows` and `paint_exposed`. Fix one side, and add a flow with an opaque colour-managed surface that has uniform rows under a blurred window.

## 4. Bench content changes needed
All content must be deterministic and seeded, and each run should print a content hash.
- **Surface client** (`packages/tools/wm/wm-bench/src/surface.rs`):
  - `WM_BENCH_CONTENT=text|ui|photo|solid`, default `text`. `text` means dense glyph-like rows with about 20% blank rows. `ui` means panels with 1 px borders and gradients.
  - 2-3 buffers rotated using `wl_buffer.release`.
  - Damage modes: 1 cell, 1 line, a 25% rectangle, full.
  - Handle `xdg_toplevel.configure` by reallocating the buffer.
  - An ARGB variant with a CSD shadow margin.
- **Wallpapers:** two seeded 2D photo-like images (noise plus diagonal gradient) at or above output size. Use them in `scripts/bench/bench-effects` (replacing the 2x1 image), in `desktop.py` `wallpaper()` (replacing the 1x1 images), and as the default for every desktop scenario and `bench_session.py`.
- **Extra clients and launch:** one background client committing small damage on each frame callback. Add a "terminal output" launch row: foot printing a seeded corpus while scrolling.
- **X11 client** (`packages/tools/wm/wm-bench/src/xsurface.rs`): PutImage seeded content and update a subregion every frame.
- **HDR client** (`tests/support/color_patch.rs`): add a `color-patch-bench` dense 10-bit gradient-plus-noise mode across the PQ range. Keep the flat patch for the correctness flows.
- **Pointer** (`bench_drag.py`, `desktop.py` pointer): a seeded monotonic sweep with 1-12 px deltas plus a short back-and-forth, replacing the ±1 px oscillation.
- **Layout:** commit new content between switches, and report cold and warm cost separately.
- **Labelled extra rows only:** solid client, 2x1 gradient wallpaper, no wallpaper, blank foot.

## 5. Agent slices, in order
1. **Bench clients:** `packages/tools/wm/wm-bench/src/{surface.rs,xsurface.rs}`, `tests/support/color_patch.rs`.
2. **Bench scenarios:** `packages/tools/wm/wm-bench/src/{desktop.py,bench_session.py,bench_drag.py,driver.py}`, `scripts/bench/bench-effects`, `scripts/bench/bench-hdr-surfaces`. Wallpaper generator, default wallpaper, labelled extra rows, new realistic baseline report. Depends on 1.
3. **Effects removal:** `packages/compositor/wm/wm/src/effects/{tile.rs,cache.rs}`. Revert `PeriodicClients`/`Stripe`, then `scripts/bench/bench-ab` before/after on the realistic set (workspace, layout, effects redraw, map/drag with effects on).
4. **Effects re-measure:** `effects/{backdrop.rs,blur.rs,cache.rs}`. Run `scripts/bench/bench-ab` with each section 2 effects trick disabled; revert any that don't win.
5. **HDR:** `render/{hdr_pixels.rs,hdr_surface.rs}`. Per-pixel-backdrop kernel, run threshold of 64 px or more, `mirror()` bug fix plus its flow.
6. **Wallpaper and shm:** `packages/shell/wm/wm-wallpaper/src/screen.rs`, `handlers/shm.rs`. Re-measure on photos and ARGB UI content; keep only what wins.

Rule for all later Phase 5 work: a gain counts only on the realistic set. Labelled best-case rows may not justify a change.