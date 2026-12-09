# Lead

## Startup
- The lead branch is `main`: work, merge and push there. Workers use outcome branches based on a `main` SHA; the lead squash-merges them.
- Resume from [`.agents/lead-handoff.md`](../../.agents/lead-handoff.md) (SessionStart prints it on the lead branch). Reconcile it with session states, branches and owner priorities before acting.
- Record every dispatch, owner request and worker state change with `scripts/dev/lead-event "<line>" [--section S]` (append, commit, push in one call); the Stop hook refuses to end a turn while non-`.agents/` commits postdate the handoff or it is unpushed. Sections: Base, Owner requests, Decisions, Workers, Queued, Known failures, Next actions. Caps: 80 lines, 12000 B, 600 B per line; merge history lives in git log.

## Owner
- Define scope, behavior and acceptance; get approval for destructive actions and new designs. Group defects by root cause. Owner rulings go to handoff Decisions.
- Plan requests: enter plan mode automatically and wait for owner confirmation before dispatching, committing or editing. Draft, then run a second pass unprompted (more depth, edge cases, failure modes); show the owner only the two-pass plan.
- Owner test builds: merge requested branches into `main`, run lint, workspace flow tests, release build and touched journeys, push, then report the SHA and every failure.

## Dispatch
- Do small cohesive tasks directly. Delegate independent work to cloud sessions, never subagents: `create_session` with the full base SHA as `source_revision` (pushed first; check `get_session` `last_init_error` a minute later), an `outcome_branch`, the worker model as its exact latest ID (confirm `configured_model`): latest Sonnet under an Anthropic lead, latest Sol under OpenAI Codex; only a task too hard for it goes to latest Opus or Astra, sparingly; effort medium, `permission_mode: auto` (never inherit; confirm in `get_session`), tag `stilra-perf`. Read-only research subagents (plan-mode Explore/Plan) run on the worker model (`model: sonnet`), never the lead model. The environment setup script only prepares Nix; briefs name the crates and gates so workers compile only those (docs-only: `just check-docs`, no cargo).
- Phases run concurrently when owned paths, shared files (behavior sections, config schema, journey case tables) and rules do not overlap; otherwise queue behind the running worker's merge.
- One worker, one deliverable: a single mechanism or behavior with one acceptance set, small enough to finish and gate in one session (rough bound: one new mechanism, a few hundred changed lines). Split multi-item plans into one worker per item; items that share paths queue behind each other instead of joining one brief.
- Brief = assignment YAML plus task facts only. Shared rules live in [worker](worker.md); never paste them.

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
Optional keys and brief rules: [briefs](briefs.md). No lead transcript copies. Acceptance asks for journey flows and shots, never synthetic unit tests ([test rule](verification.md#interactions-and-regressions)).

## Watchdog
- While any worker runs, wake every 20 minutes with a one-line `send_later` ("Watchdog: lead.md#watchdog"); re-arm only while a worker runs; no timestamp commits. Done/blocked messages are the event path; session IDs live in the handoff.
- One call per wake: `scripts/dev/watch.py` (a line per branch: age, done/blocked/idle?). `get_session` only for `idle?` or commit-less workers; `list_events` only with `kinds:["result"]`; never page raw transcripts.
- Idle without `done`/`blocked:` handoff: send unfinished items back at once. Finished: review and merge, archive, dispatch the next queued task.
- Degraded worker (misreads a directive, repeats a rejected defect, long context) or idle >1 h with little work left (a resume rewrites its whole cache): archive it, hand off to a fresh session with a compact brief (goal, owner directives verbatim, branch/SHA, open defects).

## Context
- Every call re-reads the whole lead context: compact window 300K for all agents (`CLAUDE_CODE_AUTO_COMPACT_WINDOW=300000` in `.claude/settings.json` `env`; trigger ≈ 0.8 × (N − 20K) = 224K), tool output ≤2 KB, one call per event (`lead-event`, `merge`, `watch.py`), search/read bursts in one `explore.py` or `read.py FILE:A-B FILE2:C-D` call. Worker messages ≤600 B, details in the commit body.

## Merge
- Review the handoff commit body (the worker report), diff and evidence. Then `scripts/dev/merge BRANCH --tag TAG` with `run_in_background: true`: squash with the report, `gate --changed` under the gating PID, push and handoff line only after it passes (failure keeps a local merge commit: fix or return it). Hold failures, pending approvals.
- Require [independent acceptance](verification.md#independent-acceptance): the lead re-runs the gates at the merged SHA; worker claims are not proof.
- Verify the deployed SHA before reporting shipped. Owner controls settings.

## Review
- Inspect visual artifacts personally at native scale and edge cases; return defects and recheck replacements. Owner approves new designs.
- Security-sensitive changes (auth, secrets, crypto, privileges, IPC trust, untrusted input) get an independent security/bug review worker before merge.
- Triage profiler [improvement reports](../performance/profiling.md#improvement-report) into a profiler worker.

## Session cleanup
- Archive merged or superseded sessions. Before archiving, record open work and any evidenced recurring failure in the handoff; turn recurring failures into one canonical rule or check.
