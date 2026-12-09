# WM optimization plan (from owner profiles.zip, git_rev 1094690)

## Context
Owner profile (120 Hz, 5120x1440, vulkan) shows:
- 12/608 frames missed; flip stage ~10 ms.
- Upload is 94% of compose at p99 (worst 13 ms).
- Firefox sends 170 commits/s and causes 2484 wakes/s.
- Most surfaces are held twice (CPU copy + texture; wallpaper 28+30 MiB).
- Files fully re-uploads every frame.
- 24 MiB of software blur backdrops are held while on vulkan.
- The resource sampler costs 3.1% of a core.
- Auto dumps fire on "frame exceeded four refresh periods".

Three static-read audits (pacing, uploads, profiler) located the causes below. They are code reads, not measurements, so each workstream starts by confirming its cause from the owner's trace or a journey.

Goals:
- 0 missed frames in normal use.
- Upload p99 <2 ms.
- Lower RSS and wakeups.
- The profiler no longer distorts what it measures.

## Workstreams (Sonnet workers, medium effort, auto, own outcome branch, one bounded task each)

### WP1 Pacing, which drives the missed frames. Start now.
Files: `packages/wm/wm/src/backend/kms/{timing.rs,draw.rs,dispatch.rs}`, `render/gpu/kms.rs`.
1. **Lead sample.** The adaptive lead sample (`timing.rs:86-90`, `draw.rs:131`) measures only wake + CPU compose. Add GPU completion: the fence-signal time from the `dma_poll` fence-ready handler or the `gpu-done` timestamp, minus the deadline. Raise the clamp at `timing.rs:44,48` from period/2 to about 0.7×period. The p99 sum is wake 1.7 + compose 2.3 + GPU 1.5-2 ≈ 6 ms, against a 4.17 ms cap. Fix the `timing.rs:11` doc comment.
2. **Diagnostics.** Split wake delay from compose in the demand stats. Check that `LATENCY_GRANT` (`frame_trace.rs:61-69`) actually gives the loop thread RT/nice: a 1.7 ms timerfd wake p99 suggests it does not. Name tokens 6, 7, COMPLETE+2, COMPLETE+3 and WIRE in `profile/evidence.rs:23-45`.
3. **Cursor-only fast path.** When `dirty` is empty, no swapchain image is stale and only the cursor moved, re-commit the shown framebuffer with cursor-plane properties only. Skip `gpu.draw`, the swapchain acquire and `IN_FENCE_FD` (`draw.rs:95-124`). This removes up to ~120 GPU frames/s during mouse motion.
4. **Frame callbacks.** Stop sending frame callbacks to surfaces fully occluded on a visible workspace (`timing.rs:180`, `state/frame_callbacks.rs:13-22`, coverage from `render/gpu/occlusion.rs`).

Deferred: two flips in flight or a second Vulkan slot (`draw.rs:72` pending gate, `vk/submission.rs:118`). Only if the reprofile still shows misses after WP1.

### WP2 Uploads and CPU copies. After S1b merges, because S1b overlaps on shm/upload.
Files: `state/lazy.rs`, `state/scaled/gpu.rs`, `render/gpu/lazy.rs`, `handlers/surface/{viewporter.rs,compositor.rs,color_management.rs}`, `output/scale/surface.rs`, `libs/platform/sys/src/vk/{upload.rs,staging.rs}`.
1. **Lazy-gate instrumentation first.** Add a lazy-gate failure bitmask and a client-damage-vs-buffer-area counter per surface in the profile, so every step below is confirmed rather than assumed.
2. **`texture_only_ok` color check.** `texture_only_ok` (`state/lazy.rs:36`) requires `color.is_none()`. Instead, accept a color description equal to the default sRGB description. Firefox and GTK set one, and that keeps their CPU copy alive.
3. **Native-scaled surfaces.** Make native-scaled surfaces (wallpaper) lazy-capable (`state/scaled/gpu.rs:121-196`). This drops the 28 MiB double hold.
4. **Fractional-scale damage.** Fractional-scale and viewport damage turns into WHOLE_BUFFER (`output/scale/surface.rs:178-181`, `viewporter.rs:55-93`, `compositor.rs:119`). This is the likely cause of Files re-uploading every frame. Map buffer damage through scale and viewport instead, rounding outward. Also handle `render/damage.rs:44-75`: rect LIMIT overflow should become a bounding union, not full-surface damage.
5. **Staging.** Pool staging buffers (FREE_BUFFERS=1 → a small size-bucketed pool, `staging.rs:18-100`). Use the pinned host-pointer zero-copy (`render/gpu/pinned.rs`, `vk/host_pixels.rs`) where the import is supported.
6. **WM-16 (queued).** Folds in here: an oversized buffer skips upload instead of forcing software rendering.

Deferred: async upload on a transfer queue. Only if upload p99 is still >2 ms after steps 2-5.

### WP3 Commit coalescing. After S1b; can run in parallel with WP2 (different files).
Files: `handlers/surface/{subsurface_commit.rs,linux_dmabuf_fence/ready.rs}`, `state/commit.rs`.
- For unfenced, untimed commits with no new callbacks, keep only the latest state until the repaint and release superseded buffers.
- Batch fence-ready wakes to one per loop iteration.
- First confirm per surface id from the `surface-queued` instants whether Firefox's 170/s comes from desync subsurfaces.

### WP4 Profiler and memory overhead. Start after P1 merges (P1 touches `profile.rs`).
Files: `libs/support/trace/src/profile/{resources/sampler.rs,recorder.rs,lane.rs}`, `packages/wm/wm/src/profile.rs`, `render/gpu/capture.rs`, `render/effects/*`, `main.rs:140`.
1. **Sampler.** Move the per-thread `task/*/status` reads to the 1 Hz heavy tick (`sampler.rs:228-250`). Skip processes whose stat did not change. Read client RSS from `statm`. Rescan DRM fds every 30 s.
2. **Capture fence.** Do not watch the capture fence every frame just because profiling is on (`capture.rs:49-52`). This removes ~56 wakes/s and an observer effect on timing.
3. **Dump off the loop thread.** Move `collect()` + sort and the `frames.jsonl` render to the dump worker. Pre-copy only the State fields on the loop thread. `finish()` must no longer block the loop. Without this, an auto dump likely causes the next misses.
4. **Software blur cache.** Reset `state.backdrop` when `gpu.software` flips back to false (`render/gpu/kms.rs:52`). Do not prewarm CPU blur while a GPU compositor is active (24 MiB).
5. **Rings.** Use a smaller per-component ring default (16 MiB for non-wm processes). Grow lanes in fixed chunks above 16 MiB. Fix the TRC-01 `clamp(256, cap)` panic (`lane.rs:26`).

Excluded: the Vulkan "canvas" is one of the 3 swapchain images, not an extra buffer. Keep triple buffering.

## Second pass: edge cases each worker must cover
- **WP1 lead:** with VRR on, the lead is unused, so the VRR path must stay unchanged. The software renderer has no fence, so keep CPU-only samples. The higher lead must decay back when the load drops (input latency). With mixed HDR or a capture forcing software compose, the GPU term is absent.
- **WP1 cursor fast path:** do not take it when any of these holds:
  - the software cursor is active;
  - a capture or screencast needs the cursor in frame;
  - any swapchain image has stale damage;
  - HDR output stage or a banner is showing;
  - a mode change is in progress.

  The cursor plane must still update on hotspot or image change.
- **WP1 occlusion throttle:**
  - Keep sending callbacks to surfaces that are partially visible, captured, or under a translucent or blurred surface above them.
  - Resume callbacks on the frame the surface becomes uncovered, with no stall.
- **WP2 lazy:**
  - Readers that need CPU pixels must still materialize on demand: screenshots/capture, CPU blur, software fallback, GPU loss recovery.
  - An HDR or non-sRGB color description keeps today's path.
  - A GPU device loss must not lose surface content.
- **WP2 damage:** fractional scales of 1.25/1.5/1.75, viewport crop and scale, and buffer_transform rotations. Rounding must never under-damage, and there must be no visible tearing or stale pixels.
- **WP3:** keep frame-callback and presentation-feedback order exact per commit. Keep `wp_fifo` barriers and commit-timing constraints. Superseded buffers are released in order. Synchronized subsurfaces keep parent-commit semantics.
- **WP4:** dump contents must stay the same (only the thread that renders them moves). The lanes owned by the control thread still need loop-thread access: snapshot clone on the loop thread, render on the worker. Small `STILRA_PROFILE_RING_MIB` must not panic.

## Verification
- Each worker's gates:
  - `scripts/dev/dev just lint`;
  - `just test-crates -p <touched crates>`;
  - the relevant journeys on software and vulkan: windows, panel-dock, files, hdr-switch, and the profile-case journey (P1) for WP4.
- Unit tests only for paths no interaction can reach (lead clamp at the extremes, lane clamp with a tiny ring, damage rounding at an overflowing LIMIT). No synthetic tests (verification.md).
- Each worker reports before/after numbers from a headless `stilra-profile` capture of the same journey: compose/upload p99, wakes/s, RSS per category, sampler CPU %.
- Lead squash-merges in this order: WP4, WP1, WP2, WP3. I re-run the combined test-crates and journeys on main.
- Final: an owner test build plus an owner reprofile in the same session, then a before/after table:

  | Metric | Before |
  |---|---|
  | Misses | 12/608 |
  | Upload p99 | 13 ms |
  | Firefox wakes | 2484/s |
  | Wallpaper RSS | 58 MiB |
  | Backdrops | 24 MiB |
  | Sampler | 3.1% |

  Not verifiable here: amdgpu kworker flip timing and real 120 Hz misses. Only the owner reprofile proves those.
