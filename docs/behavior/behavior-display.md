# HDR
- `stilra hdr on|off|toggle|status [OUTPUT] [--persist]` switches a running compositor over `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.stilra-ctl` (`$STILRA_CTL` overrides; mode 0600; absent for the greeter). Runtime override beats config and `--hdr`, survives reloads, never touches config unless `--persist` (writes `hdr = yes|no` to `output NAME { }`, then the config decides). Status per output: `mode`, `white` nits + source, `peak` (`-` in SDR), `hdr-capable=no (reason)`, `override=runtime`. Unknown or non-HDR-capable output: `err …`, exit 1, no state change; checks run before any change. `stilra hdr ab [SECONDS] [OUTPUT]` toggles every SECONDS (default 3) until interrupted. `stilra hdr white NITS [OUTPUT] [--persist]` sets the SDR reference white (80–1000) over config and EDID until the next config reload or restart; status shows `source runtime`; a KMS mode switch keeps it; `--persist` writes `reference-white = NITS` to `output NAME { }`. Headless switches per output with a re-description event to clients; KMS replans the connector and does one modeset (pause, resume), restoring the previous mode if it fails; nested has no runtime switch. On KMS status and commands name the DRM connector (`DP-1`), not `WM-1`; without KMS control `hdr` and `hdr white` refuse (`err`, nothing changes): encoding never changes without the modeset.
- `--hdr on` advertises BT.2020 PQ; defaults peak 1000, minimum 0.005. SDR content matches the same display in SDR mode: gamma 2.2, black 0 nits, white at `reference-white`, never tone-compressed (white at or below peak, roll-off knee above it). Sent `HDR_OUTPUT_METADATA` has MaxCLL = output peak and MaxFALL = reference white (`hdr-metadata = none` sends 0/0; `hdr white N` applies MaxFALL at the next modeset). SDR content is untagged, sRGB-tagged or wide-gamut-but-SDR: with `sdr-gamut = native` (default) untagged and sRGB-tagged surfaces use gamma 2.2 and the panel's EDID primaries and white with no adaptation, as the panel shows them in SDR mode; invalid EDID, `sdr-gamut = srgb` or an ICC profile (which wins) use colorimetric sRGB, and `vividness` applies only there. The pointer draws in software through the same transform. Only surfaces with HDR color (PQ, HLG, extended-range, luminance above SDR white) differ and pass unchanged. Preserve matching HDR, tone-map to output peak and blend in linear light. Incompatible effects or SDR outputs use the SDR path. HDR dumps are 10-bit PPM, SDR 8-bit.
- `output` tuning applies on reload: `reference-white` 80–1000 nits or `auto` (default; also `@default`) resolving config value, else EDID CTA desired max frame-average luminance clamped to 203–400 nits, else 300 nits, with the resolved value and source (`config`/`edid`/`default`) logged, in trace `output-color white= source=` and in profile `session.json` `output_color`; `sdr-gamut` `native` (default) or `srgb`; `hdr-metadata` `content` (default) or `none`; `vividness` 0–100 (default 0); `brightness` 10–100 (default 100, SDR reference white only); `night-temperature` 1700–6500 K, optional `night-from`/`night-to` (`HH:MM`, sunrise/sunset with latitude/longitude), `night-fade` default 30m.
- Keep capture untuned. Use supported KMS color properties or equivalent composed transforms; neutral tuning skips unnecessary conversion. Do not change hardware backlight from wm.

# Calibration
- `wm-calibrate` starts with an SDR match step: Left/Right move the HDR SDR white (80–400 nits, live) over a gray ramp and a test picture; compare with the same desktop in SDR mode. It saves `reference-white`. Then it adjusts paper white (80–400 nits), peak clipping and near-black. Left/Right adjust, Return advances/saves, Escape discards. Preview warns without HDR.
- Save `reference-white`, `peak`, `min` to `output`; `--config FILE` selects file, `--dry-run` prints settings.

# Color management
- `wp_color_manager_v1` v1 accepts named parametric descriptions with perceptual intent; commit color state with surface tree. Default/XWayland SDR sRGB; preferences follow output. Relative RGB maps reference white; PQ/HLG retain absolute luminance mapping.
- `output { icc = PATH }` accepts ICC v2/v4 RGB matrix/TRC and LUT profiles, reloads on change and rejects unsupported/unreadable profiles. SDR uses display response; HDR preserves PQ. Compose when hardware cannot implement the required transform.
- `wp_color_representation_manager_v1` commits alpha, coefficients, range and chroma location. Respect RGB errors and YCbCr matrices/ranges/siting; defaults premultiplied-electrical, identity, full range, unset chroma. Preserve 10-bit P010; repaint on representation changes. Scan out only compatible plane color properties.

# Scale
- `output { scale }`: multiples of 1/120 from 0.5–4; default host scale nested, otherwise 1. Named output overrides global.
- Surfaces follow greatest output overlap; layers use their output, descendants their root. Geometry/input use logical units; buffers, painting and damage use physical pixels. Round consistently; outlines are 2 logical px.
- Advertise integer `wl_output.scale`/preferred buffer scale rounded up, fractional preference ×120 and correct logical xdg-output geometry. Buffer scale/transform and viewport crop/destination apply on commit with protocol validation; retained buffers may change viewport without reattach.
- Native clients render at preferred fractional scale with viewport, or integer fallback. Reconfigure and repaint on scale change. Cursors scale with output under pointer.
- XWayland `xwayland-scale = native|upscale` (default native): native uses canvas pixels and primary-scale DPI settings; upscale uses primary logical scale and scales X buffers. Publish matching XSETTINGS/resources; reload live.

# Outputs
- `--outputs N` (headless/nested, 1–8) creates `WM-1`…`WM-N`. Named output settings: `enabled`, `scale`, `position = X,Y`, `mode = WxH[@Hz]`, `hdr`, `vrr`, `transform = normal|90|180|270|flipped|flipped-90|flipped-180|flipped-270`.
- Keep one workspace per visible output; focus existing destination instead of duplicating it. Preserve hidden workspaces on removal; restore lowest unused workspace on addition. At least one output remains.
- Move focus/windows across neighboring outputs; pointer crosses touching logical rectangles and slides along other edges. Respect transforms for native input; virtual input uses displayed axes. Layers reserve their own output, fullscreen fills its output, descendants share parent stacking.
- Publish enter/leave by overlap, update output globals on changes; panel/wallpaper follow topology. Per-output callbacks use local refresh or host feedback. KMS live single-output support; multi-output/rotation planning via snapshots and dry-run.
- Capture named output or output-local region in displayed orientation and correct scale, with local damage. Stop direct sessions when source geometry disappears/changes.

# Tearing control
- `wp_tearing_control_v1` hints apply on commit, default vsync. `allow-tearing = on` permits async only for direct fullscreen frames. KMS modesets stay synchronized; reject async safely and disable refused path.

# Presentation feedback
- `wp_presentation` v2 uses CLOCK_MONOTONIC and actual frame readiness: modeled flip headless fake clock, host completion nested, DRM timestamps/sequence KMS. Report unknown refresh under VRR/unsupported host; flags reflect actual presentation path.
- Schedule pending work against presentation deadlines; VRR submits available work without idle repaint timer. Deliver callbacks and feedback even on unchanged frames when requested. Discard replaced/unpresented, hidden or destroyed feedback; release callbacks on destruction.
- `wp_fifo_v1` barriers clear on frame completion; `wp_commit_timer_v1` timestamps set earliest eligibility. Synchronized surface groups apply atomically after all readiness/timing constraints. Captured hidden toplevels get callbacks/feedback at stream cadence.

# Explicit sync
- Advertise `wp_linux_drm_syncobj_manager_v1` v1 only with timeline support. Validate objects, dma-buf and acquire/release points; state commits with buffer and synchronized descendants.
- Wait for readiness through device fences or epoll, not blocking CPU. KMS uses `IN_FENCE_FD`; GPU sampling waits on device. Queue dependent commits in order.
- Signal release only after all display, rendering, copy and cached/queued ownership ends; release superseded unapplied buffers immediately when safe. Still send `wl_buffer.release`.

# Linux DMA-BUF
- `zwp_linux_dmabuf_v1` v4 advertises LINEAR XR24/AR24/XB24/AB24/XR30/AR30 and NV12/P010/YUYV/YU12, plus supported tiled modifiers. Validate even YCbCr dimensions, planes, offsets, stride and descriptor limits (256 per client).
- Advertise real import/scanout capabilities. Preserve fences/lifetime; prefer in-place GPU sampling or scanout, else synchronized CPU/GPU copy. Safely fall back for unsupported/lost devices.
