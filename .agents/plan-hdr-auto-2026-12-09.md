# HDR that just works — always on, automatic, SDR unchanged (2026-12-09)

## Context

Owner requirement: HDR is fully automatic; with HDR on, SDR content looks the same as in SDR mode (brightness, contrast, colour); only HDR-tagged content differs; no knob the user must touch; any monitor. Owner monitor: Samsung Odyssey G9 (LCD, edge-lit, ~10 dimming zones), DP-1 5120x1440@120, EDID peak 1015 nits, min 0.0506, frame-average 400.

Owner rulings for this plan: HDR signal **always on** (no on-demand switching); use every automatic source needed as long as the user never has to think about it; must work on all monitors.

Four earlier attempts (203 nits fixed → EDID white 400 → native gamut → cursor fixes) each changed one constant, were verified only against a synthetic fixture, and were never measured on the panel. This plan changes the method: measure first, lock compositor-side identity with a test that compares against real SDR-mode output, replace the brightness guess with real sources, and handle what the monitor itself does in HDR mode.

## What is true today (from code and owner logs)

Already right: HDR auto-enables from EDID (`backend/kms/plan.rs:135`, `Request::Auto`); SDR is decoded with gamma 2.2 and mapped onto the panel's EDID primaries (`render/output_kernel.rs`, `libs/toolkit/color/src/lib.rs:104`); the SDR scene is composed in gamma space exactly as in SDR mode, then converted once; infoframe units are correct (`libs/platform/sys/src/drm/hdr.rs`).

Why it still does not look like SDR — ranked:

| # | Cause | Evidence |
|---|---|---|
| R1 | **SDR white is a guess.** EDID "max frame-average" clamped 203–400 → 400 nits on the G9. The real SDR-mode brightness is whatever the monitor menu is set to (typically 150–250 nits). 400 on an edge-lit panel forces the backlight high: brighter image, raised blacks = "washed out" | `libs/platform/display/src/metadata.rs:115-157`; log `reference_white=400 (edid)` |
| R2 | **Monitor HDR-mode processing is unknown and unmeasured**: backlight/local dimming reacting to MaxCLL=1015, the panel's PQ tracking, black floor. `hdr-metadata=none` A/B never run; `hdr status --verbose` never captured | handoff "unverified on real HW" |
| R3 | **No test compares HDR output with SDR-mode output.** `hdr-sdr-match` checks against a formula written from the same assumptions | `scripts/journey/hdr_sdr_match.py` |
| R4 | Compositor paths that differ from SDR mode: translucent sRGB-tagged surfaces blend in linear light; CPU veil/lock fade/sprite blend in PQ-code space (50 % veil → ~5 nits instead of ~22 %); cursor edges; PQ clients without metadata compressed above ~320 nits; no dithering at 8→10 bit | `render/hdr_surface.rs`, `session/idle/veil.rs:117`, `backend/sprite.rs:130`, `toolkit/color/src/lib.rs:284` |
| R5 | Signalling/state bugs: stale restore values after a runtime toggle (`hdr_switch.rs:128-147`, hit by every `hdr match`); status still says HDR after the SDR fallback (`draw.rs:262`); MaxFALL ignores `brightness`; infoframe says peak unknown while the renderer assumes 1000; no TEST_ONLY check before the HDR modeset; the HDR gate ignores the BT.2020 colorimetry bit; `discover` prints to stdout on every status call | research pass |
| R6 | 5120x1440@120 at 10 bpc exceeds DP 1.4 without DSC (26.5 > 25.9 Gbit/s): the kernel may silently drive 8 bpc; without dithering that bands | arithmetic; not readable without root |
| R7 | Settings are persisted by editing the user config, which is read-only under Home Manager; there is no per-monitor memory | `ctl/persist.rs` |

Honest limit: no software can read the luminance a monitor produces. Brightness is therefore estimated from the monitor's own brightness setting (DDC/CI) and a luminance model, then owned by the desktop brightness control, because monitors lock their own brightness in HDR mode. If measurement (H0) shows the G9's HDR mode has a higher black floor that no metadata changes, that part cannot be matched in software; the plan has an explicit decision gate for it instead of another guess.

## Target behaviour

1. Plug in any HDR monitor, no config: HDR on. No HDR monitor or failed checks: SDR, reason in the report.
2. Desktop looks like SDR mode: same white level as the monitor's SDR brightness setting (first use), same tone curve, same saturation, same translucency/shadows/dimming, no banding.
3. Brightness keys and the panel slider change SDR white in HDR; remembered per monitor.
4. HDR-tagged content (PQ/HLG) uses the range above SDR white; nothing else does.
5. No required setting. Expert overrides (`reference-white`, `sdr-gamut`, `hdr-metadata`, `hdr = no`) keep working and win over automatic values.

## Method for every worker

- Reproduce and freeze first (`just break-check`), then fix. Journeys on both renderers prove behaviour; unit tests only for pure maths and parsers.
- Verify the stated cause in code; if wrong, report `blocked:` with evidence.
- No SDR-mode behaviour change. No protocol change beyond what the item states.
- Report: before/after numbers, and what is unverified on real hardware.
- Workers: cloud sessions, latest Sonnet, effort medium; latest Opus only for H2 (colour maths across both renderers). At most 3 HDR workers at once, started as idle-plan slots free.

## Work items

### Phase 0 — evidence (first; everything later depends on it)

**H0a `stilra hdr report`, and in every profile/crash zip.** Owned: `ctl/live.rs` diagnostics, `ctl/command.rs`, `bin/stilra.rs`, profile/crash bundle writers.
- One text file: monitor identity (PNP id, product, serial, name), raw EDID hex, parsed HDR block (raw frame-average byte included), colorimetry bits, DisplayID luminance, EDID primaries and gamut-validation result, every connector/CRTC/primary-plane property with current value, the committed infoframe bytes decoded, framebuffer format, white and its source, gamut, metadata mode, DDC reply (after H4), fallback reason if SDR.
- Written automatically into `stilra-profile` zips and crash zips, so the owner never runs a diagnostic by hand again.
- Acceptance: journey on the headless fixture asserts every field; a KMS snapshot fixture (`--kms-snapshot`) produces the same report shape.

**H0b Test card and guided comparison.** Owned: `packages/wm/wm-calibrate`.
- Fullscreen numbered card, identical logical content in both modes: PLUGE bars (codes 0–24, black floor), near-white bars (235–255, clipping), three "dither vs solid" gamma patches (a 1-px line pattern of white/black has a known average luminance on any panel; next to it solid patches of neighbouring codes — the number of the matching patch is the panel's real tone response at 50 %, 25 %, 12.5 %), R/G/B/skin saturation ramps, a 256-step gradient (banding).
- `stilra hdr compare`: shows the card in SDR, then HDR with each metadata variant (content / none / capped to SDR white) and at white = current, −25 %, −50 %; logs exactly what was shown with timestamps into the report. The owner answers on-screen single-key questions ("first visible bar?", "which patch matches?") per mode; answers go into the report.
- Fix the wm-calibrate SDR-match preview, which uses colorimetric sRGB instead of the native gamut the desktop uses (`sdr_match.rs:27`).
- Acceptance: card pixel values asserted analytically in both modes on both renderers. This is the owner acceptance instrument for V.

### Phase 1 — compositor-side identity (cloud-verifiable; concurrent with Phase 0)

**H1 Signalling and state correctness (R5).** Owned: `backend/kms/plan.rs`, `plan/hdr.rs`, `plan/discover.rs`, `hdr_switch.rs`, `hdr_metadata.rs`, `backend/kms/draw.rs` fallback block.
- Runtime toggle keeps the original restore values (carry `previous`/`previous_metadata` from the old plan; never re-read them from a connector we already changed).
- SDR fallback clears `plan.color.hdr`; status and `signalling()` report the truth and the reason.
- `TEST_ONLY` atomic check before the HDR modeset at startup and switch; on failure choose SDR without a failed frame.
- HDR gate also requires the BT2020RGB colorimetry bit unless `hdr = yes` forces it; `hdr = yes` can force PQ for EDIDs lacking the bit, with a warning.
- Infoframe and renderer use the same peak/min (defaults included); MaxFALL = white × brightness.
- `discover` logs instead of `println!`; config reload re-plans `hdr`, `peak`, `min`, `hdr-metadata`.
- Acceptance: `kms/plan/hdr_tests.rs` cases for each bullet (toggle ×3 then restore equals the originals); `hdr_cases` journey.

**H2 SDR identity lock and parity fixes (R3, R4).** Owned: `render/hdr_surface*`, `render/hdr_pixels.rs`, `render/gpu/hdr.rs`, `session/idle/veil.rs`, `backend/sprite.rs`, `backend/kms/buffer.rs` sprite part, `libs/toolkit/color/src/lib.rs` tone curve, new `scripts/journey/hdr_identity.py`. Not the cursor (idle plan C2a owns it).
- New journey `hdr-identity` first (must fail today): one scripted scene — opaque and translucent windows, panel, blur, shadows, rounded corners, veil at 50 %, lock fade, notification, sRGB-tagged and untagged ARGB windows — rendered in SDR mode and in HDR mode. The HDR frame is decoded back (PQ → nits → ÷ white → inverse panel matrix → gamma 2.2) and compared with the SDR frame over the whole frame: ≤ 1/255 per channel, both renderers, native and srgb gamut.
- SDR-range tagged surfaces (sRGB or gamma 2.2 with sRGB primaries) are composed in the SDR scene like untagged ones, so translucency blends in gamma space; only wider-gamut or PQ/HLG surfaces take the light pass.
- CPU veil, lock fade and sprite blending happen on SDR codes before the PQ conversion, not on PQ codes.
- GPU `frame_transform()` and CPU `kernel()` choose the same gamut in the "native gamut unusable" case.
- PQ content without MaxCLL/mastering assumes a 1000-nit peak (not 10000), so it is not compressed from 320 nits; an SDR white above panel peak is rolled off the same for tagged and untagged content.
- Acceptance: `hdr-identity` passes; `hdr-parity`, `hdr-sdr-match`, `chromium_rgba` pass; shots unchanged in SDR mode.

**H3 Dithering (R6).** After H2 (shared files). Owned: `libs/platform/sys/src/vk/shaders/encode.frag`, `toolkit/color/src/rows/sdr_pq.rs`, `libs/platform/sys/src/color.rs`.
- Blue-noise dither of ±0.5 LSB at 10 bit in the encode pass and the CPU kernel, plus an 8-bit variant used when the framebuffer falls back to 8 bpc. Static pattern (no temporal noise, so idle frames stay identical and damage tracking is unaffected).
- Acceptance: gradient card has no step wider than one code after averaging 4×4 blocks; `hdr-identity` stays within tolerance; `bench-output-color` not slower than 5 %.

### Phase 2 — automatic brightness (R1, R7)

**H4 Monitor identity, per-monitor state, DDC/CI.** Owned: new `libs/platform/display/src/identity.rs`, new `libs/platform/sys/src/ddc.rs`, `ctl/persist.rs`, `nix/` module (udev rule), `render/hdr_white.rs` resolution order.
- Identity = EDID manufacturer + product + serial (connector name as tie-break). State file per monitor under `$XDG_STATE_HOME/stilra/monitors/`: white, brightness, gamut, metadata mode, measured notes. Replaces config edits (`--persist` writes state); a config value still overrides state. Corrupt or missing file = ignored.
- DDC/CI read of VCP 0x10 (brightness, with its reported maximum) over the connector's I2C adapter (`/sys/class/drm/<connector>/ddc` or the DP AUX child), on a helper thread with a timeout; never on the main loop. Access through a udev `uaccess` rule for display I2C nodes shipped in the NixOS module (the same access ddcutil uses; no privileged helper). Read-only: the compositor never writes monitor settings.
- Security: lead reviews the I2C access surface (read-only requests, fixed VCP code, length-checked replies).
- Acceptance: parser and transport tested against recorded DDC replies (good, short, bad checksum, timeout, null message); flow test for state precedence (config > state > DDC > EDID estimate > default).

**H5 Luminance model and monitor table.** Owned: new `libs/platform/display/src/model.rs`, `metadata.rs` white resolution.
- White = `sdr_min + (ddc_brightness / max) × (sdr_max − sdr_min)`. `sdr_max`/`sdr_min` from a small built-in table keyed by monitor identity (seeded with the G9 from H0 results and published measurements), else `sdr_max` = DisplayID full-screen luminance, else EDID frame-average, else 300; `sdr_min` = 15 % of max.
- Table entries also carry per-monitor behaviour found in H0/H7 (metadata policy, tone trim). Unknown monitors get the generic model; nothing is required from the user.
- First resolution only; afterwards the stored value (H4) wins. White changes ease over 300 ms, never jump.
- Remove the 203–400 clamp as the primary source; it remains only as the last fallback.
- Acceptance: unit tests for the model and table lookup; journey: fixture monitor with a fake DDC reply of 40 % resolves the expected white; `hdr report` shows the source chain.

**H6 Brightness control in HDR.** Owned: `render/color_control.rs`, panel brightness request path, `hdr_metadata.rs` recommit.
- Brightness keys and the panel slider drive SDR white on an HDR output (monitors lock their own brightness in HDR mode); value stored per monitor; MaxFALL re-committed once at the end of a drag (some monitors blank on an infoframe change), not per step.
- Acceptance: journey: slider moves PQ codes of a white patch monotonically, value survives restart; no infoframe commit during the drag.

### Phase 3 — the monitor's own HDR behaviour (R2; starts when H0 data is in)

**H7 Content-adaptive metadata.** Owned: `backend/kms/plan/hdr.rs` metadata, `hdr_metadata.rs`, visibility hook for HDR surfaces.
- With no HDR surface visible the infoframe describes what is on screen: MaxCLL and mastering max = SDR white (so a monitor that scales its backlight or tone curve to the announced peak behaves as in SDR). When HDR content becomes visible: panel peak. Debounced (≥ 1 s), `TEST_ONLY` first, never a modeset. Policy per monitor: `adaptive` | `static` | `none`, default chosen by the H0 result for known monitors and `static` for unknown ones until data says otherwise.
- Acceptance: flow test of the state machine and debounce; committed-infoframe readback in `hdr report`. Hardware effect is owner-verified with `hdr compare`.

**H8 Tone trim, only if H0 shows the panel's HDR tone response differs from its SDR response.** Owned: `render/output_kernel.rs`, `toolkit/color` SDR decode table, monitor table.
- A per-monitor exponent (and nothing else) applied in the SDR decode, derived from the three gamma-patch answers in both modes; stored in the monitor table/state. Default 1.0 = today's maths.
- Acceptance: `hdr-identity` with trim 1.0 unchanged; card patches computed for a fixture trim.

**Decision gate G (lead → owner, with H0 numbers).** If the PLUGE result shows a higher black floor in HDR that neither white level nor H7 changes, the remaining difference is the monitor's backlight in HDR mode. The lead reports the numbers and the options (accept; per-monitor on-demand switching; monitor menu setting to change). No further tuning attempts before that decision.

### Phase 4 — all monitors, HDR content, docs

**H9 Monitor coverage.** Owned: `libs/platform/display` tests, `backend/kms/plan/snapshot.rs`, fixtures.
- Fixture set of real-world EDID shapes as plan-level tests: HDMI TV (HDR10 + HLG, YCbCr colorimetry only), OLED monitor, HDR400 LCD without luminance bytes, DisplayID-2.0-only luminance, HLG-only, HDR block in a broken extension, primaries failing validation, 8-bpc-only link, monitor with HDR disabled in its menu. Each asserts the decision (HDR/SDR + reason), white source, gamut choice and infoframe.
- Fix the snapshot parser key (`max_bpc` vs `max bpc`) so real dumps load.
- Out of scope (existing limits, stated in docs): more than one KMS output, connector hotplug, laptop panels with HDR backlight control.

**H10 HDR content path.** Owned: `handlers/surface/color_management*`, `render/hdr_surface/output.rs`.
- Preferred image description: reference white = current SDR white, peak/min from the panel; updated when brightness changes.
- Flows with the bench PQ client: a 100-nit patch and a 1000-nit patch land on the right PQ codes; SDR UI drawn over HDR video keeps SDR white.
- Owner check list (cannot run in the cloud): mpv `--vo=gpu-next`, a Chromium HDR video, gamescope.

**H11 Docs and options.** `docs/behavior/behavior-display.md` rewritten as one contract (it contradicts itself on MaxFALL today); `nix/options.nix` gains the missing keys; `stilra hdr` usage lists every subcommand; `stilra hdr match` removed in favour of `hdr compare` (expert tool, never required).

### Final — owner validation (V)

Lead builds the owner test build. Owner: boot with no HDR config, run `stilra hdr compare` once (about 2 minutes, single-key answers), use the desktop, send one profile zip (which now contains the report). Lead compares against the acceptance table and either closes or opens gate G.

## Order and overlap

- Now: H0a, H0b, H1, H2 (four independent path sets). Then H3 after H2; H4 → H5 → H6 after H0a; H7/H8 after the owner has run `hdr compare` once on a build containing H0–H2; H9–H11 any time after H1.
- Idle plan overlap: C2a (HDR cursor on the plane) and C6 (banner on GPU) touch `render/gpu/kms.rs` and the cursor; H2 excludes the cursor and waits for or rebases on C6. With HDR always on, C2a stays required.
- One owner interaction before Phase 3: run `stilra hdr compare` on the first test build.

## Acceptance

| # | Check | How |
|---|---|---|
| A1 | HDR on with no config on an HDR monitor; SDR with a reason otherwise | H9 fixtures; owner boot |
| A2 | HDR frame decoded back equals the SDR-mode frame ≤ 1/255 over a full desktop scene, both renderers | `hdr-identity` journey in `just gate` |
| A3 | Test card in HDR reads the same as in SDR: first visible PLUGE bar ±1, gamma patches ±1 step, no clipped near-white bar, no banding | owner `hdr compare` |
| A4 | White comes from DDC/model or stored state, never the 400-nit clamp; brightness keys work | `hdr report`; H5/H6 journeys |
| A5 | Only PQ/HLG surfaces exceed SDR white | H10 flows |
| A6 | Toggle/VT switch/exit restore the connector exactly | H1 tests; owner VT switch |
| A7 | No setting was touched by the owner | V |

Hardware-only, cannot be proven in the cloud: DDC replies of the G9 in HDR mode; the effect of adaptive metadata on its backlight; its PQ tracking and black floor; effective link bpc.

## Decisions the owner is approving with this plan

1. Brightness in HDR is owned by the desktop (keys/slider), initialised automatically from the monitor's own brightness setting via read-only DDC/CI; a udev access rule for display I2C nodes is added to the NixOS module.
2. Per-monitor values live in a state directory, not in the config file.
3. One 2-minute `stilra hdr compare` run by the owner after the first test build; it is a development measurement, not a user requirement.
4. If the measurement shows a monitor-side black-floor difference that software cannot remove, work stops at gate G for an owner decision.
5. `stilra hdr match` is removed; expert overrides stay but are never needed.
