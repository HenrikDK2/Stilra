# Roadmap

Each phase ends with flow tests and a `just bench` baseline. Latency and footprint rules from `phase1.md` apply to every phase.

| Phase | Outcome | Depends on |
| --- | --- | --- |
| 1 | Minimal tiling compositor: headless + nested, software rendering (`phase1.md`) | - |
| 2 | Hardware session: KMS, input devices, VRR | 1 |
| 3 | XWayland and global key pass-through | 1 (Wayland part), 2 (daily use) |
| 4 | HDR and color management | 2 |

Phases 2-4 are in progress in parallel with 1: pure parts (`wm/color`, `wm/display`) first, integration after Phase 1 lands.

## Phase 2: hardware session and VRR

- In-house kernel interfaces in `wm/sys`: DRM/KMS atomic modesetting, dumb buffers, evdev, VT/seat handling, udev-free device discovery.
- `backend/kms.rs`: page-flip driven frame loop, direct scanout of fullscreen client buffers (dmabuf import), hardware cursor plane.
- Rendering, by measurement: software compositing first; GPU through in-house EGL/Vulkan FFI when the frame budget requires it. 5120x1440 full-frame copy costs 1.9 ms median (`research/stack-evaluation.md`).
- VRR:
  - KMS `vrr_capable` / `VRR_ENABLED`; per-output policy `off | fullscreen | always` in config.
  - Frame scheduling: flip when the driving surface commits; cursor-only and background updates must not change the refresh cadence; rate floor to stay inside the panel's VRR range.
  - `wp_tearing_control_v1`: async page flips for surfaces that ask, fullscreen only.
- Measure: physical key-to-photon (high-speed camera or photodiode procedure documented), frame pacing jitter with VRR on/off, idle power wakeups.
- Exit: daily-usable session from a TTY; VRR verified on the 5120x1440@120 panel; baselines recorded.

## Phase 3: XWayland and global key pass-through

- Wayland apps first (no XWayland needed):
  - Config rules: `pass <combo> to <app-id>`; matching keys are delivered to that client without focus and are not consumed from the focused client unless `exclusive`.
  - No rule, no delivery: unfocused clients never see keys by default.
  - Then `xdg-desktop-portal` GlobalShortcuts over in-house D-Bus.
- XWayland:
  - Spawn `Xwayland` rootless on demand; in-house X11 wire client for the window-manager role (no `x11rb`): map/configure/focus, ICCCM/EWMH subset, clipboard bridge.
  - Same `pass` rules match X11 windows by class; option `xwayland-keys none | rules | all` (KDE-style legacy key visibility).
- Example target: Discord push-to-talk working unfocused, as Wayland or X11 client.
- Exit: flow tests with a Wayland and an X11 listener receiving a passed combo while another window is focused; latency of the pass path within noise of normal key delivery.

## Phase 4: HDR and color management

Goal: HDR outputs stay in HDR permanently; SDR content looks exactly as it does on an SDR display; HDR content is shown at its intended luminance; no mode switches, flicker or manual toggling.

### 4.1 Color model (pure, `wm/core`)

- Describe every surface and output by primaries, transfer function, reference white, min/max luminance.
- SDR default: sRGB primaries, gamma 2.2 decoding (not piecewise sRGB: avoids raised blacks and washed-out contrast), reference white 203 nits, user-adjustable per output.
- SDR gamut: colorimetric sRGB inside the BT.2020 container; no stretching to the panel gamut. Optional per-output "SDR vividness" 0-100 %, default 0.
- Blending in linear light; define alpha behavior for mixed SDR/HDR stacks.
- HDR content: PQ and HLG decoding; tone mapping to the output's peak with BT.2390 EETF using content mastering metadata; gamut mapping that preserves hue.
- Flow tests: headless PQ output; known SDR patches must produce expected 10-bit code values (sRGB white at 203 nits -> PQ ~0.58).

### 4.2 Output capabilities

- In-house EDID/DisplayID parser: HDR static metadata, colorimetry, luminance range, VRR range.
- KMS: `HDR_OUTPUT_METADATA`, `Colorspace=BT2020_RGB`, `max bpc`, 10-bit formats; fall back cleanly to SDR.
- Per-output overrides in config: peak luminance, min luminance, reference white (EDID is often wrong).

### 4.3 Protocols

- `wp_color_management_v1`: parametric descriptions, surface feedback (preferred description per output), ICC for SDR outputs if cheap.
- `wp_color_representation_v1` for YCbCr video.
- XWayland surfaces: always SDR sRGB.

### 4.4 Pipeline and performance

- Per-plane color transforms are the expensive part. Choose by measurement, in order of preference: KMS plane color pipeline offload, GPU shaders, SIMD software with LUTs.
- Fast paths: all-SDR desktop uses one precomputed LUT; fullscreen HDR surface matching the output goes to direct scanout untouched.
- Budget: no regression of focus latency p50/p99 beyond noise versus the SDR baseline; frame cost at 5120x1440@120 recorded.
- 10-bit or wider intermediate; dithering when the output is 8-bit.

### 4.5 Seamless behavior

- HDR state per output is static; apps entering or leaving HDR never retrigger a modeset.
- Screenshots and screencasts tone-map to SDR unless the consumer negotiates HDR.
- Brightness control scales reference white, not the PQ signal.
- VRR + HDR together verified (luminance flicker at low rates).

### 4.6 Calibration and verification

- `wm` calibration client: reference white, peak, black level test patterns; writes the per-output overrides.
- Verification: code-value flow tests (headless), on-panel checks with a documented procedure, colorimeter optional.
- Exit: SDR desktop visually and numerically matches SDR mode at the configured reference white; HDR video and a game render correctly; benchmarks recorded.

### Decisions

- GPU path: allowed through in-house FFI to system EGL/Vulkan in `wm/sys` when measurement shows software or KMS offload misses the frame budget. No Rust crates added.
- KMS plane color pipelines: used when the driver exposes them; never required.
- Night light and ICC interplay: after 4.6.
