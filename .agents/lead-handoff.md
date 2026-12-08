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
- Subagents never run on the lead model: `model: sonnet` (owner, 2026-12-08).
- B-HDR: SDR content in HDR must match SDR mode 1:1 (owner: "not broken like Windows"); reference-white auto (config > EDID FALL 203-400 > 300); fix MaxCLL/MaxFALL; browsers keep protocol sRGB tag. Gamma 2.2 is already the default. Video thumbnails use ffmpegthumbnailer only if installed (owner, 2026-12-08).

## Owner requests (2026-12-08)
- Approved plan `.agents/plan-2026-12-08.md` (99ab73a): HDR SDR 1:1, Files MIME icons + footer, elevated delete via polkit, video thumbnails, wm crash, profile perf (uploads, damage, pacing, idle, ring).
- Owner wants sessions started without approval; my settings edit was refused by the auto-mode classifier, so the owner adds the allow rule.

## Workers (base 99ab73a, Sonnet, medium; dispatched 23:27)
- H1 session_018eWcZ6L1GjtfiPkF5Pp3gy → claude/fix-h1-hdr-sdr-match
- F1 session_018eWcZ8RqKP23dbutjwqiXn → claude/fix-f1-files-icons-footer
- F2 session_018eWcZ65NxVzEFnHmbJtRkh → claude/fix-f2-trash-polkit
- F3 session_018eWcZ7ZLVhJVQ3Y2SqTytB → claude/feat-f3-video-thumbnails
- R1 session_018eWcZ6Q4qt6gtybyJUK5mK → claude/perf-r1-upload (merge before R2 on conflict)
- R2 session_018eWcZ6P8oKC3sMjtdCbJoT → claude/perf-r2-damage
- R3 session_018eWcZ7HcBdNFGP9r9jzsnH → claude/perf-r3-pacing
Earlier: A2 cef82cd, I3 9b62ee1, E e359565 merged; K2 closed (load flake).

## Queued
- K1 crash worker: blocked on owner journalctl/kernel log from the crash boot (plan § K1).
- Damage-scissor overdraw and P3 instrumentation folded into R2/R1.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history. All other lint rules pass on lead head. Squash-merge worker commits that carry attribution.

## Next actions
1. Watchdog every 10 min; review/merge workers as they finish (R1 before R2). main = ca61169.
2. Owner: journalctl/kernel log for 23:03:57 (unblocks K1); add create_session allow rule.
3. After merges: owner test build, HDR A/B, reprofile, before/after table (covers A2 gaps).
