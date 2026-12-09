# Plan: HDR "washed out" fix (+ profile perf fixes, outline bug dispatch)

## Context
Owner, real hardware (RX 7900 XTX, DP-1 5120×1440@120, scale 1.15, EDID peak 1015): SDR desktop in HDR looks washed out and does not match SDR mode. `stilra hdr on` → `white=400 nits (source edid)`; `off` → `white=300 (source default)`.

Code trace (read-only, both agents) found the HDR path internally correct (Colorspace BT2020_RGB + metadata + XR30 in one modeset, gamma 2.2 decode, correct PQ, no tone curve, black 0, no stale LUTs, white not stale). It is *correct to the wrong target*:
1. **Gamut (root cause, strong).** In SDR mode the panel shows raw sRGB codes on its **native wide-gamut primaries** (oversaturated, what the owner is used to). In HDR we convert sRGB→BT.2020 colorimetrically (`render/output_color.rs:41-54` `sdr_transform`, source `ColorDescription::default()` sRGB primaries), so the panel shows true sRGB saturation → looks desaturated/"washed out" next to SDR. The 1:1 contract (`docs/behavior/behavior-display.md` HDR) needs SDR content mapped onto the panel's native primaries, not sRGB. Nothing does this today (`vividness` 0, ICC only).
2. **White (secondary).** HDR white = EDID frame-average clamped to 203..400 → 400 (raw value hidden by clamp). SDR-mode white is the panel's OSD brightness, unknowable. Earlier complaint at 203 was "darker"; now 400 + desaturation reads "washed". Needs a per-panel match, not a guess.
3. **Smaller defects.** `stilra hdr white N` updates shader but not the committed MaxFALL blob; SDR-mode status prints a meaningless "300 (source default)"; MaxCLL=peak (1015) may invite panel tone mapping (unverified); hardware cursor plane is AR24 on an XR30 PQ primary (`draw/cursor.rs:26`) — cursor codes may be read as PQ; no gray-ramp/gamut guard since `sdr_ramp.rs` was deleted; nothing has ever measured the real panel.

Intended outcome: SDR desktop in HDR is visually indistinguishable from SDR mode on the owner's panel (saturation, white, black, cursor), verified numerically headless and by owner A/B.

## HDR worker (H4) — approach
1. **Native-gamut SDR mapping (core fix).**
   - Parse EDID base-block chromaticity (bytes 25-34: R/G/B/white xy, 10-bit) in `libs/platform/display` (beside `cta.rs`/`metadata.rs`; reuse existing EDID parse and `edid-dump` example to print it).
   - New per-output `sdr-gamut = native|srgb` (default `native`; `@default` native) in `wm-core` config + `nix/options.nix` + behavior-display/config docs. `native`: untagged **and** sRGB-tagged SDR surfaces use source primaries = panel EDID primaries and source white = panel EDID white with **no chromatic adaptation** (reproduces the panel's SDR-mode look exactly). `srgb`: today's colorimetric path.
   - Build via existing `libs/toolkit/color` matrix builder (`matrix.rs:99-112`, xy → matrix); feed it in `sdr_transform` / `hdr_white.rs::description` and `Transform::from_surface` for sRGB-tagged clients (GPU `render/gpu/hdr.rs`, CPU `rows/sdr_pq.rs` — both paths, same matrix).
   - Precedence: ICC profile (describes the real panel) > `sdr-gamut`. `vividness` applies only in `srgb` mode (documented). HDR-tagged content (PQ/HLG) untouched.
   - EDID validation: primaries form a sane triangle inside BT.2020, white within Δuv 0.01 of D65-ish, else fall back to `srgb` with a logged reason and status shows `gamut=srgb (edid invalid)`.
2. **White matching.**
   - Keep auto, but expose the raw EDID frame-average in status (`white=400 nits (source edid, raw 4xx clamped)`).
   - `stilra hdr white N` also re-commits the metadata blob (MaxFALL) without modeset if the driver allows, else on next modeset; status says which.
   - SDR-mode status: `white=panel (OSD)`, plus `hdr-white=N (source …)` = what HDR would use.
   - `stilra hdr match`: guided A/B — flips HDR↔SDR every 2 s on a fixed gray/color test card overlay; `+/-` keys step white by 10 nits, `g` toggles gamut, Enter persists (`--persist` semantics). Reuse `stilra hdr ab` + `wm-calibrate` SDR-match step code.
3. **Metadata A/B knob.** `hdr-metadata = content|none` (content = current MaxCLL=peak/MaxFALL=white; none = 0/0 "unknown"); default stays `content` until owner A/B decides.
4. **Cursor in HDR.** Verify hardware cursor plane brightness/colour in PQ; if it bypasses PQ, PQ-encode the cursor buffer with the same SDR transform (or use software cursor in HDR). Journey assertion on cursor pixel codes in headless HDR.
5. **Status/diagnostics.** `stilra hdr status --verbose`: EDID primaries/white, gamut in force, raw frame-average, peak/min, metadata words, Colorspace, requested max bpc, framebuffer format, cursor path. Owner pastes it back once.
6. **Optional, low priority:** ordered dither in `encode.frag`/CPU quantize10 if banding is reported.

### H4 verification (journeys per test rule, no synthetic unit tests)
- New headless HDR journey case `hdr-sdr-match` with a fixture EDID (wide-gamut primaries, frame-average known): gray ramp 0/.05/.18/.5/1 → PQ codes == PQ(white·v^2.2) ±1; pure R/G/B/sRGB-tagged swatch → codes == native-primaries matrix result ±1; `sdr-gamut srgb` reproduces current codes (and `chromium_rgba` 416/408/570 still passes under srgb, updated expectation under native); code 0 → PQ 0; cursor pixel codes match SDR transform; invalid EDID → srgb fallback + status text.
- `hdr-switch` journey extended: runtime white change updates metadata words (trace), SDR status text.
- Screenshot in HDR of SDR content round-trips to the same sRGB codes as an SDR-mode screenshot (no colour shift in captures).
- Gates: `just lint`, `just test-crates -p wm -p wm-core -p stilra-color -p stilra-display` (exact names via resolver), journeys `hdr-sdr-match hdr-switch chromium-rgba calibrate profile-gpu`, plus `just journey` HDR-touching cases.
- **Owner hardware A/B** (handoff gives exact commands): `stilra hdr status --verbose` paste; `stilra hdr match` → note white & gamut chosen; confirm saturation/black/cursor match. Lead reports before/after.

## Perf worker (WP5) — from owner profile 20261209T044654 (git a80f58c)
Evidence: files #158 full GPU upload 128/151 frames (623 MB/10 s), firefox 55/55 full; SHM ingest 0.86 ms/commit on wm main thread, commit-apply span p99 5.8 ms/max 15 ms, kms-submit-late mostly files; blur 69% of compose at p99 (max 4.3 ms); wallpaper 28 MiB CPU + 30 MiB GPU and files 8+9 MiB duplicate copies; firefox 203 commits/s at 120 Hz; input→photon p99 131 ms (client overrun 118 ms).
1. Damage-only upload: find why damage becomes full (hypothesis: buffer swap/double-buffering forces full upload in `render/gpu/damage.rs::upload_damage`); upload accumulated damage per texture across buffer changes.
2. SHM ingest: copy only damaged rows, off the main thread or sample the pool in place (`handlers/surface/shm.rs::copy_damage`).
3. Drop CPU pixel copy once the Vulkan texture owns pixels (wallpaper lazy leftover from WP2, files).
4. Blur: cache backdrop blur when the region beneath is undamaged; recompute only damaged tiles.
5. Frame callbacks at most once per output refresh per surface (firefox storm); coalesce replaceable commits.
6. Files client full damage: after SC2 merges, Files damages only changed rows/scroll band.
7. Profiler gaps from report: emit `focus-change` and `window-grab` trace events; ring size default review.
- Acceptance: re-run owner-equivalent bench (`bench-frame-profile`, `profile-gpu`, files scroll journey) with before/after table: upload bytes, full-upload count, main-thread ms/commit, blur ms p99, memory; then owner reprofile. Profiler improvement report at end (lead.md#review).
- Coordination: avoid H4 files (`output_color.rs`, `hdr_white.rs`, `render/gpu/hdr.rs`, kms plan hdr); Files client changes wait for SC2.

## Outline bug worker (O4)
Owner: "Outline doesn't reflect new focus; when I switch workspace the outline doesn't appear." Contract `behavior-windowing.md:13`: workspace bindings are keyboard focus changes → indicator shows 0.9 s, except single-window workspace. Root cause + fix in wm focus/indicator path (`render/animation/indicator.rs`, focus change on workspace switch), journey `windows`/focus case asserting outline appears after workspace switch (multi-window target) and active outline follows the new focus; report whether owner's case could be single-window (then owner decides rule).

## Execution
- Three cloud workers in parallel (Sonnet latest, medium, auto, stilra-perf), base = main HEAD after lead records K3 gates: H4 `claude/fix-h4-hdr-native-gamut`, WP5 `claude/perf-wp5-profile-uploads`, O4 `claude/fix-o4-outline-workspace`. WJ/WT/SC2 keep running; each brief lists their paths as off-limits.
- Plan saved to `.agents/plan-hdr-perf-2026-12-09.md`; handoff updated.
