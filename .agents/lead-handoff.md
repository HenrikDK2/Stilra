# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- Branch `main` (lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`; newest owner profile 20261209T201907Z (build 82a8f3e).
- Models (resolved 2026-12-10, lead session): basic `claude-haiku-5-5`, worker `claude-sonnet-5-5`, hard `claude-opus-5-5` / `claude-fable-5-2`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only). New sessions: first line of every assignment = `scripts/dev/cloud-nix-prep` (nix 403 otherwise) + `git branch -f main origin/main`; workers report "env dead" on nix 403.
- Watchdog `trig_01MBh2qfCNXXNzS5euXyKiuf (22:01Z)`: 20 min, `scripts/dev/watch.py`, re-arm only while workers run.

## Owner requests (open)
- HDR: HA merged d91ceb4 (`hdr = on|auto|off`, `stilra hdr on|auto|off|toggle [OUTPUT] [--persist]`; auto stays SDR for clients that wait for an HDR preferred description). HT in flight: remove all HDR tools except that toggle (`stilra hdr compare|metadata|report`, wm-calibrate HDR card, docs, nix options; keep config overrides and automatic report in zips). Owner rejects `hdr compare` as an owner step.
- Owner checks pending: `programs.stilra` config.managed link (HM), Discord side-button recording (owner answers pending: List after Save, voice-channel test, keyboard bind global or focused-only; PS merged 80cfd89, not reproduced), X11 GL app (XD), .exe icon, Files scroll rows, X11 button hover cursor, real-GPU/HW numbers marked unverified in commit bodies.
- Owner rule: design changes pre-approved for the session (no variant rounds). Every perf brief: research techniques and how comparable projects do it first (docs/performance/performance.md Workflow, investigation.md step 4). Journeys as fast as possible without weakening assertions.
- Owner: rebuild from main before retests (older builds still showed fixed bugs).

## Decisions
- Workers: cloud sessions (create_session, full SHA, outcome branch), never subagents; exact latest Haiku for basic work (checks, measurements, lookups; little code or reasoning), Sonnet for most, Opus/Fable only for hard tasks; effort medium; `permission_mode: auto`; tag stilra-perf. Subagents `model: sonnet`.
- One worker, one deliverable; concurrent when paths do not overlap; max 3 HDR workers.
- Tests: journey flows for behavior; unit tests only where interactions cannot reach; visuals via shots.
- B-HDR: SDR content looks identical in HDR mode; native gamut default; KWin defaults (EDID primaries, avg metadata, sRGB gamma 2.2).
- Security reviews by lead unless owner allows a reviewer; degraded worker: archive + fresh brief.
- Owner reads only the lead; workers silent; messages <= 600 B.
- Lint the staged squash BEFORE commit (`just lint` checks only branch-changed files, nothing after commit). Use `scripts/dev/merge`.
- UD: option B (udmabuf as VkBuffer transfer source + GPU copy of damage, startup self-test, kill switch, 256 MiB per-client pin budget); UD builds new modules only until P3R items 1-2 land; send UD "P3R landed".
- JS2: virtual clock (stilra-sys feature virtual-time); stage A = infra + windows, window-handle-damage, window-move-trails, notification-expiry, profile-key ("JS2A done"); stage B = rest + lint + real-time smoke.
- Empty commit 2765ba9 "x" on main is a lead mistake; leave.

## Workers
- Live only; branch worker/<name>; verify with `scripts/dev/watch.py`.
- 23:21 OWNER: everything merged by ~23:50Z, "don't care how" -> lead merges with `--skip journey` (lint+tests), full journey gate on final main afterwards; all workers told to push gated tip by 23:38Z.
- MERGED 23:21-23:25: MG1 ea056ab, NT aaca101, FS dcc2f79, HT f01d046. Queue: LK 2764d76, AR 79179eb, P3R fbe3a80, FC2 672a183, BD 864e594, UD (re-push without udev hunk).
- Sessions: HT 018eWcZ6Dqwjd7M3q2WgFRNa, LK 018eWcZA2j5Ce92fjP2BPjKY, P3R 018eWcZ9934LN34Uuu6QDSdh (Fable), UD 018eWcZ8FhNb2sm4HDDodeWv (Fable), JS 018eWcZ6483iWnWZfnqgyPP7 (Opus), FC2 018eWcZAAvCDwcQhzi1LfgTz, BD 018eWcZATPPLwu9yjzKVgnjz, NT 018eWcZ9WqjPnbyAZN8PEEbS, FS 018eWcZ7tTgL4GYgAYGUHzh8, AR 018eWcZAdEE9hXBZbtA44d81 (Opus), DP 018eWcZ7cuoWDJEsM2BH1gtY, MG 018eWcZ7ic6PFMyNqZNobWQG, BC 018eWcZAfUfp2MJ781dxvm8R, TR 018eWcZAKBma5EvDXuwhBqt8, OC2 018eWcZA6azqcfhU5fjD425L (prefix session_). TK archived; old OC inactive.
- AR: stage B + R8 ruling (verification.md#independent-acceptance: lead re-runs gates + reads diff; security-relevant diff = fresh read-only reviewer, lead self-review <= ~100 lines). Stage C go (H1 H3 H4 H5 deny Monitor H7 H8 B1 B2 D1 W1) -> 'AR C done'. H6 gate summary -> JS later. After AR merge: handoff cap 9000 B; probe worker ctx vs 65.5K.
- DP dock peek (hover fades overlappers, click raises; new panel->wm surface = security review) -> 'DP done'. MG: MG3 scratch-worktree gate, MG2 batch -> 'MG done'. BC plan -> 'BC plan'. TR terminal base-red -> 'TR done'. OC2 panel-dashboard vk (should_suspend, arrange.rs:276) -> 'OC2 done'. JS: JS2A/JS2B, then JS3 journey selection, H6.
- P3R done fbe3a80 (F1-F9; 4b/F10 listed; hw unverified). After merge: tell UD 'P3R landed'; DL (re-upload on GPU restore; LK interim = repaint via configure, foreign clients may stay blank) starts on request.
- UD: udev uaccess rule for /dev/udmabuf + wiring need security review before merge. H7 on hold (6f46da5). Plan .agents/plan-test-speed-2026-12-09.md. Owner design auto-approved for the session. Stashes on lead: all disposable squashes.
- TK final: 300K window no measured saving (N=1), T1 -13K ctx/call. worker/ab-* branches experiment-only (delete when convenient).
- 23:27 handoff rewritten (LK merge failed only on handoff 12079 B budget lint)
- LK MERGED 38fbd3b (wm: GPU device loss re-asks texture-only clients for their image); gate ok
- AR MERGED f3e5a99 (Merge remote-tracking branch 'origin/main' into worker/ar-agent-rules); gate ok
- FC2 MERGED d5b5ea1 (Merge remote-tracking branch 'origin/main' into worker/fc2-files-capti); gate ok
- BD MERGED 28a5b3b (Merge remote-tracking branch 'origin/worker/fs-frame-stall' into worke); gate ok
- P3R MERGED 4cacb5db (Merge branch 'main' of https://github.com/HenrikDK2/Stilra into worker); gate ok
- ARC MERGED 59df66f0 (Stop guard refuses idle stop while own background job runs); gate ok
- JS2A MERGED b461950a (wip: scroll trace rests on a quiet period, not three equal frames); gate ok
- DP MERGED 813d8606 (dp: dock preview peek (hover fades covering windows, shows hovered in ); gate ok
- UD MERGED 369e52b6 (Merge remote-tracking branch 'origin/main' into worker/ud-shm-udmabuf); gate ok
- NT2 MERGED 269fb5e3 (journey: move panel toast frost sample left of the corner close glyph); gate ok
- BC MERGED f5c1037d (plan: worker build/gate time and cache (BC)); gate ok
- 23:44 MERGED (lint+tests, journeys skipped): LK 38fbd3b, AR f3e5a99 + stage C 59df66f (W1 included), FC2 d5b5ea1, BD 28a5b3b, P3R 4cacb5d, JS2A b461950, DP 813d860, UD 369e52b (no udev), NT2 269fb5e, BC plan f5c1037. Open: MG 3e992d4 (lead.md conflict, 'MG rebased'), OC2, TR (vk staging assert; retest after P3R), JS2B/JS3/H6, DL + commit_fast.rs:53 vclock panic -> P3R next round. Full journey run on main in background (.target/lead/final-journey.log). OWNER: warm setup script + 8 vCPU; env tools denied by settings, re-allow edit denied by classifier -> owner pastes script in env settings.
- 23:46 SV session_018eWcZAcwNTHSYqFBF9Go7C (read-only): verifies owner-pasted warm setup script from fresh container -> 'SV <verdict>'; also read its context_usage as AR ctx probe (vs 65.5K). If cold, start a 2nd fresh session (first one may build the snapshot).
- MG MERGED c895ebba (Fix merge docstring line length); gate ok
- 23:52 MG merged c895ebb (scratch-worktree gate + batch). Sent: UD 'P3R landed' -> 'UD wiring <sha>' (needs reviewer); P3R round 2 (DL, commit_fast.rs:53 vclock panic, 4b/F10) -> 'P3R2 <item> <sha>'; JS: JS2B, JS3, H6.
- 23:55 archived: DP NT FS HT LK FC2 BD BC MG AR. HT and FC2 sessions showed unpushed_work=true at archive (merged tips 97ea370 / 672a183; content of the unpushed remainder unknown). Live: OC2 (no branch pushed yet), TR, JS, P3R, UD, SV.
- OC2 MERGED 299b8eb9 (wm: never suspend toplevels shown by slide/swipe animation or a window); gate ok
- 00:00 SV: partly warm (dev 0.03 s, wm build 0 Compiling; cloud-nix-prep 29 s, no stamp from setup; test-crates -p wm 36 s overhead). AR ctx probe: SV ~34.4K tok/call after 4 calls vs 65.5K. SV2 session_018eWcZ9ifd8f5eLPJBm7YNR decides snapshot vs boot -> 'SV2 ...'. JS: panel-dashboard calendar flake (Super+s after panel restart needs >=3 s after dock-preview steps), 5/11 with JS scroll fix -> route to a panel worker.
- JS2B MERGED 695c9303 (journey: lint real-time reads in session crates; real-time smoke recip); gate ok
- 00:03 SV2: setup script runs at each container BOOT (no cached snapshot): PID1 23:58:24, .target 00:00:09-00:01:13, proxy CA appears 00:01:13 (after setup) -> cloud-nix-prep in setup is a no-op, in-session prep 29-39 s. NP session_018eWcZ7uuzmKx8fMPgtVQYU (worker/np-nix-prep-fast): prep < 3 s when store valid + cause of 36 s test-crates overhead -> 'NP done'. Archived SV, SV2, OC2. JS2B partial merged 695c9303; JS on JS3 then H6. Rule 8db0a506: Haiku/Luna tier for basic work.
- 00:05 P3R2: vclock panic not reproduced (10/10 on c895ebb); JS asked to send P3R the digest lines. DL plan approved (weak ref to last wl_buffer, re-read on device loss, else LK configure) -> 'P3R2 DL <sha>', needs security review (client buffer read after commit).
- 00:07 FULL JOURNEY on 465a2276: red = files-trash sw+vk (files_views.py:165 Escape deselect frame never arrives, 186 s; suspects FC2/BD/FS), terminal sw+vk (TR), panel-dashboard sw (StatusNotifierWatcher not owned yet at panel_tray.py:58); rest green. FT session_018eWcZ871zMbz3LkAzMDFcv (worker/ft-files-trash-red) -> 'FT done'. PD session_018eWcZ6u1tYEfyW5ofv2ukZ (worker/pd-panel-dashboard-flakes: watcher race + Super+s after panel restart) -> 'PD done'.

## Queued
- C2b held (owner cursor retest). M1 blocked (needs hardware/owner decision). PW leftovers: M1 lazy dumb buffers, float-on 3 frames, swap damage 137-150 % candidates. Perf-doc follow-up by lead after "PW done" is done (investigation.md added; ece1c6e rule).
- P7 (C1b default on) later; wm startup 289/378 ms + 3 output announcements (P9 candidate follow-up).

## Open review notes
- F2 remove_elevated parent swap race (low); verified_tool accepts root-owned sticky dirs. LGN-01: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice.
- Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3, WP1 KMS timing, H2 modeset, HC numbers, MaxFALL, DDC replies/udev rule (H4), infoframe-only commit (H0c), banner direct scanout (C6), M3 gain, M2 real-GPU RSS, C1b latency.

## Known failures
- Base-red in cloud: terminal, lock journeys (both renderers); sw files-ops, sw panel-dock per JS (unverified on lead checkout).
- Load flakes: webrtc-share sw portal_button cancellation; panel-dashboard vk scroll-settle/calendar reveal; launcher sw; panel-dock gap frames; windows x11_activation; files-ops pin_by_drag under 4 parallel journeys (files_sidebar.py:277); vk polkit once; hdr-parity sw "SDR window beside PQ passthrough" 3/60 (2/15 at base). Run flaky journeys alone before blaming a merge.
- `gate --changed` may not finish in the sandbox: workers run targeted gates; lead re-runs at merge.
- scripts/profile/evaluate.py 2 fails (handed to P3R). Attribution: never add trailers; hook installed.

## Next actions
0. Watch workers each 20 min (`scripts/dev/watch.py`); merge with `scripts/dev/merge BRANCH --tag T` (background).
1. HT list review; decide H7 fate; TK plan2 review; LK fix review (security).
2. P3R landed? -> tell UD. JS2A/JS2B gate. OC then BL. FC2 clip fix then merge.
3. Owner pending items above; report SHAs and failures per merge.
