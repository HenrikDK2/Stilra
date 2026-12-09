# Plan: HDR cursor + HDR CPU/memory regression (owner profile 20261209T053245)

## Context
Owner, real HW (RX 7900 XTX, DP-1 5120×1440@120, scale 1.15, HDR on), build f6419f1 (has H4 core 12c615f, not WP5):
- Cursor shows a plain built-in arrow (not the theme cursor, no I-beam/resize shapes) — only with HDR on.
- High CPU / memory.
- Wallpaper now fine (no action). VPN resume works (owner had deleted state for clean logs; no action).

Root cause (code read + profile, high confidence) — one change causes both:
1. `backend/kms/cursor.rs:211-215` (12c615f) forces the software cursor whenever `state.output_color.is_some()` (HDR), because the ARGB cursor plane bypasses SDR→PQ.
2. `render/gpu/kms.rs:20` `eligible = !software_cursor && …` → every HDR frame leaves the Vulkan path and composes on the CPU (`scan_out`/`paint_dumb`), then CPU PQ-converts (`render/output_color.rs` convert) and CPU-resamples 1.15 scale. Profile: 947/947 frames software cursor, 0 GPU stages; compose p99 27.8 ms / max 73.7 ms, 72 compose-over-budget misses, 129/947 missed vblanks; wm CPU 9.9→13.9 %, RSS 257→412 MiB (per-surface CPU pixel copies 13.8 MiB each + dmabuf readbacks + software canvas 28 MiB + blur backdrops 24 MiB — all only needed by the CPU path).
3. The CPU software-cursor branch `backend/kms/buffer.rs:196-240` only blends the themed sprite (`s.cursor.image()`, `sprite::sprite_rect`, `blend_row`) for SDR; HDR/XR30 takes "10-bit outputs keep the built-in arrow" → hard-coded 12×20 triangle. That is the wrong-cursor bug.

Also open on main: WP5 (56a726d) made blurred surfaces textured-only while CPU effect readers (`render/effects/sample.rs:21` via `render::limited`) still read `Surface::pixels` → wm panic on vulkan `windows` journey and `files-scroll` vulkan failure. Lead has a local hotfix (restore the EFFECTS gate in `state/lazy.rs` + `materialize_for_readers` in `render/gpu/lazy.rs`); WP5F worker is fixing it properly.

Intended outcome: in HDR the cursor is the exact theme/client cursor at the same size, hotspot and look as in SDR mode; HDR frames compose on the GPU like SDR; wm CPU/memory back to the SDR-mode level.

## Step 0 — hotfix main (lead, now)
- Apply the stashed EFFECTS-gate restore; gates: lint, test-crates -p wm, journeys windows files-scroll launcher profile-gpu (both renderers). Commit + push. WP5F then lands the proper textured-only fix on top (readers never index empty pixels; no panic path anywhere).

## Step 1 — HC worker: HDR cursor on the GPU path (core fix)
1. Remove `state.output_color.is_some()` from the software-cursor decision as a reason to leave the GPU path. Split two decisions that are conflated today: "cursor plane usable" vs "compose on CPU".
2. GPU HDR: draw the cursor sprite inside the Vulkan output pass, in the SDR domain **before** the SDR→PQ encode (same transform as SDR content: gamma 2.2 + native gamut + white), so it matches SDR mode exactly. Reuse the existing sprite upload/blend used by capture/nested paths (`backend/sprite.rs`, `handlers/cursor_surface` candidate path, `render/gpu/hdr.rs` encode). Cursor-only motion stays a small damaged-rect recompose (no full-frame repaint per pointer move).
3. Cursor plane in HDR (optional, behind measurement): pre-encode the sprite to PQ at SDR white into the ARGB plane only if amdgpu's cursor plane is proven to bypass the colour pipeline; otherwise keep the in-pass cursor. Not required for this fix.
4. CPU fallback (software renderer / GPU lost): `buffer.rs` 10-bit branch blends the themed sprite (`s.cursor.image()` + `sprite_rect`, clipped) in the PQ/XR30 domain using `output.cursor_white()` — template `backend/nested/overlay.rs:61-86`; XR30-without-HDR expands 8→10-bit. Delete the built-in arrow.
5. Diagnostics: `stilra hdr status --verbose` cursor path (`gpu-pass|plane|cpu`); fix `output ready hdr=false` printed while HDR is active.
- Tests (journeys/shots, no synthetic unit tests): headless HDR journey sets a themed cursor and a client `cursor-shape` (I-beam), captures frames **with** the pointer (add a capture option including the cursor if headless frames lack it), asserts sprite shape and PQ codes == SDR transform of the sprite ±1; asserts `frame-planes` software_cursor=0 and GPU stages present in HDR (`profile-gpu`-style trace check). Shots SDR vs HDR at 1.0/1.15.
- Off-limits: WP5F paths (state/lazy.rs, state/shm.rs, render/effects/*), H4b branch files except where rebased.

## Step 2 — memory follow-through (after Step 1 + WP5F merge)
- Re-measure with `profile-gpu` / bench in HDR headless: per-surface `Surface pixel copy`, dmabuf readbacks, software canvas and backdrops must disappear on the GPU path (lazy/textured-only working in HDR).
- Wallpaper duplicate (wm 28 MiB CPU copy + 30 MiB texture; WP2 leftover): drop the wm CPU copy once effects read textures (WP5F outcome). Same worker as WP5F follow-up if small, else separate.
- Small items: `session/latency.rs:36-41` RLIMIT log prints soft > hard (check the values); panel 1240 wayland wakes in 3 s burst — trace what animated (low).

## Out of scope / external
wineserver/Proton, Firefox, steamwebhelper, Thunderbird, Discord CPU/memory are client-side; profiler collector 32 % of a core is capture overhead (note for profiler improvement report).

## Pending merges (unchanged by this plan, lead reviews + gates before merge)
PU 986999d (lead must run lint, panel-dock/panel-dashboard journeys, shots — worker couldn't), H4b 7a86864, WT tooling, O4, FK, SC2, CF, FI, WP5F. H4b may conflict with HC on cursor files → merge H4b first, HC rebases.

## Verification
- Gates per worker: `just lint`; `just test-crates -p wm` (+ exact names touched); journeys `hdr-sdr-match hdr-switch` + new HDR cursor journey, `profile-gpu windows files-scroll launcher` both renderers.
- Numbers (headless HDR bench, before/after): software_cursor frames, GPU stages present, compose p50/p99, wm RSS after opening 5 windows.
- Owner HW: HDR on → cursor = theme cursor incl. I-beam/resize, same size as SDR; new profile (Mod+Shift+F12) during the same window storm → lead before/after table vs 20261209T053245 (compose p99, misses, wm CPU, RSS).
