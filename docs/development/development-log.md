# Development log

## Desktop

WM R-opt: SDR colour stage follows the shown night tint, Vulkan pipeline cache persists with effect pipelines built after frames, `FB_DAMAGE_CLIPS` for dumb-buffer flips; switches in the [registry](../../libs/platform/sys/src/opt/registry.rs).

WM culls occluded draws, VRAM. Panel skips title-only layouts. [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% background visibility, keeping panel, dock blur.

Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares), [sharing popovers](../usage/samba.md). Menu A R1 restores **Compress**, 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd via nix-ld.

Archive R3 shows source, size, icon.

Files R1 layout 2 centers confirmations; dialogs move by heading.

Files R4 manages shares and share-only accounts through administrator approval on a worker. [Guarded](../usage/samba.md) sharing pins devices. Network R5 B updates SMB dialog, picker, sidebar.

login/unlock fades: 300/260 ms; disclosures reverse over 100 ms. Dashboard, Task Manager retain timing.

[Greeter handoff](../usage/display-handoff.md) defaults on without boot passphrases, keeps greeter's frame.

Files startup marks, fused listing, upload bench; tests use the [result cache](testing.md#result-cache).

## Maintenance

[Host-tool launcher](launchers.md#host-tools) is std-only Rust built by plain `rustc`. The [nightly pin](checks.md) brought lint fixes.

Launchers cache stilra-score; CI drops stress, shards evals. Stress records fixtures, caches baselines, `--switch` confirms in-build; opt-verify scopes diffs; jobs fit RAM. Stilra-dev shares file URI encoding through the stilra-file-uri leaf.

Executable lookup, openers typed; D-Bus bounded; releases share a snapshot.

ui-core split.

[Promote staging](../../.github/workflows/promote-staging.yml) merges green staging→main PRs.

Files fixtures configure palette, motion, viewer; resolves shortcuts, splits network operations, rejects stale metadata, caps history, heap.

Properties reuses app data. Panel tracks Bluetooth.

[Trusted networks](../usage/samba.md#trusted-networks) pin router keys.

ZeroTier clips blur, sleeps closed; Rust imports directories.

Apps share clipboard readiness, key symbols, menu sizing, config traversal.

Smoke tests use compiled catalogs. Fakes replace syncobj, flips. Nix checks components against Cargo metadata.

WM row history tracks generations and retries. Delayed comparisons require full copies. Negative coordinates retain rounding.

WM checks callbacks, retention policy and frosted bindings. Wallpaper blurs skip intermediate layers.

Profile stages share one retention list; dump worker reads smaps; captures [spill to disk](profile-capture.md#lost-events).

Viewport-scaled HDR stays whole; FP16 reads PQ-encode.

Vague names renamed descriptively.

Upload profiles keep mixed routes. Settings defer MCP schemas.

Harden tooling: fuzz targets, cargo-deny, sanitizers ([hardening](hardening.md)).

Nix component inventory lists `stilra-vmtest`; `stilra-bench` takes `stilra-fixtures` through `workspace = true`.

## CI performance

Nix 2.31.2 ABBA: CPU 17.0→6.4 s, peak RSS 159→250 MiB, 87 scans guarded. Batching 5,938 entries: commands 6,822→15, time 60.05→0.55 s.

Gauges: VRAM, scanout, input trace, GPU sim, [sim display](performance.md#simulated-display); `ux` feeds (input-to-photon, pacing). `opt` forwards args. `shm-import-retry`, `shared-fence-timer`, `evdev-short-read`.

KMS `--dry-run` needs a text VT.
