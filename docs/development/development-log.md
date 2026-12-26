# Development log

## Desktop

[Panel](../usage/panel.md) keeps launch bounces, trims drawers, bounds hover damage, paces preview captures, skips title-only layouts. [Profiles](../reference/trace.md) timestamp PSS. Reports mark redactions.

WM compacts hidden scaled images off-loop. Occlusion culling. KMS flip recovery (three modesets), descriptor-shortage retries, DPMS `link-status`, 250 ms outputless rescans. Hermetic fonts; relative crash `file:line`.

[Switch registry](../../libs/platform/sys/src/opt/registry.rs) covers SDR night-tint, Vulkan pipeline cache/release, effect and PQ-path prebuild, `FB_DAMAGE_CLIPS`/`GAMMA_LUT`/`STAGING_IDLE`, HDR/SHM retention, pinned-DSO trim.

[ZeroTier](../usage/panel.md#zerotier) collapses IDs. [Frost](../usage/display.md#appearance) keeps 7% background and panel/dock blur.

Files R1 [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), [SMB](../usage/files.md#network-shares), [sharing popovers](../usage/samba.md). Menu A R1 restores **Compress** (272px minimum).

[Archive passwords](../contracts/files.md#archive-availability) [guest ZIP tests](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd.

`stilra_announce` filters untrusted names. [Read-only folders](../contracts/files.md) survive copies.

Files R4 [sharing](../usage/samba.md) pins devices. Workers need admin approval for shares, share-only accounts. Network R5 B updates SMB dialog/picker/sidebar.

Presented login/unlock fades (300/260 ms), 100 ms disclosure reversal. [Focus](../usage/desktop.md#focus-indicator) measures per-window dwell.

[Greeter handoff](../usage/display-handoff.md) defaults on without boot passphrases.

[Rendering, graphs, thumbnails](render-measurements.md). [Test cache](testing.md#result-cache). Memory trim (Task Manager scratch, `CroppedSurface::free_memory`, `LayerViews::trim_released`, `Text::trim_idle`, `Shapes::clear_masks`, `EffectImages`, `shm_copy`, `tune_heap`, scroll/reclaim).

## Maintenance

[Tools](tool-index.md), [ABI pins](upstream-pins.md). [Harness gates](agent-harness.md#updating-the-pin) check provider paths, production references and guide coverage. [Roadmap](../roadmap.md) uncapped.

[Launcher](launchers.md#host-tools). [Nightly](checks.md). [Iteration](iteration.md), [APIs](thin-crates.md).

Launchers cache stilra-score; CI drops stress, shards evals. Stress records fixtures, caches baselines, `--switch` confirms in-build; opt-verify scopes diffs. Scroll: `damage_surface/scroll.rs`.

UI core, sys split; `journey-wm` journeys.

[Promote staging](../../.github/workflows/promote-staging.yml) merges green staging→main PRs.

Files fixtures configure palette, motion, viewer; resolves shortcuts, splits network operations, rejects stale metadata, caps history, heap.

[Trusted networks](../usage/samba-networks.md) pin keys. ZeroTier clips blur, sleeps closed; Rust imports directories.

Apps share clipboard readiness, key symbols, menu sizing, configs.

Smoke: compiled catalogs; fakes replace syncobj, flips; Nix checks components, audits unit macro

Wayland [reparenting](wm-pixels.md) preserves queued commits. [Downscaled SHM](hidden-workspaces.md) handles overlaps.

WM tracks row generations/retries. Delayed comparisons need full copies.

WM checks callbacks, retention, frosted bindings. Opaque wallpaper skips blur layers/fills.

Profile stages share retention; dump worker reads smaps; captures [spill](profile-capture.md#lost-events).

Viewport-scaled [HDR](testing.md#hdr) preserves luminance. FP16 reads PQ-encode.

Upload profiles keep mixed routes; Settings defer MCP schemas.

Hardening: fuzzing, cargo-deny, sanitizers ([hardening](hardening.md)).

Nix inventories `stilra-vmtest`. `stilra-bench` uses workspace `stilra-fixtures`.

## CI performance

Nix 2.31.2 ABBA: CPU 17.0→6.4 s, peak RSS 159→250 MiB, 87 scans guarded. Batching 5,938 entries: commands 6,822→15, time 60.05→0.55 s.

Gauges: VRAM, scanout, input trace, GPU sim, [sim display](performance.md#simulated-display); `ux` feeds input-to-photon, pacing. Hardware-only: `overlay-translucent-blend`, `vrr-cursor-only`; rest in techniques.toml.

KMS `--dry-run` needs VT. `wm-flow-client` CI, lint.

WM builds once ([`--test unit`](../../libs/support/unit/src/lib.rs)): 35.0→23.9 s.
