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

## Owner requests (2026-12-08, planning)
- Bugs: HDR too dark, no archive icons, trash needs polkit, Files footer right inset, video thumbnails, wm crash (SIGKILL 23:03:57, owner says crashed). Plus profile findings. Draft plan `.agents/plan-2026-12-08.md` (1161580); two-pass plan pending owner approval, then replaces the draft.

## Workers
None running (no dispatch until plan approval). Merged: A2 cef82cd, I3 9b62ee1, E e359565 (squashed).
K2 session_018eWcZ7dCuED4kneYienVYg interrupted with nothing pushed; windows journey
now passes on lead head, so the kdialog failure looks load-related (I3 deadline scaling).

## Queued (owner: on hold; finish current workers, then merge with main)
- Later: render/gpu damage-scissor overdraw fix (wallpaper redrawn under moved window, 28 ms/frame lavapipe; scene.rs culls only via visibility::top_cover); P3 hot-path instrumentation.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history. All other lint rules pass on lead head. Squash-merge worker commits that carry attribution.

## Next actions
1. Finish second planning pass; present plan; on approval dispatch K1, H1, F1, F2, F3, R1, R2, R3 (Sonnet) per plan. main = ca61169.
2. A2 missing data: compose/upload span, PSS with several large idle windows, real GPU (R1 covers the first two).
3. Owner action: journalctl/dmesg around 23:03:57 for the crash.
