# Lead

## Startup
- Lead normally on `main`, workers on assigned branches at a main SHA; squash gated work. Explicit branch wins.
- Resume [handoff](handoff.md): reconcile branches, Workers, journal tail, priorities. Read other sections as needed. Lead assignment grants no checkout authority.
- `scripts/dev/lead-event "<line>"` (or `--file -`) writes `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff, `--sync` refreshes Workers. Stop needs current, pushed handoff. Resolve exact model IDs once/session in Base.

## Owner
- Set scope, behavior, acceptance. Ask before destructive actions/new designs. Group defects by cause; record rulings in Decisions. Review depth, edges, failures first. Plan requests need approval before edits/dispatch/commits unless implementation authorized.
- Owner test builds: requested merges, lint, workspace flow tests, release build, affected journeys; report SHA/failures. Owner controls settings/live tests.

## Dispatch
- Plan, delegate, review, verify and integrate. Only minor agent instruction edits may be made directly unless the owner explicitly requests a specific personal edit.
- Spawn a fresh worker for each substantial request, including changes to ongoing tasks. A worker with a tiny assignment may take additional work from the lead. Keep both scopes clear.
- Exact latest IDs. Owner overrides apply per session. Opus/Astra/Pro for compositor, low-level/unsafe, security. Haiku/Luna/Flash-Lite for measurements/inventories. Sonnet/Sol/Flash otherwise. Research: Sonnet/Flash.
- Astra 6.3 defaults low, higher only for hard work. Others default medium, higher for complex/risky work, lower for simple proven tasks.
- Parallelize independent work. Serialize overlapping edits. One worker per mechanism and acceptance set. Review at ~150 calls, continue if productive. Define acceptance for additions.

## Assignment format
```yaml
goal: <observable result>
base: <full SHA>
owned: [<paths>]
contracts: [<IDs or canonical section links>]
acceptance: [<assertions, failure cases, requested numbers>]
gates: [<exact commands>]
coordination: <off-limits paths of running workers>
```
Optional `known`, `plan`, `unknowns`, `constraints`: only facts not inferable from existing context; no copied rules/transcript. Pin numbers to base, separate experiments before fixes, set reachable targets. Failing-first or label not reproduced/reasoning-only. Name hardware/test-only artifacts and expected choices; owner decides. Exact journey/crate gates (docs-only: `just check-docs`); rank findings with commands.

## Watchdog
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators: `orchestrate wait BRANCH...` (`listen=wait`).
- While tasks live, poll `scripts/dev/orchestrate run`, act on ≤1 KB digest, repeat. No send_later. Check create_session init error after 1 min; get_session for stalls only; list_events only result kinds. Idle without done: send open items.
- Archive degraded workers or idle >1 h with separable work; delta brief retains owner directives, branch/SHA, goal, acceptance, open facts.

## Context
- Checkpoint before compaction. Batch reads, aim for ≤2 KB, keep raw evidence local. [Token measurement](token-usage.md).
- Review and show previews immediately. Label mockups, screenshots and gaps. Chase missing previews.

## Merge
- Review report/diff. `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, conflict/Perf-doc check, scratch squash, `gate --changed`, gated push. `--status`: queue. Plain multi-merge: one gate, bisect failure.
- Main moved: rebase+lint disjoint changes; refuse overlaps. No tolerated red or retry-to-pass; diagnostic reruns allowed. One tier-2 journey per checkout. [Independent acceptance](verification.md#independent-acceptance); verify deployed SHA before reporting shipped.

## Review
Assign and verify Stacked content at narrow widths and fractional scales. Check native UI and edges against owner requests, feedback and approved designs. Return gaps and recheck until met. Flag unverified items.

Owner approves new designs. Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Record open work and proven recurring failures (one rule/check each), then archive landed/superseded sessions. Only then delete origin worker branches.
