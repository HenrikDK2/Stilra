# GPU product investigation, cycle 1

No product patch, timed trial, reservation, win or failed round. These diagnostic captures use headless Vulkan llvmpipe LLVM 21.1.8 on a 5120×1440 output, scale 1.15 at 120 Hz, with positional SHM copies and profiling. They are separate bench-fast builds. Repeat with release and complete coverage before selection. No hardware presentation, physical VRAM or hardware engine load was measured.

| Source in the lead workspace | Recorded WM revision | Limits |
|---|---|---|
| `.target/focus-gap/firefox/20261213T010006Z-l0m6xttm` and `.target/focus-gap/firefox-focus.md` | b43a9997 | One run, four phases, 325 headless frames |
| `.target/stress/disk-check/20261213T010045Z-v5337lau` | 6acd86273 | One disk-backed run, 2,353 frames. Startup confirmation missing for 11 planned windows and 45 filler placements |

Use `frames.jsonl` frame_ns for phase membership, `wm.trace.json` timestamps in µs for individual spans and `surfaces.identity.json` for ownership. Frame IDs link `gpu-upload-surface` arg0 and `gpu-scene-surface` arg0 to frames, with client ID in arg3. GPU intervals can overlap CPU submit wall time. They include software execution, profiling and scheduling effects. Do not add them together or infer CPU time from them. Both WM traces report zero dropped or overwritten events.

## Priority 1 · Full-width partial SHM damage on the CPU staging route

High plausible impact on the Firefox trial, medium complexity and medium confidence. No impact expected on direct imports.

| Phase | Frames | Composition misses | Uploads of Firefox subsurface 5 | Misses among those frames |
|---|---:|---:|---:|---:|
| Within Firefox | 33 | 13 | 1 | 1 |
| Crossing | 78 | 25 | 17 | 17 |
| Settle | 175 | 23 | 7 | 7 |

Crossing produced more misses in absolute terms but a lower fraction than within Firefox. All 17 child uploads were prepared copies, mapped lazy generation 1. Their frames account for 550.5 ms of 820.0 ms total submit wall time. Fourteen were 1248×512 bands (35.78 MB and 401.50 ms associated submit). Three were 1248×1412 (21.15 MB and 149.00 ms). The 512-row copies have 4,992 visible bytes per row and equal pitch. The three full hash samples show no previous comparison. Seven full hash comparisons in stationary saw zero changes. The partial bands have no measured changed-row count. If 29 contiguous rows changed in each, those 14 partial uploads alone could save 33.76 MB and 8.44 MP of damage before merging. This sensitivity calculation is not an estimate of actual changes.

[Mozilla WebRender](https://github.com/mozilla-firefox/firefox/blob/main/gfx/wr/webrender/src/picture.rs#L34-L59) describes 2048×512 tiles and dirty rectangle unions. [Firefox GTK](https://github.com/mozilla-firefox/firefox/blob/main/widget/gtk/WaylandSurface.cpp#L1271-L1280) forwards each invalid rectangle. [Wayland](https://github.com/wayland-mirror/wayland/blob/main/protocol/wayland.xml#L1876-L1904) defines pending damage in buffer coordinates. A tile-sized claim is consistent with coarse invalidation. It cannot prove unchanged contents.

- In `packages/wm/wm/src/state/shm_copy/diff.rs`, `diffs_rows` only accepts the whole image. In `state/lazy.rs`, a matching `Prepared::Copied` with no diff clears the entire previous table. Unsupported narrow damage should invalidate the affected rows in a current table. An incompatible epoch must discard stale results.
- Consider a single clipped, full-width band above the existing 1 MiB threshold on the worker route. Compare the appropriate table slice starting at y and use buffer offset + y × stride. Preserve global band coordinates. Update only that slice in a table whose full height and image identity remain valid. Keep unknown rows conservative, including after queued copies. Keep direct client-page import preference, score backoff and merge limits. Avoid new synchronous full-pool reads when a worker finishes late.
- Reuse the repository’s existing 64-bit fingerprints. They carry a theoretical collision risk. Verify reconstructed output byte for byte against a direct copy after each commit. Test padded strides, unaligned offsets, final row, nonzero y, partial-width invalidation, no changes, one altered byte in each edge row, multiple sparse bands, dense updates, half-height updates, concurrent stale tickets, supersession, unmap/remap, resized images and renderer recovery. Include synchronized subsurfaces and callback ordering.
- Compare changed-row counts, upload bytes, painted pixels, actual WM worker and loop CPU, PSS and tail latency. Reject dense or half-height regressions. Historical `c1b6abb61` noted a half-height p95 CPU increase on a different scoring change. `1b16b02b0` documents why direct GPU imports take precedence over hashing.

## Priority 2 · Repeated scene damage and opaque animated images

Medium to high potential on mixed workloads, medium complexity and medium confidence. Independent of the SHM path.

| Phase | Frames | Composition misses | Submit wall s | GPU intervals s | Damage MP | Painted MP | Background MP |
|---|---:|---:|---:|---:|---:|---:|---:|
| Spawn | 249 | 152 | 52.64 | 51.41 | 399.6 | 638.9 | 255.8 |
| Actions | 1,021 | 415 | 160.46 | 154.59 | 1,589.1 | 2,962.1 | 1,201.9 |
| Animations | 5 | 5 | 2.52 | 2.49 | 35.8 | 66.9 | 31.7 |
| Idle | 80 | 53 | 1.19 | 1.05 | 20.4 | 33.2 | 0 |

Pixel sums use frame IDs for `frame-paint-area` arg0 and `scene-cover` arg3 matched to `frames.jsonl`. Upload, BLIT and per-clip overlap summaries use trace timestamps. Spans crossing phase boundaries can fall in different bins. The paint-area counter counts tile overlap and excludes some decorations. Frame 1598 spent 14.014 of 15.345 s in generic GPU scene intervals and just 2 ms on surface uploads. Generic intervals are not dedicated background timers.

### Repeated damage

The CPU specialist flagged overlap. A separate join of all frame IDs confirmed 45 action frames with 328 clips and 65.81 MP minimum overlap, calculated by summing the excess of each frame’s total clipped area over 7,372,800 pixels. These frames recorded 83.587 s submit and 64.19 s generic GPU scene intervals. Of those, 43 frames had one clip above 7.1 MP. Spawn had 14 such overdrawn frames with 24.98 MP excess. A high submit cost can come from contention. Treat the overlap as an area bound only.

`packages/wm/wm-gpu/src/coalesce.rs::paint` already searches for repeated damage on small lists with large rectangles. Above 16 rects the linear merge may leave a large rectangle following earlier clips that it covers. Investigate GPU-only removal of wholly contained clips after this fallback. Preserve order and keep one of any duplicates. More aggressive merging into a bounding box whose area costs no more than existing clips might repaint previously undamaged holes. Require differential captures with blur, translucent overlays, scrolling, animation, outline edges, monitor seams, display-only decorations and repair damage. Leave `wm-core::Damage`, callbacks and texture-upload damage unchanged. Check small-update CPU and previous fragmented-damage tests.

### Opaque animated images

Group `surface-scene` by preceding `scene-cover` on the main thread. In actions, BLITs with flags 80 (opaque format, animated, scaled, no reduced alpha or rounded outline) covered 168.54 MP. In animations they covered 13.3 MP. For each clip sum the positive difference between the largest such image scissor and that clip's total already occluded area. This conservative overlap indicator gives 90.7 MP in actions and 10.7 MP in animations before eligibility checks. It is not a predicted gain.

- `render/visibility.rs::covers` rejects any visual. Keep general visibility rules intact and investigate a GPU-only proof in `render/gpu/occlusion.rs::Visible::compute`. Use the actual `Placement::of` intersection of image, content, tile and scissor. Never infer cover from the static layout tile while moving.
- Restrict to available opaque-format textures at full effective opacity. Exclude capture-hidden, filtered, overlay, rounded, missing textures, translucent, unsupported transforms and clips outside content. Preserve existing fragment bound. Keep the image's own draw and subtract only from lower layers and background.
- Differential pixel tests at frozen progress values must cover translated and stretched visuals, clips, stacked overlaps, fade reversals, rounded and transparent edges, vacated areas, capture exclusion, preview layers, and reveal after animation. Preserve every callback, transition and frame cadence.

## Other opportunities and exclusions

- Partial opaque declarations may save underdraw on unscaled stationary SHM clips. Full declarations cover only 29,280 Firefox child pixels in crossing. Large clips have unknown alpha. Intersect individual declared rectangles conservatively. Never fill gaps by using their bounding box.
- Hidden full uploads look unpromising. Join upload spans to the next headless submission and compare its GPU scene IDs. In actions 955 of 956 full uploads had a same-frame scene interval, and 4,304.4 of 4,305.6 MB were pinned. Resizes change dimensions frequently. In idle, four animated clients account for all 123 uploads (247.6 MB) with 123 staging hits. Treat this as a loaded idle phase.
- The end snapshot reports 732.1 MB of Vulkan surface textures and 129.0 MB of parked unscaled pixels on a separate surface. The three largest textures belong to 11, 160 and 162. All three are texture-only. Discarding them could destroy the only copy. Investigate lossless eviction only after measuring repeated lifetimes, restoration latency and memory pressure.
- Crossing had 33 upload-free two-handle frames. Settle had 11 more then 97 single-handle frames at +1.587 to +1.721 s. `render/animation/indicator.rs` arms 1.6 s and `advance_fades` damages the changed 160×3 handle via `outline.rs`. Scheduling belongs to the latency specialist.

## Geometry and frame-order cross-checks

In all 45 over-canvas action frames the largest rectangle comes last. Its area uniquely determines 5069×1440 in 26 frames, 5069×1426 in 10, 5083×1440 in four and 5106×1440 in two when restricted to positive integer dimensions within the output. There are 283 earlier clips. The trace lacks their coordinates. Use a single linear retain of wholly contained earlier rects if release geometry proves frequent containment. The 16-box repair optimization in `712deb029` deliberately kept fragmented lists on the linear path. Preserve the existing gap and fragmented controls. For actual animated candidates, the CPU specialist independently counted 464 BLITs with flag 80 in actions. They all require treating scaled XRGB sampling as opaque. An unscaled-only rule would miss this case.

The latency specialist’s ready-event lookahead could affect which surface commits contribute to each draw. Among GPU completion handlers, 90 of 1,021 in actions and 94 of 249 at spawn were followed by timer token 5. This ordering does not prove the token was already ready. In `render/gpu/callbacks.rs`, the tick with no pending GPU frame delivers committed callbacks. With work in flight it drains only completed watermarks. Reordering a timer before submission could prematurely acknowledge newer, dirty commits. Test both independent and shared output clocks, fake KMS, direct scanout and recovery. Confirm a successful completion sequence increment before lookahead and no recursive drain. Retain the pre-dispatch serial, dirty state, pre-draw capture setup, input flush, completion ordering and mandatory draw after one handler. In actions, 102 of 527 client handlers immediately following completion exceeded a refresh, so one token alone cannot guarantee timely submission.

## VRAM retention cross-check

Join `memory.snapshot.json` texture owners to their last `surface-storage` in the mixed trace. All 103 live textures (732.13 MB) were mapped and lazy with zero main and parked image lengths. Of these, 89 had scaling. Last explicit visibility change was hide for 76 textures (518.07 MB), show for 23 (211.41 MB), and absent for four (2.65 MB). Textures 11 and 160 each retained 129.05 MB after hides around 31.6 and 19.3 seconds before the trace ended. Every texture had a scene BLIT in the last minute. Of 535 paired hide/show transitions, 134 lasted ≥60 seconds and 116 of those were lazy at both endpoints. Surface 22’s 128.98 MB CPU parked image was committed while hidden. No texture for 22 or nonzero retired texture allocation appeared in the end snapshot.

`render/gpu/retention.rs::keep_texture` preserves lazy images as their only copy. `render/gpu/compose.rs` uploads hidden lazy updates to release pending staging, while deferring ordinary hidden uploads. `state/scaled/texture.rs` requires native texture dimensions to recover lazy contents. The eight explicit readbacks transferred 51.43 MB in 25.64 ms elapsed, six for previews and two for SHM transitions. Forcing readback trades device allocations for host pixels and risks reveal latency, particularly when a hidden window is still updating. No leak established.

Hardware-only follow-up with low present confidence: [VK_EXT_pageable_device_local_memory](https://docs.vulkan.org/refpages/latest/refpages/source/VK_EXT_pageable_device_local_memory.html) and [vkSetDeviceMemoryPriorityEXT](https://docs.vulkan.org/refpages/latest/refpages/source/vkSetDeviceMemoryPriorityEXT.html) permit relative residency hints on supported drivers. A lower priority does not guarantee reclamation. Check actual device-local allocations, extension and feature support, restore priority on exposure or preview and compare native pressure, residency, readback counts and reveal tails before considering changes. Preserve unsupported paths.

## Bounded consolidation check

For each action frame, use the `scene-cover` arg3 frame ID and positive arg0 areas. Filter to at least two clips, total area above 7,372,800 and largest area within 131,072 pixels of that canvas. The 32 matching frames have 221 clips, all with the largest last. Replacing those clips by their bounding union saves at least 43,036,854 scissored pixels in aggregate, since no bounding union can exceed the canvas. At most 2,162,880 previously outside the largest rect could be painted across those frames. No GPU blur, backdrop or capture readback interval matched the 32 IDs. These are geometric bounds only. They do not predict elapsed time, CPU, texture work or number of surface BLITs.

- Preserve original capture and swapchain damage. In `Renderer::merge_dirty`, `capture::record` precedes `erase_indicator` and `gpu_repair_damage`. The latter marks other images with true damage before adding repairs. Apply any bounded merge just after `coalesce::paint` and before replacing state dirty rectangles. Keep `coalesce::UPLOAD` unchanged. The compositor uses the same merged vector later for upload scratch, so do not retain references.
- Use actual union area versus summed clip area and the largest rectangle. Never apply the bound to a list containing out-of-bounds inputs. A linear pass can collect all three values. Restrict to fragmented lists to preserve `712deb029` repair behavior. Test thresholds and same-area ties. Include an unchanged fragmented control with distant gaps.
- `effects::prepare` must see the final paint list so its stale cells cover newly repainted holes. The scene initializes each clip with background or an opaque contributor and then draws translucent surfaces in order. Validate opaque coverage cutoffs, scaled SHM, translucent edges, animated tiles, rounded corners, layered blur, HDR and SDR tuning against a fresh full reference. Keep overlay exclusions, DMA imports, held SHM, upload order, release fences, frame callbacks, and commit history intact. No client buffer access should bypass `compose.rs` preparation.
- Exclude active software sprites initially. `cursor::sdr_sprites` and `cursor::shown` clip per damage rectangle, so duplicate blending after the main scene could change edge pixels. Exclude active capture and display-only veil until verified. Readback follows original damage, while `mirror_damage` consumes the final list. Compare clean capture and displayed output separately on both native and emulated scanout.
- For multiple outputs, require a single output containing the entire union or separate proof of correct clipping across seams, gaps and mixed SDR/PQ. Test every rotating scanout image with `WM_TEST_IMAGE_AUDIT` and compare against complete reference frames. Hardware cursor-only eligibility and true per-output scheduling must not change.

## Exact-coverage alternative

For the 32 bounded action frames, the 189 earlier clips cover 45,199,734 pixels including 33,207,367 of background, 458 foreground BLITs over 31,402,733 image pixels and 94 visit-only entries. Every earlier BLIT's surface ID also occurs among that frame’s final foreground BLITs. Every frame includes a filtered surface flag, even though no GPU blur spans were emitted. A late bounding union must not expose unprepared backdrops.

The 32 final rectangles span the entire 1,440-pixel height. Their widths are 5,069 (26), 5,083 (4), and 5,106 (2). For each earlier area A, enumerate positive integer heights h up to 1,440 dividing A exactly with w=A/h ≤5,120. No feasible w exceeds the final rectangle’s width F in any of the 189 cases. The final rectangle therefore cannot split an earlier clip across opposite sides. The unavoidable overlap of a candidate is h × max(0, w + F − 5,120). Summing the minimum for each A gives 35,366,652 pixels of guaranteed overlap, positive for 181 of 189 clips. The weaker area-only check max(0, A + 1440 × F − 7,372,800) guarantees 32,141,043 pixels. Both bounds concern geometric scissor area only.

Prefer testing a scene-only alternative that preserves exact requested coverage. Subtract the last clipped rectangle from each earlier clip. Drop empty remainders, keep a single surviving piece, and retain the original clip whenever two or more pieces would increase draw count. Preserve final rectangle and order. The existing `libs/platform/scale/src/rect.rs::Rect::subtract` returns stack-backed pieces. This plan adds no new pixels, preserves damage for effects, capture, mirror, sprite blending, PQ, KMS and callbacks, and avoids changing upload geometry. Restrict changes to the main scene paint path and compare fresh-reference bytes including partially transparent surfaces, textured corners, actual movement, layer previews, effects, capture and monitor seams. Existing `frame-paint-area` and `scene-cover` must describe actual painted clips while `compose-damage` remains the compositor’s requested coverage.

Independent geometry model: enumerate all 150 positive rectangles of a 5×4 canvas, then all 22,500 ordered pairs. Model the existing subtraction order (above, below, left, right) and fall back to the original earlier rectangle when more than one fragment remains. Pixel-set union and subset checks passed for all pairs. There were 2,450 covered, 4,550 trimmed and 15,500 unchanged cases. This checks mathematical coverage only. No product build or rendered comparison was performed. In future tests, preserve the original full-image viewport of `scene::blit` when narrowing the scissor. Keep `paint_whole` unchanged for offscreen layers.

Across the whole mixed capture, the same conservative full-height or full-width proof covers 44 frames and 55,006,013 pixels. Looking for the best *later* clip instead of just the final one gives the identical lower bound on both the action interval and the whole run. This argues against a quadratic search. In `scene::paint_region` use the last visible clipped damage as the subtractor without changing original state. A single rectangle should bypass subtraction, and identical clips must preserve one final draw. `outline::visit` intersects strips and rounded spans with each clip. `banner::draw` and `scene::blit` use the original viewport. Verify that narrowing does not change z-order when `visibility::top_cover` selects a newly sufficient opaque layer ahead of ghost or preview passes.

## Animated coverage prerequisites

All 464 flag-80 calls used scaling, so excluding every scaled texture would leave no observed opportunity. For SHM uploaded via `render/gpu/lazy.rs::texture`, `libs/platform/sys-vulkan/src/vk/texture.rs` swizzles XRGB alpha to ONE and `pipelines.rs` clamps sampling to the edge. `quad.rs` already chooses opaque BLIT for uploaded opaque texels at unit opacity without rounded styling. External DMA images and layers use separate bindings. Keep them out of the initial proof. Reject missing textures using the renderer's own eligibility logic and exclude solid, HDR, rounded, filtered, hidden, excluded and non-unit-alpha surfaces. For moving tiles, `render/animation/path.rs` sets Move and Slide opacity to 100 and permits an explicit clip on Slide. Always clip against `visual.visible()` as well as the actual placement, never static tile coordinates. Restrict changes to GPU main scene visibility, since `visibility::occluder` is also used during blur propagation. The CPU specialist found only 57 of the 1,021 action frames included flag 80. None of the five slowest did. This narrows expectations to animation workloads.

## Release guard and low-load texture review

The CPU specialist’s early guard in `State::release_uploaded_pixels` is equivalent by inspection for `surface.lazy || !surface.mapped`. A lazy surface already fails the transition. An unmapped surface always fails `texture_gate` on HIDDEN. `native_pixels_held`, `texture_matches`, corner eligibility and capture queries are read-only. Preserve the remaining texture gate and native storage, solid rows, row epoch and SHM recovery-source invalidation when a transition succeeds. Mapped visuals can still draw even when no static tile exists. Never apply this guard to the actual commit or upload loop. `retire_shm_copies` must still run after successful recording to tie held attachments to the completion fence. Confirm release optimization before considering a change.

In mixed focus A/B and cursor A/B there were no surface uploads. Upload preparation still took 25.17 ms across 523 frames and 5.99 ms across 297 frames, medians 13.85 and 14.48 µs. A shortcut based solely on visible damage would be unsafe. `upload_commits` drains pending work for hidden lazy textures, and staged copies precede held client pages. Symbolizing WM thread 4 in `wm.cpu.json` against the matching bench-fast executable (executable LOAD VA minus file offset 4096) gives three of 1,741 stacks under `upload_commits`, two under texture Retention, and 27 under `configure_texture`. Of the latter 22 included texture construction or initialization during spawn and actions. No clear support for skipping the no-upload pass.

All 1,397 full uploads match the byte extent of the latest same-ID attached image. A model using consecutive full uploads per ID, with each changed format and size returning the previous image to a one-frame pool, finds only 23 matching requests among 956 action full uploads in the immediately following frame. Only 20 were at most 2 MiB. This ignores binding, linear sampling and held references, and lacks retirements from destruction. It estimates compatibility only. Reusing an in-frame retirement is unsafe because current commands may still reference it. Reassignment across clients would require strict initialization of every texel before sampling, preservation of descriptor format, alpha and filter, fence completion and a bounded memory policy. Keep this option low priority.

## Scene-only clipping audit

The [Vulkan scissor test](https://docs.vulkan.org/spec/latest/chapters/fragops.html#fragops-scissor) evaluates framebuffer sample coverage. `vk/canvas.rs::set_area` takes viewport from the original area and scissor from the clip separately. `scene::blit` uses the full image viewport. The ghost path uses the same placement and scissoring. `tile_preview::paint_zone` computes its rounded shape before intersecting each piece. `session_shades` and `veil_areas` intersect rectangles with constant colors. These paths preserve sample locations when a scene clip shrinks. Keep post-paint software cursor, clean capture, mirror and HDR output damage consumers on their original clip list. Additional differential tests must check that every overlapping pixel's last clip starts with a valid background or opaque contributor. Do not elide the last clip itself.

## Reproduction

From the checkout containing the captures, run the analysis script with each capture directory as the sole positional argument. The script is `scene_trim.py` in the cycle research directory. It accepts `--phases FILE` for a relocated phase table. It streams compact WM trace events and counts only frames in `frames.jsonl`. It rejects multiple outputs, nonpositive or rotated geometry, nonzero origins, a mismatched reported canvas, trace drops and inconsistent clip totals. Output columns count recorded frames, matching scene frames, frames exceeding one canvas, frames with a near-canvas last clip, the full-height subset, single-remainder candidates, positive minimum overlap cases and guaranteed repeated pixels.

```sh
python3 .codex/optimization/cycle-1/research/scene_trim.py .target/stress/disk-check/20261213T010045Z-v5337lau
python3 .codex/optimization/cycle-1/research/scene_trim.py .target/focus-gap/firefox/20261213T010006Z-l0m6xttm
```

| Scope | Recorded | Scene | Over canvas | Full-height bounded | Single remainder | Positive | Minimum pixels |
|---|---:|---:|---:|---:|---:|---:|---:|
| Mixed actions | 1,021 | 1,021 | 45 | 32 | 189 | 181 | 35,366,652 |
| Mixed focus | 523 | 523 | 0 | 0 | 0 | 0 | 0 |
| Mixed cursor | 297 | 297 | 1 | 1 | 4 | 3 | 831,618 |
| Mixed idle | 80 | 80 | 0 | 0 | 0 | 0 | 0 |
| Mixed all | 2,353 | 2,348 | 62 | 44 | 234 | 213 | 55,006,013 |
| Firefox all | 325 | 325 | 0 | 0 | 0 | 0 | 0 |

The mixed trace has one scene ID outside the frame file. Four Super+W frames and one Dashboard frame have no matching scene summary. Do not extrapolate to these rows. Synthetic 5×4 input with earlier area 8 and final area 16 gives a four-pixel guarantee. Six negative cases checked absent output, duplicate outputs, offset, rotation, invalid width and changed canvas.

## Secondary command batching idea

Of 477 partially occluded action clips, 189 on 129 frames report open areas with no possible rectangular shape fitting any feasible damage dimensions. Therefore each requires multiple background rectangles. The current `scene::paint_rects` calls `frame.overwrite` for each one. The Vulkan [vkCmdClearAttachments](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdClearAttachments.html) API accepts an array, and `vk/display_overlay.rs` already batches same-color clears. Consider pooling up to eight unchanged background pieces within a single clip before the first surface draw. Preserve piece order, bounds, layers and clear color. Avoid crossing intervening draws or capture boundaries. This only targets recording overhead. No timing benefit was demonstrated.

## Candidate verification paths

- Use `packages/wm/wm/tests/journey_window_handle_damage.rs` for float toggles, retile, workspace slides, resizing behind glass and outline comparisons. The journeys check settled markers, so add differential images at fixed mid-animation progress for the candidate.
- Exercise `packages/wm/wm-gpu/tests/readback.rs` sparse gaps and overlapping captures. It compares retained capture to the canvas, and can early-return without Vulkan. Confirm the software device actually ran before counting a pass.
- Cover independent outputs and cache replacement with `libs/platform/sys-vulkan/tests/vk_blur.rs`, exclusion patches and reset with `vk_capture.rs`, and newest-commit ordering and pending pixels with `vk_commit_copy.rs`. Add journey coverage through `journey_capture_exclude.rs`, `journey_hdr_capture.rs`, `journey_hdr_veil.rs` and `journey_hdr_mixed_tuned.rs`. These existing controls do not establish parity for the new scene iterator by themselves.
