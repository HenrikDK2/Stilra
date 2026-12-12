# Handoff (single agent, branch `WIP`)

Default direct assignment: single agent, implement, verify, commit. Explicit lead assignment follows [lead](lead.md); preserve owner scope. Tick tasks in the same commit. First unchecked task is next unless dependencies or owner priority say otherwise. Merge history = `git log`.

## Repository cleanup
- Root cleanup `ad27c4fd`: 135 focused tooling tests, fmt/clippy, guards, lines, attribution, docs/budget/routing passed. Full product/Nix/GPU checks were not run.
- Agent context changes implemented on WIP: before integration run focused Rust tests/fmt/clippy, Claude/Codex hook smoke tests, docs/guards/budget checks, independent review and paired task trials per [docs maintenance](docs-maintenance.md). See [hooks](hooks.md). No product task was completed by this cleanup.

## Start here
1. `git checkout WIP` (`main` `cce536d` + 10 unverified `wip/*` branches merged). Prefix repo commands with `scripts/dev/dev` when Nix is available; otherwise use the toolchain pinned in `nix/rust-toolchain.toml` directly. Set `CARGO_TARGET_DIR` to a writable build directory (devbox: `/tmp/target-wip`), build `cargo build --locked -p stilra-dev`, then run `$CARGO_TARGET_DIR/debug/stilra-dev`. Product iteration profile: `bench-fast`.
2. At the root cleanup commit `ad27c4fd`, `check-guards` passed: shared handoff Markdown editing lives in `tools/common`; `tools/dev` is 24993 lines, below the unchanged 25000 ceiling. Workspace `cargo fmt --all -- --check` still fails at `packages/file-manager/files/src/app/input/keys.rs:265`; `check-quality` reports 11 existing UI/Files/panel files (spacing and that long line).
2b. Reported product build blocker, not rerun during repository cleanup: `cargo check --workspace --all-targets --profile bench-fast` fails in `wm`, `packages/wm/wm/src/render/gpu/callbacks.rs:15,30,39` E0502 (`state.surfaces`/`state.trace` borrowed immutably then mutably; task 2). Fix first; more errors may appear afterwards.
3. Work tasks in listed order (task 2 first, then task 1; rest independent). One commit per task (squash the WIP snapshot), message style `<area>: <imperative summary>`, no `Co-Authored-By`/AI trailers.
4. When all tasks are done and gated: merge `WIP` into `main`, push `main`, delete `origin/wip/*` and `origin/WIP`, then update this file.

## Gate (per task, before commit)
- `cargo fmt --check`; `cargo clippy -p <crates> --all-targets -- -D warnings`; tests named per task.
- `$CARGO_TARGET_DIR/debug/stilra-dev check-quality`, `check-lines` (`.rs` <= 300 code lines, <= 100 cols), `check-guards` (`packages/wm/wm/src/` <= 67000 lines), `check-attribution`; `check-ui-home` for UI; `check-docs`/`check-budget` after editing docs.
- `panel` and `stilra-notifications-daemon` are bin-only: use `--bins`. Panel tests must not pull `wm`/`stilra_journey` (duplicate `#[global_allocator]`).
- Cannot run on devbox: Vulkan `Fixture`/`journey_*` tests (`hostile_new_id`, `motion_cost`), `nix` eval, `shaders` lint (no `/dev/dri`, `VK_KHR_external_semaphore_fd`, `glslangValidator`). State this in commit bodies of affected tasks.
- No stored screenshots/dumps/binaries. UI components go in `stilra_ui` (reuse first; `docs/architecture/design-language.md`).

## Tasks
Source branches `origin/wip/<name>` are reference only. Read listed contracts via `just tool task-context show ID...`; expand only for affected dependencies.
- [ ] 2. xwayland-cursor (FIX BUILD FIRST): Steam/XWayland windows don't get cursor shape changes (fine in Wayland windows). Fix cursor-surface frame callbacks in `backend/kms/timing.rs`, `render/gpu/callbacks.rs`; test `cursor_surface_callbacks_complete_in_gpu_callbacks`; audit other cursor paths. `-p wm --lib -p wm-xwayland`. Contracts: input.cursor, window.xwayland, display.presentation.
- [ ] 1. wm-loop-pass (owner's last optimization pass): move ClientData/Dispatch out of `packages/wm/wm/src/testing/pass.rs` (332 -> <= 300). Tests `-p wm-kms -p wm --lib -p wm --test input_wake_pass`. Bench (`bench-fast`) baseline 1.609/2.619/5.062/44.011 us -> candidate 0.903/0.895/3.313/3.377 us; commit body needs numbers + `Perf-doc:` trailer. Contracts: performance.architecture, performance.resources, performance.measurement.
- [ ] 3. wine-input: Wine XWayland typing/focus; ICCCM `SetInputFocus(None, x_time)` + focus plan in `libs/protocol/x11/src/requests.rs`, `wm-xwayland/src/{keys.rs,manager/*}`, `wm/src/xwayland/reconcile.rs`. `-p stilra-x11 -p wm-xwayland -p wm --lib`. Contracts: window.xwayland, window.activation, input.keybindings.
  - Worker 3 checkpoint (blocked): timestamped ICCCM focus, generation-checked key handover, child-focus reconciliation and regression coverage. Rust/Nix gates, failing-first/20-run journey evidence and independent acceptance pending; coordinate task 2 build dependency with worker 1 via lead.
- [ ] 4. security-f2: split `libs/platform/os/src/permissions.rs` (329) <= 300. `is_trusted_mode` wrongly rejects `/nix/store` `0o1775` root:nixbld: accept it; reject `/tmp` `0o1777` and other writable dirs; fix `remove_elevated` parent-swap TOCTOU and `verified_tool` sticky-dir acceptance. `-p stilra-os -p files-ops`. Contracts: files.permissions, files.trash, session.polkit, coding.issue-review.
- [ ] 5. files-fuse-ops (phone/USB Slice B): split `files-ops/src/devices.rs` (338) and `fileops/direct.rs` (305) <= 300; add tests. `-p files-ops`. Contracts: files.navigation, files.permissions.
- [ ] 6. files-gvfs-monitor (Slice C): drop `unsafe libc::getuid` (`gvfs.rs:127`), `is_empty()` calls (`:194`,`:239`), unused statvfs import (`loader.rs:29`), false mounted state from mtp/afc URI (`:233`), `set_var` test race (`:287`). `-p files-ops`. Blocked: code checkpoint; required gates not run (no Rust/Nix). Contracts: files.navigation, files.config.
- [ ] 7. files-kbd-nav (Files keyboard navigation best practices): grid LEFT/RIGHT (`focus.rs:72-97`), pathbar Tab trap (`input/keys.rs:53`), cursor focus ring (`list.rs:243`, `grid/paint.rs:44`), Ctrl+Space toggle (`Entries::select(id,true)` already toggles), real tests replacing `focus_cycling_order` stub. `-p files`. Contracts: files.navigation, files.selection, files.pointer, design.principles. Blocked: worker 7 code checkpoint; required Rust/UI gates, failing-first runs and independent acceptance pending (toolchain unavailable).
- [ ] 8. orch-base-fix: focused `stilra-dev` fmt, clippy and tests pass; the size guard is fixed. Complete acceptance of the merged orchestration changes and full branch gates after the remaining product failures are resolved. Contracts: verification.gates, assignment.format.
- [ ] 9. panel-notice-icon: card shows `entry.image`, else sender app icon, else omit the 40x40 gray tile; left-align text/body/buttons; subtle bell glyph beside app name. Fix `notice.rs:52` E0308, `:53` nesting, `rows.rs:29,36` INSET vs TEXT by `has_art`, `ui/widgets/notification.rs` <= 300 (356 now). Tests via `Widgets::new(&mut text,&theme,&mut shapes).draw(pixels,region,scale,|brush|..)` (`Brush::new` does not exist). `-p stilra-ui -p panel --bins`; clippy also `-p stilra-notifications-daemon`. Contracts: surface.notifications, panel.base, app.widgets, design.principles.
- [ ] 10. panel-tray-layout: tray + status icons in one 2-column grid, consistent alignment, normalized size/padding (`rail/paint/tray.rs`, `rail/widgets/status.rs`, `GLYPH=20 CELL=24 PITCH=28`). `grid_cell` i32 cast, capacity `total_capacity.saturating_sub(status_count)`, restore 2 deleted comments, fix test imports, real rect/overflow tests. `-p panel --bins`. Contracts: panel.tray, panel.base, design.principles.
  - Worker 10 checkpoint: unified grid and overflow/hit regression coverage; Rust/UI gates and independent acceptance pending (toolchain unavailable).
- [ ] 11. files-viewer (not started, no WIP): `packages/file-manager/files/src/app/viewer.rs` (close at `:116` sets `viewer.view = None`): smoothness, close animation, click outside exits (click vs drag), no aspect warp on image switch. Preserve `#![forbid(unsafe_code)]` and `Overlay::dialog`. `-p stilra-ui -p stilra-app -p files -p image-viewer`. Contracts: surface.viewer, rendering.animations, app.widgets, design.principles.

## Then (not started, in order)
- `files-devices-ui` (needs 5, 6, 7): `files/src/app/sidebar/devices*`, `navigation.rs`.
- `x11-tray-proto` (needs 3): `libs/protocol/x11/src/{lib.rs,events*,requests*,wm/atoms.rs}` -> `xembed-tray-bridge` (new `packages/wm/xembed-tray/`) -> `wm-xwayland-tray-isolation` (needs 2; `wm-xwayland` + `wm-session/src/spawn/`).

## Context
- Owner rules: focus on bug fixes/features, no more optimization after task 1; terse reports; disclose unverified gates; always merge finished gated work to `main` and push.
- Renderer Vulkan-only + lavapipe fallback; Nix is the only install path; native gamut default for B-HDR.
- Open notes: LGN-01 `TakeDevice`/`ReleaseDevice` still sync; WMH-08 inhibitor escape key = owner choice; UD fix `fb8d4be7` not independently re-reviewed; colour management intentionally skips protocol v1 `max_cll`/`max_fall` range error (mpv).
- Unverified on owner hardware: see [owner acceptance checks](../testing/hardware-test.md#owner-acceptance-checks).
