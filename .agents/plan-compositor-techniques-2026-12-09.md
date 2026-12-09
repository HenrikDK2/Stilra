# Techniques from sway/wlroots, KWin, Hyprland — what applies to Stilra

Sources read 2026-12-09 from source at HEAD: wlroots 10ade92e, sway 9912109a, KWin 4b1e6f33, Hyprland fca078ad, aquamarine 409a2438; Xaver Hugl's blog for stated gains. No commit history read: gains are blog or wiki statements, not measured here.

| # | Technique | Who (where) | Stilra finding it answers | Decision |
|---|---|---|---|---|
| T1 | Zero-copy SHM: wrap the client's memfd in a udmabuf and import it as a GPU image; no upload, no CPU copy. Needs page-aligned offset; KWin disables it on Nvidia and i915; buffer held until replaced, release fence. Blog: KWin CPU 80–90 % → 20 % of a core scrolling KDevelop | KWin `ShmClientBuffer`, `GpuManager::createUdmabuf`, `loadUDmabufTexture` | F2 (4.67 ms/commit, memcmp 18 %), F1 (parked copies), F9 (83 MiB staging) | **Worker UD**, feasibility first |
| T2 | No compositor CPU copy of SHM pixels; upload only the damage the client gave; release at commit (wlroots, Hyprland) or on replacement (KWin). None does a row diff | wlroots `wlr_client_buffer_apply_damage`; Hyprland `updateSynchronousTexture`; KWin `updateShmTexture` | F1, F2 | P3R items 1–2 (already planned); rule: trust client damage, no diff |
| T3 | Cursor on its own plane, moved by a plane-only atomic commit that bypasses compositing; cursor image rendered by the compositor in the output's colour space so HDR does not disable the plane | KWin `canSkipMoveRepaint` → `DrmPipeline::presentAsync`; sway and Hyprland still run a frame per move | F7 (3025 of 3025 frames full GPU pass) | P3R item 5, with KWin's design as the target |
| T4 | Sum consecutive relative pointer motion events read in one batch into one event | KWin `Connection::processEvents` | F6 (288 mouse wakes/s, 5130 dispatches without work) | P3R item 4b |
| T5 | No frame callbacks to surfaces that are fully occluded, on a hidden workspace or minimized; `xdg_toplevel` `suspended` state for hidden windows so clients stop drawing | wlroots `wlr_scene_surface_send_frame_done` (visible region empty), sway staging tree; KWin `WindowItem::computeVisibility` + `setSuspended`; Hyprland `shouldRenderWindow` | F11 (Firefox 240 commits/s, Thunderbird 200/s), wakes from wayland clients 172/s | **Worker OC** |
| T6 | Blur of static content computed once and reused until what is behind changes | Hyprland `m_blurFB` + `m_blurFBDirty` (`new_optimizations`); KWin has no result cache | F10 (blur 67 % of compose in the slowest 1 %) | Queued **BL** after OC: audit what Stilra caches, then decide |
| T7 | Staging buffers above 1 MB freed after a period without use | wlroots `vulkan_stage_buffer_reclaim`, `stage_buffer_gc` | F9 | P3R item 7 |
| T8 | Render start = vblank − (predicted render time + margin), prediction from a moving average plus variance; a late frame raises the margin at once, it decays slowly | KWin `RenderJournal`, `RenderLoopPrivate::scheduleRepaint` | F10 (13 fence, 24 scanout misses) | Compare with `backend/kms/pacing.rs` inside P3R item 4a; change only if misses remain |
| T9 | Commit on a real-time thread that sleeps until just before the deadline | KWin `DrmCommitThread`; Hyprland `render:async_commit` (off by default) | F10 | Listed; large, only if T8 is not enough |
| T10 | Overlay planes for video/games; scanout tranche in dmabuf feedback | KWin `assignLayers` (off in release builds: slow atomic tests on amdgpu, freezes); wlroots feedback tranche | — | Listed; KWin itself keeps it off |
| T11 | Opaque-region occlusion culling of damage and draws | all three | check in OC whether Stilra already subtracts opaque regions | part of OC's audit |

Confirmed as not worth doing: freeing textures of hidden workspaces (none of the three does it).

## Workers
- **P3R** (running, Fable): receives T2, T3, T4, T7, T8 as design input.
- **UD** (Fable): T1. Step 1 is a feasibility report: can `/dev/udmabuf` be opened by the session user on NixOS (udev `uaccess`/group; KWin's approach), does RADV import a linear udmabuf of ARGB8888/XRGB8888 for sampling, what wl_shm clients satisfy (memfd, seals, page-aligned offset), cost of import per commit vs upload, lifetime and release rule, what a client can do to the compositor by writing or truncating during sampling (must stay as safe as the current copy path: SIGBUS guard, no stale read across clients). Then implement behind automatic detection with the copy path as fallback. Security-sensitive: lead review.
- **OC** (Sonnet): T5 + T11 audit first (what Stilra does today for occluded, hidden-workspace and minimized surfaces), then implement what is missing. Screen capture, thumbnails, overview and presentation feedback must keep working: a surface that a capture or preview shows is not hidden.
