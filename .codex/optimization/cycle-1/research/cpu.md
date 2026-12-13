# CPU and RAM · Cycle 1 preflight

Base `303c0d169a54aacc85c8de7069f05d0af913042a`. No selected area, attempts, gains or failed rounds. The only shared entry at preflight was GOAL.md. Refresh the shared log and coordinate selection with the lead after profiling.

## Evidence and limits

`scripts/dev/dev just start` failed at line 32 with `nix: command not found`. The fallback at line 53 reported `exec: nix: cannot execute: Is a directory`. Neither just nor cargo was on PATH. The host exposed CPUs 0–4 with quota 400000/100000, a 16 GiB cgroup memory limit, readable /proc/self/smaps_rollup, taskset and strace. perf was absent. These observations describe the environment only. No product samples were collected.

## Ranked hypotheses pending attribution

| Priority | Candidate | Potential impact | Complexity | Confidence | First test |
|---|---|---|---|---|---|
| 1 | Eliminate obsolete idle service deadlines at their source | High if sustained across idle hours | Medium | Medium | Attribute idle wakes by PID and timer, compare active to quiescent transitions. Verify event delivery after reactivation. |
| 2 | Release retained per-window working sets after churn | High if post-close anonymous PSS grows | Medium | Medium | Repeat map, focus and close sequences. Compare per-mapping PSS after equal quiet periods against live heap bytes. Distinguish shared client pages and allocator fragmentation. |
| 3 | Reuse callback bookkeeping across frames | Medium if allocation or syscall cost is measurable | Low | Low | Count per-frame allocations and timer operations. Coordinate with latency specialist before reserving this area. Check callback order, destruction, throughput and tail latency. |

## Sources and implications

- [Linux proc documentation](https://docs.kernel.org/filesystems/proc.html) describes Pss_Anon, Pss_File and Pss_Shmem in smaps_rollup. Sample the rollup outside timed intervals and use smaps to identify mapping owners.
- [Powers et al., Mesh](https://arxiv.org/abs/1902.04738) shows how fragmentation can increase resident memory even after objects are freed. Compare live heap and page occupancy before attributing retained memory to a cache.
- [Sway output.c, pinned lines 94–191](https://github.com/swaywm/sway/blob/afc2d54e3cd3fac0b1bfa49b6fe797f8e34b56ee/sway/desktop/output.c#L94-L191) reuses a lazily created timer tied to buffer destruction, with immediate callback delivery when no delay applies. Check lifetime costs without changing Stilra pacing.

## Resume

After shell recovery and exclusive access, pin the approved CPU set and current integrated revision. Run `STILRA_BENCH_PROFILE=release scripts/dev/dev just bench-idle`, then `just bench` and `just bench-stress` under the same wrapper and profile. Save repeated control distributions and separate profiling runs. Compare service and WM CPU, wakes, PSS and retained memory with the team’s matched latency and rendering results. Select only a measured, unclaimed cost. Never treat missing telemetry as zero.

## Exploratory evidence after Nix recovery

Bench-fast only, private positional SHM and lavapipe. No baseline registration, accepted optimization, product edit or experiment clock. Shared journal checked. The GPU agent owns SHM changes. The latency agent owns dispatch. Read artifacts under the integration checkout.

- `.target/stress/disk-check/20261213T010045Z-v5337lau` on 100 planned windows with disk-backed fixture. The report warns 11 unconfirmed windows, 45 unconfirmed placements and only 3/50 overlapping intervals. No release qualification. Actions cost 57.34 WM CPU seconds in 201.03 s and end at 1286.3 MiB PSS. Settle 1183.9 MiB. Idle ends at 1067.5 MiB, with 1.16 s CPU in 2.01 s, 123 commits and 80 frames. This is active client traffic.
- Grouping `wm.cpu.json` samples by TID gives 11,925/15,291 software Vulkan worker, 1,741 WM main and 906 SHM copies. Actions alone yield 7,937/1,120/754 respectively, idle 151/27/18. The report attributes 3.864 s of 4.553 s copy-thread work and 2.99 s of 4.126 s Wayland client work to a syscall whose displayed caller is portable read. Treat this as proxy-dependent. Resource and CPU profiler threads account for 562 and 98 samples. Four Files sessions have no CPU samples. No Task Manager in this workload.
- Memory snapshot `report.md` 1094.1 MiB WM PSS including 734.5 MiB allocation fd (214 maps), 45.2 MiB client SHM, 123.0 MiB parked unscaled #22, 0.3 MiB row scratch. The parked copy may be authoritative while hidden. `state/lazy.rs:131–181` guards release on upload freshness and reader constraints. Never drop it merely because pixels appear duplicated. The distinct phase PSS numbers and sampled memory snapshot have different observation times.
- `.target/focus-gap/firefox/20261213T010006Z-l0m6xttm` 32 within and 32 crossing motions. WM CPU 0.26 versus 0.55 s. Vulkan worker covers 40/44 and 89/98 samples, then 107/117 during settle. Near 1.537 and 3.538 s, 27,820 KiB of +28,960 KiB WM PSS is SHM. Quiet pools release over 2–4 s, so 2 s settle does not prove a leak. Separate Task Manager PID 21 `report.json` idle_budget.cpu top self samples from sparkline.rs lines 146,150,155,169 including inlined iterators total 23/64 at 199 Hz (18 transpose + 5 fade). Do not count caller totals again.

### Re-ranked CPU and RAM opportunities pending qualification

1. Task Manager graph paint, high local impact, modest complexity and high confidence in exact-byte testability. `libs/toolkit/ui/src/widgets/sparkline.rs:145–155,167–173` transposes both coverage layers column-by-column and fades fill separately. Try 16-column blocks with contiguous destination stores and exact f32 fade in the transfer. Reuse masks and preserve antialiasing, clipping, strip generation and graph cadence. `layout.rs::metrics` and `paint/cards.rs::plot` at 2170 logical width, scale 138/120 give plots 470,471,470,472,472 pixels wide ×55 or 129,525 pixels per layer. Field stress does not exercise this app. Require a separate matched Task Manager replay as well as full shared regression checks.
2. Task Manager backdrop, medium-to-high RAM impact, modest complexity. `paint.rs::draw` → `paint/performance.rs::backdrop` → `libs/toolkit/ui/src/painter.rs::fill_pixels` → `shapes.rs:193–233` caches an all-255 unrounded mask for each physical size, e.g. 3,524,352 bytes at 2496×1412 until 512-key turnover. If verified, directly blend clipped radius-zero fill rows with the existing `libs/toolkit/raster/src/canvas.rs::blend_solid` operation. Retain all rounded masks, ring and frost behavior. Compare partial clips, nonzero origins, odd strides, empty areas and translucent blending with the current mask path.
3. WM cleanup under high client counts, smaller but measurable potential, high correctness risk. Main-thread sampled get_object stacks reach `state/lifecycle/cleanup.rs:22,40` in 20 samples each via addr2line first WM source frame. Every client dispatch scans output and surface state. Consider explicit destroyed-resource and disconnected-client notifications only if exact lifetime and role-loss semantics, display teardown, 100-window client churn and callback cleanup are provable. Do not bypass liveness checks on an inferred heuristic.
4. Parked CPU images are the largest plausible RAM target. Low confidence until per-surface read and damage evidence proves the texture complete, recoverable and free of in-flight readers. Coordinate with GPU before any claim.

### Pixel and measurement gates

Untimed independent Python coverage model of 16-column blocked transpose matched scalar transpose followed by fade in 280 cases, 4,341,348 output bytes, SHA-256 `71753bc7272c191266b7ff6e79ff00b97b5df8b1009bbd8ab0600a902323478c`. Loop heights 1,18,22,38,48,55,56,96,107,186 then widths 1,7,8,9,15,16,17,255,256,257,470,471,472,1208 then fade false,true. Input byte at x*h+y is (197*x+97*y)%256. Round each arithmetic operation to f32 via ctypes.c_float. At height 55 integer division differs from the original in 25/14,080 cases including row 19 coverage 165 → 107 in f32, 108 in integer arithmetic. This checks an algorithm only. Require byte-exact Rust reference tests, odd dimensions, one pixel, gaps and nonfinite samples plus existing sparkline, strip and graph repaint tests at 1×, 1.15× and 2× before acceptance.

Proposed 12 unchanged pairs and 12 matched AB/BA interleaved pairs per fixed replay. Ordered paired differences 3rd through 10th give 96.14% distribution-free median interval under independent pairs. Require lower bound above unchanged-pair 95th absolute difference percentile and max(2%,20 ms) CPU or max(1%,1 MiB) PSS. Freeze scope, command, target and regression tolerances with lead before selection and require independent reproduction and all shared gates. No measured improvement yet.

Additional sources include [GNOME System Monitor graph painting](https://github.com/GNOME/gnome-system-monitor/blob/d464bed88296cf219564e28a1232d151f801ab50/src/load-graph.cpp#L376-L392) for static background reuse and clipping and [Algorithmica matrix transposition](https://en.algorithmica.org/hpc/external-memory/oblivious/#matrix-transposition) for locality. Avoid caching dynamic chart states across motion or resize.

### Attribution follow-up

In the disk diagnostic, 11,921 of 11,925 worker TID 11 stacks traverse libvulkan_lvp.so. All 123 idle client-commit events are from wm-bench IDs 163/168/172/179 with 30/30/31/32 respectively. Their PIDs 1727/1743/1778/1794 match the four 11.3 MiB active SHM holders. The final parked CPU copy of #22 is 7548×4272 at timestamp 2823029351.931 µs. Its last Vulkan texture gauge was only 4340×2456 at 2782929506.640 µs. There is no matching GPU duplicate evidenced. Deprioritize dropping this storage.

## Mixed trace review on 20261213T010045Z-v5337lau

### WM cleanup

The first executable mapping in `wm.cpu.json` corresponds to the bench-fast PIE. Resolve each PC in that mapping with `addr2line -Cfe` using VA = PC − mapping base + file offset + 0x1000 (ELF RX LOAD difference). Of 1,741 WM main samples, 73 had a lifecycle cleanup frame, about 367 ms at 199 Hz. First WM frames include 23 at output retention and 29 at surface/role liveness. Of these 73 cleanup stacks, 72 include run.rs:239, the return site in the ordinary client dispatch arm. Duplicate role_taken/prepare scans are a weak target.

`state/lifecycle/cleanup.rs:16–48` uses object_info for output, device, surface and role checks. Wayland-backend 0.3.17 `rs/server_impl/client.rs:105–119,392–398` clones map objects and checks ID serials. A move to destroyed callbacks alone risks stale output bindings because server-side destruction queues notifications and `common_poll.rs:81–104` skips pending destructors on an empty event batch. If a standalone experiment is justified, investigate output invalidation by `Dispatch::destroyed` after a successful nonempty client batch only. Preserve pending::note, complete direct cleanup for server destruction, idle/zero-dispatch cleanup, role loss, client disconnect and display shutdown. Test same numeric ID reuse across client lifetimes, release within a batch and loss of all surfaces. Existing checks include `output_bindings_can_outlive_all_surfaces` and `losing_a_role_keeps_the_surface_and_callbacks_until_object_destruction`. With only ~116 ms at the output-retain site over a 311 s capture, defer unless a release trace reproduces a larger share.

### Finished staging cache policies

Read-only demand model, **not an allocation measurement**. Match every positive `commit-copy` path 2 event to the next `surface-storage` event on the same ID with change 1. All 1,325 matched. Keep the 694 ending with lazy bit 9 set on 23 surfaces to isolate likely staging copies (other path 2 events include full PixelStorage replacement). Sort by request time, use one bucket per request for aggregate bytes, round up to powers of two from 64 KiB to 1 MiB then whole MiB, keep the largest spare per surface, reuse when in [request, 4×bucket] and reset age on reuse. For the cap variant evict least-recently-used spares. Integrate retained capacity over time from first to last request. Model action-only requests independently from a cold cache. See `libs/platform/sys-vulkan/src/vk/commit_pool.rs:14–119,154–188` and `packages/wm/wm/src/state/{lazy,shm}.rs`.

| Policy | Hits / 694 | MiB requested on misses | Peak MiB | Time-weighted mean MiB | Action hits / 357 | Action misses MiB |
|---|---:|---:|---:|---:|---:|---:|
| 3 s spare window as used today | 638 | 546 | 124 | 8.77 | 308 | 449 |
| 2.5 s for spares ≥16 MiB only | 638 | 546 | 110 | 7.96 | 308 | 449 |
| 2 s all sizes | 637 | 587 | 110 | 6.77 | 308 | 449 |
| 1 s all sizes | 624 | 818 | 110 | 4.31 | 296 | 639 |
| 3 s plus 64 MiB total spare cap | 626 | 835 | 62 | 7.49 | 296 | 738 |

The model assumes immediate recycle, no ownership overlap, no texture loss before expiry, no shared free list, no split rects or inline commits. These assumptions differ from actual asynchronous staging. The 122 observed upload-staging gauges peaked at 124.56 MiB and ended at 8.5 MiB. The apparent peak match is insufficient to validate the model. Keep existing policy unless paired measurements with real GPU fences support changing it. The 2.5 s variant is exploratory and may overfit this single replay. Eight observed texture requests comprised six preview and two SHM readers. None targeted #22, whose 123.01 MiB parked pixels remained mapped, non-lazy and scaled for the last 37 s. Do not remove the authoritative pixels.

### Independent GPU cross-review

Join scene-cover arg3 and frame-paint-area arg0 to frames.jsonl frame for action frame_ns in [2615762702010,2816796060176). All 1,021 frame IDs matched. Total damage 1,589.10 MP, open background 1,198.30 MP, painted 2,951.92 MP, summed submit spans 160.456 s. These counts sum rectangles and may repeat pixels. 45 frames have summed damage above 5120×1440, at least 65.81 MP overlap with 83.587 s associated submit. In 28 frames summed background alone exceeds the screen, at least 34.74 MP overlap with 62.443 s associated submit. The 20 costliest submit spans total 81.737 s. These associations do not measure background cost or predict savings.

`wm-core/src/damage.rs::add` rejects incoming contained rectangles but keeps existing contained ones for non-fullscreen additions. Prefer verifying geometry and pruning contained paint rectangles only in `render/gpu/scene.rs::paint_region` before changing shared damage or visibility rules. Check equal rectangles, partial overlap, clipping, animated transforms, rounded corners, layered transparency, blur, capture exclusion, preview overlays and first/last visual frames. Keep client damage, input, callbacks and capture semantics unchanged. Coordinate this with GPU ownership.

### Animated occlusion bound

Group surface-scene after each scene-cover and before frame-paint-area by action frame ID. 464 calls with flag 80 (scaled full-opacity XRGB animated foreground) total 168.535 MP across 57/1021 frames. Limiting the eligible sum per scene-cover to that damage's open area gives at most 165.543 MP before overlap and the open-piece limit. These 57 frames have 25.972 s of elapsed submit, only two of the costliest 20, none of the top five. Excluding scaled draws removes all observed candidates. Require exact animated placement's tile, image, content and clip intersection, guaranteed backing, no effects or partial opacity, no capture exclusion, overlay, rounded or filtered coverage. Coordinate with GPU. These bounds cannot predict driver savings.

### SHM costs during action input waits

Aligned with latency's 440 disjoint waits in `wm.trace.json`. Use thread 1 pointer-dispatch arg1=1, nonzero arg0 and timestamp in [2615762702.010,2816796060.176) µs. Wait is [min((arg0+1)×1000,ts),ts). Match enclosing event-handler token for each thread 1 shm-rows span and intersect elapsed spans with the waits. Thread CPU for each whole row operation is arg3−1 ns when arg3 is nonzero. Below 64 KiB the recorder omits CPU. No proportional assumption on partial intersections.

| Handler | All handler overlap s | Overlapping row operations | Row overlap s | Full row span s | Recorded full row CPU ms |
|---|---:|---:|---:|---:|---:|
| Wayland 2 | 4.57895 | 408 | 2.7911 | 2.7955 | 599.64 for 358, 50 tiny unknown |
| Fence u64::MAX−1 | 2.31583 | 31 | 1.0628 | 1.1328 | 93.34 for 31 |

Match enclosing commit-copy surface to preceding surface-buffer dimensions and format on the same ID, compare to prior attachment, then join surfaces.identity.json. The 768 KiB to <1 MiB Wayland band has 162 records. All are wm-bench fills. 138 route 5 full changed geometry images total 117.2 MiB, 1.6230 s overlap and 256.36 ms CPU. 136 pitched cases contain 13,044 rows. Remaining 24 route 4 same-geometry fills total 20.1 MiB, 18.9 ms overlap and 8.42 ms CPU. All 31 fence rows are ≥1 MiB, route 5, pitched, full changed geometry wm-bench with 10,220 rows. By comparison the 256–768 KiB Wayland route 5 cohort has 19 Files and 15 foot full changed geometry copies, 18.99 and 6.11 ms CPU respectively. Across the whole action phase, not just waits, the 323 Wayland route 5 copies in 768 KiB to <1 MiB were all from wm-bench (444.96 ms CPU).

The 1 MiB threshold in `state/shm_copy.rs:52,369–375` applies to summed lazy clipped damage. `state/shm_copy/start.rs:98–158` uses that same threshold for new/resized full images, with 256 MiB held-work cap and no prior in-flight copy for that surface. The 18 Wayland route 5 full images at or above 1 MiB overlapped waits when 7 or 15 copy records were held. All 31 fence cases also had outstanding records. Counts do not prove the byte cap or per-surface limit was reached. 102/138 sub-MiB new images in the target band already had outstanding copy records. Moving work risks adding queue latency.

For large changed geometry images `state/shm.rs:81–119` skips solid detection, then `handlers/surface/shm.rs:60–78` uses Mapping::copy_rows. The positional fixture performs one pread per pitched row. Production batches 32 rows in `libs/platform/sys/src/memory/mapping.rs:267–308`. For the 136 pitched sub-MiB cases the ideal counts are 13,044 positional reads versus 504 native vector batches. For fence rows they are 10,220 versus 336. This does not model faults, retries or CPU speedup. Worker route 4 uses a separate packed 128-row batch in production. Sealed borrow route 3 does not require the positional fallback. Keep the shared threshold unchanged. If representative native evidence warrants a trial, separate only the full-image threshold from lazy copies and row hashing. Test timing, cancellation, stale size, clipping, release, memory pressure and queue contention, preserving all data and lifetime guards. No row comparison change proposed.

### Lower-risk main-thread candidate

`state/lazy.rs::release_uploaded_pixels` computes image size and `native_pixels_held` before checking lazy status. The bench-fast executable confirms an unconditional call at 0x289a6c before the conditional at 0x289a75. Of 1,741 WM main samples, 63 stacks include [0x2899c0,0x289c00), with 27 direct samples and 21 in `native_pixels_held`. The current release binary has no separate symbol, so re-check optimized release code before targeting this.

Consider continuing early on `surface.lazy || !surface.mapped`. The existing condition already excludes lazy surfaces. The mandatory HIDDEN gate at line 141 always excludes unmapped surfaces. Keep the remaining release and damage checks, texture readiness, capture protection, native pixel swap, solid rows and hash invalidation unchanged. No row comparison edit. Of 12,888 action surface-storage sample rows (change 8), 12,050 meet that early exit (93.5%). Pre-action 4,236/4,980 and post-action 712/716. These are periodic state samples rather than counts of actual per-frame checks. Verify release compiler behavior and samples first. Test detached and unmapped, hidden mapped with pending damage, lazy native and plain, stale upload, fresh upload and capture-active surfaces for identical pixels, row hashes and callback state. A low-risk alternative to replacing liveness scans, subject to ownership clearance.

Release code-shape follow-up. Integration's pre-existing `.target/release/wm` inlines release_uploaded_pixels into Renderer::draw. Decoded DWARF lines and objdump show size loads at 0x4ddc47 and 0x4ddc59, native and parked data inspection at 0x4ddc66–0x4ddcc8, lazy only at 0x4ddcca or 0x4ddd25, texture_gate at 0x4ddd48. Re-resolve addresses for later builds. This is not a qualifying release run. The bench-fast 63 release-loop stacks by cohort are 50/1120 main samples in actions, 8/355 spawn, 2/27 idle, 2/4 recovery and 1/13 cursor. No focus samples in this loop. In actions, 479 of the 838 remaining state samples last reported Hide. That alone cannot exclude visible animations. If moving the full HIDDEN predicate ahead of the pure native image inspection preserve visual.is_some() as a shown surface, and keep the original gate for all other consumers. The simpler lazy/unmapped check avoids coupling to animation visibility.

Preflight release LTO also confirms the redundant inspection in `/workspace/stress-preflight/.target/release/wm`. Resolve Renderer::draw with nm -CS and disassemble [0x4dfe10,0x4e196e) with objdump -Cd. Size loads 0x4e0f37 and 0x4e0f49, native 0x4e0f56 and 0x4e0f61, lazy 0x4e0fba or 0x4e1015, texture_gate 0x4e1038. Check measured PCs against this image only if unchanged after the workload.

Separate Firefox focus replay PID 21 peak PSS was 34,671 KiB total and 23,600 KiB anonymous. The full-frame mask would account for 3,442 KiB if resident. The heap source grew only 52 KiB during capture, so test startup and resize steady states. There is no evidence for a growing leak here.

Validation details. `render/gpu/compose.rs:99–112` records Vulkan stages before the post-success release sweep. Compare main-thread CPU per successful submission in addition to whole-WM CPU, input delay and return-to-loop latency. Do not expect the compose span alone to move. A boolean model enumerating lazy, mapped, rect present, visual present, native pixels, main pixels and another active gate matched the current predicate for all 128 combinations (nine allow release). Real lifetime fixtures and release measurements remain required.

Task Manager tests include `paint/tests/trends.rs::first_available_rate_fills_the_card_without_leaking_past_rounded_corners`, rolling history interpolation and `paint/tests/trends/repaint.rs` partial repair. `tests/journey_performance.rs` checks history, pause, inspection and scrolling with a virtual clock. These behavior checks complement an exact-byte scalar oracle. The virtual-clock journey is not a substitute for matched release CPU replay.

### Backdrop correctness details

`libs/facade/app/src/frost.rs::paint` starts shape collection on every pass and stages collected glass geometry only on complete redraws. The 1×1 color probe in Task Manager graph_frame is therefore specific to partial paints. Copying that shortcut onto a complete repaint would publish only a 1×1 blur silhouette. Preserve `Painter::glass` and the logical surface rectangle, with any unrounded optimization confined to the subsequent `fill_pixels` composition after clipping. The existing `Canvas::composite` uniform 255 path calls blend_run → blend_solid, including the invalid-premultiplication fallback. Compare both ARGB bytes and `Widgets::frost_shapes()` for disabled, unavailable and supported frost, including transparent theme colors and negative-origin clips. Verify mask-cache pressure separately after repeated resize. No change selected.

Workload scope clarification. The 100-window mixed segment above contains no Task Manager client profile. The full default bench-stress command subsequently runs separate desktop and Firefox-pair stages (`tools/bench/src/stress.rs:180–191`). Each successful full run should therefore supply the Task Manager pair replay under firefox/. Use the matched PID, app ID and tile geometry. Compare client CPU over equal trace phases, graph activity counts and end-of-phase PSS. A --focus-only trial may diagnose the effect but cannot qualify a full run.

### Task Manager client-phase mix

In `20261213T010006Z-l0m6xttm`, join the Task Manager surface 2 surface-buffer-geometry arg2 damaged-pixel count and PID 21 sampled CPU timestamps to the exact phase bounds in firefox-focus.md. Stationary had 23 graph-band commits and five CPU samples. Within Firefox had 31 graph-band and one full commit, 12 CPU samples. Crossing had 11 full commits and 22 samples. Settle had 57 graph-band and two full commits, 21 samples. Graph band is 139,776 pixels (2496×56), full is 3,524,352 (2496×1412). The coarse samples.jsonl has only four PID 21 temporal snapshots. Do not compare raw crossing CPU to within-window CPU as an isolated graph microbenchmark.

One possible UI invalidation source is `runtime/protocol/input.rs` processing an Enter or Leave with unchanged Hit::None. Empty hover_rows falls through to `Client::handle`, which marks dirty even when there is no request. The diagnostic does not record exact hit values, so this is a hypothesis. Require event-specific reproduction and maintain cursor changes, menus, divider and query drags, stale tooltip repair, selection and animation deadlines. Do not generalize to same-row moves whose location can change a tooltip.

### Allocation alternatives to defer

Native scaling `state/scaled/gpu.rs::defer_resample` collects a temporary Vec of projected rectangles and allocates a boxed Swapped record. PixelStorage::default also initializes an Arc for lease tracking. No evidence that these allocations dominate. For a future isolated trial a one-to-one projection could rebuild the bounded Damage array in place: consume each old rectangle before calling add, which inserts at most one rectangle and therefore never overwrites a future input. Preserve clipping, original order, full-bound resets, contained-rectangle semantics and one-texel expansion. Require randomized equivalence against the existing ordered Vec path, including 64-slot saturation. Avoid coupling this to GPU damage geometry work or altering lease ownership. Do not select without allocator attribution.
