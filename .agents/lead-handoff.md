# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `claude/eager-feynman-knyy4x`; owner test build `443f6ae`; owner profiles from `ca61169`; draft plan 1161580. Since then merged: docs plan C/D, Phase 2 1f48ae8, I3 80faa6c, tray wraps at 6 items, B1 (c843976), A2 split 644b4df (72c58b9).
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

## Workers (base dc7b698 full SHA, Sonnet, medium, auto; dispatched 23:32)
- H1 session_018eWcZ7rQA1PPzdMtusYPa1 → claude/fix-h1-hdr-sdr-match
- F1 session_018eWcZ9vFPT9Z5SirznNg9A → claude/fix-f1-files-icons-footer
- F2 session_018eWcZ7ziiZWdxqPckxzPMY → claude/fix-f2-trash-polkit
- F3 session_018eWcZ6sYb6ecCvMr75NbfY → claude/feat-f3-video-thumbnails
- R1 session_018eWcZ8CTAZELuWCFXVM4kG → claude/perf-r1-upload (merge before R2 on conflict)
- R2 session_018eWcZ8HGNbrJqWQQd79bx1 → claude/perf-r2-damage
- R3 session_018eWcZ72821eXRhGBxFGfdu → claude/perf-r3-pacing
- N1 session_018eWcZ6ow3h8Lc6rGZQaD5c → claude/feat-n1-notify-expiry (9f9e845 timeouts done; 23:42 lead approved additive toolkit/ui opacity, avoid F1's file_symbol fns; animations/stack pending)
- A1 session_018eWcZ93tFQLj9zYNPAqpor → claude/audit-bugs-security (Opus by explicit owner request 23:45; read-only whole-codebase bug/security audit → .agents/audit-2026-12-09.md; findings feed new worker briefs)
- K1 session_018eWcZ8D4sHoWbN8uikbEod → claude/fix-k1-rttime-crash (base c8122f8; crash = RLIMIT_RTTIME SIGKILL of RT main thread, soft==hard 200 ms, trigger likely sync profile dump; plan § K1)
First dispatch (99ab73a, default mode) archived unused. Earlier: A2 cef82cd, I3 9b62ee1, E e359565 merged; K2 closed (load flake).

## Queued
- A1 audit done → verify top findings, then split fixes into disjoint-path Sonnet workers and dispatch without waiting (owner pre-approved 23:47). Wait on paths owned by in-flight workers; group by crate/area; crit/high first.
- Damage-scissor overdraw and P3 instrumentation folded into R2/R1.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution check rejects 299d07a, c8122f8, 4b3822c, 05365b9, f42d614 (Co-Authored-By); cannot rewrite pushed history (K1 based on c8122f8). commit-msg hook now installed locally; never add attribution trailers (repo rule overrides harness reminder). All other lint rules pass on lead head. Squash-merge worker commits that carry attribution.

## Next actions
1. Watchdog every 10 min; review/merge workers as they finish (R1 before R2). main = ca61169.
2. Owner workaround until K1 merges: avoid manual profile captures (dump can exceed the RT limit).
3. After merges: owner test build, HDR A/B, reprofile, before/after table (covers A2 gaps).
