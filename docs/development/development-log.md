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

Files retries scans. Services retain failures. Lint preserves unusual paths.

Nix checks shader dependencies and package inventory.

Installed helpers share trusted pkexec discovery.

Apps share SquashFS, DwarFS and ISO AppImage readers, executable artwork, mount checks, URI encoding and desktop metadata.

Viewers share cursor feedback. Animation settings retain precision.

Network parameters have descriptive names.

AppImage readers share a process-group watchdog and retain prefix limits.

Enabled controls use pointer cursors. Light error subtitles use contrasting ink.

Task Manager refreshes cursors after asynchronous paste.

Eligible opaque wallpaper blurs skip an intermediate layer.

## 2026-12-15 — CI performance

Busy-host medians (default three ABBA blocks) cannot establish CI gains.

- Shallow checkout cut packed bytes 56,584,263→7,761,457. Batched Git cut stress CPU 296→187 ms (identical refs).
- Cargo.lock filtering cut Files rebuilds 15→1 derivations. Guarding 87 scans cut CPU 17.0→6.4 seconds, raising peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching directory creation cut commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs, 5,938 matching entries).
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA). 29 clones share one 38.4 ms scan.
- CI shell reuse cut WM pixel-check inputs 51→39. DE grouped Cargo runs 10→4.

Synthetic corner checks improved 4.87→1.26 ms (maximum difference, flow, five ABBA blocks).
