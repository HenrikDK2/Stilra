# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need).
- History of merges before 04:00 2026-12-09: git log; older handoff text in git history of this file.

## Owner requests (open)
- OWNER 04:4x: iteration-speed plan APPROVED (`.agents/plan-iteration-2026-12-09.md`): faster journeys, checks, internal tools. Owner allowed 2 workers for it (overrides 03:27 "no more workers" for this plan only): W-J journeys, W-T tooling.
- OWNER 05:0x: "step it up" HDR still washed out / not matching SDR (DP-1 white=400 edid, peak 1015). Plan APPROVED `.agents/plan-hdr-perf-2026-12-09.md`: root cause = sRGB→BT.2020 colorimetric vs panel-native gamut in SDR mode → H4 native-gamut SDR mapping + white match tooling + cursor + metadata knob. Same plan: WP5 perf fixes from owner profile `.agents/profiles/owner-20261209T044654/` and O4 outline-on-workspace-switch bug.
- OWNER 04:5x: workers allowed again (lifts 03:27 "no more workers"). Security reviews → lead reviews itself unless owner allows a reviewer.
- OWNER 03:49: degraded worker (misreads directives, repeats defects, long context) → archive + fresh session with compact brief (lead.md#watchdog).
- OWNER 04:2x rule: dropdown list matches its trigger size; fix such inconsistencies (applied in F5; audit found no others).
- Unified smooth scroll, all apps (owner 02:55): SC1 merged 519de2b; SC2 migrates remaining surfaces.
- K3 (owner): login keyring unlocks via PAM + Stilra-styled prompter; last VPN remembered/autoconnected. Owner approved keyring card design (shots/k3/polkit) 04:3x. RustCrypto exception allowed (aes cbc crypto-bigint hkdf sha2 zeroize, pinned).
- OWNER 05:3x bugs (shots in chat): hover outline asymmetric (panel clock/VPN/dock hover pills); compress dialog no keyboard nav + no button state transitions; Files size column pops in (needs fade); tooltips don't match dashboard design; clock says "Right-click for tray" then shows empty "No tray items" (no tray → no hint, no empty popup); no tooltip for idle items (Files "Not running"). Rule added to design-language: interaction states always transition; tooltips dashboard-styled and only when informative. → PU (panel) + FK (files/toolkit).
- OWNER 05:3x profile 20261209T053245 + logs (scratchpad up-prof/up-logs): HDR cursor = built-in arrow; high CPU/mem. Plan APPROVED `.agents/plan-hdr-cursor-2026-12-09.md`: 12c615f forces sw cursor in HDR → CPU compose every frame (947/947, p99 27.8 ms, RSS 412 MiB) + arrow fallback buffer.rs:217 → HC worker. Wallpaper OK now; VPN resume works (owner deleted state). Owner unsure about VPN icon accent colour: asked neutral/green/glyph, awaiting answer.
- Step 0 hotfix DONE bd45a42 (EFFECTS gate restored; lint, wm tests, windows files-scroll profile-gpu ok; launcher software flake passed rerun). WP5F does proper fix.
- OWNER 06:0x profiler plan APPROVED `.agents/plan-profiler-idle-2026-12-09.md` (idle CPU/RAM to function/call site; STILRA_PROFILE = whole-session disk recording, key saves all; env off = key records next 30 s + notifications) → PF6 + PF7.
- Phase 1 perf before/after numbers in final report; final validation and reprofile.
- Provenance tags banned in docs; check-docs enforces.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents.
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`) on Anthropic, latest Sol on OpenAI Codex; effort medium; `permission_mode: auto`; tag stilra-perf.
- Non-overlapping phases may run concurrently; wait when paths overlap.
- No perf judgement or revert of A2 until more data (owner, 22:45).
- Agents compile only what their session needs; no environment prebuild (owner, 22:50).
- Tray: two columns when tray items + status indicators exceed five (owner).
- Plan requests: plan mode, two passes, wait for owner confirmation (lead.md#owner).
- Owner reads only the lead; workers/subagents write token-minimal for agents. OWNER 05:2x: workers work silently (worker.md: waiting turns end with `waiting`, findings only in handoff body); broadcast to all 9.
- Subagents never run on the lead model: `model: sonnet`.
- B-HDR (OWNER 05:0x, supersedes): SDR content in HDR looks exactly as in SDR mode; only HDR-tagged content differs. All SDR (untagged + sRGB-tagged) uses gamma 2.2 + panel-native primaries; srgb gamut opt-in only. White auto + per-panel match. Video thumbnails use ffmpegthumbnailer only if installed.
- Tests: journey flows for behavior; unit tests only for what interactions cannot reach; visuals via shots (verification.md).
- Lead merge → PostToolUse hook lists unstarted work; dispatch what is unblocked.
- Profiler-based perf work ends with a profiler improvement report; lead triages into a profiler worker.

## Workers (Sonnet, medium, auto)
- SC2 MERGED (all scroll surfaces on shared scroller; Files blank rows = wm damage clipped to output size -> bounds 8192; audio card wheel rules). Gates ok (lint, tests, files-scroll files-viewer launcher files-pe-icon). Archived. Leftovers: drawer list pixel glide; 1.15 fling assert.
- K3 MERGED 57aad78 (lead reviewed caller.rs: ok; fixture bypass gated by root-owned marker). Archived. Lead gates at 57aad78 ok: lint, test-crates stilra-polkit/panel-system/stilra-network, journey polkit. OWNER 05:0x: allow gcr-ssh-agent → lead commit (trusted by root-owned program file, no bus-name requirement; gcr-prompter stays denied; lint/stilra-polkit/polkit ok).
- WJ session_018eWcZ9U8W8D2q5HVDndqHz → claude/perf-wj-journey-speed (base 6a2298f; plan P0 journey, P1, P4; scripts/journey, scripts/fixtures, journey recipes).
- WT MERGED (just gate + pass cache, scoped lint, test-crates resolver; lead gates check-docs, lint, test-hooks, test-crates ok). Archived. Lead may use `echo $$ > .target/lead/gating` to end turn while gates run.

- H4b MERGED 565d601 (gamut ctl, MaxFALL recommit, verbose committed state, hdr-parity journey); gates ok (lint, docs, wm tests, hdr-parity hdr-sdr-match hdr-switch dmabuf-rgba); archived. H4 core MERGED 12c615f (native gamut, sdr-gamut/hdr-metadata, sw cursor, status --verbose, hdr match); lead gates at 12c615f+76dfc78 ok: lint, tests wm/wm-core/color/display, journeys hdr-sdr-match hdr-switch dmabuf-rgba calibrate profile-gpu wallpaper(-default). H4 continues as claude/fix-h4b-hdr-parity (g toggle, tagged==untagged/HDR passthrough/cursor asserts, rgba expectation, MaxFALL, real verbose, night/brightness/ICC parity). Owner A/B: stilra hdr status --verbose, stilra hdr match.
- WP5 MERGED 56a726d (adaptive row diff, textured-only under blur, blur occlusion, focus/grab events; firefox #74 = client-side). Archived. Lead gates running (w-gates.txt). Follow-up after owner reprofile: SHM ingest off main thread, blur p99 cause (needs GPU).
- O4 session_018eWcZAXQjw7s9vfp4psowV → claude/fix-o4-outline-workspace (base 42bb837; outline after workspace switch). Fix 8327045: panel click + swipe used Cause::Other; Super+N fine at base. Finishing journeys/shots; owner asked which switch method.

- WB MERGED 76dfc78: not reproduced headless; journey wallpaper-default + log "wallpaper surface state". Archived. Owner asked what they see + log line.
- CF session_018eWcZ7HnMnwoTYKRDpXcbw → claude/chore-cf-default-config: OWNER 05:5x approved config + "make the handle the default" (focus-indicator-style = handle built-in default); worker rebasing + adding.

- PU session_018eWcZ89zpdgBYJ7aExUhKP → claude/fix-pu-panel-hover-tooltips (base a6e0bff; hover outline symmetry, dashboard-styled tooltips, clock empty-tray, drop idle tooltips).
- FK session_018eWcZ77bRadjaVD9gkSQ4A → claude/fix-fk-files-keyboard-transitions (base a6e0bff; compress keyboard nav, toolkit state transitions, size fade-in).
- HC MERGED (HDR pointer in GPU light pass, themed CPU fallback, arrow deleted; journey hdr-cursor). Gates running (hc-gates.txt). Archived. Owner: HDR cursor shape + CPU under motion + reprofile.
- MI session_018eWcZ84B5ESzh8Tt3tMPqL → claude/perf-mi-idle-memory (OWNER 05:4x: wm idle 1% CPU / 381 MB (profiler DISABLED, HDR OFF — owner 06:1x; HC not the cause) vs kwin 0.1%/100 MB; target <80 MB, ~0.1%; measure + bench-idle + profiler/idle/allocator/Vulkan fixes; off HC/WP5F paths). OWNER smaps 06:1x: anon 164, libLLVM 85.9 (lavapipe ICD loaded), memfd 62.9, heap 30.1, radeon 14.7, nouveau 6.1, lvp 6.1 MB → MI P1 load only matching ICD, P2 shm pool mappings.
- PF6 session_018eWcZ7krHDiRq4zm7BgHFd → claude/perf-pf6-profiler-cpu-session (base e3cb84e; session recording, 30 s on-demand, perf TASK_CLOCK sampler, per-source wakeups, report skeleton).
- PF7 session_018eWcZAn4JVbiy8Qm89fVmd → claude/perf-pf7-profiler-memory (base e3cb84e; smaps classes, VMA naming, sampling allocator, malloc_info, VK memory report, gauges coverage).
- WP5F session_018eWcZ7SrK7VwZuT32Giwqq → claude/fix-wp5f-files-scroll-vulkan (textured-only vs CPU effect readers).
- PU MERGED (986999d squash), archived. Lead gates: lint, panel+stilra-ui tests ok; panel-dock vulkan ok, software gap-frames flake (known); panel-dashboard fails at known pre-existing step (launch foot from dock). Owner checks hover symmetry at 1.15. DONE awaiting lead review:.
- FI MERGED (PE icon parser, lead security review ok); gates ok (tests, files-pe-icon). Archived. Owner checks .exe icon.

## Recently merged (04:xx)
- F5 604639e (compress dialog suffix dropdown, owner approved), SC1 519de2b. Lead gates at 519de2b ok: lint, test-crates files/files-ops/stilra-ui/stilra-app/stilra-wlclient/wm, journeys files-compress/files-scroll/files-restart/panel-dock. Archived.
- X2 828bc8f, PF3/PF4/CI1, WP1-4, SY1, LW1, W1, security batch, C1: merged and archived.

## Open review notes
- F2 remove_elevated parent-component swap race (low); verified_tool accepts root-owned sticky dirs.
- LGN-01 partial: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice.
- Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3 numbers, WP1 KMS timing, H2 KMS modeset.
- WP2 left: wallpaper lazy; before/after numbers need owner reprofile.

## Known failures
- panel-dashboard fails on main 6d8d6d6 (vulkan: timeout after "launch foot from the dock"; failure capture killed by leftover 1 s alarm in slow frame_pixels.halve). Pre-SC1. → W-J P4 first item.
- files-restart journey 245 s per renderer (needs JOURNEY_TIMEOUT_SCALE>2). → W-J P1.2.
- panel-dock gap frames, windows x11_activation, files-ops: load flakes. → W-J P4.
- Attribution: never add attribution trailers; hook installed.

## Next actions
1. Watchdog every 10 min; review/squash-merge workers into main as they finish.
2. After merges: owner test build, HDR A/B, reprofile, before/after table (covers A2 gaps).
