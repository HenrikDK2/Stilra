# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `claude/eager-feynman-knyy4x`; owner test build `443f6ae`; head now has docs plan C/D (7f73330) and Phase 2 1f48ae8 + I3 80faa6c merged (2856200).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script prebuilds release/flow/clippy into `.target/base`).

## Owner requests (open)
- Docs/context plan (approved 2026-12-08). Done: A (handoff, guards), C (split docs, context-budget lint), D (Paseo and verifier removed). Open: B quiet `scripts/dev/run` wrapper + token-guard cargo refusal (worker B1); E lookup-docs worker after A2 merge. Plan text: first commit of this file.
- Report after owner testing of `443f6ae` (owed: kdialog failure, line limits, attribution).
- Phase 1 perf before/after numbers in final report; final validation and reprofile.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents. Cloud only; Paseo dropped.
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`) when the lead runs on Anthropic, latest Sol when it runs on OpenAI Codex; effort medium.
- Non-overlapping phases may run concurrently; wait when paths overlap. Workers never idle.
- Owner AGENTS rule: terse replies (794e4f7) is owner-authored.

## Workers
| Name | Session | Branch | Task | State 22:40Z |
|---|---|---|---|---|
| A2 | session_018eWcZ6W7EcLvET68XSF4qd | claude/perf-a-shm-upload | drop SHM CPU pixel copy | told: merge lead head, split state.rs/commit.rs under 300, then measure gain |
| Phase2 | session_018eWcZ9aheR3bhDCrMwDptJ | claude/phase2-focus-indicator | focus indicators | 1f48ae8 merged; archive after review |
| I3 | session_018eWcZ7yotxrbpWAcZ7UNwA | claude/speed-i3-tests | journey reliability | 80faa6c merged; told: fix files-viewer, panel-dock, panel-dashboard journeys |
| K | session_018eWcZ7AiDBMFbzJ3rftTCG | claude/bug-k-kdialog | bisect windows journey "kdialog never mapped" | started 22:19 |
| B1 | session_018eWcZ7auz4vQ2RKKXvMdbh | claude/plan-b-quiet-run | plan item B | new |

## Queued
- After A2: render/gpu damage-scissor overdraw fix (wallpaper redrawn under moved window, 28 ms/frame lavapipe; scene.rs culls only via visibility::top_cover); P3 hot-path instrumentation; plan item E.

## Known failures
- `just journey windows` "kdialog never mapped" (both renderers) since 443f6ae; K bisecting.
- Line limit: wm state.rs 301, state/commit.rs 306 (A2 fixing).
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history. Use scratch lint_noattr for other rules.
- Full journey: files-viewer, panel-dock, panel-dashboard (I3).

## Next actions
1. Watchdog every 10 min: lead.md#watchdog with this file.
2. Review/merge K, A2, I3, B1 as they hand off; archive Phase2.
3. Send owner the 443f6ae test report.
