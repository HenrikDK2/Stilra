# Development log

## Desktop

[WM](multiwindow.md) culls occluded draws. Panel skips title-only layouts. Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R2](../usage/display.md#appearance) supersedes R1 with 7% wallpaper tint and keeps live panel and dock blur.

Approved Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and authenticated [usershares](../usage/samba.md). Menu A R1 restores **Compress** and 272px minimum width.

[Archive passwords](../contracts/files.md#archive-availability) have [guest ZIP coverage](launchers.md#native-caches-and-worktrees). [NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

Approved Create archive R3 shows source, optional size and archive icon.

Approved Files R4 manages shares and Samba passwords through administrator approval on a dedicated worker. Configured exports remain external. Network R5 B updates the SMB dialog, picker and sidebar.

## Maintenance

Files retries rejected scans. Menus retain roots. Services retain failures. Task Manager dispatches named actions. Portals share decoding. Lint preserves unusual paths.

Nix tracks the frost shader and checks package inventory. CI covers Samba administration.

Task Manager and Files share trusted pkexec discovery.

Panel, Files and Seek share SquashFS, DwarFS and ISO AppImage readers.

GVfs and SMB share strict URI encoding.

Files and Seek share executable artwork, mount checks and desktop metadata.

Files and Image Viewer share cursor feedback.

Widgets support error subtitles, file symbols and icon colors.

System animation settings preserve submillisecond precision.

## 2026-12-15 — CI performance

Busy-host medians (default three ABBA blocks) cannot establish CI gains.

- Shallow checkout cut packed bytes 56,584,263→7,761,457. Batched Git cut stress CPU 296→187 ms (identical refs).
- Cargo.lock filtering cut Files rebuilds 15→1 derivations. Guarding 87 scans cut CPU 17.0→6.4 seconds, raising peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching directory creation cut commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs, 5,938 matching entries).
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA). 29 clones share one 38.4 ms scan.
- CI shell reuse cut WM pixel-check inputs 51→39. DE grouped Cargo runs 10→4. Warm checks fell 1.491→0.043 seconds outside sandbox outputs.

Journeys reuse 23 frames. Synthetic 320×160 corner changes at 1280×800 improved 4.87→1.26 ms (maximum difference) and 3.34→0.93 ms (damage bounds, Rust 1.100.1, flow, five ABBA blocks).
