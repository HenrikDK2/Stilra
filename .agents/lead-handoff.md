# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Merge history = `git log`; only live state here.

## Base
- Branch `main` (lead works directly on `main`) = `0fa73a2` (merged Phase-1: `49caeed` `nix-devices`, `d60f7dd` `notif-flake`, `0fa73a2` `sni-context-menu`). Tooling: `stilra-dev`, `stilra-bench`, `stilra-launch`, `stilra-profile`; hooks via `scripts/hooks/run.sh`.
- Task #7 (`wm` per-wake loop-pass cost, final optimization pass) draft parked on `wip/wm-loop-pass-draft` (`876dc70d5`, baseline 1.609/2.619/5.062/44.011 us -> candidate 0.903/0.895/3.313/3.377 us in `bench-fast`; hit `packages/wm/wm` 67000-line crate cap) and assigned to `wm-loop-pass-v2` to finish cleanly; optimization work is closed after this pass.
- Models: Pro-tier Rust pool `gemini-4-carbon-medium` and `gemini-4-neon-medium` (`claude-opus-5-5-medium`/`claude-sonnet-5-5-medium` hit third-party 5h quota limit and `gemini-4-hydrogen-medium` hit per-model quota; `gemini-3-flash` unsuitable for Rust implementation); Flash-Lite `gemini-3.5-flash-lite` for read-only audits.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (`scripts/dev/cloud-setup`). Worktrees live under `/home/antigravity/wt-<name>` with `CARGO_TARGET_DIR=/tmp/target-<name>`; no `send_later`.
- Devbox runtime constraints: `nix`, `just`, and `glslangValidator` are not installed (run `cargo` + `.target/debug/stilra-dev` directly); `/dev/dri` and `/dev/udmabuf` absent and Mesa 25.2.8 lavapipe lacks `VK_KHR_external_semaphore_fd`, so Vulkan `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`) cannot run here.

## Owner requests (open)
- Optimization stopped after task #7; focus exclusively on bug fixes and feature work. Lead orchestrates and swarms workers across Pro/Opus/Sonnet tiers matched to task complexity (lead does not implement product code).
- Standing rules: report milestones and decisions only; NO compaction, handoff, or rotation before 300K; always merge finished gated work to `main` and push `main` without asking.
- Open items:
  1. Files phone & USB support: Slice A (`nix-devices`, `49caeed`) merged; Slices B (`files-fuse-ops-v2`) and C (`files-gvfs-monitor-v2`) active; Slice D (`files-devices-ui`) queued.
  2. Wine: (a) Slice 2 (`sni-context-menu`, `0fa73a2`) merged; Slices 1/3/4 queued after `wine-input-v2` and `xwayland-cursor-v2`; (b) Wine XWayland typing/focus (`wine-input-v2`) active.
  3. Notifications (Option B): render `entry.image` if present, else real sender app desktop icon, else omit 40x40 gray tile cleanly, left-align text + body/buttons, and show subtle inline bell glyph beside app name (`panel-notice-icon-v2`).
  4. Panel tray (Option A): flow tray items + status icons in a single unified 2-column grid with consistent column alignment and normalized icon sizing/padding (`panel-tray-layout-v2`).
  5. Files image viewer: smoothness/lag, closing animation instead of immediate close, click outside image exits viewer, eliminate aspect-ratio warp when switching images (`files-viewer-v2`).
  6. XWayland / Steam cursor shapes: Sunity cursor state changes missing inside XWayland windows (`xwayland-cursor-v2` cursor surface frame callbacks + secondary cursor paths).
  7. Files keyboard navigation: best-practice keyboard navigation in Files (`files-kbd-nav-v2`).

## Decisions
- Tiers: Pro (`gemini-4-carbon-medium`, `gemini-4-neon-medium`) / Opus (`claude-opus-5-5-medium`) / Sonnet (`claude-sonnet-5-5-medium`) for Rust/UI/architecture/security; Flash-Lite (`gemini-3.5-flash-lite`) for read-only audits/inventories.
- One worker, one disjoint deliverable on `worker/<name>` branch in `/home/antigravity/wt-<name>` from `main`; workers NEVER push or modify `main`.
- UI components belong in the single widget crate `stilra_ui` (reuse before adding; follow `docs/architecture/design-language.md`; `check-ui-home`). No stored screenshots, dumps, or binaries in git (`check-guards`).
- Renderer is Vulkan-only + lavapipe fallback; native gamut default for B-HDR (`sdr-gamut = native|srgb`); KWin defaults. Nix is the only install path (`release` builds by owner; devbox uses `--profile bench-fast` + non-Vulkan tests).
- Never add `Co-Authored-By` or AI attribution trailers (`check-attribution`). `.rs` files <= 300 code lines (`check-lines`); `packages/wm/wm/src/` <= 67000 lines (`check-guards`). Report unverified gates (Vulkan/shaders/nix/real hardware) explicitly in commits and replies.

## Workers
- `wm-loop-pass-v2` (`gemini-4-carbon-medium`, `wt-wm-loop-pass`): finish task #7 crate-size split (`testing/pass.rs` <= 300 code lines).
- `xwayland-cursor-v2` (`gemini-4-carbon-medium`, `wt-xwayland-cursor`): Item 6 Steam/XWayland Sunity cursor states.
- `wine-input-v2` (`gemini-4-carbon-medium`, `wt-wine-input`): Item 2(b) Wine XWayland ICCCM focus/typing fix.
- `security-f2-v2` (`gemini-4-carbon-medium`, `wt-security-f2`): F2 `verified_tool` sticky dirs + `remove_elevated` TOCTOU (`permissions.rs` split <= 300 lines, preserve `/nix/store` `0o1775` compatibility).
- `files-fuse-ops-v2` (`gemini-4-carbon-medium`, `wt-files-fuse-ops`): Item 1 Slice B FUSE/GVFS cross-fs ops (`devices.rs`/`direct.rs` <= 300 lines).
- `files-viewer-v2` (`gemini-4-neon-medium`, `wt-files-viewer`): Item 5 image viewer clean implementation preserving `Overlay::dialog` + `#![forbid(unsafe_code)]`.
- `files-kbd-nav-v2` (`gemini-4-neon-medium`, `wt-kbd`): Item 7 grid arrows, `Ctrl+Arrow` ring, pathbar `Tab`, toggle + real unit tests.
- `orch-base-fix-v2` (`gemini-4-neon-medium`, `wt-orch-base-fix`): `orch_observe` base branch fmt + clippy + body-spacing fixes.
- `files-gvfs-monitor-v2` (`gemini-4-neon-medium`, `wt-files-gvfs-monitor`): Item 1 Slice C GVFS phone/MTP/AFC monitor without `unsafe`, false mounted state, or `set_var`.
- `panel-notice-icon-v2` (`gemini-4-neon-medium`, `wt-panel-notice-icon`): Item 3 Option B card/paint/rows alignment fixes + tests.
- `panel-tray-layout-v2` (`gemini-4-neon-medium`, `wt-panel-tray-layout`): Item 4 Option A unified 2-col grid capacity, icon normalization + rect tests.

## Queued
- `files-devices-ui` (Item 1 Slice D, after `files-fuse-ops-v2`, `files-gvfs-monitor-v2`, `files-kbd-nav-v2`): `files/src/app/sidebar/devices*`, `navigation.rs`.
- `x11-tray-proto` (Item 2a Slice 1, after `wine-input-v2`): `libs/protocol/x11/src/{lib.rs,events*,requests*,wm/atoms.rs}`.
- `xembed-tray-bridge` (Item 2a Slice 3, after `x11-tray-proto`): new `packages/wm/xembed-tray/` crate.
- `wm-xwayland-tray-isolation` (Item 2a Slice 4, after `wine-input-v2`, `xwayland-cursor-v2`, `xembed-tray-bridge`): `wm-xwayland` + `wm-session/src/spawn/`.

## Open review notes
- F2 `remove_elevated` parent-swap race; `verified_tool` accepts root-owned sticky dirs (`security-f2-v2` fixing). LGN-01: `TakeDevice`/`ReleaseDevice` still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit `fb8d4be7` not independently re-reviewed.
- Real GPU/hardware behavior unverified in cloud/devbox; state explicitly in affected commit bodies and owner reports.

## Known failures
- Devbox lacks `/dev/dri`, `/dev/udmabuf`, `VK_KHR_external_semaphore_fd`, `nix`, `just`, and `glslangValidator`: headless Vulkan/lavapipe `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`), `nix` eval/build (`nix-devices` `49caeed`), and `shaders` lint fail or cannot run here.
- Unverified on owner hardware (`docs/migration-2026-12.md` section d): real GPU/KMS, KVM VM test, mpv vaapi + HDR journeys, bench/churn 10/10 + planted leak, sandbox launcher, profiler Nix build; prior hardware-unverified items (`motion coalescing`, `context-menu separator`, `in-place diff`, `udmabuf`, `greeter cursor`, `archive Properties`, `notification_expiry` `d60f7dd`).
- Deviation: colour management does not raise protocol v1 `max_cll`/`max_fall` range error (mpv compatibility).
- Lead disk: allowance ~70 GB; prune `.target/lead/gate-wt/.target` and `.target/flow` when low.

## Next actions
- Gate and integrate Wave-2 `*-v2` workers onto `main` as they report `@coordinator [done]`.
- Launch Wave-3 queued slices (`files-devices-ui`, `x11-tray-proto` -> `xembed-tray-bridge` -> `wm-xwayland-tray-isolation`) once dependencies land.
- Owner hardware checks (`docs/migration-2026-12.md` section d). `origin` currently holds only `main` and `claude/eager-feynman-knyy4x`.
