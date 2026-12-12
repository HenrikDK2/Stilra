# Lead

## Startup
- Lead normally on `main`, workers on assigned branches at a main SHA; squash gated work. Explicit branch wins.
- Resume [handoff](handoff.md): reconcile branches, Workers, journal tail, priorities. Read other sections as needed. Lead assignment grants no checkout authority.
- `scripts/dev/lead-event "<line>"` (or `--file -`) writes `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff, `--sync` refreshes Workers. Stop needs current, pushed handoff. Resolve exact model IDs once/session in Base.

## Owner
- Set scope, behavior, acceptance. Ask before destructive actions/new designs. Group defects by cause; record rulings in Decisions. Review depth, edges, failures first. Plan requests need approval before edits/dispatch/commits unless implementation authorized.
- Owner test builds: requested merges, lint, workspace flow tests, release build, affected journeys; report SHA/failures. Owner controls settings/live tests.

## Dispatch
- Delegate all edits of any size (code, tests, docs, config) to workers or subagents unless the owner explicitly asks the lead to make that specific edit personally. Plan, review, verify and integrate. Return fixes to workers or subagents. Respect solo assignments.
- Exact latest model ID; effort medium by default, higher for complex/high-risk work, lower only for simple proven tasks: Opus/Astra/Pro for compositor, low-level/unsafe, security; Haiku/Luna/Flash-Lite for measurements/inventories; Sonnet/Sol/Flash otherwise. Research: sonnet/flash.
- Parallel only with disjoint owned paths and shared contracts/config/journey tables; else queue. One worker per mechanism/behavior and acceptance set. Review scope at ~150 calls; continue if productive. Owner additions need acceptance.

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
- Use owner's 300K window; compact/rotate when quality or cost benefits, after a recoverable checkpoint. Batch `explore`/`read`; output ≤2 KB if possible, raw evidence local. Worker messages only for decisions; status in trailers/digest. [Token measurement](token-usage.md).

## Merge
- Review report/diff. `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, conflict/Perf-doc check, scratch squash, `gate --changed`, gated push. `--status`: queue. Plain multi-merge: one gate, bisect failure.
- Main moved: rebase+lint disjoint changes; refuse overlaps. No tolerated red or retry-to-pass; diagnostic reruns allowed. One tier-2 journey per checkout. [Independent acceptance](verification.md#independent-acceptance); verify deployed SHA before reporting shipped.

## Review
Inspect native-scale artifacts/edge cases yourself; return defects, recheck fixes. Owner approves new designs. Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Record open work and proven recurring failures (one rule/check each), then archive landed/superseded sessions. Only then delete origin worker branches.
