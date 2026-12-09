# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need).
- Merges before 06:00 2026-12-09: git log; older handoff text in git history of this file.

## Owner requests (open)
- OWNER 08:5x (crash zip 085053, commit 6dba681): profile key crash = KMS software fallback (banner) painting WP5F textured-only surfaces → 9d0bb5b; notify-send missing on NixOS → wm wrapper PATH; HDR double cursor (white arrow plane + themed pass) = modeset re-attaches arrow plane → lead fix; gates m12. Wallpaper fill colour: ~/.config/stilra/config.managed gone since 08:49 (HM no longer links it) → owner to check HM programs.stilra. Owner: "don't spawn agents, fix it yourself".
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
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`); performance tasks: Opus (`claude-opus-5-5`) (owner 2026-12-09, next perf tasks); effort medium; `permission_mode: auto`; tag stilra-perf.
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

- OWNER 09:0x direct fixes (no new agents): indicator hold 1.6 s + eased 2.5x fade + taller handle + no inactive outline with handle (6f858b3); sound tooltip live refresh + clock centred in tile (3989c10); audio list wheel scrolls window, fixed overflow height; gates m14 ok.
- OWNER 09:1x direct fixes: Files folder menu drops Bookmark, editor next to terminal, no Compress on single archive, AppImage icons via squashfs scan (5798159); ffmpegthumbnailer in Files runtime (7d2ed2f); DnD folder onto Bookmarks edge pins + Properties Details keeps height (5c5d392). Owner said merge now, fix later: lint + journeys files-ops/files (properties) NOT rerun after 5c5d392. HDR-off crash zip 091712 = old 6dba681 sample.rs panic, fixed 9d0bb5b; owner to rebuild.

## Workers (Sonnet, medium, auto)
- FK2 MERGED 9d18c4f. FK3 MERGED 73327e1 (journey conflicts with FK2 resolved by lead, both kept); gates ok. Both archived.
- WR MERGED (journey-only: Stop/Revoke x for 384 popover; picker detector fix, no backwards glide; assert_idle ignore rect), archived.
- VK2 MERGED (copier shares renderer VkDevice; RSS -8..9 MiB; real-GPU dmabuf copy untested), archived; gates ok (m9, after line-limit split 4ef4055).
- WP6 MERGED 1ae54c9 (headless GPU path resets CPU blur tiles; 28 MiB premise not reproduced on lavapipe = GPU canvas memfd; owner-HW unconfirmed). PF16 MERGED c0d7ea9 (`stilra-profile trim`). Both archived; gates ok except webrtc-share (fails on main → WR).
- PF11 MERGED (timer fallback on SIGURG, SI_TIMER only), archived; gates ok.
- PF13 MERGED 295a328 (sampler ≤0.05%: smaps_rollup every 5th heavy tick). PF14 MERGED ba9f0d8 (Mod+Shift+F12 = profile toggle; notify-send start/saved). Both archived; gates ok (m7).
- PF15 MERGED 96fd50f (report streams all segments; frames stay newest window; synthetic 7.8M-sample report peak 837 MiB), archived; gates m8 running.

- MI finding: ICD cause needs owner wm log `loader=`; headless idle 0% CPU → owner 1% is KMS/HW-only.

## Merged 06:30-07:10 (gates by lead)
- FK (keyboard, FocusRing, size fade), PF6 part 1, XC, O4, PF7, WJ, MI, PF9, WP5F (replaces hotfix bd45a42), PF10 (headless software redraws without damage), PF12 (component heap), PF8 4dbcccb (disk session segments; gates ok after profile-gpu heap env fix).

## Merged 05:00-06:30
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
- webrtc-share software: portal_feedback portal_button cancellation check flakes (3/4 runs per WR); ease settle vs harness unverified. panel-dashboard vulkan scroll-never-settled once.
- Load flakes 07:3x (pass alone): vulkan profile-idle sampler 0.055% vs 0.05 bound; vulkan files-compress FK2 dropdown-close 4-rendering check.
- panel-dashboard flaky after WJ (portal start timeout once; vulkan Calendar reveal frame once; software passes). launcher software flake once, rerun ok.
- files-restart fixed by WJ (4-6 s).
- panel-dock gap frames, windows x11_activation, files-ops, launcher software: load flakes → WJ.
- terminal, lock journeys fail at base in cloud env.
- Attribution: never add attribution trailers; hook installed.

## Next actions
0. Gate 5c5d392: just lint; just journey files-ops + properties shard (Details height==Permissions assert assumes window fits rows).
1. Watchdog every 10 min; review/squash-merge workers as they finish.
2. Owner: send wm log `loader=` line (Vulkan device selected) → ICD fix worker. After merges: owner test build, HDR A/B, idle profile with PF6/PF7 → ranked fix list.
