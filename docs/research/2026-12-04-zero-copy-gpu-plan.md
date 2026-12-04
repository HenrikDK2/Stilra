# Plan: zero-copy first, then a GPU compositor (software renderer kept)

The judges split: one picked the GPU compositor, the other zero-copy first. This plan uses the GPU compositor as the end state and borrows zero-copy first's order. Direct scanout and dmabuf land first, then the renderer.

## 1 Recommendation

1. Add linux-dmabuf v4 and wp_presentation, plus primary-plane direct scanout behind `--scanout auto|off` (off by default until your hardware run passes).
2. Add a Vulkan renderer on our own FFI. It is loaded with dlopen on the render node, never takes DRM master and loads no implicit layers.
3. The GPU renderer composites in SDR encoding and then PQ-encodes, the same order as the spec. The software renderer stays the pixel reference, the fallback and the `just test` default.
4. Never read GPU memory from the CPU (measured 14–22 MB/s). Dumps and fallbacks always go through a GPU copy.
5. `--renderer auto` switches to the GPU only after `just bench` shows a win on every row (Phase 5 rule).

## 2 Expected gains per row (EST = estimate, M = probe measurement)

| Row (5120x1440) | Today | Plan |
|---|---|---|
| Fullscreen opaque dmabuf | 1.03 ms headless; KMS about 2.3 ms EST (adds the 1.24 ms BAR write, M) | scanout: 0.02–0.2 ms CPU, 0 B copied EST |
| Composited dmabuf, effects off | 1.03 ms, 112 ms/s | 0.15–0.3 ms latency, 6–10 ms/s EST |
| Sealed shm, full damage | 1.03 ms | about 1.2–1.3 ms latency (PCIe bound, M 1.13 ms DMA), CPU about 0.05 ms EST |
| Unsealed shm, full damage | 1.03 ms | about 2.4 ms headless EST, a loss. Software stays the renderer until measured. |
| Effects on | 2.74 ms, 241 ms/s | 0.3–0.5 ms, 8–15 ms/s EST |
| HDR full frame | 5.6 ms wall, 42 ms CPU | +0.038 ms GPU (M) |
| Small damage, focus | 44 µs | +20–40 µs submit cost EST, a possible loss |
| Key, idle | 13 µs, 0 | unchanged, 0 wakeups |
| Startup | about 8 ms | +15–45 ms (M 13–44 ms init) unless init runs off the main thread |
| Binary | 2.03 MB | +250–330 KB EST |
| PSS | 86.9 MiB | +15–25 MiB with Vulkan loaded. No drop while the software fallback buffers stay resident. |

Bench must confirm:
- the KMS output-write-inclusive row;
- the GPU wake penalty;
- RADV idle threads;
- lavapipe flow time;
- the 28 MiB memcpy baseline, which needs its destination named: 0.52 ms into ordinary memory, 1.05 ms into WC GTT.

## 3 Architecture

**Components (unsafe code only in wm-sys):**
- `sys/dmabuf.rs`: SYNC, EXPORT/IMPORT_SYNC_FILE, udmabuf, and the exporter name from fdinfo `exp_name`.
- `sys/drm/prime.rs`: PRIME import and ADDFB2 with modifiers, with a refcounted GEM handle map.
- `sys/vk/*`:
  - a loader that disables implicit layers before the pixel pool spawns any thread (or uses direct driver loading);
  - device pick by render-node dev_t;
  - const size and offset asserts on every FFI struct;
  - images and memory that expose no CPU read.
- In the compositor:
  - `handlers/linux_dmabuf*` and `handlers/presentation.rs`;
  - `render/planes.rs`, a pure planner;
  - `gpu/*`, the renderer;
  - `backend/kms/{scanout,gpu_target}.rs`.

**Data flow per frame:**
1. Client commit.
2. Get the acquire sync_file (EXPORT_SYNC_FILE).
3. Planner.
4. Then one of:
   - scanout: the client fence is the plane's IN_FENCE_FD;
   - GPU: one scissored pass per damage rect, then the render fence is IN_FENCE_FD (KMS) or an fd on epoll (headless);
   - software: today's path.
5. The previous buffer is released after the replacing flip completes.

**Decision rule, checked in order each frame:**
1. **Scanout** when all of these hold:
   - `--scanout auto` is set;
   - the top surface is an opaque dmabuf that covers the output at opacity 100;
   - nothing is above it;
   - format, modifier and colour match the plane;
   - the cursor plane is accepted;
   - the modifier is not on the blacklist.
2. **GPU renderer**, when it is active and the device is ready.
3. **Software.** It may read only CPU-resident sources:
   - shm;
   - dmabufs whose exporter is system memory (udmabuf, iGPU GTT);
   - GPU dmabufs, only after a copier pass into a page-rounded, sys-owned anonymous `MAP_PRIVATE` buffer, borrowed only after its fence signals.

Unknown exporters are treated as GPU exporters. With no GPU device, only LINEAR is advertised for system-memory buffers.

Renderers are never switched per frame. The design that alternated per frame needed linear BAR images (84 of the 256 MiB BAR per output) and CPU reads of VRAM. A static small-damage CPU threshold is a leftover, to be tried only after measurement.

## 4 Feature coverage

- **Tiling and floating:** the same Scene and Damage code. A float or popup above a fullscreen window forces composition.
- **Effects:** the spec formulas in shaders, with a blur cache per window. A ±1 LSB tolerance (±2 for blur and frost) is checked against the software output.
- **HDR:** LUTs come from wm-color. PQ and HLG surfaces get BT.2390 tone mapping. A fullscreen PQ surface that matches the output is scanned out.
- **VRR:** the existing commit-generation logic is unchanged.
- **XWayland:** drop `-shm` (switching to glamor) only when GPU modifiers are advertised.
- **Wallpaper and banner:** shm. A sealed wallpaper pool goes through udmabuf.
- **Screenshots and dumps:** a GPU copy into host-cached GTT. screencopy is a leftover.
- **Tests without a GPU:**
  - udmabuf client buffers, which skip cleanly when the ACL is missing. A plain memfd is never passed as a dmabuf.
  - `--planes` fake caps on headless.
  - The trace events `scanout` and `composite`.
  - A `WM_TEST_GPU_LOSE` hook.
  - Lavapipe GPU flows run as a separate suite until they are shown to fit the 0.5 s per-flow budget.

## 5 Risks and containment

- **FFI layout bugs:** size asserts, plus a validation layer in the devshell.
- **Foreign DCC images:** the copier must take queue-family ownership from `VK_QUEUE_FAMILY_FOREIGN_EXT` before reading.
- **Default feedback tranche:** plane IN_FORMATS ∩ {XR24, AR24, XR30, AR30}, validated lazily. On import failure, send per-surface feedback without that modifier.
- **Fences:**
  - A fence that never signals holds only that surface's commit.
  - Imported fds are capped per client.
  - Release on disconnect.
- **Scanout rejection:** fall back to composite and blacklist the modifier. Scanout stays default-off until your hardware run.
- **Device lost:** fall back to software and re-import. This is why the frame and pixel buffers stay resident.
- **Implicit layers** (Steam, LSFG, fossilize): disabled before any thread starts.
- **Lifecycle** (VT switch, buffer destroyed in flight): framebuffers and imports are freed only after the last fence.
- **Line limit:** keep hooks to one line and put logic in new files.

## 6 Slices (dependency order; ★ = can start now)

1. ★ **S0 docs (lead):**
   - ADR 0003;
   - phase1 batch: dmabuf, release order, fence policy, `--scanout` and `--renderer`, trace events;
   - hardware-test checklist.
2. ★ **S1 sys-dmabuf** (`sys/dmabuf.rs`, `sys/drm/prime.rs`). Publish an API stub on day 1. Acceptance: udmabuf round-trip flow.
3. ★ **S2 vk-core** (`sys/vk/{loader,ffi/*,device,cmd,sync}`). Acceptance:
   - layers off;
   - device picked by dev_t;
   - the example reports init time and PSS.
4. ★ **S3 wp_presentation** (`handlers/presentation.rs`). Flow: presented and discarded events.
5. ★ **S4 bench** (`crates/wm/bench`):
   - udmabuf client mode;
   - output-write-inclusive row;
   - memcpy destinations labelled;
   - baselines before any renderer lands.
6. ★ **S5 shaders** (`sys/shaders`, freshness lint).
7. **S6 linux-dmabuf protocol + software import** (after S1):
   - `handlers/linux_dmabuf*`;
   - exporter classification;
   - flows for validation errors, release and partial damage.
8. **S7 planner + headless** (after S6): `render/planes.rs`, `--planes`. Flows: scanout, a popup forcing composite, HDR match, disconnect.
9. **S8 KMS scanout** (after S1, S7): `backend/kms/scanout.rs`, IN_FENCE_FD, blacklist. Sandbox: compile and headless only.
10. **S9 copier** (after S2): `sys/vk/external.rs`, foreign ownership transfer, sys-owned host buffer. This enables GPU modifiers and the XWayland `-shm` drop.
11. **S10 GPU renderer core** (after S5, S9): `gpu/*`, `--renderer`, lavapipe parity flows.
12. **S11 effects, S12 HDR, S13 KMS GPU targets** (after S10).
13. **S14 device-lost fallback** (after S10).

Bench scope for every slice: the rows it touches, before and after `just bench quick`.

## 7 Needs your hardware run

- Scanout acceptance for each DCC modifier at 5120x1440@120 (possible two-pipe split).
- IN_FENCE_FD flips.
- Cursor plane over a scanned-out window.
- VT switch while scanned out.
- VRR game.
- HDR mpv PQ scanout.
- GPU target modifier choice.
- The real KMS before/after bench, used to confirm the 2.3 ms estimate.