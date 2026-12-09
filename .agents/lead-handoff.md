# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main; claude/eager-feynman-knyy4x fast-forwarded into main at bcc4af5, now retired). Owner test build `443f6ae`; owner profiles from `ca61169`; draft plan 1161580. Since then merged: docs plan C/D, Phase 2 1f48ae8, I3 80faa6c, tray wraps at 6 items, B1 (c843976), A2 split 644b4df (72c58b9).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need — owner rule).

## Owner requests (open)
- Docs/context plan (approved 2026-12-08). Done: A, B (quiet `scripts/dev/run`, cargo guard), C, D. E done. Plan text: first commit of this file.
- Report after owner testing of `443f6ae` (sent; follow up with K2 cause).
- Phase 1 perf before/after numbers in final report; final validation and reprofile.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents. Cloud only; Paseo dropped.
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`) when the lead runs on Anthropic, latest Sol when it runs on OpenAI Codex; effort medium.
- Non-overlapping phases may run concurrently; wait when paths overlap. Workers never idle.
- Owner AGENTS rule: terse replies (794e4f7) is owner-authored.
- No perf judgement or revert of A2 until more data (owner, 22:45).
- Agents compile only what their session needs; no environment prebuild (owner, 22:50).
- Tray: two columns when tray items + status indicators exceed five (owner, 96f80b4).
- Plan requests: plan mode, two passes (draft + depth/edge cases), wait for owner confirmation (owner, 2026-12-08; lead.md#owner).
- Owner reads only the lead; workers/subagents write token-minimal for agents (owner, 2026-12-08; AGENTS.md).
- Subagents never run on the lead model: `model: sonnet` (owner, 2026-12-08).
- B-HDR: SDR content in HDR must match SDR mode 1:1 (owner: "not broken like Windows"); reference-white auto (config > EDID FALL 203-400 > 300); fix MaxCLL/MaxFALL; browsers keep protocol sRGB tag. Gamma 2.2 is already the default. Video thumbnails use ffmpegthumbnailer only if installed (owner, 2026-12-08).

## Owner requests (2026-12-08)
- Approved plan `.agents/plan-2026-12-08.md` (99ab73a): HDR SDR 1:1, Files MIME icons + footer, elevated delete via polkit, video thumbnails, wm crash, profile perf (uploads, damage, pacing, idle, ring).
- Owner pushed dc7b698 "Fix permissions" (session-tool allow rules). Workers always get explicit `permission_mode: auto` (lead.md#dispatch).
- New feature (23:33): notifications auto-dismiss by urgency (mako-like), animations, clean stacking → N1.

## Owner crash 01:16 (2026-12-09, build 2323e00): wm crash loop, profiler.json ring_bytes on K1 offload thread hit control-thread assert. Lead hotfix f978d6a (test-crates wm + lint ok; no failing-first test possible). Owner to retest main.
## Owner requests 00:20: C1 auto crash zip, H2 CLI HDR/SDR toggle (dispatched).

## Merged 2026-12-09: R1 ea81ab6→47134d1 (lint ok; HDR path unexercised by journeys; session archived)

## Merged 23:58 (squash, lead branch; combined test-crates 17 crates PASS at 106a268; lint ok except known attribution; sessions archived)
- F2 bd2f2b1→12bd62c, F3 762e429→688d747, F1 53aa1cc→78155f2 (behavior-files conflict: kept both), H1 3487c49→3ef78c7, K1 2e0e940→690db56, R2 7b3d6b1→ef36f4b, R3 c16fa53→5253a33 (R3 may push a final update; told to skip ring replay unless cheap).
- Review notes: F2 remove_elevated has a parent-component swap race (low; needs attacker-owned ancestor); verified_tool accepts root-owned sticky dirs. F3 decoders get absolute paths (confirm in A1). Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3 numbers.

## Workers (Sonnet, medium, auto)
- N1 session_018eWcZ6ow3h8Lc6rGZQaD5c → claude/feat-n1-notify-expiry (36cfa2c stack/anim pushed; lead decided: bar tick only while popups visible, "+N more" local expand (history IPC = follow-up), shots + idle wakes required, rebase on 47134d1)
- D1 session_018eWcZ9UBygRAkgEDhqEAb2 → claude/feat-d1-dashboard-audio (owner 23:57: wider dashboard, mic slider beside output, default device first animated, scroll indicator + wheel-not-captured-by-slider; shots → owner approval)
- M1 session_018eWcZ9gvCYy8Qfc6zNPDYL → claude/fix-m1-mic-mute-feedback (owner 23:58: bigger mic OSD + label, mute/unmute sound cue (theme→pw-play/paplay→generated tone, only if installed), tray muted-mic indicator; + rail clock spacing fix (owner 00:03); shots → owner)
- Audit fix workers (base 2323e00, from .agents/audit-2026-12-09.md; A1 archived; lead verified WMH-05, WM-01, SVG-01):
  S1a session_018eWcZ8oRqbmxdk45kHK9WG → claude/sec-s1a-surface-dos (WM-01 WMH-01 SCL-01 WMH-06 WM-08 WM-10 WM-11)
  S1b session_018eWcZ9fSeQeUPhm25c28aP → claude/sec-s1b-fd-shm-caps (WMH-02 WMH-03 SYS-01 WMH-07 WM-14 WM-17 SYS-09 SYS-10)
  S2a session_018eWcZAqiouT2pfobu5MJHU → claude/sec-s2a-lock-gating (WMH-05 WM-03 WM-07 WMH-08 APP-01 WM-06)
  S2b session_018eWcZ8jo4aHMH1Cw3Q6asV → claude/sec-s2b-capture-portal (CAP-01..03 WMH-04 PRT-01..04 PRT-07)
  S3a session_018eWcZ8MJi7exEsPDeZzpXT → claude/sec-s3a-wire-decoders (DBS-01 PW-01/02 SHP-01 WLC-01/02 LGN-01)
  S3b session_018eWcZ7mXTuXK6b7PW1mkbW → claude/sec-s3b-image-svg-icons (SVG-01/02 ICN-01/02 IMG-01 DIM-01 FOP-01..03)
  S4 session_018eWcZAebaSHS6fSgUZ2JHm → claude/sec-s4-display-xwayland (WM-02 DSP-01 WM-04 WM-09 WM-15 WM-16 XWL-01..03 INP-01)
- T1 session_018eWcZ79wp1EA6hyww1s62V → claude/feat-t1-tile-preview-fill (owner 00:00: Shift+drag tile preview filled translucent rounded zone, animated morph like Plasma; color = new theme token defaulting to panel bg, not accent (owner 00:02); shots → owner)
- O2 session_018eWcZ6ki59MGU9fgUUGneP → claude/fix-o2-outline-missing (owner 00:05: no window outline or focus indicator/"flap" on latest build; repro main ca61169 vs lead 431c9ce; suspects R2 occlusion, context mode, HDR color; don't change defaults, report per-mode behavior)
- C1 session_018eWcZ6ZvgC2PW2pKKtq9Hu → claude/feat-c1-auto-crash-bundle (auto zip crash bundle via session, debounce bursts)
- H2 session_018eWcZ95mreCJcAoEVj8AiP → claude/feat-h2-hdr-toggle-cli (runtime HDR/SDR CLI; merge after S2a/S4, kms overlap)
First dispatch (99ab73a, default mode) archived unused. Earlier: A2 cef82cd, I3 9b62ee1, E e359565 merged; K2 closed (load flake).

## Queued
- Audit leftovers (owner pre-approved dispatch): NTF-01 after N1 merges; FNT-01 UI-01..03 after N1 (toolkit/ui); SYS-02..05 SYS-07 after S1b (sys overlap); R1 follow-ups need owner trace (native-scaled wallpaper CPU copy, wallpaper full re-upload cause, staging spread); DBS-02/WM-05 check K1 covered; remaining lows (TRC-01 DSK-01 LOG-01 UDK-01 SCR-01 PRT-03 etc.) → one low-sweep worker after the S wave.
- Merge order for S wave: S2a before S4 (both touch kms/dispatch.rs); S3a may need N1 first (ay consumer).
- Damage-scissor overdraw and P3 instrumentation folded into R2/R1.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution: old lead commits are now in main history, so the check (base..HEAD vs main) passes. Hook installed; never add attribution trailers.

## Next actions
1. Watchdog every 10 min; review/squash-merge workers into main as they finish. A1 audit done (a615fcc): dispatch fix workers next.
2. K1 merged; owner test build can include it.
3. After merges: owner test build, HDR A/B, reprofile, before/after table (covers A2 gaps).
