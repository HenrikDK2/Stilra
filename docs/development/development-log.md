# Development log

## Desktop

[WM](multiwindow.md) culls occluded draws. Panel skips title-only layouts. Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% background visibility and keeps live panel and dock blur.

Approved Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and authenticated [usershares](../usage/samba.md). Menu A R1 restores **Compress** and 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

Approved Create archive R3 shows source, optional size and icon.

Approved Files R1 layout 2 centers confirmations over full-window dimming. Approved R1 dialogs move by heading.

Approved Files R4 manages shares and share-only accounts through administrator approval on a dedicated worker. [Guarded](../usage/samba.md) sharing pins devices. Network R5 B updates the SMB dialog, picker and sidebar.

Approved login/unlock fades last 300/260 ms from presentation. Account switches retain 220 ms.

Approved disclosures reverse over 100 ms. Dashboard and Task Manager retain timing.

[Greeter handoff](../usage/display-handoff.md) defaults on without boot passphrases. First commits keep matching links.

## Maintenance

Executable lookup checks type and permissions.

Files fixtures configure palette, motion and viewer independently.

Files resolves effective shortcuts, separates network operations and rejects stale metadata.

Properties reuses application data.

Seek refreshes changed artwork.

Panel covers Bluetooth ownership changes.

ZeroTier clips disclosure blur, sleeps closed.

Apps share clipboard readiness, seat setup, key symbols, menu sizing and configuration traversal.

SSH prompt construction stays separate.

Smoke tests use compiled catalogs. Stress checks installed launchers. Nix validates components against Cargo metadata.

Check plans explain selection. Doctor probes prerequisites.

Launchers serve guidance. Review previews preserve manual logs.

WM row history tracks generations and retries. Delayed comparisons require full copies. Negative coordinates retain rounding.

WM checks callback state and shares retention policy and frosted client bindings. Eligible wallpaper blurs skip an intermediate layer.

Window frost samples visible content throughout fades.

Viewport-scaled HDR stays whole.

Upload profiles preserve mixed routes.

## CI performance

Noisy Nix 2.31.2 ABBA measured CPU 17.0→6.4 seconds and peak RSS 159→250 MiB guarding 87 scans. Batching 5,938 entries reduced commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs).

Synthetic corner checks improved 4.87→1.26 ms (maximum difference, flow, five ABBA blocks).
