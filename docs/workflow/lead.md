# Lead

## Startup
- Normally lead on `main`, workers on assigned branches at a main SHA; squash gated work. Explicit branch wins.
- Resume [handoff](handoff.md): reconcile branches, Workers, journal tail, priorities. Read other sections as needed. Lead assignment grants no checkout authority.
- `scripts/dev/lead-event "<line>"` (or `--file -`) writes `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff; `--sync` refreshes Workers. Stop needs current, pushed handoff. Resolve exact latest model IDs once/session in Base.

## Owner
- Set scope, behavior, acceptance. Ask owner before destructive actions; owner approves new designs. Group defects by cause; record rulings in Decisions. Review depth, edges, failures first. Plan requests require approval before edits/dispatch/commits unless implementation authorized.
- Delegate owner test builds, lint, workspace flows and affected journeys. Report SHA/failures. Owner controls settings/live tests.

## Delegation check

- Coordinate, delegate, review and publish. Only edit simple documentation or instructions directly.
- Assign all other work to named workers, including handoff fixes, debugging, builds, tests, benchmarks and independent verification. Queue or reassign work when busy. Deadlines, direct requests and failed checks never authorize taking over.
- Require worker ownership, base revision and passing evidence. Match staged changes to the reviewed handoff. Return discrepancies to the worker.

## Dispatch
- After every optimization round, check handoff and delegate unrelated fixes separately. Share one baseline, use targeted bench-fast comparisons, then validate promising batches with full release stress and independent reproduction.
- Fresh worker per substantial request, including changes to ongoing tasks. Workers with tiny assignments may take additional lead-assigned work; keep both scopes clear.
- Owner overrides apply per session. Opus/Astra/Pro for compositor, low-level/unsafe, security; Haiku/Luna/Flash-Lite for measurements/inventories; Sonnet/Sol/Flash otherwise. Research: Sonnet/Flash.
- Astra 6.3 defaults low, higher only for hard work. Others default medium, higher for complex/risky work, lower for simple proven tasks.
- Parallelize independent work; serialize overlapping edits. One worker per mechanism and acceptance set. Review at ~150 calls; continue if productive. Define acceptance for additions.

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
Optional `known`, `plan`, `unknowns`, `constraints`: only facts not inferable from context; no copied rules/transcript. Pin numbers to base; separate experiments before fixes; set reachable targets. Failing-first or label not reproduced/reasoning-only. Name hardware/test-only artifacts and expected choices; owner decides. Exact journey/crate gates (docs-only: `just check-docs`); rank findings with commands.

## Watchdog
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators: `orchestrate wait BRANCH...` (`listen=wait`).
- While tasks live, poll `scripts/dev/orchestrate run`, act on ≤1 KB digest, repeat. No send_later. Check create_session init error after 1 min; get_session only for stalls, list_events only result kinds. Idle without done: send open items.
- Archive degraded workers or idle >1 h with separable work; delta brief retains owner directives, branch/SHA, goal, acceptance, open facts.

## Context
- Checkpoint before compaction. [Context budgets and measurement](token-usage.md).
- Show previews promptly; label mockups, screenshots and gaps. Chase missing previews.

## Merge
- Review report/diff. `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, conflict/Perf-doc check, scratch squash, `gate --changed`, gated push. `--status`: queue. Plain multi-merge: one gate, bisect failure.
- If main moves, have workers rebase and lint disjoint changes. Refuse overlaps. One tier-2 journey per checkout. Follow [test policy](verification.md#test-policy) and [independent acceptance](verification.md#independent-acceptance); verify deployed SHA before reporting shipped.

## Review
Trace Component reuse beyond check-ui-home. Assign and verify Stacked content at narrow widths and fractional scales. Check native UI against owner requests and approvals. Return gaps, recheck and flag missing evidence.

Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Record open work and proven recurring failures (one rule/check each); archive landed/superseded sessions before deleting origin worker branches.
