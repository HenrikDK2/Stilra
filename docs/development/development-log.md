# Development log

## Desktop

[Panel](../usage/panel.md) keeps launch bounces, trims drawers, bounds hover damage, paces preview captures, skips title-only layouts. [Profiles](../reference/trace.md) timestamp PSS. Reports mark redactions; quieter logs.

WM compacts hidden scaled images off-loop; occlusion culling; KMS flip recovery (3 modesets), descriptor-shortage retries, DPMS `link-status`, 250ms outputless rescans; GPU capture epoch/pre-draw flush, wake guards. Hermetic fonts; relative crash `file:line`; exit stops portal; Nix paths fixed.

[Switch registry](../../libs/platform/sys/src/opt/registry.rs): SDR night-tint, Vulkan cache/prebuild, `FB_DAMAGE_CLIPS`/`GAMMA_LUT`/`STAGING_IDLE`, HDR/SHM retention, pinned-DSO trim.

[ZeroTier](../usage/panel.md#zerotier) collapses IDs; [Frost](../usage/display.md#appearance): 7% background, panel/dock blur.

Files R1: [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [icons](../usage/files.md#previews), [terminal](../usage/files.md#opening-files), [SMB](../usage/files.md#network-shares), [sharing](../usage/samba.md); Menu restores **Compress** (272px min).

[Archive passwords](../contracts/files.md#archive-availability), [guest ZIP tests](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos): libglvnd. `stilra_announce` filters untrusted names; [read-only folders](../contracts/files.md) survive copies.

Files R4 [sharing](../usage/samba.md): pinned devices, admin approval, share-only accounts, `stilra-files-remove` `statx`-verified Polkit deletes; SMB dialog/picker/sidebar.

Login/unlock fades (300/260ms), 100ms reversal; [focus](../usage/desktop.md#focus-indicator) dwell; [greeter handoff](../usage/display-handoff.md) (passphraseless boots, already-HDR); [startup](startup.md).

[Rendering](render-measurements.md), [test cache](testing.md#result-cache). Trims: surfaces, caches, `shm_copy` downscaled hash-only, `tune_heap`, reclaim, 1s SHM eviction, `row_scratch`, `sim_counters`, `Placement`, GPU timestamps, `MaskKey` FxHash, switch-walk, DMA-BUF eviction, `writable()`, `may_async_flip` pacing, async issue-report/fixture settle.

## Maintenance

[Tools](tool-index.md), [ABI pins](upstream-pins.md): test discovery, block gaps, named toolkit args; profile stdin, Samba JSON; [lints, hot-path tests](testing.md).

Launchers cache stilra-score; CI shards evals; stress caches fixtures/baselines, `--switch`, scoped opt-verify; `damage_surface/scroll.rs`, UI core/sys, `wm-{seat-model,surface-proto,boot+startup,commit-apply,window-ops,dnd,shell-proto,input-ops,lifecycle,xwayland-ops,selection}`/`wm-capture-{model,window,proto}`/`panel_capture`/KMS/evdev splits, `journey-wm`/animation-bench/cycle-cuts/handlers.

[Promote staging](../../.github/workflows/promote-staging.yml) merges green staging→main. Files fixtures set palette/motion/viewer; resolve shortcuts, split network ops, reject stale metadata, cap history/heap.

[Trusted networks](../usage/samba-networks.md) pin keys. ZeroTier clips blur, sleeps closed; Rust imports directories.

Apps share clipboard readiness, keysyms, menu sizing, configs, link-watches. Compiled catalogs, simulated syncobj/flips, Nix component/unit-macro checks.

[Reparenting](wm-pixels.md) keeps queued commits; [downscaled SHM](hidden-workspaces.md) handles overlaps; tracks generations/retries, callbacks, retention, frosted bindings; opaque wallpapers skip blur.

Profile stages share retention; dump worker reads smaps; captures [spill](profile-capture.md#lost-events). [HDR](testing.md#hdr) compares PQ; FP16 PQ-encodes; [empty submissions](wm-crates.md#rendering-owners) accept signaled exports.

Upload profiles keep mixed routes; Settings defer MCP schemas. [Hardening](hardening.md). Nix inventories `stilra-vmtest`; `stilra-bench`: `stilra-fixtures`.

Retired 24 `opt!` switches; shared `StackBuf`, `stat_at::walk`, instant `stilra-files` sizing; [WM-model/capture-state/crate/KMS-damage-clip splits](architecture.md), [`wm-spawn`](../../packages/stilra-wm/spawn/src/lib.rs). [Typed WM data](../../packages/stilra-wm/main/tests/unit/user_data.rs).


## CI performance

362 journeys: 6× green.

Nix 2.31.2 ABBA: 17.0→6.4s CPU, 159→250MiB RSS, 87 guarded; 5,938 batched: 6,822→15 cmds, 60.05→0.55s.

Gauges: VRAM, scanout, input-trace, GPU-sim, [sim display](performance.md#simulated-display); `ux`: latency/pacing; HW-only: `overlay-translucent-blend`, `vrr-cursor-only`.

KMS `--dry-run` needs VT; CI installs `bsdtar`, lints `wm-flow-client`; wm runtime crates deny `unwrap` and have hot-path allocation tests; WM [`--test unit`](../../libs/support/unit/src/lib.rs): 35.0→23.9s.

Perf R1–4: 1s `STAGING_IDLE`, 250ms `SHM_HOLD`, quiet/evdev/callback fast-paths, cached occlusion, blur-cache, HDR dead-SDR drop, idle DMA-BUF/SHM eviction; wallpaper stash; notifications 20Hz, per-bar damage, exact `PixelCanvas`, settle trim, fractional sprites, banded copy.
