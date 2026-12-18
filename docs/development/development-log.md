# Development log

## Desktop

Hermetic fonts.

Files name editor: new-item placement moved to `ops_ui/names/place.rs`; no behaviour change.

WM R-opt: SDR stage follows the shown night tint; persistent Vulkan pipeline cache, effect pipelines built after frames; dumb-buffer `FB_DAMAGE_CLIPS`; CRTC `GAMMA_LUT` tuning ([switches](../../libs/platform/sys/src/opt/registry.rs)).

WM culls occluded draws, VRAM. Panel skips title-only layouts. [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% background visibility, keeping panel, dock blur.

Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares), [sharing popovers](../usage/samba.md). Menu A R1 restores **Compress**, 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd via nix-ld.

Warnings fail every build; `check-dead-pub` fails unused `pub` items; dead code removed.

Files R4 manages shares, share-only accounts via worker-side admin approval. [Guarded](../usage/samba.md) sharing pins devices. Network R5 B updates SMB dialog, picker, sidebar.

Login/unlock fades 300/260 ms; disclosures reverse in 100 ms.

[Greeter handoff](../usage/display-handoff.md) defaults on without boot passphrases; keeps its frame.

Files fused listing, parallel thumbnails, upload bench; tests use the [result cache](testing.md#result-cache).

## Maintenance

[Host-tool launcher](launchers.md#host-tools) is std-only Rust, built by `rustc`. [Nightly pin](checks.md) brought lint fixes.

Launchers cache stilra-score; CI drops stress, shards evals. Stress records fixtures, caches baselines, `--switch` confirms in-build; opt-verify scopes diffs. Scroll copies: `damage_surface/scroll.rs`.

Typed executable lookup, openers; bounded D-Bus; shared release snapshot.

UI core, sys split; `journey-wm` journeys.

[Promote staging](../../.github/workflows/promote-staging.yml) merges green staging→main PRs.

Files fixtures configure palette, motion, viewer; resolves shortcuts, splits network operations, rejects stale metadata, caps history, heap.

Properties reuses app data; panel tracks Bluetooth.

[Trusted networks](../usage/samba.md#trusted-networks) pin router keys.

ZeroTier clips blur, sleeps closed; Rust imports directories.

Apps share clipboard readiness, key symbols, menu sizing, configs.

Smoke: compiled catalogs; fakes replace syncobj, flips; Nix checks components, audits unit macro

WM row history tracks generations, retries; delayed comparisons need full copies; negative coordinates keep rounding.

WM checks callbacks, retention, frosted bindings; wallpaper blurs skip intermediate layers.

Profile stages share a retention list; dump worker reads smaps; captures [spill to disk](profile-capture.md#lost-events).

Viewport-scaled HDR stays whole; FP16 reads PQ-encode.

Upload profiles keep mixed routes; Settings defer MCP schemas.

Hardening: fuzzing, cargo-deny, sanitizers ([hardening](hardening.md)).

Nix inventory lists `stilra-vmtest`; `stilra-bench` takes `stilra-fixtures` via workspace.

## CI performance

Nix 2.31.2 ABBA: CPU 17.0→6.4 s, peak RSS 159→250 MiB, 87 scans guarded. Batching 5,938 entries: commands 6,822→15, time 60.05→0.55 s.

Gauges: VRAM, scanout, input trace, GPU sim, [sim display](performance.md#simulated-display); `ux` feeds input-to-photon, pacing. Hardware-only: `overlay-translucent-blend`, `vrr-cursor-only`; rest in techniques.toml.

KMS `--dry-run` needs VT. `wm-flow-client` CI, lint.

WM unit tests build once ([`--test unit`](../../libs/support/unit/src/lib.rs)): 35.0→23.9 s.
