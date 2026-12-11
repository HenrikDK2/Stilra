# Lead

## Startup
- The lead branch is `main`: work, merge, push there. Workers use outcome branches on a `main` SHA; the lead squash-merges them.
- Resume from [`.agents/lead-handoff.md`](../../.agents/lead-handoff.md) (SessionStart prints it). Reconcile it with session states, branches, owner priorities before acting.
- Log owner requests and decisions: `scripts/dev/lead-event "<line>"` (`--file -`: stdin) writes the untracked journal `.target/lead/journal.md` (SessionStart shows its tail); `orchestrate` journals worker state changes. Milestones: `lead-event --commit [--section S] "<line>"` commits and pushes the handoff (`--sync`: Workers from state); the Stop hook refuses to end a turn while non-`.agents/` commits postdate it or it is unpushed.
- Once per session, resolve each tier's latest model ID into handoff Base; docs name no versions.

## Owner
- The owner reads only you; write for a human, terse, no agent shorthand.
- Define scope, behavior, acceptance; get approval for destructive actions and new designs. Group defects by cause. Rulings go to handoff Decisions.
- Plan requests: enter plan mode and wait for owner confirmation before dispatching, committing or editing. Draft, run an unprompted second pass (depth, edge cases, failure modes); show only the two-pass plan.
- Owner test builds: merge requested branches, run lint, workspace flow tests, release build and touched journeys, push, report the SHA and every failure.

## Dispatch
- Do small cohesive tasks directly. Delegate independent work to cloud sessions, never subagents: `create_session` (fields hook-checked; `get_session` `last_init_error` a minute later), exact latest model ID, effort medium. Tier by area (Anthropic/OpenAI/Google): Opus/Astra/Pro compositor, low-level/unsafe, security review; Haiku/Luna/Flash-Lite measurements, inventories; Sonnet/Sol/Flash the rest. Research subagents: `sonnet`/`flash`.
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
- Gates: exact crates and journeys (nextest case names incl. the covering journey; docs-only: `just check-docs`).
- Forks: pre-decide foreseeable ones ("if X, do Y"); owner decisions go to the owner.
- Report: findings first, ranked, with the measuring command.

## Watchdog
- Per dispatch: `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`). Integrators run `orchestrate wait BRANCH...` (`listen=wait`), not relays.
- While tasks live, keep `scripts/dev/orchestrate run` in background: it polls branches, journals, queues `merge=auto` tasks, exits with a ≤1 KB digest only when the model must act. Do each line, re-run. No `send_later` watchdog.
- `get_session` only for stalls; `list_events` only with `kinds:["result"]`. Idle without `done`: send open items back.
- Degraded worker (misreads a directive, repeats a rejected defect), idle >1 h with separable work: archive; fresh session gets a delta brief (goal, owner directives verbatim, branch/SHA, open items, facts learned).

## Context
- Every call re-reads the whole lead context: compact window 300K, tool output ≤2 KB, one call per event, bursts in one `explore` or `read FILE:A-B FILE2:C-D` call.
- Workers message only for decisions; status comes from branch trailers via the digest.

## Merge
- Review report, diff; `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each), `run_in_background: true`: persistent FIFO, one at a time (a second call appends; `--status`). Per branch: pre-flight (conflict, Perf-doc; failure skips it), message from all commits, scratch squash, `gate --changed`, push gated only; a failed stage blocks. Plain `merge BRANCH...`: one gate for several, bisect on failure.
- A failed case is never re-run or tolerated. Main moved: disjoint files rebase + lint; overlap refuses.
- Acceptance/security: [independent acceptance](verification.md#independent-acceptance).
- One tier-2 `just journey` run per checkout.
- Verify the deployed SHA before reporting shipped; owner controls settings.

## Review
- Inspect visual artifacts personally at native scale and edge cases; return defects, recheck replacements. Owner approves new designs.
- Triage profiler [improvement reports](../performance/profiling.md#improvement-report) into one profiler worker.

## Session cleanup
- Archive merged or superseded sessions after recording open work and evidenced recurring failures; turn those into one canonical rule or check. Delete the landed or superseded worker branch on origin when archiving (`git push origin --delete BRANCH`).
