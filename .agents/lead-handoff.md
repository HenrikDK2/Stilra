# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `claude/eager-feynman-knyy4x`; owner test build `443f6ae`. Since then merged: docs plan C/D, Phase 2 1f48ae8, I3 80faa6c, tray wraps at 6 items, B1 (c843976), A2 split 644b4df (72c58b9).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need — owner rule).

## Owner requests (open)
- Docs/context plan (approved 2026-12-08). Done: A, B (quiet `scripts/dev/run`, cargo guard), C, D. Open: E (worker E). Plan text: first commit of this file.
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
| Name | Session | Branch | Task | State 22:50Z |
|---|---|---|---|---|
| A2 | session_018eWcZ6W7EcLvET68XSF4qd | claude/perf-a-shm-upload | SHM copy drop | report cb90c0a: +30 MB PSS (staging pool), no CPU gain; owner: keep 299d07a, no revert, data still missing; told to finish and list missing measurements |
| I3 | session_018eWcZ7yotxrbpWAcZ7UNwA | claude/speed-i3-tests | journey reliability | files-viewer fixed; on panel-dock |
| K2 | session_018eWcZ7dCuED4kneYienVYg | claude/bug-k-kdialog | windows journey "kdialog never mapped" | running since 22:29 |
| E | session_018eWcZAmbG4Y2yDd6emACF9 | claude/plan-e-lookup-docs | plan item E: lookup docs | started 22:42 |

## Queued (owner: on hold; finish current workers, then merge with main)
- Later: render/gpu damage-scissor overdraw fix (wallpaper redrawn under moved window, 28 ms/frame lavapipe; scene.rs culls only via visibility::top_cover); P3 hot-path instrumentation.

## Known failures
- `just journey windows` "kdialog never mapped" (both renderers) since 443f6ae; K2.
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history. All other lint rules pass on lead head. Squash-merge worker commits that carry attribution.
- Full journey: panel-dock (I3); panel-dashboard passes on lead head.

## Next actions
1. Watchdog every 10 min: lead.md#watchdog with this file.
2. Review/merge K2, A2, I3, E as they hand off; no new dispatches.
3. Then merge origin/main into the lead branch with all workers, verify, report to owner.
