# Lead

## Startup
- The lead branch is `main`: work, merge, push there. Workers use outcome branches on a `main` SHA; the lead squash-merges them.
- Resume from [`.agents/lead-handoff.md`](../../.agents/lead-handoff.md) (SessionStart prints it). Reconcile it with session states, branches, owner priorities before acting.
- Log each dispatch, owner request and worker state change: `scripts/dev/lead-event "<line>"` (`--file -`: stdin) writes the untracked journal `.target/lead/journal.md` (SessionStart shows its tail). Milestones (decision, wave end, prune): `lead-event --commit [--section S] "<line>"` commits and pushes the handoff; the Stop hook refuses to end a turn while non-`.agents/` commits postdate it or it is unpushed.
- Once per session, resolve each tier's latest model ID into handoff Base; docs name no versions.

## Owner
- The owner reads only you; write for a human, terse, no agent shorthand.
- Define scope, behavior, acceptance; get approval for destructive actions and new designs. Group defects by cause. Rulings go to handoff Decisions.
- Plan requests: enter plan mode and wait for owner confirmation before dispatching, committing or editing. Draft, run an unprompted second pass (depth, edge cases, failure modes); show only the two-pass plan.
- Owner test builds: merge requested branches, run lint, workspace flow tests, release build and touched journeys, push, report the SHA and every failure.

## Dispatch
- Do small cohesive tasks directly. Delegate independent work to cloud sessions, never subagents: `create_session` (fields hook-checked; `get_session` `last_init_error` a minute later), exact latest model ID, effort medium. Tier by area (Anthropic/OpenAI): Opus/Astra compositor, low-level/unsafe, security review; Haiku/Luna measurements, inventories; Sonnet/Sol the rest. Research subagents: `model: sonnet`.
- Phases run concurrently only when owned paths, shared files (behavior sections, config schema, journey case tables) and rules do not overlap; else queue behind the running merge.
- One worker, one deliverable: one mechanism or behavior, one acceptance set, ≤150 calls. Split multi-item plans per item; items sharing paths queue behind each other.
- Brief = assignment YAML, task facts only; never paste [worker](worker.md) rules. A later owner addition is a message with its own acceptance.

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
Optional: `known` (`path:line` facts, sibling SHA/API, build/sandbox facts, base lint state; hypotheses ranked, unproven), `plan`/`unknowns`/`constraints` (only what the worker cannot derive). Task facts only, no transcript copies. Rules (each prevented a round trip):
- Base: every number names its SHA; other-base results are void.
- Hypotheses: ask for the separating experiment, not a favourite fix.
- Acceptance: journey flows and shots, not synthetic unit tests ([test rule](verification.md#interactions-and-regressions)); numbers reachable together; on conflict say which wins.
- Evidence: a check failing at base precedes the fix, else "not reproduced" plus attempts; label reasoning-only hardening.
- Artefacts: name what is test-only and what needs owner hardware.
- Gates: exact crates and journeys (`just journey --list` names, incl. the covering one; docs-only: `just check-docs`).
- Forks: pre-decide foreseeable ones ("if X, do Y"); owner decisions go to the owner.
- Report: findings first, ranked, with the measuring command.

## Watchdog
- While a worker runs, wake every 20 minutes via one-line `send_later` ("Watchdog: lead.md#watchdog"); re-arm only while one runs. Done/blocked messages are the event path.
- One call per wake: `scripts/dev/watch.py`. `get_session` only for `idle?` or commit-less workers; `list_events` only with `kinds:["result"]`; never page raw transcripts.
- Idle without `done`/`blocked:` handoff: send unfinished items back. Finished: review, queue the merge, archive, dispatch the next.
- Degraded worker (misreads a directive, repeats a rejected defect), idle >1 h or >115K context with separable work: archive; fresh session gets a delta brief (goal, owner directives verbatim, branch/SHA, open items, facts learned).

## Context
- Every call re-reads the whole lead context: compact window 300K, tool output ≤2 KB, one call per event (`lead-event`, `merge`, `watch.py`), bursts in one `explore.py` or `read.py FILE:A-B FILE2:C-D` call.
- Archive: `archive_session` + `lead-event`; notifications: `ReadNotifications` + one `lead-event --file -` (MCP, no script).

## Merge
- Review report, diff; `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each), `run_in_background: true`: persistent FIFO, one at a time (a second call appends; `--status`). Per branch: pre-flight (conflict, `journey-paths.toml` entry, Perf-doc; failure skips it), message from all commits, scratch squash, `gate --changed`, push gated only; `known-red.toml` journeys pass. Plain `merge BRANCH...`: one gate for several, bisect on failure. `watch.py` flags `CONFLICT`.
- A failed case re-runs alone once: pass = `FLAKY`, named in summary, handoff, squash. Main moved: disjoint files rebase + lint; overlap refuses.
- Acceptance/security: [independent acceptance](verification.md#independent-acceptance).
- `python-format-files` conflicts: keep both. One journey run per checkout.
- Verify the deployed SHA before reporting shipped; owner controls settings.

## Review
- Inspect visual artifacts personally at native scale and edge cases; return defects, recheck replacements. Owner approves new designs.
- Triage profiler [improvement reports](../performance/profiling.md#improvement-report) into one profiler worker.

## Session cleanup
- Archive merged or superseded sessions after recording open work and evidenced recurring failures; turn those into one canonical rule or check.
