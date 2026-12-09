# Lead handoff

Read first after any context loss. Record events with `scripts/dev/lead-event "<line>"`. Caps: 80 lines, 12000 B, 600 B per line. Merge history = `git log` (commit body = worker report); only live state here.

## Base
- Branch `main` (lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`; newest owner profile 20261209T201907Z (build 82a8f3e).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only). New sessions: first line of every assignment = `scripts/dev/cloud-nix-prep` (nix 403 otherwise) + `git branch -f main origin/main`; workers report "env dead" on nix 403.
- Watchdog `trig_01MBh2qfCNXXNzS5euXyKiuf (22:01Z)`: 20 min, `scripts/dev/watch.py`, re-arm only while workers run.

## Owner requests (open)
- HDR: HA merged d91ceb4 (`hdr = on|auto|off`, `stilra hdr on|auto|off|toggle [OUTPUT] [--persist]`; auto stays SDR for clients that wait for an HDR preferred description). HT in flight: remove all HDR tools except that toggle (`stilra hdr compare|metadata|report`, wm-calibrate HDR card, docs, nix options; keep config overrides and automatic report in zips). Owner rejects `hdr compare` as an owner step.
- Owner checks pending: `programs.stilra` config.managed link (HM), Discord side-button recording (owner answers pending: List after Save, voice-channel test, keyboard bind global or focused-only; PS merged 80cfd89, not reproduced), X11 GL app (XD), .exe icon, Files scroll rows, X11 button hover cursor, real-GPU/HW numbers marked unverified in commit bodies.
- Owner rule: design changes pre-approved for the session (no variant rounds). Every perf brief: research techniques and how comparable projects do it first (docs/performance/performance.md Workflow, investigation.md step 4). Journeys as fast as possible without weakening assertions.
- Owner: rebuild from main before retests (older builds still showed fixed bugs).
- Token usage (21:34): TK plan agreed; owner 21:41 wants deeper research -> "TK plan2 <sha>" owed, lead must agree again. Lead transcript: 6946 calls, mean context 221K.
- Files grid selected-caption look: FC2 in flight. VPN indicator: done (VP).

## Decisions
- Workers: cloud sessions (create_session, full SHA, outcome branch), never subagents; exact latest Sonnet for most, Opus/Fable only for hard tasks; effort medium; `permission_mode: auto`; tag stilra-perf. Subagents `model: sonnet`.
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
- HT `session_018eWcZ6Dqwjd7M3q2WgFRNa` ht-hdr-tools: done 97ea370 (HDR tools removed + hdr-banner journey fix; first gate failed only on base-red). BD: sw files-ops stall was harness (FS fix).
- LK `session_018eWcZA2j5Ce92fjP2BPjKY` lk-lock-idle (Sonnet): see 23:13 line. HT4 97ea370 = hdr-banner journey fix (first red f523456). Stashes on lead: stash@{0} HT squash, stash@{1} BD squash (both disposable).
- TK `session_018eWcZA5UXNvpxQ7QuSvjqH` tk-token-usage (Sonnet; tooling a2589b7 merged by lead; plan2 owed).
- P3R `session_018eWcZ9934LN34Uuu6QDSdh` p3r-perf-round3 (Fable; plan `.agents/plan-perf3-2026-12-09.md`; F1 fix 7a87162 pushed, throughput concern: diff removal -> full uploads; F7 cursor plane default 8a82b6e; slice1 pending; also owns evaluate.py failures: GATE_BITS 21 names vs lazy.rs 18, stale span-map entry).
- UD `session_018eWcZ8FhNb2sm4HDDodeWv` ud-shm-udmabuf (Fable; findings a60f2bd; lead security review at merge).
- OC `session_018eWcZ9RhfQMFL3bbyEUj9h` oc-hidden-surfaces (Sonnet; MERGED c27862a; follow-up OC2: vk panel-dashboard fails 2/2 on c27862a 'scroll never settled', reproduce vs pre-OC and fix or say not-mine; >refresh commit coalescing open, after P3R/UD with source survey). Queued BL (blur cache audit T6) after OC.
- JS `session_018eWcZ6483iWnWZfnqgyPP7` js-journey-speed (Opus; scripts/journey + justfile only). Follow-up 8c75f25 (cores column) unmerged: take with JS2. Unproven flakes: sw notification-timer, vk files-viewer, sw webrtc-share; JS2A in progress.
- FC2 `session_018eWcZAAvCDwcQhzi1LfgTz` fc2-files-caption (c9a63b4; pill done, bottom-row clip reproduced via files-grid-clip, fixing).
- H7 `worker/h7-adaptive-metadata` (6f46da5 reviewed, on hold until owner sees HK; HK merged, decide with HA). BD `session_018eWcZATPPLwu9yjzKVgnjz` bd-bookmarks-dnd: NOT merged; vk files-ops ok, sw fails 'reorder: sidebar did not reach 408' (stale frame), instrumenting; after merge drop stash@{0}.
- HA, P0 idle gates, PW wm sweep, WD/WD2 trails, DB, PS, P1-P10, HK, VP, JS part1 etc.: merged and archived (git log).
- OC2 21:55: lead bisect — should_suspend=false makes vk panel-dashboard pass 2/2, unmodified fails 2/2; OC told to fix (previews count as shown / debounce), 'OC2 done'. Main red on vk panel-dashboard + lock until OC2/LK.
- TK: plan2 3f0ee697 agreed; tooling/TK2a/T1 merged (explore.py, read.py, hooks, tool denies); compact window 300K owner-set (trigger ~224K). TK now: FG/C6/H3 A/B reruns for X1 adoption -> TK AB.
- 22:56 OWNER: deep analysis of agent instructions (less context per agent, trim/merge/rewrite rules, internal tools allowed, online + in-project research). AR session_018eWcZAdEE9hXBZbtA44d81 ar-agent-rules (Opus, base 5eac97f): stage A plan .agents/plan-agent-rules-2026-12-09.md -> 'AR plan <sha>', lead 'AR go', stage B 'AR done'. Off TK files. NT session_018eWcZ9WqjPnbyAZN8PEEbS nt-notification-design done eab9e4a, merge gating (.target/lead/nt-merge.log). HT squash stashed stash@{0}.
- 23:00 OWNER: dock preview 'peek' — hovering a preview of a covered same-workspace window fades overlapping windows and shows it; click raises above all; polished transitions. DP session_018eWcZ7cuoWDJEsM2BH1gtY dp-dock-peek (Sonnet, base b4e5710; journey dock-peek, shots .agents/shots/dp/; new panel->wm surface needs lead security review; off OC2 suspension logic, P3R render paths) -> 'DP done <sha>'. AR init ok (Opus, auto).
- 23:12 OWNER delegated R8 to lead. Ruling (sent to AR, replaces 'Security reviews by lead unless owner allows'): every merge = lead re-runs gates on staged squash + reads diff; security-relevant diff (privilege/auth/sandbox/lock, new IPC/protocol, secrets, agent-gating hooks/settings) = fresh read-only reviewer session before merge, lead self-review only <= ~100 changed lines; non-security no reviewer. Applies to LK, DP, UD merges.
- 23:10 OWNER: automatically agree on any design for the rest of the session (lead approves worker design choices without asking owner; no variant rounds).
- 23:11 OWNER: plan + delegate test-speed work. Plan .agents/plan-test-speed-2026-12-09.md (3922a13). MG session_018eWcZ7ic6PFMyNqZNobWQG mg-merge-gate (known-red.toml, scratch-worktree gate, batch merge; 'MG1 <sha>' early, 'MG done'); BC session_018eWcZAfUfp2MJ781dxvm8R bc-build-cache-plan (plan only, 'BC plan <sha>'); TR session_018eWcZAKBma5EvDXuwhBqt8 tr-terminal-journey (terminal base-red, 'TR done'); JS3 queued at JS (journey selection by changed paths). All Sonnet, base 3922a13. ENV cores = owner after BC numbers.
- 23:13 LK done 2764d76 (on 4f8f795): device-loss black desktop CONFIRMED product bug (forget_lazy_pixels zero-fills texture-only surfaces); interim fix = repaint request via same-size configure; lock sw+vk green alone. Limit: foreign clients not redrawing on configure stay blank until next commit -> DL at P3R narrowed to wl_buffer hold/re-upload after 'P3R done'. LK merge: security-relevant (lock) + wm paths, ~40 product lines -> lead review at merge. Queue after NT: FS, AR T, HT 97ea370, LK 2764d76.
- 23:14 FS session_018eWcZ7tTgL4GYgAYGUHzh8 done 220b37c (files_launch.py stderr pump; sw files-ops 5/5). Watchdog trig_01VSp1DvikCpigpHhowtB8gY 23:26Z.
- 23:16 MG1 cb96a52 ready (known-red.toml + merge passes listed-only failures): merge FIRST after NT gate (skip journey: tooling), then re-gate queue with it.
- 23:18 AR done b27fdec (stage B R1-R7 + T) + plan2 a7f3c39: hook-enforced rules hold, text-only output rules fail (silent 0/9, <=600 B 3/9, commit -- paths 4/19, 80/130 gates piped to tail). 'AR C go' sent: H1 msg-size hook, H3 commit form, H4/H8 refusal fixes, H5 deny Monitor, H7 brief stub, B1 brief lint, B2 start.py nix retry, D1 briefs.md into lead.md, R8 ruling -> 'AR C done'. H6 (gate summary output) queue to JS. Merge b27fdec (replaces AR T 16f81c9 in queue), then send 'AR merged'.
- 23:19 handoff cap becomes 9000 B after AR merge: prune hard then
- 23:20 TK AB final: N=1 C6, cost +20 %, wall 72 vs 144 min, quality equal; no measured saving from 300K window (model-only); T1 -13K ctx/call deterministic. TK closed (archive on 'TK closed'). Its lint-red claim not on main (caption_fade absent; ab-c6 only). W1 (workers idle on own background job) forwarded to AR C.
- MG1 MERGED ea056ab (MG1: known-red list for the merge gate); gate ok
- NT MERGED aaca101 (notifications: hide default/generic actions, simplify toast design); gate ok
- FS MERGED dcc2f79 (journey: drain Files stderr on a thread so frame traces never freeze F); gate ok
- HT MERGED f01d046 (journey: hdr-banner compares against the default sRGB SDR look); gate ok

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
