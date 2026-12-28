# Development log

## Desktop

[Panel](../usage/panel.md) keeps launch bounces, trims drawers, bounds hover damage, paces preview captures, skips title-only layouts. [Profiles](../reference/trace.md) timestamp PSS. Reports mark redactions.

WM compacts hidden scaled images off-loop; occlusion culling; KMS flip recovery (3 modesets), descriptor-shortage retries, DPMS `link-status`, 250ms outputless rescans; GPU capture epoch/pre-draw flush, wake guards. Hermetic fonts; relative crash `file:line`.

[Switch registry](../../libs/platform/sys/src/opt/registry.rs): SDR night-tint, Vulkan pipeline cache/release, effect/PQ prebuild, `FB_DAMAGE_CLIPS`/`GAMMA_LUT`/`STAGING_IDLE`, HDR/SHM retention, HDR opt-switch tags, pinned-DSO trim.

[ZeroTier](../usage/panel.md#zerotier) collapses IDs; [Frost](../usage/display.md#appearance) keeps 7% background and panel/dock blur.

Files R1 [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), [SMB](../usage/files.md#network-shares), [sharing popovers](../usage/samba.md). Menu A R1 restores **Compress** (272px minimum).

[Archive passwords](../contracts/files.md#archive-availability), [guest ZIP tests](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd. `stilra_announce` filters untrusted names; [read-only folders](../contracts/files.md) survive copies.

Files R4 [sharing](../usage/samba.md) pins devices; admin share approval, share-only accounts; `stilra-files-remove` (`org.stilra.files.remove`) runs `statx`-verified Polkit deletes. Network R5 B updates SMB dialog/picker/sidebar.

Login/unlock fades (300/260ms), 100ms disclosure reversal. [Focus](../usage/desktop.md#focus-indicator) tracks per-window dwell. Default [greeter handoff](../usage/display-handoff.md) skips passphrase boots. [Startup](startup.md).

[Rendering, graphs, thumbnails](render-measurements.md). [Test cache](testing.md#result-cache). CPU/VRAM trims: surfaces, caches, `shm_copy`, `tune_heap`, scroll/reclaim, wallpaper SHM, `row_scratch`, `sim_counters`, scene `Placement`, GPU timestamps, `MaskKey` FxHash, switch-walk skip, DMA-BUF eviction, `writable()` syncobj, identity catalog/launchers.

## Maintenance

[Tools](tool-index.md), [ABI pins](upstream-pins.md). Test discovery, staging block gaps, named toolkit args. Profile awaits stdin; decode Samba JSON.

Launchers cache stilra-score. CI shards evals, drops stress. Stress records fixtures, caches baselines, `--switch` confirms; opt-verify scopes diffs. Scroll: `damage_surface/scroll.rs`. UI core/sys split; `journey-wm`.

[Promote staging](../../.github/workflows/promote-staging.yml) merges green staging→main PRs. Files fixtures set palette/motion/viewer; resolve shortcuts, split network ops, reject stale metadata, cap history/heap.

[Trusted networks](../usage/samba-networks.md) pin keys. ZeroTier clips blur, sleeps closed; Rust imports directories.

Apps share clipboard readiness, key symbols, menu sizing, configs. Compiled catalogs, simulated syncobj/flips, Nix component/unit-macro checks.

Wayland [reparenting](wm-pixels.md) keeps queued commits; [downscaled SHM](hidden-workspaces.md) handles overlaps. WM tracks generations/retries, callbacks, retention, frosted bindings; opaque wallpapers skip blur.

Profile stages share retention; dump worker reads smaps; captures [spill](profile-capture.md#lost-events). [HDR](testing.md#hdr) compares PQ; FP16 PQ-encodes; [empty submissions](wm-crates.md#rendering-owners) accept signaled exports.

Upload profiles keep mixed routes; Settings defer MCP schemas. [Hardening](hardening.md): fuzzing, cargo-deny, sanitizers. Nix inventories `stilra-vmtest`; `stilra-bench` uses `stilra-fixtures`.

## CI performance

362 journeys: 6× green.

Nix 2.31.2 ABBA: 17.0→6.4s CPU, 159→250MiB RSS, 87 guarded; 5,938 batched: 6,822→15 cmds, 60.05→0.55s.

Gauges: VRAM, scanout, input-trace, GPU-sim, [sim display](performance.md#simulated-display); `ux` feeds latency/pacing; HW-only: `overlay-translucent-blend`, `vrr-cursor-only`.

KMS `--dry-run` needs VT. CI lints `wm-flow-client`. WM builds once ([`--test unit`](../../libs/support/unit/src/lib.rs)): 35.0→23.9s.

Wakeups: 1s `STAGING_IDLE` backoff, 250ms `SHM_HOLD`, 20Hz notifications, quiet maintenance skips `before_draw`/`flush_clients`, active capture flushes evdev.
