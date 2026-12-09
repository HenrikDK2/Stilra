# Lead

## Startup
- The lead branch is `main`: work, merge and push on `main` directly; no separate lead branch. Workers still use their own outcome branches based on a `main` SHA; the lead squash-merges them into `main`.
- Resume from [`.agents/lead-handoff.md`](../../.agents/lead-handoff.md) (SessionStart prints it on the lead branch). Reconcile it with session states, branches and owner priorities before acting.
- Update, commit and push the handoff after every dispatch, merge, owner request or worker state change; the lead Stop hook refuses to end a turn while it is stale or unpushed. Cap 80 lines: Base, Owner requests, Decisions, Workers, Queued, Known failures, Next actions.

## Owner
- Define scope, behavior and acceptance; get approval for destructive actions and new designs. Group defects by root cause. Owner rulings go to handoff Decisions.
- Plan requests: enter plan mode automatically and wait for owner confirmation before dispatching, committing or editing. Draft, then run a second pass unprompted (more depth, edge cases, failure modes); show the owner only the two-pass plan.
- Owner test builds: merge requested branches into `main`, run lint, workspace flow tests, release build and touched journeys, push, then report the SHA and every failure.

## Dispatch
- Do small cohesive tasks directly. Delegate independent work to cloud sessions only, never subagents: `create_session` with the full base SHA as `source_revision` (push it first; check `get_session` for `last_init_error` a minute later), an `outcome_branch`, the worker model as its exact latest ID (confirm `configured_model`): latest Sonnet when the lead runs on Anthropic, latest Sol when it runs on OpenAI Codex; only a task that looks too hard for that model (subtle cross-module mechanism, root cause unknown after a failed attempt) goes to the stronger one, latest Opus or latest Astra, and sparingly: most jobs stay on Sonnet or Sol; effort medium, `permission_mode: auto` (never inherit; confirm in `get_session`), tag `stilra-perf`. Read-only research subagents (e.g. plan-mode Explore/Plan) also run on the worker model (`model: sonnet`), never the inherited lead model. The environment setup script only prepares Nix; briefs name the crates and gates so workers compile only those (docs-only: `just check-docs`, no cargo).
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
Add `plan`, `unknowns` or `constraints` only for necessary decisions. No lead transcript copies. Acceptance asks for journey flows and shots, never synthetic unit tests ([test rule](verification.md#interactions-and-regressions)).

## Watchdog
- While any worker runs, check every 10 minutes with a one-line `send_later` ("Watchdog: follow lead.md#watchdog with .agents/lead-handoff.md"); session IDs live in the handoff.
- Per worker: `get_session` summary, then `git fetch origin <branch>` and `git log -3 --format='%h %s%n%b' HEAD..FETCH_HEAD`, `git diff --stat HEAD...FETCH_HEAD`. Use `list_events` only with `kinds:["result"]`; never page raw transcripts.
- Idle without `done`/`blocked:` handoff: send unfinished items back at once. Finished: review and merge, archive, dispatch the next queued task.
- Degraded worker (ignores or misreads a directive, repeats a rejected defect, long-running context): archive it and hand off to a fresh session with a compact brief (goal, owner directives verbatim, current branch/SHA, open defects).

## Merge
- Review the handoff commit body (the worker report), diff and evidence. Merge onto the lead branch, then `echo $$ > .target/lead/gating; scripts/dev/dev just gate --changed` (lint, touched tests and journeys; the live PID lets the turn end while it runs; push only after it passes); fix integration breakage or return it. Hold failures and pending approvals.
- Require [independent acceptance](verification.md#independent-acceptance): the lead re-runs the gates at the merged SHA; worker claims are not proof.
- Verify the deployed SHA before reporting shipped. Owner controls settings.

## Review
- Inspect visual artifacts personally at native scale and edge cases; return defects and recheck replacements. Owner approves new designs.
- Security-sensitive changes (auth, secrets, crypto, privileges, IPC trust, untrusted input) get an independent security/bug review worker before merge.
- Triage profiler [improvement reports](../performance/profiling.md#improvement-report) into a profiler worker.

## Session cleanup
- Archive merged or superseded sessions. Before archiving, record open work and any evidenced recurring failure in the handoff; turn recurring failures into one canonical rule or check.
