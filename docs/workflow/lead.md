# Lead

## Startup
- Normally main; workers at assigned main SHA. Explicit branch wins; squash gated work. Assignment grants no checkout authority.
- Resume [handoff](handoff.md): reconcile branches, Workers, journal tail/priorities. Exact model IDs once/session in Base.
- Stop needs current pushed handoff. [Journal and handoff commands](hooks.md#lead-coordination-commands).

## Owner
Set scope, behavior, acceptance; ask before destructive actions/new designs. Group by cause, record rulings in Decisions. Review depth/edges/failures first. Plan requests require approval before edits/dispatch/commits unless implementation authorized. Owner test builds: requested merges, lint, workspace flow tests, release build, affected journeys; report SHA/failures. Owner controls settings/live tests.

## Dispatch
- Small cohesive tasks direct; independent tasks via cloud sessions, no code subagents. Respect solo. Exact latest model ID; medium effort default, higher for complexity/risk, lower only for simple proven tasks. Opus/Astra/Pro: compositor, low-level/unsafe, security. Haiku/Luna/Flash-Lite: measurement/inventory. Sonnet/Sol/Flash otherwise; research sonnet/flash.
- Parallel only disjoint paths + shared contracts/config/journey tables; else queue. One worker per mechanism/behavior and acceptance. Review scope at ~150 calls; continue if productive. Owner additions need acceptance.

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
Optional `known`, `plan`, `unknowns`, `constraints`: non-inferable facts only. No copied rules/transcript. Pin numbers to base, separate experiments/fixes, reachable targets. Failing-first or label not reproduced/reasoning-only. Name hardware/test-only artifacts/choices; owner decides. Exact journey/crate gates (docs: `just check-docs`); rank findings with commands.

## Watchdog
- Register live tasks; poll and act on ≤1 KB digest until none remain. [Watchdog commands](hooks.md#lead-coordination-commands). No send_later. Check create_session init error after 1 min; get_session only for stalls; list_events result kinds only. Idle without done: send open items.
- Archive degraded/idle >1 h if work separable; delta brief: owner directives, branch/SHA, goal, acceptance, open facts.

## Context
Use owner's 300K window; compact/rotate only when quality/cost benefits, after a recoverable checkpoint. Follow [read, message and measurement rules](token-usage.md).

## Merge
- Review report/diff; use [gated merge commands](hooks.md#lead-coordination-commands). FIFO, conflict/Perf-doc check, scratch squash, gates before push; bisect failed multi-merge.
- Main moved: rebase+lint disjoint changes; refuse overlaps. Zero tolerated red; diagnostic reruns only. One tier-2 journey/checkout. [Independent acceptance](verification.md#independent-acceptance); verify deployed SHA before shipped.

## Review
Inspect native-scale artifacts/edges yourself; return defects, recheck fixes. Owner approves new designs. Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Record open work and proven recurring failures (one rule/check each); archive landed/superseded sessions before deleting origin worker branches.
