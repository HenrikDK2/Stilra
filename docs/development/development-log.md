# Development log

## Desktop

WM culls occluded draws. Panel skips title-only layouts. Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% background visibility, keeping panel and dock blur.

Approved Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and [sharing popovers](../usage/samba.md). Menu A R1 restores **Compress** and 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

Approved Create archive R3 shows source, optional size and icon.

Approved Files R1 layout 2 centers confirmations over full-window dimming; dialogs move by heading.

Approved Files R4 manages shares and share-only accounts through administrator approval on a dedicated worker. [Guarded](../usage/samba.md) sharing pins devices. Network R5 B updates the SMB dialog, picker and sidebar.

Approved login/unlock fades last 300/260 ms. Account switches retain 220 ms.

Approved disclosures reverse over 100 ms. Dashboard and Task Manager retain timing.

[Greeter handoff](../usage/display-handoff.md) defaults on without boot passphrases. First commits keep matching links.

## Maintenance

Executable lookup, file openers check type; D-Bus decoding bounded; release passes share one snapshot.

Files fixtures configure palette, motion and viewer.

Files resolves effective shortcuts, separates network operations, rejects stale metadata.

Properties reuses app data. Seek refreshes artwork changes. Panel tracks Bluetooth owners.

[Trusted networks](../usage/samba.md#trusted-networks) pin router keys.

ZeroTier clips disclosure blur, sleeps closed.

Apps share clipboard readiness, seat setup, key symbols, menu sizing, configuration traversal, rtnetlink and base64 parsing.

SSH prompt construction stays separate.

Smoke tests use compiled catalogs. Nix validates components against Cargo metadata.

Check plans explain selection. Doctor probes prerequisites.

Launchers serve guidance. Review previews preserve manual logs.

WM row history tracks generations and retries. Delayed comparisons require full copies. Negative coordinates retain rounding.

WM checks callback state, shares retention policy and frosted client bindings. Eligible wallpaper blurs skip intermediate layers.

Window frost samples mid-fade.

Profile stages derive retention from one list; shadow spans; submit excludes record; unobserved causes name the missing evidence.

Viewport-scaled HDR stays whole; FP16 reads PQ-encode.

Upload profiles keep mixed routes. Settings defer MCP schemas.

## CI performance

Nix 2.31.2 ABBA: CPU 17.0→6.4 s, peak RSS 159→250 MiB, 87 scans guarded. Batching 5,938 entries: commands 6,822→15, time 60.05→0.55 s.

`just opt` forwards arguments. shm failures trace step, errno; `shm-import-retry`.
