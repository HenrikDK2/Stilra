# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Merge history = `git log`; only live state here.

## Base
- Branch `main` (lead works directly on `main`) = `8573718` before this handoff (merged Phase-1: `49caeed` `nix-devices`, `d60f7dd` `notif-flake`, `0fa73a2` `sni-context-menu`). Tooling: `stilra-dev`, `stilra-bench`, `stilra-launch`, `stilra-profile`; hooks via `scripts/hooks/run.sh`.
- Models: Claude `claude-opus-5-5-*`/`claude-sonnet-5-5-*` (5h third-party quota) and Pro `gemini-4-{carbon,neon,hydrogen}-*` (per-model individual quota) for Rust; `gemini-3-flash` unsuitable for Rust implementation; Flash-Lite `gemini-3.5-flash-lite` for read-only audits. Wave-2 v2 stopped on `resource_exhausted: Individual quota reached`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (`scripts/dev/cloud-setup`). Worktrees under `/home/antigravity/wt-<name>` with `CARGO_TARGET_DIR=/tmp/target-<name>`; no `send_later`.
- Devbox runtime constraints: `nix`, `just`, and `glslangValidator` are not installed (run `cargo` + `.target/debug/stilra-dev` directly); `/dev/dri` and `/dev/udmabuf` absent and Mesa 25.2.8 lavapipe lacks `VK_KHR_external_semaphore_fd`, so Vulkan `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`) cannot run here.

## Owner requests (open)
- Optimization stopped after task #7; focus exclusively on bug fixes and feature work. Lead orchestrates and swarms workers across Opus/Sonnet/Pro tiers matched to task complexity (lead does not implement product code).
- Standing rules: report milestones and decisions only; keep this handoff current with every update so the owner can continue elsewhere; always merge finished gated work to `main` and push `main` without asking.
- Open items (branch = WIP in `## Workers`):
  1. Files phone & USB: Slice A (`nix-devices`, `49caeed`) merged; Slice B `wip/files-fuse-ops`, Slice C `wip/files-gvfs-monitor`; Slice D `files-devices-ui` queued.
  2. Wine: (a) native tray Slice 2 (`sni-context-menu`, `0fa73a2`) merged; Slices 1/3/4 queued; (b) XWayland typing/focus `wip/wine-input`.
  3. Notifications (Option B): render `entry.image`, else sender app desktop icon, else omit the 40x40 gray tile; left-align text + body/buttons; subtle inline bell glyph beside app name (`wip/panel-notice-icon`).
  4. Panel tray (Option A): tray items + status icons in one 2-column grid, consistent column alignment, normalized icon size/padding (`wip/panel-tray-layout`).
  5. Files image viewer: smoothness/lag, closing animation, click outside image exits (click vs drag), no aspect-ratio warp when switching images (`files-viewer`, no WIP).
  6. Sunity cursor shapes missing inside XWayland windows (Steam); fine in Wayland windows (`wip/xwayland-cursor`).
  7. Files keyboard navigation best practices (`wip/files-kbd-nav`).
  8. Task #7 `wm` per-wake loop-pass cost, last optimization pass (`wip/wm-loop-pass`; baseline 1.609/2.619/5.062/44.011 us -> candidate 0.903/0.895/3.313/3.377 us `bench-fast`).

## Decisions
- Tiers: Opus/Sonnet/Pro for Rust/UI/architecture/security; Flash-Lite for read-only audits/inventories.
- One worker, one disjoint deliverable on `worker/<name>` branch in `/home/antigravity/wt-<name>` from `main`; workers NEVER push or modify `main`. Killed swarm names cannot be reused: relaunch as `<name>-v3`.
- UI components belong in the single widget crate `stilra_ui` (reuse before adding; follow `docs/architecture/design-language.md`; `check-ui-home`). No stored screenshots, dumps, or binaries in git (`check-guards`).
- Renderer is Vulkan-only + lavapipe fallback; native gamut default for B-HDR (`sdr-gamut = native|srgb`); KWin defaults. Nix is the only install path (`release` builds by owner; devbox uses `--profile bench-fast` + non-Vulkan tests).
- Never add `Co-Authored-By` or AI attribution trailers (`check-attribution`). `.rs` files <= 300 code lines (`check-lines`); `packages/wm/wm/src/` <= 67000 lines (`check-guards`). Report unverified gates (Vulkan/shaders/nix/real hardware) explicitly in commits and replies.

## Workers
No live workers. All WIP is unverified and pushed to `origin/wip/<name>` (tip = snapshot commit `wip: <name> snapshot`; squash before merge). Resume: `git worktree add /home/antigravity/wt-<name> -b worker/<name> origin/wip/<name>`, rebase onto `main`, finish, then lead gates. Every branch also needs clippy `-D warnings`, `cargo fmt --check`, `check-quality`/`check-lines`/`check-guards`/`check-attribution` (+ `check-ui-home` for UI).
- `wip/wm-loop-pass` (`2b46565`, base `4509221`): `wm-kms` report move, `state/pass.rs`, new `testing/pass.rs` (332 lines) + `tests/input_wake_pass.rs`. Left: move ClientData/Dispatch out of `testing/pass.rs` (<= 300), `-p wm-kms -p wm --lib -p wm --test input_wake_pass`, `check-guards` <= 67000, squash with bench numbers + `Perf-doc:` trailer. Supersedes local `wip/wm-loop-pass-draft` (`876dc70`).
- `wip/xwayland-cursor` (`6bc0862`, base `4509221`): cursor-surface frame callbacks in `backend/kms/timing.rs`, `render/gpu/callbacks.rs` + test `cursor_surface_callbacks_complete_in_gpu_callbacks`. Left: verify, audit other XWayland cursor paths, `-p wm --lib -p wm-xwayland`.
- `wip/wine-input` (`7a555a5`, base `4509221`): ICCCM focus (`SetInputFocus(None, x_time)`, focus plan) across `libs/protocol/x11/src/requests.rs`, `wm-xwayland/src/{keys.rs,manager/*}`, `wm/src/xwayland/reconcile.rs`. Left: verify, `-p stilra-x11 -p wm-xwayland -p wm --lib`.
- `wip/security-f2` (`3529d6b`, base `4509221`): `libs/platform/os/src/permissions.rs` (329) + `permissions/tests.rs`. Bug: `is_trusted_mode` rejects `/nix/store` `0o1775` root:nixbld. Left: split <= 300, accept `/nix/store`, reject `/tmp` `0o1777` and other writable dirs, fix `remove_elevated` TOCTOU, `-p stilra-os -p files-ops`.
- `wip/files-fuse-ops` (`39f3542`, base `4509221`): `files-ops` `devices.rs` (338), new `fileops/direct.rs` (305), `fileops/{transfer,trash}.rs`. Left: split both <= 300, tests, `-p files-ops`.
- `files-viewer` (no WIP; restart from `main`): all 4 item-5 fixes; preserve `#![forbid(unsafe_code)]` and `Overlay::dialog`; close at `files/src/app/viewer.rs:116`. `-p stilra-ui -p stilra-app -p files -p image-viewer`.
- `wip/files-kbd-nav` (`588a16a`, base `8573718`): 3 commits + snapshot (`grid/paint.rs`, `input/keys.rs`, `list.rs`). Left: grid LEFT/RIGHT (`focus.rs:72-97`), pathbar Tab trap (`keys.rs:53`), cursor focus ring (`list.rs:243`, `grid/paint.rs:44`), Ctrl+Space toggle (`Entries::select` already toggles), real tests replacing `focus_cycling_order` stub; `-p files`.
- `wip/orch-base-fix` (`fbde40d`, base `8573718`): `tools/dev/src/ops/{orch_observe,orchestrate,watch}.rs`. Left: fmt, body-spacing (`orch_observe.rs:125,188,200`, `orchestrate.rs:20,31,54,187,226,238,270,285`, `watch.rs:188`), collapsible_if (`orch_observe.rs:188,189`, `orchestrate.rs:57`); `-p stilra-dev`.
- `wip/files-gvfs-monitor` (`c25d865`, base `8573718`): `gvfs.rs`, `gvfs/`, `loader.rs`. Left: drop `unsafe libc::getuid` (`gvfs.rs:127`), `is_empty()` (`:194`, `:239`), unused statvfs import (`loader.rs:29`), false mounted state from mtp/afc URI (`:233`), `set_var` race in tests (`:287`); `-p files-ops`.
- `wip/panel-notice-icon` (`413c795`, base `8573718`): `ui/widgets/notification.rs` (356) + `notification/`, `dashboard/drawer/card/rows.rs`, `dashboard/paint/card/notice.rs`. Left: tests via `Widgets::new(..).draw(..)` (no `Brush::new`), `notice.rs:52` E0308 + `:53` excessive_nesting, `rows.rs:29,36` INSET vs TEXT by `has_art`, `notification.rs` <= 300; `-p stilra-ui -p panel --bins`, clippy incl. `stilra-notifications-daemon`.
- `wip/panel-tray-layout` (`05b8523`, base `8573718`): `rail/paint/tray.rs`, `rail/widgets/status.rs` + `status/`. Left: `grid_cell` i32 cast, capacity `total_capacity.saturating_sub(status_count)`, restore 2 deleted comments, normalize tray vs status icon padding, fix test imports (no `wm`/`stilra_journey` in panel tests: duplicate `#[global_allocator]`), real rect/overflow tests; `-p panel --bins`.

## Queued
- `files-devices-ui` (Item 1 Slice D, after `files-fuse-ops`, `files-gvfs-monitor`, `files-kbd-nav`): `files/src/app/sidebar/devices*`, `navigation.rs`.
- `x11-tray-proto` (Item 2a Slice 1, after `wine-input`): `libs/protocol/x11/src/{lib.rs,events*,requests*,wm/atoms.rs}`.
- `xembed-tray-bridge` (Item 2a Slice 3, after `x11-tray-proto`): new `packages/wm/xembed-tray/` crate.
- `wm-xwayland-tray-isolation` (Item 2a Slice 4, after `wine-input`, `xwayland-cursor`, `xembed-tray-bridge`): `wm-xwayland` + `wm-session/src/spawn/`.

## Open review notes
- F2 `remove_elevated` parent-swap race; `verified_tool` accepts root-owned sticky dirs (`wip/security-f2`). LGN-01: `TakeDevice`/`ReleaseDevice` still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit `fb8d4be7` not independently re-reviewed.
- Real GPU/hardware behavior unverified in cloud/devbox; state explicitly in affected commit bodies and owner reports.

## Known failures
- Devbox lacks `/dev/dri`, `/dev/udmabuf`, `VK_KHR_external_semaphore_fd`, `nix`, `just`, and `glslangValidator`: headless Vulkan/lavapipe `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`), `nix` eval/build (`nix-devices` `49caeed`), and `shaders` lint fail or cannot run here.
- Unverified on owner hardware (`docs/migration-2026-12.md` section d): real GPU/KMS, KVM VM test, mpv vaapi + HDR journeys, bench/churn 10/10 + planted leak, sandbox launcher, profiler Nix build; prior hardware-unverified items (`motion coalescing`, `context-menu separator`, `in-place diff`, `udmabuf`, `greeter cursor`, `archive Properties`, `notification_expiry` `d60f7dd`).
- Deviation: colour management does not raise protocol v1 `max_cll`/`max_fall` range error (mpv compatibility).
- Lead disk: allowance ~70 GB; prune `.target/lead/gate-wt/.target` and `.target/flow` when low.

## Next actions
- When quota resets, relaunch `## Workers` items as `<name>-v3` from their `origin/wip/<name>` branches; gate independently, merge `--no-ff` to `main`, delete the `wip/<name>` branch.
- Launch `## Queued` slices once dependencies land.
- Owner hardware checks (`docs/migration-2026-12.md` section d).
