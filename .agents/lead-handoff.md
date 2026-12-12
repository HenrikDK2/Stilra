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
- Open items (all on branch `WIP`; see `## Workers`):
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
- One worker, one disjoint deliverable on `worker/<name>` branch in `/home/antigravity/wt-<name>` from `main`; workers NEVER push or modify `main`. Swarm is not in use: one agent works `WIP`.
- UI components belong in the single widget crate `stilra_ui` (reuse before adding; follow `docs/architecture/design-language.md`; `check-ui-home`). No stored screenshots, dumps, or binaries in git (`check-guards`).
- Renderer is Vulkan-only + lavapipe fallback; native gamut default for B-HDR (`sdr-gamut = native|srgb`); KWin defaults. Nix is the only install path (`release` builds by owner; devbox uses `--profile bench-fast` + non-Vulkan tests).
- Never add `Co-Authored-By` or AI attribution trailers (`check-attribution`). `.rs` files <= 300 code lines (`check-lines`); `packages/wm/wm/src/` <= 67000 lines (`check-guards`). Report unverified gates (Vulkan/shaders/nix/real hardware) explicitly in commits and replies.

## Workers
Single agent on branch `WIP` (= `main` `cce536d` + all 10 `wip/*` merged, unverified; no conflicts). No lead/swarm: one agent does everything below. Do NOT merge `WIP` to `main` until every gate passes; land per task (squash) or all at once.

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
- Single agent: fix build, then tasks 1-11 in `## Workers`, gate each, merge `WIP` to `main`, delete `wip/*` branches.
- Launch `## Queued` slices once dependencies land.
- Owner hardware checks (`docs/migration-2026-12.md` section d).
