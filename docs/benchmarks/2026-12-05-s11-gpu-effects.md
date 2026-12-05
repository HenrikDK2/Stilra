# S11 GPU effects

Blur, frost and ext_background_effect regions on the headless Vulkan renderer. Backdrops are rebuilt from the surfaces below (as in software); each filtered surface keeps its blurred grid cells in an RGBA16F GPU cache, and only cells under changed backdrop are filtered again. Lavapipe frames match software within one level (gpu-flow `effects`, `nested`, `region`; tolerance two).

RADV on `/dev/dri/renderD128` (PCI 1002:744c), release builds of `2f51140b` (beside-rail Vulkan rows: `244f4f43`), base `e022fbe9`, serial runs under the bench lock, one run per row. Vulkan times run from recording to fence completion (`gpu-compose-ns`); software times are `compose-ns`. Machine load varied between runs: the Vulkan effects-off row read 1.64 and 2.79 ms p50 at 1080p in two runs.

## `scripts/bench/bench-effects` (terminal over photo wallpaper, `window { opacity 80%, blur 20 }`)

p50 / p95 in ms.

| Row | 1920×1080 software | 1920×1080 Vulkan | 5120×1440 software | 5120×1440 Vulkan |
|---|---:|---:|---:|---:|
| Effects off | 0.08 / 0.10 | 1.64–2.79 / 2.20–5.66 | 0.93 / 2.69 | 6.86–10.0 / 7.35–20.8 |
| Blur redraw | 0.92 / 1.13 | 1.99 / 2.89 | 6.83 / 12.9 | 8.78–15.3 / 9.32–20.0 |
| Blur, wallpaper fade | 65.1 / 115 | 2.37 / 2.94 | stalled (> 120 s alarm) | 11.9 / 17.3 |

Before the GPU cache (refilter per damage): Vulkan blur redraw at 1080p 6.22 ms p50.

## `scripts/bench/bench-panel-blur` (rail blur region)

| Row | 1920×1080 software | 1920×1080 Vulkan | 5120×1440 software | 5120×1440 Vulkan |
|---|---:|---:|---:|---:|
| Hover redraw p50 (µs) | 2.4 | 108.7 | 2.3 | 84.7 |
| Fading wallpaper p50 (ms) | 1.06 | 2.05 | 2.92 | 9.07 |
| Window beside rail p50 (µs) | 4.7 | 207 | 10.1 | 223 |
| Idle wakeups / 10 s | 3 | 8 | 1 | 2 |
| Compositor PSS (MiB) | 22.1 | 43.4 | 63.6 | 66.4 |

Window beside rail refiltered 0 frames after the region clamp fix (141 before, 278 µs p50 at 1080p).

## Findings

- The Vulkan per-frame floor (S10: upload, submission, fence wake) dominates small updates: hover and beside-rail frames cost 85–220 µs against 2–10 µs in software.
- Full refilters win on the GPU: the wallpaper fade under a blurred window is 27× faster at 1080p, and software stalls at 5120×1440.
- Blur pass cost is the next target: pass 0 reads four pixels per cell for every kernel tap, and every tap evaluates `exp`.
