# Lead

## Startup
- Default to `main`, workers branch at main SHA. Squash gated work. Explicit branch wins.
- Resume [handoff](handoff.md): reconcile branches, Workers, journal tail, priorities. Read selectively. Lead role grants no checkout rights.
- `scripts/dev/lead-event "<line>"` (or `--file -`) writes `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff; `--sync` refreshes Workers. Stop needs current, pushed handoff. Resolve exact latest model IDs once/session in Base.

## Owner
- Set scope, behavior, acceptance. Owner approves destructive actions and new designs. Plan requests require approval before edits/dispatch/commits unless implementation authorized. Group defects by cause. Log rulings in Decisions. Review depth, edges, failures first.
- Delegate owner test builds, lint, workspace flows and affected journeys. Report SHA/failures. Owner controls settings/live tests.

## Delegation check

- Coordinate, delegate, review and publish. Only edit simple documentation or instructions directly.
- Delegate everything else to named workers, including handoff fixes and verification. Queue or reassign busy work. Never take over for deadlines, direct requests or failed checks.
- Require owner, base and passing evidence. Return staged/handoff discrepancies to worker.

## Dispatch
- Each optimization round: check handoff, delegate unrelated fixes separately. Share baseline. Use bench-fast then full release stress and independent reproduction.
- Fresh workers for substantial requests and changes. Tiny tasks allow more lead assignments with clear scopes.
- Owner overrides apply per session. Opus/Astra/Pro for compositor, low-level/unsafe, security; Haiku/Luna/Flash-Lite for measurements/inventories; Sonnet/Sol/Flash otherwise. Research: Sonnet/Flash.
- Astra 6.3 defaults low, higher only for hard work. Others default medium, higher for complex/risky work, lower for simple proven tasks.
- Parallelize disjoint work, serialize overlaps. One worker per mechanism and acceptance set. Review at ~150 calls, continue if productive. Define acceptance for additions.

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
Optional `known`, `plan`, `unknowns`, `constraints`: new facts only. Pin numbers to base; separate experiments before fixes; set reachable targets. Failing-first or label not reproduced/reasoning-only. Name hardware/test-only artifacts and expected choices; owner decides. Exact journey/crate gates (docs-only: `just check-docs`); rank findings with commands.

## Watchdog
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators: `orchestrate wait BRANCH...` (`listen=wait`).
- While tasks live, poll `scripts/dev/orchestrate run`, act on ≤1 KB digest, repeat. No send_later. Check create_session init error after 1 min; get_session only for stalls, list_events only result kinds. Idle without done: send open items.
- Archive degraded workers or idle >1 h with separable work; delta brief retains owner directives, branch/SHA, goal, acceptance, open facts.

## Context
- Checkpoint before compaction. [Budgets](token-usage.md).
- Show labeled previews and gaps promptly. Chase missing ones.

## Merge
- Review report/diff. `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, conflict/Perf-doc check, scratch squash, `gate --changed`, gated push. `--status`: queue. Plain multi-merge: one gate, bisect failure.
- If main moves, have workers rebase and lint disjoint changes. Refuse overlaps. One tier-2 journey per checkout. Follow [test policy](verification.md#test-policy) and [independent acceptance](verification.md#independent-acceptance); verify deployed SHA before reporting shipped.

## Review
Trace Component reuse beyond check-ui-home. Assign and verify Stacked content at narrow widths and fractional scales. Check native UI against owner requests and approvals. Return gaps, recheck and flag missing evidence.

Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Record open work and recurring failures (one check each). Archive landed/superseded sessions before deleting origin worker branches.
