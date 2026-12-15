# Development log

## [Multiwindow](multiwindow.md) performance

WM hashes sealed corners directly, tracks per-surface focus, grows workspace lists lazily, skips hidden output scans, packs uploads, counts staging reuse, narrows activation damage and culls draws behind opaque children. VAES interleaves four rows.

Panel moves strings, skips title-only layouts, limits damage and frees stopped previews. Dock marks track focus. Cycling remembers press focus.

## Files sign-in

D-Bus ProcessFD replies negotiate descriptor passing. Private buses test credentials and delivery. Files distinguishes mount-time bus failures.

## 2026-12-15 — CI performance

Busy-host medians cannot establish CI or shipping gains. Three ABBA blocks unless noted.

Policy fetches merge parents. Agent VM retains stress and scoped-check history. Both reuse fresh tools. Grouped filters isolate collectors.

- Shallow checkout shrank packed bytes 56,584,263→7,761,457. Batched Git setup cut stress fixture CPU 296→187 ms with identical refs.
- Restored Cargo.lock filtering cut Files rebuilds 15→1 derivations. Guarding 87 workspace scans cut CPU 17.0→6.4 seconds, raising peak RSS 159→250 MiB (Nix 2.31.2, one noisy ABBA).
- Batching directory creation across fifteen postPatch scripts cut commands 6,822→15 and elapsed seconds 60.05→0.55 (one ABBA, tmpfs). All 5,938 entries matched.
- Cloning 4,503 entries fell 210→98.5 ms (ten ABBA blocks). All 29 clones share a 38.4 ms scan. Edits replace hardlinks.
- Reusing the CI shell cut WM pixel check inputs 51→39, excluding 294,983,761 compressed bytes across sixteen cached outputs.
- DE grouped ten Cargo runs into four. Archives batch duplicates. Diagnostics match initial P/p passphrase markers. Locked launcher reuse outside writable sandbox outputs cut warm checks 1.491→0.043 seconds.

Journeys reuse 23 frames. Eleven Task Manager frames avoid 45,056,000 readback bytes at 1280×800. Comparisons skip identical rows. Threshold checks stop at the first out-of-tolerance RGB difference. Synthetic 1280×800 comparisons with 320×160 corner changes improved 4.87→1.26 ms (maximum difference) and 3.34→0.93 ms (damage bounds, Rust 1.100.1, flow, five ABBA blocks).

## Internals

WM classifies requests. ZeroTier reads cached neighbors. Files separates SMB sources, shares Windows icon scaling and implements approved [preview](../usage/apps.md#image-viewer) and [root breadcrumb](../usage/files.md#navigation-and-devices) R1 designs. [Archive creation](../contracts/files.md#archive-availability) groups passwords.

Tests cover transfers, caches, [profiling](profiling.md), [optimization](performance.md) and [guest ZIP encryption](launchers.md#native-caches-and-worktrees).
