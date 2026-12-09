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
- HT `session_018eWcZ6Dqwjd7M3q2WgFRNa` ht-hdr-tools (Sonnet; sends "HT list" keep/remove/unsure first).
- LK `session_018eWcZA2j5Ce92fjP2BPjKY` lk-lock-idle (Sonnet; lock journey red sw+vk at shell_cases.py:155, idle lock never redraws; bisect + fix; security-relevant).
- TK `session_018eWcZA5UXNvpxQ7QuSvjqH` tk-token-usage (Sonnet; tooling a2589b7 merged by lead; plan2 owed).
- P3R `session_018eWcZ9934LN34Uuu6QDSdh` p3r-perf-round3 (Fable; plan `.agents/plan-perf3-2026-12-09.md`; F1 fix 7a87162 pushed, throughput concern: diff removal -> full uploads; F7 cursor plane default 8a82b6e; slice1 pending; also owns evaluate.py failures: GATE_BITS 21 names vs lazy.rs 18, stale span-map entry).
- UD `session_018eWcZ8FhNb2sm4HDDodeWv` ud-shm-udmabuf (Fable; findings a60f2bd; lead security review at merge).
- OC `session_018eWcZ9RhfQMFL3bbyEUj9h` oc-hidden-surfaces (Sonnet; MERGED c27862a; follow-up OC2: vk panel-dashboard fails 2/2 on c27862a 'scroll never settled', reproduce vs pre-OC and fix or say not-mine; >refresh commit coalescing open, after P3R/UD with source survey). Queued BL (blur cache audit T6) after OC.
- JS `session_018eWcZ6483iWnWZfnqgyPP7` js-journey-speed (Opus; scripts/journey + justfile only). Follow-up 8c75f25 (cores column) unmerged: take with JS2. Unproven flakes: sw notification-timer, vk files-viewer, sw webrtc-share; JS2A in progress.
- FC2 `session_018eWcZAAvCDwcQhzi1LfgTz` fc2-files-caption (c9a63b4; pill done, bottom-row clip reproduced via files-grid-clip, fixing).
- H7 `worker/h7-adaptive-metadata` (6f46da5 reviewed, on hold until owner sees HK; HK merged, decide with HA). BD `session_018eWcZATPPLwu9yjzKVgnjz` bd-bookmarks-dnd: NOT merged; vk files-ops ok, sw fails 'reorder: sidebar did not reach 408' (stale frame), instrumenting; after merge drop stash@{0}.
- HA, P0 idle gates, PW wm sweep, WD/WD2 trails, DB, PS, P1-P10, HK, VP, JS part1 etc.: merged and archived (git log).
- HT list approved 21:48: remove hdr report/white/gamut/metadata/ab/compare CLI, status --verbose, wm-calibrate, DDC read + udev rule; KEEP automatic hdr-report.txt in zips, hdr status, journey assertions. TK tooling MERGED 5283269; TK fixes asked (watch.py filter, merge lint-before-commit, --message-file) + plan2 owed; lead transcript aggregates via subagent -> forward to TK.
- OC2 21:55: lead bisect — should_suspend=false makes vk panel-dashboard pass 2/2, unmodified fails 2/2; OC told to fix (previews count as shown / debounce), 'OC2 done'. Main red on vk panel-dashboard + lock until OC2/LK.
- TK fix merged (watch.py filter, merge gates staged squash, --message-file); scripts/dev/merge still unused on a real merge. TK plan2 in progress (59 sessions, $369 fleet data); Bash-family aggregate via subagent -> forward to TK.
- TK plan2 3f0ee697 agreed 21:58 (TK go2): L1 lead window 200K + compact instructions, X1 explore helper, H1 hook-block text, lead.md subagent + idle-resume rules -> 'TK2a done'; W1 worker window 200K and T1 tool denies only after A/B (TK runs 3 pairs, tag stilra-ab, <=$30) -> 'TK AB'. Fleet 12-09: workers $369 (59 sessions), lead ~$200; est saving ~25 %.
- TK2a MERGED (explore.py, read.py multi-range, PreCompact compact-focus hook [unverified effect], heredoc into .target allowed, lead.md 200K); lead .claude/settings.local.json sets CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000 (gitignored; effective next start/resume; check first-call ctx after next compaction ~65-70K). TK running A/B pairs (stilra-ab) for W1/T1.
- 22:02 TK A/B: briefs FG/C6/H3 pushed 81d9be3 (.agents/ab/); TK probes real compact threshold for WINDOW=N, lead settings.local N may change on TK's word. Watchdog trig_01USdL599sEHX5GZCJdjA2TR 22:22Z.
- 22:03 TK probe: threshold = 0.8*(N-20000); lead settings.local WINDOW=270000 (trigger ~200K), pending TK 2nd probe.
- 22:05 OWNER: compact window 300K globally -> .claude/settings.json env (committed); settings.local removed. W1 A/B moot (TK: only T1/X1 remain).
- 22:07 b066bc0 lead.md budget fix after a800214 (lint was red on push; chain with pipefail from now). TK told: W1 moot, A/B only T1+X1.
- 22:09 HT done a299aa1 (+268 -5264) NOT merged: sent back (HT2) — restore automatic hdr-report.txt in zips/crash bundles (was KEEP), keep dither coverage, drop dead white_ease branch -> 'HT2 done'. BD: sw files-ops stall = 12 s presentation stall (window.target.ready false), final runs pending.
- 22:12 TK T1 merged (deny Artifact/SearchMcpRegistry/SuggestConnectors/ListConnectors: first-call ctx 45.0K->32.0K). Window formula confirmed, 300K->224K trigger. TK next: FG/C6/H3 reruns for X1 adoption (~$12) -> 'TK AB'.
- 22:55 HT merge gate FAILED on squash of 957abb6 (nothing committed): hdr-banner sw+vk 'HDR banner frame differs from SDR max 32' whole frame -> HT3 sent (compare vs main, fix or base-red). Also failed (base/load?): lock, terminal, panel-dashboard sw+vk, vk windows x11_activation, sw files-ops pin, vk files-picker, vk files-compress dropdown fill, vk polkit timeout. Failed squash still STAGED in lead worktree (reset --hard denied by classifier; needs owner ok before next merge).
- 22:56 OWNER: deep analysis of agent instructions (less context per agent, trim/merge/rewrite rules, internal tools allowed, online + in-project research). AR session_018eWcZAdEE9hXBZbtA44d81 ar-agent-rules (Opus, base 5eac97f): stage A plan .agents/plan-agent-rules-2026-12-09.md -> 'AR plan <sha>', lead 'AR go', stage B 'AR done'. Off TK files. NT session_018eWcZ9WqjPnbyAZN8PEEbS nt-notification-design done eab9e4a, merge gating (.target/lead/nt-merge.log). HT squash stashed stash@{0}.
- 22:58 HT3: hdr-banner sw+vk is BASE-RED on main 7bf8e59 (same histogram as HT tip) -> not HT. HT 957abb6 to merge after NT gate (re-apply; stash@{0} disposable). HT4 sent: bisect hdr-banner base-red (HK/HA suspects), fix compositor or journey -> 'HT4 done <sha>'.
- 23:00 OWNER: dock preview 'peek' — hovering a preview of a covered same-workspace window fades overlapping windows and shows it; click raises above all; polished transitions. DP session_018eWcZ7cuoWDJEsM2BH1gtY dp-dock-peek (Sonnet, base b4e5710; journey dock-peek, shots .agents/shots/dp/; new panel->wm surface needs lead security review; off OC2 suspension logic, P3R render paths) -> 'DP done <sha>'. AR init ok (Opus, auto).
- 23:06 AR plan e5262c8 agreed (AR go): T2-T4 settings denies + skillOverrides (remote MCP tool defs 25K tok/call at call 2; worker fixed ctx 65.5K -> ~38K) -> 'AR T <sha>' merge early, probe ctx on next create_session; R1 start.py bootstrap (brief line 'git branch -f main origin/main' FAILS in fresh clone), R2 stop-hook gate check, R3 handoff > 10K-char SessionStart cap -> lead gets 2KB preview: cap 9000 B (lead must prune), R4 create_session guard, R5/R6 trims, R7 waiting state. R8 OWNER: independent-acceptance wording conflict. 'AR plan2' owed (deeper research).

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
