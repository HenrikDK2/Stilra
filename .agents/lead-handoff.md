# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `claude/eager-feynman-knyy4x`; owner test build `443f6ae`. Since then merged: docs plan C/D, Phase 2 1f48ae8, I3 80faa6c, tray wraps at 6 items, B1 (c843976), A2 split 644b4df (72c58b9).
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

## Workers
None running (owner paused 23:00). Merged: A2 cef82cd, I3 9b62ee1, E e359565 (squashed).
K2 session_018eWcZ7dCuED4kneYienVYg interrupted with nothing pushed; windows journey
now passes on lead head, so the kdialog failure looks load-related (I3 deadline scaling).

## Queued (owner: on hold; finish current workers, then merge with main)
- Later: render/gpu damage-scissor overdraw fix (wallpaper redrawn under moved window, 28 ms/frame lavapipe; scene.rs culls only via visibility::top_cover); P3 hot-path instrumentation.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history. All other lint rules pass on lead head. Squash-merge worker commits that carry attribution.

## Next actions
1. Paused by owner. main = ca61169 (fast-forwarded from the lead branch, owner request 23:00).
2. A2 missing data: compose/upload span, PSS with several large idle windows, real GPU.
3. Queued items stay on hold until the owner resumes them.
