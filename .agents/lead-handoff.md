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
- UD: udev uaccess rule for /dev/udmabuf + wiring need security review before merge. H7 on hold (6f46da5). Plan .agents/plan-test-speed-2026-12-09.md. Owner design auto-approved for the session. Stashes on lead: all disposable squashes.
- 00:07 FULL JOURNEY on 465a2276: red = files-trash sw+vk (files_views.py:165 Escape deselect frame never arrives, 186 s; suspects FC2/BD/FS), terminal sw+vk (TR), panel-dashboard sw (StatusNotifierWatcher not owned yet at panel_tray.py:58); rest green. FT session_018eWcZ871zMbz3LkAzMDFcv (worker/ft-files-trash-red) -> 'FT done'. PD session_018eWcZ6u1tYEfyW5ofv2ukZ (worker/pd-panel-dashboard-flakes: watcher race + Super+s after panel restart) -> 'PD done'.
- 00:20 TR merged e116ba4d, archived: terminal journey fix (session profile env, report cap 300->700 lines, zero-dwell ZeroDivisionError in surface_report.py guarded, fixed sleep 5 in profile_case.py -> JS follow-up 'JS TS done'). Worker-run terminal sw+vk 3/3; not re-run by lead.
- 00:27 DL merged ff6e150b (P3R2 553f61b): device loss re-reads the client's last shm buffer via weak handle, else configure. Lead security self-review (118 product lines): reads only the surface's own client buffer through the same fallible map.copy_rows as commits, size/format/limit checked, nothing held; accept. Worker journeys lock/device-loss-foreign/windows/profile-gpu sw+vk green; not re-run by lead. P3R continues with 4b.
- 00:32 UDR (archived): accept with fixes. M1 no global pinned-byte cap (per-connection 256 MiB x N, holes filled in wm context -> wm OOM); m1 hold released mid-frame on write_shm failure; m2 hugetlb undercount; m4 one client can take all 512 slots; m5 nix/nixos.nix uaccess rule on /dev/udmabuf = OWNER decision, removed from this merge. Reviewer line numbers were wrong (substance matches code) -> UD confirms each finding with test/trace -> 'UD fixed <sha>'. Then lead re-checks M1 fix before merge.
- 00:35 SV4 (Haiku, archived): with both lines in setup, flow-build 24 s / 32 Compiling, test-crates 23 s / 0 Compiling, prep 30 s -> the two builds invalidate each other (also hits every worker alternating build/test). BT session_018eWcZ7i6qnckrGG26Xb1dK (worker/bt-build-test-thrash): find fingerprint cause, A,B,A,B with 0 Compiling -> 'BT done'. Setup script stays as is until BT lands.
- 00:40 OWNER: no more sessions; wants everything merged and all sessions closed to start from a fresh lead session. All 6 live workers (JS, P3R, UD, FT, PD, BT) told: no new items, push gated final within ~15 min with NOT-done list -> '<TAG> final <sha>'. Merge each, archive, write remaining work into handoff Queued. UD: merge only with M1 fixed or import path default off.
- BT MERGED 074fa04c (dev: build and test share one cargo fingerprint (registry path, featur); gate ok
- HID MERGED 1fe000a0 (checks: keep main's python format list entries after the merge (P3R fi); gate ok
- 00:45 WRAP-UP state. Merged: BT 074fa04c (sandbox cargo home = host path, test feature set; A,B,A,B 0 Compiling), HID 1fe000a0 (P3R hidden surfaces get no frames; 4b/F10 not fixed; vclock panic not reproduced; sw panel-dock 3/5 red under load unproven). Open: UD 7d4d9a7 (review fixes done, udev rule removed) fails to compile on main (E0061) -> 'UD rebased'; UD fix commit NOT independently re-reviewed. FT debugging Escape branch in files keys.rs, no fix yet. PD, JS finals awaited. Live: JS, UD, FT, PD, P3R (archive).
- UD MERGED fb8d4be7 (wm: hidden lazy surfaces pass the shm holds to their upload (UD, merge); gate ok
- FT MERGED 0e7e78c9 (files: a finished file drag no longer swallows the next Escape); gate ok
- JS3 MERGED d4194955 (Merge remote-tracking branch 'origin/main' into worker/js-journey-spee); gate ok
- 00:58 after /clear: FT merged 0e7e78c9 + JS merged d4194955 (gate ok), FT archived. Live: JS session_018eWcZ6483iWnWZfnqgyPP7 (told: stop full gate, 'JS final'), PD session_018eWcZ6u1tYEfyW5ofv2ukZ (no branch yet; told: push proven work/findings in 10 min, 'PD final'). Then archive both, write Queued, report to owner. Watchdog send_later 10 min.
- 01:06 JS H6 landed on main (cherry-pick of afe612fd; squash of whole branch conflicted; lint + test-lead-tools ok, no journeys). JS archived (record flagged unpushed_work; afe612fd is on origin). JS NOT done -> Queued: profile_case.py sleep(5) follow-up; vclock windows re-add (vclock.py CASES); P3R panic digest lost. JS3 full gate: lint 250 s, tests 368 s ok; vk windows/files-viewer/hdr-brightness flaky pass on rerun. Live: PD only.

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
