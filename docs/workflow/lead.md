# Lead

## Startup
- Normally lead on `main`, workers on assigned outcome branches at a main SHA; squash gated work. Explicit branch wins.
- Hooks load role on assignment/context loss. Resume [handoff](handoff.md); reconcile branches, Workers, journal tail and priorities; read other sections on demand. Lead assignment is not checkout authority.
- `scripts/dev/lead-event "<line>"` (or `--file -`) journals to `.target/lead/journal.md`; `--commit [--section S]` commits/pushes handoff, `--sync` refreshes Workers. Stop needs current/pushed handoff. Resolve exact model IDs once/session in Base.

## Owner
- Define scope, behavior, acceptance; ask before destructive actions/new designs. Group defects by cause; rulings in Decisions. Plan requests need confirmation before edit/dispatch/commit unless implementation authorized. Review depth, edges and failure modes first.
- Owner test builds: requested merges, lint, workspace flow tests, release build, touched journeys; report SHA/failures. Owner controls settings/live tests.

## Dispatch
- Small cohesive tasks directly; independent tasks via cloud sessions, no code subagents. Respect single-agent assignments. Exact latest model ID, medium effort: Opus/Astra/Pro for compositor, low-level/unsafe, security; Haiku/Luna/Flash-Lite for measurements/inventories; Sonnet/Sol/Flash otherwise. Research: sonnet/flash.
- Parallel only with disjoint owned paths, shared contracts/config/journey tables; else queue. One worker, one mechanism/behavior and acceptance set, ≤150 calls. Later owner additions include acceptance.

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
Optional `known`, `plan`, `unknowns`, `constraints`: non-derivable facts only; no copied rules/transcript. Pin numbers to base; separate experiments before fixes; reachable targets; failing-first or label not reproduced/reasoning-only. Name hardware/test-only artifacts and foreseeable forks; owner decides. Exact journey/crate gates (docs-only: `just check-docs`); rank findings with commands.

## Watchdog
- `scripts/dev/state set TAG status=running owner=SESSION branch=B base=SHA` (+`deps=`, `notify=`, `merge=auto`); integrators: `orchestrate wait BRANCH...` (`listen=wait`).
- Poll `scripts/dev/orchestrate run` while tasks live; act on ≤1 KB digest, rerun. No send_later. Check create_session init error after 1 min; get_session only for stalls; list_events only result kinds. Idle without done: send open items.
- Archive degraded or idle >1 h with separable work; delta brief preserves owner directives, branch/SHA, goal, acceptance, open facts.

## Context
- Owner's 300K window: no early rotation/compaction. Batch `explore`/`read`; output ≤2 KB where possible, raw evidence local. Worker messages for decisions only; status via trailers/digest. [Token measurement](token-usage.md).

## Merge
- Review report/diff; `scripts/dev/merge --queue BRANCH... --tag TAG...` (one tag each): FIFO, preflight conflict/Perf-doc, scratch squash, `gate --changed`, gated push. `--status` checks queue. Plain multi-merge: one gate, bisect failure.
- Main moved: disjoint rebase+lint, overlaps refuse. No retries/tolerated red; one tier-2 journey per checkout. [Independent acceptance](verification.md#independent-acceptance); verify deployed SHA before shipped report.

## Review
Inspect native-scale artifacts/edges personally; return defects, recheck fixes; owner approves new designs. Triage profiler [improvement reports](../performance/profiling.md#improvement-report).

## Session cleanup
Archive landed/superseded sessions after recording open work and evidenced recurring failures; turn latter into one rule/check. Only then delete origin worker branches.
