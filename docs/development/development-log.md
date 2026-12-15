# Development log

## Desktop

[WM](multiwindow.md) culls occluded draws. Panel skips title-only layouts. Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% wallpaper tint and keeps live panel and dock blur.

Approved Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and authenticated [usershares](../usage/samba.md). Menu A R1 restores **Compress** and 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

Approved Create archive R3 shows source, optional size and archive icon.

Approved Files R4 manages shares and Samba passwords through administrator approval on a dedicated worker. Configured exports remain external. Network R5 B updates the SMB dialog, picker and sidebar.

Approved login and authorized unlock fades last 300 and 260 ms from presentation. Account switches retain 220 ms.

Approved disclosures reverse over 100 ms by default. Dashboard and Task Manager retain existing timing.

## Maintenance

Executable lookup checks file type and permissions across consumers.

Files fixtures configure palette, motion and viewer independently.

DE smoke cases use compiled catalogs. Nix checks component selection against Cargo metadata.

Check plans explain selection. Doctor probes task prerequisites.

Validated launchers serve guidance. Review previews leave log updates manual.

WM row history owns baselines, generations and retries. Delayed comparisons require a fresh full copy. Negative popup coordinates retain output rounding.

Files retries scans. Services retain failures. Helpers verify pkexec. Apps share executable artwork, AppImage readers, mount checks and pointer feedback. Eligible wallpaper blurs skip an intermediate layer.

## CI performance

Busy-host medians cannot establish hosted gains. Measurements used three ABBA blocks unless noted.

- Checkout shrank 56,584,263→7,761,457 bytes. Batched Git reduced CPU 296→187 ms.
- Files rebuilds fell 15→1 derivations. Guarding 87 scans cut CPU 17.0→6.4 seconds but raised peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching 5,938 entries reduced commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs).
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA). 29 clones share one 38.4 ms scan.
- WM pixel inputs fell 51→39. DE grouped Cargo runs fell 10→4.

Synthetic corner checks improved 4.87→1.26 ms (maximum difference, flow, five ABBA blocks).
