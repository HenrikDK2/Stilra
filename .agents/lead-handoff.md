# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Merge history = `git log`; only live state here.

## Base
- Branch `main` (lead works directly on `main`) = `c54b8eded` (model tiers added across lead docs; refactor merged `a8ec70aba`). Tooling: `stilra-dev`, `stilra-bench`, `stilra-launch`, `stilra-profile`; hooks via `scripts/hooks/run.sh`.
- Task #7 (`wm` per-wake loop-pass cost, final optimization pass) draft parked on `wip/wm-loop-pass-draft` (`876dc70d5`, baseline 1.609/2.619/5.062/44.011 us -> candidate 0.903/0.895/3.313/3.377 us in `bench-fast`; hit `packages/wm/wm` 67000-line crate cap) and handed to worker `wm-loop-pass` to finish cleanly; optimization work is closed after this pass.
- Models (resolved 2026-12-11): Anthropic `claude-haiku-5-5`, `claude-sonnet-5-5-medium`, `claude-opus-5-5-medium` / `claude-fable-5-2`; Google/Antigravity `gemini-3.5-flash-lite` (`flash_lite`), `gemini-3-flash` (`flash`), `gemini-4-hydrogen-medium` (`pro`).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (`scripts/dev/cloud-setup`). Watchdog: `scripts/dev/orchestrate run` in background while workers run; no `send_later`.
- Devbox runtime constraints: `nix`, `just`, and `glslangValidator` are not installed (run `cargo` + `.target/debug/stilra-dev` directly); `/dev/dri` and `/dev/udmabuf` absent and Mesa 25.2.8 lavapipe lacks `VK_KHR_external_semaphore_fd`, so Vulkan `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`) cannot run here.

## Owner requests (open)
- Optimization stopped after task #7; focus exclusively on bug fixes and feature work. Lead orchestrates and swarms workers across Opus, Sonnet, and Google models matched to task complexity (lead does not implement product code).
- Standing rules: report milestones and decisions only; NO compaction, handoff, or rotation before 300K; always merge finished gated work to `main` and push `main` without asking.
- Open items:
  1. Files phone & USB support: connect a phone (Android MTP / iPhone) and retrieve its files in Files; seamless USB drives (appear, browse, copy, eject without setup).
  2. Wine: (a) Wine tray items natively supported and rendered in panel tray; (b) fix Wine input bugs (e.g., BSG launcher for Escape from Tarkov: mouse works, typing into input fields fails). Goal: Wine apps behave seamlessly.
  3. Notifications: owner dislikes the bell tile icon left of every entry in the notification list; remove or redesign it (confirm option with owner).
  4. Panel tray: fix uneven vertical panel tray grid (Discord alone row 1, pairs below, muted mic alone, chevron; inconsistent sizes/alignment); confirm exact fault/layout with owner before designing.
  5. Files image viewer: (a) laggy/smoothness, (b) missing closing animation, (c) click outside viewer to exit, (d) weird warp effect when switching between images.
  6. XWayland / Steam cursor shapes (12-11): Sunity cursor does not show different cursor states inside XWayland windows (e.g., Steam does not use pointer cursor on buttons); works in Wayland windows.
  7. Files keyboard navigation (12-11): keyboard navigation isn't working properly inside Files; fix/complete using best practices.

## Decisions
- Tiers: Opus (`claude-opus-5-5-medium`) / Google Pro (`gemini-4-hydrogen-medium`) for compositor, XWayland/unsafe, security, and complex architecture; Sonnet (`claude-sonnet-5-5-medium`) / Google Flash (`gemini-3-flash`) for standard app/UI/tooling implementation; Flash-Lite (`gemini-3.5-flash-lite`) / Haiku for read-only audits/inventories.
- One worker, one disjoint deliverable on `worker/<name>` branch from current `main`; owner reads only lead; workers report to lead concisely. Workers NEVER push to `main` or modify `main`.
- UI components belong in the single widget crate `stilra_ui` (reuse before adding; follow `docs/architecture/design-language.md`; `check-ui-home`). No stored screenshots, dumps, or binaries in git (`check-guards`).
- Renderer is Vulkan-only + lavapipe fallback; native gamut default for B-HDR (`sdr-gamut = native|srgb`); KWin defaults. Nix is the only install path (`release` builds by owner; devbox uses `--profile bench-fast` + non-Vulkan tests).
- Never add `Co-Authored-By` or AI attribution trailers (`check-attribution`). `.rs` files <= 300 code lines (`check-lines`); `packages/wm/wm/src/` <= 67000 lines (`check-guards`). Report unverified gates (Vulkan/shaders/real hardware) explicitly in commits and replies.

## Workers
- `wm-loop-pass` (`claude-opus-5-5-medium`, share): finish task #7 crate-size split (`ctl/report.rs -> wm-kms::report` + `tests/input_wake_pass.rs` + `PassHarness`).
- `xwayland-cursor` (`claude-opus-5-5-medium`, share): Item 6 XWayland/Steam Sunity cursor states.
- `wine-input` (`claude-opus-5-5-medium`, share): Item 2(b) Wine XWayland typing/focus bugs.
- `files-kbd-nav` (`claude-sonnet-5-5-medium`, share): Item 7 Files keyboard navigation.
- `files-viewer` (`claude-sonnet-5-5-medium`, share): Item 5 Files image viewer (lag/close anim/click-outside/no-warp).
- `security-f2` (`claude-opus-5-5-medium`, share): F2 `verified_tool` sticky dirs + `remove_elevated` TOCTOU race.
- `orch-base-fix` (`gemini-3-flash`, share): `orch_observe` base branch vs hardcoded `origin/main`.
- `notif-flake` (`gemini-3-flash`, share): `notification_expiry` parallel-load flake.
- `files-devices-arch` (`gemini-4-hydrogen-medium`, inherit, read-only): Item 1 phone/USB architecture & Wave-2 slices.
- `wine-tray-arch` (`gemini-4-hydrogen-medium`, inherit, read-only): Item 2(a) Wine XEmbed tray architecture & Wave-2 slices.
- `panel-audit` (`gemini-3.5-flash-lite`, inherit, read-only): Items 3 & 4 bell-tile & vertical tray-grid audit + owner options.

## Queued
- none

## Open review notes
- F2 `remove_elevated` parent-swap race; `verified_tool` accepts root-owned sticky dirs (`security-f2` fixing). LGN-01: `TakeDevice`/`ReleaseDevice` still sync. WMH-08 inhibitor escape key = owner choice. UD fix commit `fb8d4be7` not independently re-reviewed.
- Real GPU/hardware behavior unverified in cloud/devbox; state explicitly in affected commit bodies and owner reports.

## Known failures
- Devbox lacks `/dev/dri`, `/dev/udmabuf`, `VK_KHR_external_semaphore_fd`, `nix`, `just`, and `glslangValidator`: headless Vulkan/lavapipe `Fixture` tests (`hostile_new_id`, `motion_cost`, `journey_*`) and `shaders` lint fail here.
- Unverified on owner hardware (`docs/migration-2026-12.md` section d): real GPU/KMS, KVM VM test, mpv vaapi + HDR journeys, bench/churn 10/10 + planted leak, sandbox launcher, profiler Nix build; prior hardware-unverified items (`motion coalescing`, `context-menu separator`, `in-place diff`, `udmabuf`, `greeter cursor`, `archive Properties`).
- 12-10: `notification_expiry` failed once under parallel load (`notif-flake` diagnosing).
- Deviation: colour management does not raise protocol v1 `max_cll`/`max_fall` range error (mpv compatibility).
- Lead disk: allowance ~70 GB; prune `.target/lead/gate-wt/.target` and `.target/flow` when low.

## Next actions
- Gate & integrate Wave-1 workers cleanly onto `main` as they complete (`wm-loop-pass` last perf pass, Items 2b/5/6/7, F2, `orch-base-fix`, `notif-flake`).
- Collect owner decisions on Items 3 & 4 from `panel-audit` options, then launch Wave-2 (`panel-fixes`, `files-devices` slices, `wine-tray` slices after `wine-input` + `xwayland-cursor` land).
- Owner hardware checks (`docs/migration-2026-12.md` section d). `origin` currently holds only `main` and `claude/eager-feynman-knyy4x`.
