# S10 headless Vulkan renderer

Software remains the default and the automatic choice. Lavapipe rendered the reference scenes within one 8-bit channel value. RADV missed the software latency and CPU targets at both output sizes.

## Rebased workload

Base `364483b`, compositor from `f7e2a59`. Same release compositor selected with `--renderer software` and `--renderer vulkan`. RADV used `/dev/dri/renderD128` (PCI 1002:744c). Sessions ran serially under the bench lock with effects off, wallpaper, seed 17 client content and 120 Hz callback pacing. Video uses full damage. Terminal uses line damage.

Numbers are medians across three quick runs. Latency cells give p50 / p99 in microseconds, eight measured commits per run. CPU/commit is mean compositor thread runtime over those commits, then median across runs. CPU ms/s comes from five 120-frame samples per run. PSS and process peak RSS are for one idle terminal over wallpaper. Driver bytes sum allocated GTT and VRAM once per DRM client after the terminal's first frame callback. Idle wakeups/s uses voluntary context switches during one subsequent second.

| Effects off | 1920×1080 software | 1920×1080 RADV | 5120×1440 software | 5120×1440 RADV |
|---|---:|---:|---:|---:|
| Video commit (µs) | 868.8 / 918.4 | 2,106.1 / 2,306.2 | 2,016.8 / 2,119.6 | 4,911.5 / 5,155.2 |
| Video CPU/commit (µs) | 877.6 | 1,503.8 | 2,223.5 | 3,187.2 |
| CPU under 120 Hz client (ms/s) | 105.5 | 162.1 | 266.5 | 398.2 |
| Terminal line commit (µs) | 36.8 / 42.9 | 232.5 / 239.4 | 41.9 / 48.1 | 254.6 / 264.3 |
| Terminal line CPU/commit (µs) | 41.9 | 106.0 | 45.5 | 121.8 |
| Idle wakeups/s | 0.0 | 0.0 | 0.0 | 0.0 |
| Idle PSS (MiB) | 34.2 | 66.9 | 114.8 | 127.0 |
| Peak RSS (MiB) | 36.5 | 77.1 | 117.1 | 137.1 |
| Retained GTT + VRAM (MiB) | 0.0 | 45.9 | 0.0 | 133.2 |

The software control sets the cost target. Video p50 budgets were 869 µs at 1080p and 2,017 µs at 5120×1440 (10.4% and 24.2% of an 8.33 ms frame). RADV used 2,106 and 4,912 µs (25.3% and 58.9%). The 120 Hz frame deadline was met in both quick p99 samples. CPU targets were 105 and 266 ms/s. Idle target was zero wakes/s. PSS and driver memory had no predeclared numeric cap. Peak RSS includes shared mappings. Driver allocation and PSS can overlap.

## Original fixed-base comparison

Software `3e8f07e`, Vulkan `a51e2f7` on that base. This earlier benchmark used synthetic full damage. The subsequent rebase changed the benchmark content and callback code.

| Effects off | 1920×1080 software | 1920×1080 RADV | 5120×1440 software | 5120×1440 RADV |
|---|---:|---:|---:|---:|
| Client commit (µs) | 391.3 / 414.4 | 1,325.3 / 1,357.0 | 1,406.5 / 1,596.9 | 4,782.7 / 5,830.3 |
| CPU under 120 Hz client (ms/s) | 46.2 | 97.7 | 211.1 | 416.6 |

## Design review and optimization handoff

- **Copies and ownership.** For ordinary packed shm damage, commit copies client rows into the surface's CPU shadow. Upload copies them into mapped coherent staging, then Vulkan transfers staging into the texture. Three transfers on a fully damaged frame exceed the one-copy target. Surface pixels and compact solid rows own the committed content needed for software fallback. The texture is a derived cache. Normal GPU presentation never maps the attachment. Explicit dumps copy it into host staging.
- **Change and skipping.** Placement and focus change quad coordinates or border color. Output scissors limit draws to dirty pixels. Texture upload damage accumulates across skipped frames. Hidden workspace surfaces defer uploads until visible. Unchanged images reuse their descriptors and storage. Fully covered mapped layers can still upload and draw behind opaque quads.
- **Memory.** The canvas owns one dedicated BGRA8 output, persistent upload chunks and visible surface textures. Replaced textures survive the submitting fence. Upload capacity stays at its scene high-water mark until canvas destruction. Damage tracking is released on surface teardown. Dumps own temporary staging for one transfer. The measured footprint includes context and driver allocations. High-water staging has no configured byte cap.
- **Wakeups and future paths.** Each GPU submission adds one sync_file to existing epoll. Frame callbacks use the existing absolute refresh timer only for pending work. The compositor submits surface IDs, viewport and scissor to the graphics API. S10 imports from CPU shadows. Direct-present selection and GPU-native dmabuf texture import remain follow-ups.
- **Where to profile.** Start at `gpu::Renderer::draw`, `gpu::scene::paint` and `stilra_sys::vk::Uploads::write`. Measure host copies and staging capacity, then compare occluded work and fixed submission cost on the terminal-line case. Keep software as the reference.

Run `nix develop -c just gpu-flow` for lavapipe frame comparisons, effects and HDR fallback, feedback and no-device auto. Run `nix develop -c cargo test -p stilra-sys --test vk` for rounded corner, border, texture, export and fence coverage on both drivers. Use `WM_BENCH_RENDERER=software nix develop -c just bench quick` and `WM_BENCH_RENDERER=vulkan nix develop -c just bench quick` for the focused comparison.
