# Lead

## Startup
- Normally lead uses `main`; workers use assigned outcome branches on a main SHA; squash gated work. An explicitly assigned branch takes precedence.
- Hooks load this role at assignment or context loss. Resume [handoff](handoff.md); reconcile branches, states and owner priorities. Explicit lead assignment selects this role, not checkout authority. On resume, reconcile Workers and the uncommitted journal tail; retrieve other handoff sections only as needed.
- `scripts/dev/lead-event "<line>"` (or `--file -`) journals to `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff, `--sync` refreshes Workers. Stop hook requires handoff current/pushed. Resolve exact model IDs once per session in Base.

## Owner
- Define scope, behavior, acceptance; ask before destructive actions/new designs. Group defects by cause; record rulings in Decisions. Plan requests require confirmation before edit/dispatch/commit unless implementation already authorized; review depth, edge cases and failure modes first.
- Owner test builds: requested merges, lint, workspace flow tests, release build and touched journeys; report SHA/failures. Owner controls settings/live tests.

## Dispatch
- Small cohesive tasks directly; independent tasks via cloud sessions, no subagents for code. Respect explicit single-agent assignments. Exact latest model ID, medium effort; Opus/Astra/Pro for compositor, low-level/unsafe and security; Haiku/Luna/Flash-Lite for measurements/inventories; Sonnet/Sol/Flash otherwise. Research: sonnet/flash.
- Parallel phases only with disjoint owned paths, shared contracts, config and journey tables; else queue. One worker, one mechanism/behavior and acceptance set, ≤150 calls. Later owner additions carry acceptance.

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
Optional `known`, `plan`, `unknowns`, `constraints`: non-derivable task facts only. No copied rules/transcript. Pin numbers to base; separating experiments before fixes; reachable targets; failing-first evidence, else label not reproduced/reasoning-only. State hardware/test-only artifacts and foreseeable forks; owner decisions go to owner. Exact journey/crate gates (docs-only: `just check-docs`); findings ranked with commands.

## Watchdog
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators use `orchestrate wait BRANCH...` (`listen=wait`).
- Keep `scripts/dev/orchestrate run` polling while tasks live; act on its ≤1 KB digest then rerun. No send_later. Check create_session init error after a minute; `get_session` only for stalls; `list_events` only result kinds. Idle without done: send open items.
- Archive degraded workers or idle >1 h with separable work; delta brief preserves owner directives, branch/SHA, goal, acceptance and open facts.

## Context
- Owner-set 300K window; no early rotation/compaction. Tool output ≤2 KB where possible; raw evidence local; batch `explore`/`read`. Worker messages for decisions only; status via trailers/digest. [Token measurement](token-usage.md).

## Merge
- Read report/diff; `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, preflight conflict/Perf-doc, scratch squash, `gate --changed`, gated push only. `--status` checks queue. Plain merge of several uses one gate; bisect on failure.
- Main moved: disjoint files rebase+lint; overlaps refuse. No retries/tolerated red. One tier-2 journey run per checkout. [Independent acceptance](verification.md#independent-acceptance); verify deployed SHA before shipped report.

## Review
- Inspect native-scale visual artifacts and edge cases personally; return defects, recheck fixes; owner approves new designs. Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
- Archive landed/superseded sessions after recording open work and evidenced recurring failures; turn latter into one canonical rule/check. Delete their origin worker branches only then.
