# Development log

## Desktop

[WM](multiwindow.md) tracks per-surface focus, grows workspaces lazily and culls occluded draws.

Panel skips title-only layouts and releases stopped previews.

Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs. [Frost R1](../usage/display.md#appearance) combines 10% wallpaper tint, smooth panel and dock blur, and denser menus.

Approved Files R1 covers [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [terminal actions](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and authenticated read-only [usershares](../usage/samba.md). Menu A R1 restores **Compress** and 272px minimum width.

[NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

Tests cover [profiling](profiling.md), [optimization](performance.md), [archive passwords](../contracts/files.md#archive-availability) and [guest ZIP encryption](launchers.md#native-caches-and-worktrees).

## Maintenance

Files separates share updates from dialog replies. Default menus have roots. Sizing skips unused anchors. System services retain attachment failures until reconnection. Task Manager dispatches named process actions. Portal clients share output decoding. Files tracks idle, pending and retry states. Loader completions retry rejected device scans without repeating Places. Newer snapshots supersede retries. Lint includes branch changes and local edits, preserving unusual paths.

## 2026-12-15 — CI performance

Busy-host medians (default three ABBA blocks) cannot establish CI gains.

Policy fetches merge parents. Agent VM retains stress and scoped-check history. Both reuse tools. Grouped filters isolate collectors.

- Shallow checkout cut packed bytes 56,584,263→7,761,457. Batched Git cut stress CPU 296→187 ms (identical refs).
- Cargo.lock filtering cut Files rebuilds 15→1 derivations. Guarding 87 scans cut CPU 17.0→6.4 seconds, raising peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching directory creation across fifteen postPatch scripts cut commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs, 5,938 matching entries).
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA). 29 clones share one 38.4 ms scan. Edits replace hardlinks.
- CI shell reuse cut WM pixel-check inputs 51→39, excluding 294,983,761 compressed bytes across sixteen cached outputs.
- DE grouped Cargo runs 10→4. Archives batch duplicates. Passphrase diagnostics check initial P/p. Reusing locked launchers outside sandbox outputs cut warm checks 1.491→0.043 seconds.

Journeys reuse 23 frames. Eleven 1280×800 Task Manager frames save 45,056,000 readback bytes. Comparisons skip matching rows and stop at threshold violations. Synthetic 320×160 corner changes at 1280×800 improved 4.87→1.26 ms (maximum difference) and 3.34→0.93 ms (damage bounds, Rust 1.100.1, flow, five ABBA blocks).
