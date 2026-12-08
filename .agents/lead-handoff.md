# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `claude/eager-feynman-knyy4x`; owner test build `443f6ae` (main + all merged workers + A2 299d07a + Phase 2 e98b841 + I3 615e536 + owner AGENTS rule 794e4f7).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script prebuilds release/flow/clippy into `.target/base`).

## Owner requests (open)
- Docs/context reduction plan (approved 2026-12-08): A handoff+guards, B quiet `scripts/dev/run` wrapper + token-guard cargo refusal, C split AGENTS/worker/lead + context-budget check, D drop Paseo + protected verifier, E lookup-docs worker after A2/Phase 2 merge. Plan text: commit message of this file's first commit.
- Report after owner testing of `443f6ae`.
- Phase 1 perf before/after numbers in final report; final validation and reprofile.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents. Cloud only; Paseo dropped.
- "Sonnet" = latest exact ID `claude-sonnet-5-5`, effort medium.
- Non-overlapping phases may run concurrently; wait when paths overlap.
- Owner AGENTS rule: terse replies (794e4f7) is owner-authored.

## Workers
| Name | Session | Branch | Task | State 22:17Z |
|---|---|---|---|---|
| A2 | session_018eWcZ6W7EcLvET68XSF4qd | claude/perf-a-shm-upload | drop SHM CPU pixel copy (readback) | 299d07a pushed, no gain measured; told to measure total wm CPU/frame, upload span, PSS with large windows; else blocked |
| Phase2 | session_018eWcZ9aheR3bhDCrMwDptJ | claude/phase2-focus-indicator | focus indicators | e98b841 + 2 AGENTS commits; told to merge base, fix line limits |
| I3 | session_018eWcZ7yotxrbpWAcZ7UNwA | claude/speed-i3-tests | journey reliability, test wall time | 615e536; launcher 20/20 |

## Queued
- After A2: render/gpu damage-scissor overdraw fix (wallpaper redrawn under moved window, 28 ms/frame lavapipe; scene.rs culls only via visibility::top_cover); P3 hot-path instrumentation.
- After A2 + Phase 2: plan item E (lookup docs).
- After I3: plan item B (or give to I3).

## Known failures on 443f6ae
- `just journey windows` fails "kdialog never mapped" (both renderers); passed on e325632 for B. Bisect A2/Phase2/I3 merges.
- Line limit: wm state.rs 301, state/commit.rs 306, state/lifecycle.rs 304 (A2+Phase2 combined).
- Attribution check rejects 299d07a (Co-Authored-By); cannot rewrite pushed history.
- Cloud: windows x11_activation step (I3 owns); launcher flake ~1/7 (I3 reports fixed).

## Next actions
1. Bisect kdialog regression; fix or send to owner of the cause.
2. Plan items A, C, D (lead-owned workflow files).
3. Watchdog every 10 min while workers run: follow docs/workflow/lead.md and this file.
