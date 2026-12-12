# HDR

Full HDR contract: signalling, content switching, gamut, luminance, monitor state, metadata, tuning and runtime control. Retrieve only affected sections for scoped work.

## HDR signalling and capability
- Default (unset): automatic KMS HDR (BT.2020 PQ, 10 bpc, XR30) requires EDID HDR block, PQ with static metadata type 1, BT2020RGB colorimetry, connector HDR_OUTPUT_METADATA and Colorspace BT2020_RGB, max bpc ≥10, primary XR30. Otherwise SDR: first missing item in status (`hdr-capable=no (reason)`) and log (`HDR not used (auto): reason`).
- `hdr = off|no` / `--hdr off` forces SDR; `on|yes` / `--hdr on` skips only three EDID checks (warnings), not connector/bpc/format checks. `hdr = auto` is content switching. Precedence: runtime `stilra hdr on|auto|off` > named output > common output > CLI > EDID default.
- Refused modeset: SDR, `SDR (HDR modeset rejected): reason`. Restore original HDR_OUTPUT_METADATA, Colorspace and max bpc on SDR/exit, including replans. Headless switches per output and re-describes to clients. KMS: one output, no hotplug or laptop HDR backlight control.

## HDR content switching
- `hdr = auto` (named/common output): HDR while visible mapped/placed overlapping surface has PQ, HLG, wider-than-sRGB or extended-range image description; SDR otherwise. sRGB/gamma 2.2 within SDR white excluded. Description counts even for dmabuf during SDR. Locked session has no visible HDR content.
- Enter immediately; leave 5 s after last HDR content; retry refusal after 30 s. Use runtime hdr on/off path (one KMS modeset), preserving SDR gamma 2.2/white. Incapable displays stay SDR. Clients without HDR descriptions (including Xwayland/gamescope without protocol, or clients that require HDR output before advertising HDR) stay SDR in auto.

## SDR gamut and HDR composition
- SDR: gamma 2.2, black 0 nits, white at SDR white, no tone compression (white ≤ peak, roll-off knee above white). `sdr-gamut = native` default uses panel EDID primaries/white for untagged and sRGB-primaries SDR, gamma 2.2, no adaptation. `srgb`: colorimetric sRGB→BT.2020; untagged/gamma22 decode pure gamma 2.2; srgb-tagged decode IEC 61966-2-1 in SDR/HDR. Vividness (default 0) only in srgb mode.
- Invalid/unusable native gamut falls back to sRGB (`srgb (native gamut unusable)`, both renderers); explicit srgb: `srgb (config)`; ICC wins. HDR desktop decoded back matches SDR frame within 1/255 per channel (`hdr-identity`): sRGB/gamma-2.2-tagged sRGB-primaries surfaces use SDR codes; veil, dim and software pointer blend on SDR codes before PQ conversion.
- Only wider gamut/PQ/HLG/extended-range/above-SDR-white surfaces use light pass: preserve matching HDR, tone-map to peak (PQ with neither MaxCLL nor mastering display: 1000 nits), blend linear light. Incompatible effects/SDR output use SDR path. HDR dumps 10-bit PPM, SDR 8-bit.
- PQ encode GPU/CPU: static 16×16 position-only blue-noise threshold, deterministic frames within ±0.5 code of plain rounding at 10 bits; no 8-bpc variant.

## HDR white and brightness
- Peak/min: config > EDID > 1000/0.005 nits; InfoFrame matches renderer assumptions. SDR white before brightness: reference-white config > per-monitor state > EDID desired max frame-average luminance clamped 200–500 nits > 200. Auto/@default skips config; never read monitor DDC brightness.
- HDR panel slider/keys (`wm_panel_v1.set_brightness`, 10–100): white = sdr_max × percent/100 divided by configured brightness; sdr_max from built-in table > DisplayID > EDID frame average > 300 nits. Ease 300 ms from current white, cancel previous ease; show white as percentage. On settle (not each drag step) store white/percentage and re-commit MaxFALL once. Restore on restart, config reference-white wins. SDR request scales output, stores nothing.
- Log resolved `reference_white=N (source)`; report in hdr status, trace `output-color white= source=`, profile session.json output_color.

## HDR monitor state
- `$XDG_STATE_HOME/stilra/monitors/<identity>`: EDID manufacturer/product/serial (add connector if no serial); key=value, ≤4096 bytes. Unknown key, bad value or oversize: ignore whole file, log once/process. Keys white, gamut, brightness, metadata, notes. White and gamut=native apply; brightness records panel percentage. Brightness changes write state, never config.

## HDR metadata
- `hdr-metadata = average` (default): EDID primaries/white (BT.2020/D65 if invalid), mastering maximum = MaxCLL = MaxFALL = EDID max frame-average luminance (else SDR white × brightness/100, min 1). Mastering minimum = config min > EDID > 0.005. Static average prevents monitor dimming from peak announcements; does not follow brightness.
- `content`: BT.2020/D65, mastering maximum/MaxCLL=peak, MaxFALL=SDR white × brightness/100 (min 1). `none`: MaxCLL/MaxFALL=0. Brightness re-commits MaxFALL without modeset (test-only commit first); refusal defers to next modeset and reports it.

## HDR output tuning
- Reloadable output keys: reference-white 80–1000 nits/auto; peak/min nits; sdr-gamut native (default)/srgb; hdr-metadata average (default)/content/none; vividness 0–100 (default 0); brightness 10–100 (default 100, SDR white/MaxFALL only); night-temperature 1700–6500 K; optional night-from/night-to HH:MM or sunrise/sunset (latitude/longitude); night-fade 30m default; icc, vrr, scale, xwayland-scale, xwayland-acceleration auto/off.
- Keep capture untuned. Prefer supported KMS color properties, else equivalent composed transforms; neutral tuning skips conversion. No hardware backlight changes from wm.

## HDR runtime control
- `stilra hdr on|auto|off|toggle|status [OUTPUT]`; `--persist` for on/auto/off/toggle only; invalid usage exits 1. Socket $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.stilra-ctl ($STILRA_CTL override, 0600, absent on greeter).
- Runtime override beats config/CLI, survives reload, never edits config; persist writes named output hdr=on/auto/off and drops override. Unknown/incapable output or no KMS control: err, exit 1, unchanged; validate before mutation. KMS uses DRM connector (DP-1), not WM-1.
- Status per output: mode SDR/HDR; hdr-mode=on/off/default or hdr-mode=auto: sdr/hdr (reason: no hdr content; hdr content visible; no hdr content, holding for a few seconds; hdr content visible, switch refused; display not HDR-capable); white nits/source (raw N clamped if clamped); peak (- in SDR), gamut in HDR, hdr-capable=no (reason), override=runtime.

# Color management
- `wp_color_manager_v1` v1 accepts named parametric descriptions with perceptual intent; commit color state with surface tree. Default/XWayland SDR sRGB; preferences follow output. Relative RGB maps reference white; PQ/HLG retain absolute luminance mapping.
- `output { icc = PATH }` accepts ICC v2/v4 RGB matrix/TRC and LUT profiles, reloads on change and rejects unsupported/unreadable profiles. SDR uses display response; HDR preserves PQ. Compose when hardware cannot implement the required transform.
- `wp_color_representation_manager_v1` commits alpha, coefficients, range and chroma location. Respect RGB errors and YCbCr matrices/ranges/siting; defaults premultiplied-electrical, identity, full range, unset chroma. Preserve 10-bit P010; repaint on representation changes. Scan out only compatible plane color properties.

# Scale
- `output { scale }`: multiples of 1/120 from 0.5–4; default 1. Named output overrides global.
- Surfaces follow greatest output overlap; layers use their output, descendants their root. Geometry/input use logical units; buffers, painting and damage use physical pixels. Round consistently; outlines are 2 logical px.
- Advertise integer `wl_output.scale`/preferred buffer scale rounded up, fractional preference ×120 and correct logical xdg-output geometry. Buffer scale/transform and viewport crop/destination apply on commit with protocol validation; retained buffers may change viewport without reattach.
- Native clients render at preferred fractional scale with viewport, or integer fallback. Reconfigure and repaint on scale change. Cursors scale with output under pointer.
- XWayland `xwayland-scale = native|upscale` (default native): native uses canvas pixels and primary-scale DPI settings; upscale uses primary logical scale and scales X buffers. Publish matching XSETTINGS/resources; reload live.

# Outputs
- `--outputs N` (headless, 1–8) creates `WM-1`…`WM-N`. Named output settings: `enabled`, `scale`, `position = X,Y`, `mode = WxH[@Hz]`, `hdr`, `vrr`, `transform = normal|90|180|270|flipped|flipped-90|flipped-180|flipped-270`.
- Keep one workspace per visible output; focus existing destination instead of duplicating it. Preserve hidden workspaces on removal; restore lowest unused workspace on addition. At least one output remains.
- Move focus/windows across neighboring outputs; pointer crosses touching logical rectangles and slides along other edges. Respect transforms for native input; virtual input uses displayed axes. Layers reserve their own output, fullscreen fills its output, descendants share parent stacking.
- Publish enter/leave by overlap, update output globals on changes; panel/wallpaper follow topology. Per-output callbacks use local refresh or host feedback. KMS live single-output support; multi-output/rotation planning via snapshots and dry-run.
- Capture named output or output-local region in displayed orientation and correct scale, with local damage. Stop direct sessions when source geometry disappears/changes.

# Tearing control
- `wp_tearing_control_v1` hints apply on commit, default vsync. `allow-tearing = on` permits async only for direct fullscreen frames. KMS modesets stay synchronized; reject async safely and disable refused path.

# Presentation feedback
- `wp_presentation` v2 uses CLOCK_MONOTONIC and actual frame readiness: modeled flip headless fake clock, DRM timestamps/sequence KMS. Report unknown refresh under VRR/unsupported host; flags reflect actual presentation path.
- Schedule pending work against presentation deadlines; VRR submits available work without idle repaint timer. Deliver callbacks and feedback even on unchanged frames when requested. Discard replaced/unpresented, hidden or destroyed feedback; release callbacks on destruction.
- `wp_fifo_v1` barriers clear on frame completion; `wp_commit_timer_v1` timestamps set earliest eligibility. Synchronized surface groups apply atomically after all readiness/timing constraints. Captured hidden toplevels get callbacks/feedback at stream cadence.
- Surfaces nothing shows get no frame callbacks until shown (then at once): fully covered by opaque windows, on a hidden workspace, minimized, or only on a blanked output. Window/output captures, previews and the overview keep them. A mapped toplevel off every workspace or minimized, and not captured, in the overview or animating into or out of view, gets xdg_toplevel `suspended` (xdg-shell v6 clients), cleared when shown. No keep-alive.

# Explicit sync
- Advertise `wp_linux_drm_syncobj_manager_v1` v1 only with timeline support. Validate objects, dma-buf and acquire/release points; state commits with buffer and synchronized descendants.
- Wait for readiness through device fences or epoll, not blocking CPU. KMS uses `IN_FENCE_FD`; GPU sampling waits on device. Queue dependent commits in order.
- Signal release only after all display, rendering, copy and cached/queued ownership ends; release superseded unapplied buffers immediately when safe. Still send `wl_buffer.release`.

# Linux DMA-BUF
- `zwp_linux_dmabuf_v1` v4 advertises LINEAR XR24/AR24/XB24/AB24/XR30/AR30 and NV12/P010/YUYV/YU12, plus supported tiled modifiers. Validate even YCbCr dimensions, planes, offsets, stride and descriptor limits (256 per client).
- Advertise real import/scanout capabilities. Preserve fences/lifetime; prefer in-place GPU sampling or scanout, else synchronized CPU/GPU copy. Safely fall back for unsupported/lost devices. A lost device takes the texture-only copies of client images: each such client is sent its current configure again and Stilra clients repaint on it; other clients repaint if their toolkit does, else on their next commit, and show nothing until then.

# SHM buffers
- Vulkan, with `/dev/udmabuf` usable: a large SHM buffer is released when the frame showing its commit completes instead of at commit, at most 100 ms later when no frame shows it. This starts with a buffer's second commit. Buffers past 256 MiB per client or 512 MiB overall, hugetlb pools, pool ranges the client never wrote and any buffer the device refuses are copied at commit as before; `STILRA_SHM_IMPORT=0` restores that for all.
