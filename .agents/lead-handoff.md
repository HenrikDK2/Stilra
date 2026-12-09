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
- OWNER 05:3x UI rule (design-language): interaction states always transition; tooltips dashboard-styled, only when informative. PU merged; FK partial (leftovers: other Files dialogs/controls on Ease, mid-transition frames).
- VPN icon neutral (owner 06:2x) → lead commit. Files footer device label truncated with room (owner 06:3x) → lead commit (full width unless footer too narrow; owner to confirm). XWayland cursor shape on hover (owner 06:2x) → XC.
- CF MERGED (shorter aligned config, handle default); gates ok.
- Owner checks: .exe icon (FI), panel hover symmetry 1.15 (PU), Files scroll rows + audio card wheel (SC2), outline after workspace switch (O4 asked method).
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
- Lead gating: `echo $BASHPID > .target/lead/gating` lets the turn end while gates run.

## Workers (Sonnet, medium, auto)
- WJ session_018eWcZ9U8W8D2q5HVDndqHz → claude/perf-wj-journey-speed (journey speed + flakes).
- O4 session_018eWcZAXQjw7s9vfp4psowV → claude/fix-o4-outline-workspace (fix 8327045 panel click + swipe Cause::Other; finishing journeys/shots).
- CF MERGED, archived.
- FK session_018eWcZ77bRadjaVD9gkSQ4A: parts 1+2 MERGED (compress/extract/confirm/conflict keyboard, FocusRing, eased checkbox, press frames; gates ok); now leftovers (size-fade frames, toolbar/sidebar/dropdown easing, extract/conflict journeys).
- MI session_018eWcZ84B5ESzh8Tt3tMPqL → claude/perf-mi-idle-memory (bench-idle + RAM/CPU fixes; no profiler files).
- PF6 session_018eWcZ7krHDiRq4zm7BgHFd → claude/perf-pf6-profiler-cpu-session: part 1 MERGED be09791 (CPU sampler, arming sites, Idle budget, key modes; gates pending); now disk session segments, sampler ≤0.05%, env-off journey+notify, dispatch CPU, motion chain, paranoid fallback, overhead table.
- PF7 session_018eWcZAn4JVbiy8Qm89fVmd → claude/perf-pf7-profiler-memory: partial 3609b66 unverified (dev shell 403: told to run scripts/dev/cloud-nix-prep); continuing item 3; profile trim + non-wm allocator → PF6 later.
- XC session_018eWcZAUwQBxoFxH9XiwZQA → claude/fix-xc-xwayland-cursor (X11 apps keep arrow over buttons).
- WP5F session_018eWcZ7SrK7VwZuT32Giwqq → claude/fix-wp5f-files-scroll-vulkan (textured-only safe under blur; drop sw canvas/backdrops on Vulkan).

## Merged 05:00-06:15 (gates by lead)
- HC (HDR pointer GPU light pass; gates ok).
- WP5 56a726d + hotfix bd45a42 (EFFECTS gate restored after panic in effects/sample.rs).
- H4 12c615f, H4b 565d601, WB 76dfc78, K3 57aad78 + gcr-ssh-agent, PU, FI (PE parser reviewed), WT, SC2 (Files blank rows = damage clipped to output; bounds 8192).

## Open review notes
- F2 remove_elevated parent-component swap race (low); verified_tool accepts root-owned sticky dirs.
- LGN-01 partial: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice.
- Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3, WP1 KMS timing, H2 modeset, HC numbers, MaxFALL acceptance.
- WP5 follow-ups after reprofile: SHM ingest off main thread, blur p99 cause.

## Known failures
- panel-dashboard fails at "launch foot from the dock" (pre-existing) → WJ.
- files-restart slow/timeout at Ctrl+2 (pre-existing) → WJ.
- panel-dock gap frames, windows x11_activation, files-ops, launcher software: load flakes → WJ.
- terminal, lock journeys fail at base in cloud env.
- Attribution: never add attribution trailers; hook installed.

## Next actions
1. Watchdog every 10 min; review/squash-merge workers as they finish.
2. After merges: owner test build, HDR A/B, idle profile with PF6/PF7 → ranked fix list.
