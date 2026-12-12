# WIP branch: single-agent plan

Branch `WIP` = `main` (`cce536d`) + 10 unverified worker branches merged (no conflicts). Nothing here is gated. Do NOT merge `WIP` to `main` wholesale: finish each task, verify, then land per task (cherry-pick/squash per area) or land `WIP` once all gates pass. Devbox lacks `nix`/`just`/`glslangValidator`/GPU: use `cargo` + `.target/debug/stilra-dev`; Vulkan `Fixture`/`journey_*` tests cannot run. Never add AI/Co-Authored-By trailers. `.rs` <= 300 code lines, <= 100 cols, `packages/wm/wm/src/` <= 67000 lines.

Per task: `cargo fmt --check`, `cargo clippy -p <crates> --all-targets -- -D warnings`, tests listed, `stilra-dev check-quality check-lines check-guards check-attribution` (+ `check-ui-home` for UI). `panel` and `stilra-notifications-daemon` are bin-only (`--bins`).

## Known build state
`cargo check --workspace --all-targets --profile bench-fast` fails: `wm` lib, `packages/wm/wm/src/render/gpu/callbacks.rs:15,30,39` E0502 borrow errors (`state.surfaces`/`state.trace`; from xwayland-cursor WIP). Fix first (task 2); other crates may show more errors once `wm` compiles.

## Tasks (independent; do in any order)
1. wm-loop-pass (task #7): move ClientData/Dispatch out of `packages/wm/wm/src/testing/pass.rs` (332 -> <= 300). Tests `-p wm-kms -p wm --lib -p wm --test input_wake_pass`; `check-guards` <= 67000. Bench baseline 1.609/2.619/5.062/44.011 us -> 0.903/0.895/3.313/3.377 us; commit body needs bench numbers + `Perf-doc:` trailer.
2. xwayland-cursor: Steam/XWayland windows don't get cursor shape changes. Fix in `backend/kms/timing.rs`, `render/gpu/callbacks.rs` (test `cursor_surface_callbacks_complete_in_gpu_callbacks`). Audit other cursor paths. `-p wm --lib -p wm-xwayland`.
3. wine-input: ICCCM focus (`SetInputFocus(None, x_time)`, focus plan) in `libs/protocol/x11/src/requests.rs`, `wm-xwayland/src/{keys.rs,manager/*}`, `wm/src/xwayland/reconcile.rs`. `-p stilra-x11 -p wm-xwayland -p wm --lib`.
4. security-f2: split `libs/platform/os/src/permissions.rs` (329) <= 300. `is_trusted_mode` currently rejects `/nix/store` `0o1775` root:nixbld (bug): accept it, reject `/tmp` `0o1777` and other writable dirs; fix `remove_elevated` TOCTOU. `-p stilra-os -p files-ops`.
5. files-fuse-ops: split `files-ops/src/devices.rs` (338) and `fileops/direct.rs` (305) <= 300; add tests. `-p files-ops`.
6. files-gvfs-monitor: remove `unsafe libc::getuid` (`gvfs.rs:127`), `is_empty()` calls (`:194`,`:239`), unused statvfs import (`loader.rs:29`), false mounted from mtp/afc URI (`:233`), `set_var` test race (`:287`). `-p files-ops`.
7. files-kbd-nav: grid LEFT/RIGHT (`focus.rs:72-97`), pathbar Tab trap (`input/keys.rs:53`), cursor focus ring (`list.rs:243`, `grid/paint.rs:44`), Ctrl+Space toggle (`Entries::select(id,true)` toggles), real tests replacing `focus_cycling_order` stub. `-p files`.
8. orch-base-fix: fmt, body-spacing (`orch_observe.rs:125,188,200`, `orchestrate.rs:20,31,54,187,226,238,270,285`, `watch.rs:188`), collapsible_if (`orch_observe.rs:188,189`, `orchestrate.rs:57`). `-p stilra-dev`.
9. panel-notice-icon: card shows `entry.image`, else sender app icon, else omit 40x40 gray tile; left-align text/body/buttons; subtle bell glyph by app name. Fix `notice.rs:52` E0308 and `:53` nesting, `rows.rs:29,36` INSET vs TEXT by `has_art`, `ui/widgets/notification.rs` <= 300 (was 356); tests via `Widgets::new(&mut text,&theme,&mut shapes).draw(pixels,region,scale,|brush|..)` (no `Brush::new`; no `wm`/`stilra_journey` in panel tests: duplicate `#[global_allocator]`). `-p stilra-ui -p panel --bins`; clippy incl. `-p stilra-notifications-daemon`.
10. panel-tray-layout: unified 2-column tray+status grid (`rail/paint/tray.rs`, `rail/widgets/status.rs`). `grid_cell` i32 cast, capacity `total_capacity.saturating_sub(status_count)`, restore 2 deleted comments, normalize tray vs status icon padding (`GLYPH=20 CELL=24 PITCH=28`), fix test imports, real rect/overflow tests. `-p panel --bins`.
11. files-viewer (NOT started): in `packages/file-manager/files/src/app/viewer.rs` (close at `:116`): smoothness, close animation, click outside exits (click vs drag), no aspect warp on image switch. Preserve `#![forbid(unsafe_code)]` and `Overlay::dialog`. `-p stilra-ui -p stilra-app -p files -p image-viewer`.

## Later (after above)
files-devices-ui (sidebar devices, after 5/6/7); x11-tray-proto -> xembed-tray-bridge -> wm-xwayland-tray-isolation. See `.agents/lead-handoff.md`.
