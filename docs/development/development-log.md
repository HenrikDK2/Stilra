# Development log

## Desktop

[WM](multiwindow.md) hashes sealed corners directly, tracks per-surface focus, grows workspace lists lazily, skips hidden output scans, packs uploads, counts staging reuse, narrows activation damage and culls draws behind opaque children. VAES interleaves four rows.

Panel moves strings, skips title-only layouts, limits damage and frees stopped previews. Dock marks track focus. Cycling remembers press focus.

Approved [ZeroTier B R1](../usage/panel.md#zerotier) collapses IDs above members or cached neighbors.

Approved [10% window background](../usage/display.md#appearance).

Approved Files R1 includes [previews](../usage/apps.md#image-viewer), [breadcrumbs](../usage/files.md#navigation-and-devices), [Linux icons](../usage/files.md#previews), [Run in terminal](../usage/files.md#opening-files), direct [SMB](../usage/files.md#network-shares) and authenticated read-only [usershares](../usage/samba.md). Menu A R1 groups folder, file and archive actions, restoring **Compress** and 272px minimum width.

[NixOS](../usage/nix.md#nixos) supplies libglvnd with nix-ld.

ProcessFD negotiates descriptors. Private buses test credential delivery. Files identifies mount-time bus failures.

WM classifies requests. Files separates SMB sources, shares Windows icon scaling and groups [archive passwords](../contracts/files.md#archive-availability).

Tests cover transfers, caches, [profiling](profiling.md), [optimization](performance.md) and [guest ZIP encryption](launchers.md#native-caches-and-worktrees).

## 2026-12-15 — CI performance

Busy-host medians (default three ABBA blocks) cannot establish CI gains.

Policy fetches merge parents. Agent VM retains stress and scoped-check history. Both reuse tools. Grouped filters isolate collectors.

- Shallow checkout cut packed bytes 56,584,263→7,761,457. Batched Git cut stress CPU 296→187 ms (identical refs).
- Cargo.lock filtering cut Files rebuilds 15→1 derivations. Guarding 87 scans cut CPU 17.0→6.4 seconds, raising peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching directory creation across fifteen postPatch scripts cut commands 6,822→15 and time 60.05→0.55 seconds (one ABBA, tmpfs, 5,938 matching entries).
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA). 29 clones share one 38.4 ms scan. Edits replace hardlinks.
- CI shell reuse cut WM pixel-check inputs 51→39, excluding 294,983,761 compressed bytes across sixteen cached outputs.
- DE grouped Cargo runs 10→4. Archives batch duplicates. Passphrase diagnostics check initial P/p. Reusing locked launchers outside sandbox outputs cut warm checks 1.491→0.043 seconds.

Journeys reuse 23 frames. Eleven 1280×800 Task Manager frames avoid 45,056,000 readback bytes. Comparisons skip matching rows. Threshold checks stop at RGB violations. Synthetic 320×160 corner changes at 1280×800 improved 4.87→1.26 ms (maximum difference) and 3.34→0.93 ms (damage bounds, Rust 1.100.1, flow, five ABBA blocks).
