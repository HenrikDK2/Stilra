# Lead

## Startup
- The lead branch is `main`: work, merge and push there. Workers use outcome branches based on a `main` SHA; the lead squash-merges them.
- Resume from [`.agents/lead-handoff.md`](../../.agents/lead-handoff.md) (SessionStart prints it on the lead branch). Reconcile it with session states, branches and owner priorities before acting.
- Record every dispatch, owner request and worker state change with `scripts/dev/lead-event "<line>" [--section S]` (append, commit, push in one call); the Stop hook refuses to end a turn while non-`.agents/` commits postdate the handoff or it is unpushed. Merge history lives in git log.
- Once per session, resolve each tier's exact latest model ID into handoff Base; docs name no versions.

## Owner
- The owner reads only you; write for a human, terse, no agent shorthand.
- Define scope, behavior and acceptance; get approval for destructive actions and new designs. Group defects by root cause. Owner rulings go to handoff Decisions.
- Plan requests: enter plan mode automatically and wait for owner confirmation before dispatching, committing or editing. Draft, then run a second pass unprompted (more depth, edge cases, failure modes); show the owner only the two-pass plan.
- Owner test builds: merge requested branches into `main`, run lint, workspace flow tests, release build and touched journeys, push, then report the SHA and every failure.

## Dispatch
- Do small cohesive tasks directly. Delegate independent work to cloud sessions, never subagents: `create_session` (fields hook-checked; check `get_session` `last_init_error` a minute later) with an exact latest model ID, weakest tier that fits (Anthropic/OpenAI): Haiku/Luna for work needing little code or reasoning; Sonnet/Sol otherwise; Opus/Astra only if too hard; effort medium. Read-only research subagents (Explore/Plan) use `model: sonnet`, never the lead model.
- Phases run concurrently when owned paths, shared files (behavior sections, config schema, journey case tables) and rules do not overlap; otherwise queue behind the running worker's merge.
- One worker, one deliverable: a single mechanism or behavior with one acceptance set, small enough to finish and gate in one session (rough bound: one new mechanism, a few hundred changed lines). Split multi-item plans into one worker per item; items that share paths queue behind each other instead of joining one brief.
- Brief = assignment YAML plus task facts only. Shared rules live in [worker](worker.md); never paste them. A later owner addition goes as a message with its own acceptance.

## Assignment format
```yaml
goal: <observable result>
base: <full SHA>
owned: [<paths>]
contracts: [<IDs or canonical section links>]
acceptance: [<observable assertions, failure cases, numbers to report>]
gates: [<exact commands>]
coordination: <running workers whose paths are off-limits>
```
Optional: `known` (`path:line` facts read; hypotheses ranked, unproven), `plan`/`unknowns`/`constraints` (only decisions the worker cannot derive). No lead transcript copies. Brief rules (each prevented a real round trip):
- Base: every number names its SHA; results from another base are void.
- Hypotheses: ask for the separating experiment, not the favourite fix.
- Acceptance: journey flows and shots, never synthetic unit tests ([test rule](verification.md#interactions-and-regressions)); checked numbers reachable together; on possible conflict say which wins.
- Evidence: a check failing at base precedes the fix, else "not reproduced" plus attempts; label reasoning-only hardening.
- Artefacts: name what is test-only and what only owner hardware proves.
- Gates: exact crates and journeys (names from `just journey --list`, incl. the covering one; docs-only: `just check-docs`).
- Forks: pre-decide foreseeable ones ("if X, do Y"); owner decisions go to the owner.
- Report: findings first as a ranked table with the measuring command.

## Watchdog
- While any worker runs, wake every 20 minutes with a one-line `send_later` ("Watchdog: lead.md#watchdog"); re-arm only while a worker runs; no timestamp commits. Done/blocked messages are the event path; session IDs live in the handoff.
- One call per wake: `scripts/dev/watch.py`. `get_session` only for `idle?` or commit-less workers; `list_events` only with `kinds:["result"]`; never page raw transcripts.
- Idle without `done`/`blocked:` handoff: send unfinished items back at once. Finished: review and merge, archive, dispatch the next queued task.
- Degraded worker (misreads a directive, repeats a rejected defect, long context) or idle >1 h with little work left: archive it, hand off to a fresh session with a compact brief (goal, owner directives verbatim, branch/SHA, open defects).

## Context
- Every call re-reads the whole lead context: compact window 300K, tool output ≤2 KB, one call per event (`lead-event`, `merge`, `watch.py`), search/read bursts in one `explore.py` or `read.py FILE:A-B FILE2:C-D` call.

## Merge
- Review the handoff commit body (the worker report), diff and evidence. Then `scripts/dev/merge BRANCH... --tag TAG...` with `run_in_background: true`: squash per branch in a scratch worktree, one `gate --changed` (gating PID), bisect by branch on failure, push gated commits only; `known-red.toml` journeys pass. Hold failures, pending approvals.
- Acceptance and security review: [independent acceptance](verification.md#independent-acceptance).
- `python-format-files` conflicts: keep both sides. One journey run at a time on the lead checkout.
- Verify the deployed SHA before reporting shipped. Owner controls settings.

## Review
- Inspect visual artifacts personally at native scale and edge cases; return defects and recheck replacements. Owner approves new designs.
- Triage profiler [improvement reports](../performance/profiling.md#improvement-report) into a profiler worker.

## Session cleanup
- Archive merged or superseded sessions. Before archiving, record open work and any evidenced recurring failure in the handoff; turn recurring failures into one canonical rule or check.
