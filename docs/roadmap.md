# Roadmap

Each phase ends with flow tests and a `just bench` baseline. Latency and footprint rules from `phase1.md` apply to every phase.

| Phase | Outcome | Depends on |
| --- | --- | --- |
| 1 | Minimal tiling compositor: headless + nested, software rendering (`phase1.md`) | - |
| 2 | Hardware session: KMS, input devices, VRR | 1 |
| 3 | XWayland and global key pass-through | 1 (Wayland part), 2 (daily use) |
| 4 | HDR and color management | 2 |
| 5 | Performance: lowest latency and footprint across the whole stack | 1-4 |
| 6 | Structure and maintainability review | 5 |

Phases 2-4 are in progress in parallel with 1: pure parts (`wm/color`, `wm/display`) first, integration after Phase 1 lands.

## Phase 2: hardware session and VRR

- In-house kernel interfaces in `wm/sys`: DRM/KMS atomic modesetting, dumb buffers, evdev, VT/seat handling, udev-free device discovery.
- `backend/kms.rs`: page-flip driven frame loop, direct scanout of fullscreen client buffers (dmabuf import), hardware cursor plane.
- Rendering, by measurement: software compositing first; GPU through in-house EGL/Vulkan FFI when the frame budget requires it. 5120x1440 full-frame copy costs 1.9 ms median (`research/stack-evaluation.md`).
- VRR:
  - KMS `vrr_capable` / `VRR_ENABLED`; per-output policy `off | fullscreen | always` in config.
  - Frame scheduling: flip when the driving surface commits; cursor-only and background updates must not change the refresh cadence; rate floor to stay inside the panel's VRR range.
  - TODO: implement `wp_tearing_control_v1`, double-buffer the presentation hint on surface commit, check atomic async-flip capability, and request PAGE_FLIP_ASYNC only for the visible fullscreen driving surface with an async hint. Fall back to a synchronized flip on rejection.
- Measure: physical key-to-photon (high-speed camera or photodiode procedure documented), frame pacing jitter with VRR on/off, idle power wakeups.
- Exit: daily-usable session from a TTY; VRR verified on the 5120x1440@120 panel; baselines recorded.

## Phase 3: XWayland and global key pass-through

- Implemented Wayland global keys: per-app pass rules, exclusive routing and default focus isolation (see [Config](phase1.md#config)).
- Planned: `xdg-desktop-portal` GlobalShortcuts over in-house D-Bus.
- Implemented rootless XWayland, X11 window management, text clipboard and class-based key routing. See [XWayland](phase1.md#xwayland).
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

## Phase 5: performance

Starts when the features in flight are merged. No new features. Work is driven by one ranked list, weighted by how often each cost occurs, top to bottom.

Goal: fastest compositor on the market, with every feature on. Frame budget is an alarm, never a target: fitting 8.33 ms is not done. Target per row: lowest achievable cost; benchmark against KWin, sway, Hyprland, niri on the same machine and beat each on every row where comparable. Architecture changes that cut cost (zero-copy dmabuf, direct scanout, overlay planes, GPU composition) are in scope when measured faster.

### Method

1. Measure every cost in the stack at 5120x1440@120 and 1920x1080, idle and under load: per-stage latency (input -> dispatch -> state -> compose -> present), CPU per frame and per event, memory per process/window/output, wakeups, startup, disk I/O, binary size by crate. Include wallpaper, XWayland, config reload, effects, floating drags.
2. Give each cost a frequency from a documented usage profile (`docs/benchmarks/usage-profile.md`): how often it occurs in a typical day of use. Examples: frame composition up to 120/s while content changes; key and pointer events hundreds to thousands per minute; focus change, window open/close, workspace switch a few per minute; wallpaper change per interval; config reload and startup a few per day; memory and idle wakeups continuous.
3. Rank by weighted impact = cost x frequency, with two overrides: anything that misses a frame budget or produces a visible stall ranks above everything else regardless of frequency; continuous costs (memory, idle wakeups) are weighted by time held.
4. Write `docs/benchmarks/cost-ranking.md`: one row per cost, sorted high to low. Columns: rank, cost, measured value, best competitor value, frequency, weighted impact, budget or floor, where (file/function), suspected cause, owner.
5. Take the top unowned row. Profile, fix, measure. Keep the change only if it wins beyond noise and regresses nothing. One commit per kept change, before/after in the message. Several agents may take different rows in separate modules.
6. A pass = work the list top to bottom once, then re-measure everything and re-rank. Record per pass in `cost-ranking.md`: the gain on each row and on the total weighted impact.

### Stop rule

First gate: every comparable row beats the best competitor measured on this machine (`scripts/bench-competitors`; lower cost, higher delivered rate). Phase cannot end before that. Then keep running passes until three consecutive passes each gain less than 5 % (on total weighted impact, and no single row improved by 5 % or more). Gains count only when they exceed measurement noise. Rows at a proven hardware or kernel floor are marked and excluded from the gain figure.

### Standing work

- Physical key-to-photon rig (photodiode or high-speed camera) next to the software proxies; record the gap.
- Tail-capable baselines: enough iterations and a quiet-run procedure for p99 noise under 5 %.
- Regression gate: `just bench` compares against the stored baseline and fails beyond noise; part of `just check`.
- Split every file in `scripts/line-limit-exempt` until the list is empty.

### Known candidates (to be ranked by measurement, not by this order)

- KMS path: evdev read to atomic commit, repaint scheduling before vblank, direct scanout and overlay planes, tearing and VRR for fullscreen, cursor plane.
- Composition: zero-copy client buffers (dmabuf), remaining second copy for nonuniform translucent surfaces, blur and color transforms, HDR via KMS color pipeline before GPU before software.
- Protocol and loop: allocations in wayland-rs dispatch, flush batching; in-house wire implementation if profiling puts wayland-rs on the critical path.
- Wallpaper: decode, scale, transition frames, memory peaks.
- XWayland: first-start time (57 ms), key delivery (27 µs vs 15 µs native).
- Footprint: memory per window and output, binary size (1.63 MB), startup, zero idle wakeups with every feature on.
- Worst case: many clients, hostile and slow clients, memory pressure, CPU saturation; realtime priority and CPU affinity for the compositor thread.

Exit: the stop rule is met; final before/after report in `docs/benchmarks/`.

## Phase 6: structure and maintainability review

Starts when Phase 5 meets its stop rule. Goal: future changes easier, fewer regressions, consistent with existing conventions. No features, no performance work.

### 1. Examine

Repository structure, module boundaries, crate and module dependencies, build and test setup.

Look for: tight coupling; unclear responsibility or ownership; duplicated logic; circular dependencies; oversized or hard-to-navigate modules (`scripts/line-limit-exempt`); inconsistent organization or conventions; gaps in tests or docs.

Weigh language, scale and established patterns. No new abstraction or tool without clear benefit.

Input: code quality audit backlog (`research/2026-12-04-code-quality-audit.md` section 5): mass blank-line fix, Python reformat, per-module readability refactors, burning down `scripts/quality-baseline` and `#[expect]` quality markers.

### 2. Report and plan (owner approval gate)

Findings summary plus prioritized plan. Per proposed change: problem, expected benefit, scope, risks. Nothing is implemented before the owner approves; unapproved items are dropped or deferred.

### 3. Implement

- Approved changes only, incrementally, one reviewable commit each.
- Behavior and public interfaces preserved unless a change is necessary and justified.
- Flows added or updated where they protect a boundary or prevent a regression.
- Docs and configuration updated with the change.
- Too broad or risky to do confidently: state the concern, recommend a smaller next step.

### 4. Verify and conclude

`just check` (lint, dependency policy, line limit, tests, release build), `nix flake check`, `just bench` against the Phase 5 baseline (no regression beyond noise).

Final summary: what changed and why it helps, checks run and results, remaining structural issues and risks.
