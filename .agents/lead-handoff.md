# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need).
- Merges before 06:00 2026-12-09: git log; older handoff text in git history of this file.

## Owner requests (open)
- Iteration-speed plan `.agents/plan-iteration-2026-12-09.md` (WT merged; WJ running).
- HDR plans `.agents/plan-hdr-perf-2026-12-09.md` + `.agents/plan-hdr-cursor-2026-12-09.md`: H4/H4b/HC merged. Owner A/B pending: `stilra hdr status --verbose`, `stilra hdr match`, HDR cursor shape, CPU under motion.
- Profiler plan `.agents/plan-profiler-idle-2026-12-09.md` (06:0x): idle CPU/RAM to function/call site; STILRA_PROFILE = whole-session disk recording, key saves all; env off = key records next 30 s + notifications → PF6 + PF7.
- OWNER 05:4x idle budget: wm 1% CPU idle, 4% on mouse motion, 381 MB (profiler OFF, HDR OFF, SDR) vs kwin 0.1%/100 MB; target <80 MB, ~0.1%. Owner smaps 06:1x: anon 164, libLLVM 85.9 (lavapipe ICD loaded), memfd 62.9, heap 30.1, radeon 14.7, nouveau 6.1, lvp 6.1 MB → MI (P1 only matching Vulkan ICD, P2 shm pool mappings), WP5F (pixel copies/canvases), PF7 (attribution).
- OWNER 05:3x UI rule (design-language): interaction states always transition; tooltips dashboard-styled, only when informative. PU merged; FK parts 1+2 merged, leftovers running.
- VPN icon neutral (owner 06:2x) → lead commit. Files footer device label truncated with room (owner 06:3x) → lead commit (full width unless footer too narrow; owner to confirm). XWayland cursor shape on hover (owner 06:2x) → XC merged.
- CF MERGED (shorter aligned config, handle default); gates ok.
- Owner checks: .exe icon (FI), panel hover symmetry 1.15 (PU), Files scroll rows + audio card wheel (SC2), outline after workspace switch (O4 merged), X11 button hover cursor (XC merged; theme-named cursors unverified).
- Phase 1 perf before/after numbers in final report; final validation and reprofile.
- Provenance tags banned in docs; check-docs enforces.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents.
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`); effort medium; `permission_mode: auto`; tag stilra-perf.
- Non-overlapping phases may run concurrently; wait when paths overlap.
- Agents compile only what their session needs; no environment prebuild (owner, 22:50).
- Tray: two columns when tray items + status indicators exceed five (owner).
- Plan requests: plan mode, two passes, wait for owner confirmation (lead.md#owner).
- Owner reads only the lead; workers silent (worker.md). Lead also silent unless reporting (owner 05:2x).
- Subagents never run on the lead model: `model: sonnet`.
- B-HDR: SDR content in HDR looks exactly as in SDR mode; only HDR-tagged content differs; native gamut default.
- Tests: journey flows for behavior; unit tests only for what interactions cannot reach; visuals via shots.
- Security reviews: lead reviews itself unless owner allows a reviewer. Degraded worker → archive + fresh brief.
- Dropdown list matches its trigger size (owner rule).
- One worker, one deliverable (owner 06:5x; lead.md#dispatch).
- Lead gating: `echo $BASHPID > .target/lead/gating` lets the turn end while gates run.

## Workers (Sonnet, medium, auto)
- WJ stopped by owner 06:4x ("done"); merged 208800e; archived.
- FK MERGED a3ef801 (size fade, settle frame, ring reset), archived. FK2 session_018eWcZ6H9dfP5a85vdjamBt → claude/fix-fk2-ui-checkbox-dropdown-ease. FK3 session_018eWcZ8Xojxf4Ly42u4DWmY → claude/fix-fk3-files-toolbar-sidebar-ease.
- VK2 session_018eWcZ9Mi4CK3GnCb1fqdUr → claude/perf-vk2-shared-device (dmabuf copier reuses renderer VkDevice; RSS before/after).
- MI merged 2cab69d (bench-idle, loader=direct/enumerated log), archived. No RSS fix: ICD cause needs owner wm log `loader=`; dmabuf_copier.rs:64 opens a 2nd VkInstance+Device (share renderer device); headless idle 0% CPU → owner 1% is KMS/HW-only.
- PF6 archived (degraded; part 1 merged be09791; c58e9de not merged: fails vulkan bound).
- PF8 session_018eWcZADMnPKNCe7sG3XGyE → claude/perf-pf8-profiler-session-disk: scope cut to disk session segments only (owner: split large tasks).
- PF9 session_018eWcZATMQd4WxFAz5RWLG8 → claude/perf-pf9-profiler-dispatch-motion: scope cut to per-dispatch CPU/no-work only.
- PF10 session_018eWcZ6zoex2HcEyfcPAsGP → claude/perf-pf10-motion-counters. PF11 session_018eWcZ79X22L3rPDeoyUktr → claude/perf-pf11-sampler-fallback. PF12 session_018eWcZ6cRFXiPJsLySoxEs8 → claude/perf-pf12-component-heap. PF13 session_018eWcZAckhcCqmdXxRiCgY8 → claude/perf-pf13-sampler-cost (≤0.05% + on/off table).
- Queued after PF8 (profile.rs key paths): `stilra profile trim`; env-off key journey + stilra-notify start/saved.
- WP5F session_018eWcZ7SrK7VwZuT32Giwqq → claude/fix-wp5f-files-scroll-vulkan: cc576d8 reviewed ok (4 pixel readers fixed); merging origin/main to replace hotfix bd45a42. Then queue separate worker: drop sw canvas/blur backdrops on Vulkan + RSS before/after.

## Merged 05:00-06:15 (gates by lead)
- 06:40: XC (Xwayland cursor has_role), O4 (outline after panel/swipe switch), PF7 (memory attribution; lead gated heap sampler to profiling only); gates ok.
- HC (HDR pointer GPU light pass; gates ok).
- WP5 56a726d + hotfix bd45a42 (EFFECTS gate restored after panic in effects/sample.rs).
- H4 12c615f, H4b 565d601, WB 76dfc78, K3 57aad78 + gcr-ssh-agent, PU, FI (PE parser reviewed), WT, SC2 (Files blank rows = damage clipped to output; bounds 8192).

## Open review notes
- F2 remove_elevated parent-component swap race (low); verified_tool accepts root-owned sticky dirs.
- LGN-01 partial: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice.
- Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3, WP1 KMS timing, H2 modeset, HC numbers, MaxFALL acceptance.
- WP5 follow-ups after reprofile: SHM ingest off main thread, blur p99 cause.

## Known failures
- panel-dashboard flaky after WJ (portal start timeout once; vulkan Calendar reveal frame once; software passes). launcher software flake once, rerun ok.
- files-restart fixed by WJ (4-6 s).
- panel-dock gap frames, windows x11_activation, files-ops, launcher software: load flakes → WJ.
- terminal, lock journeys fail at base in cloud env.
- Attribution: never add attribution trailers; hook installed.

## Next actions
1. Watchdog every 10 min; review/squash-merge workers as they finish.
2. Owner: send wm log `loader=` line (Vulkan device selected) → ICD fix worker. After merges: owner test build, HDR A/B, idle profile with PF6/PF7 → ranked fix list.
