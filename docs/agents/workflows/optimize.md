# Optimize

[performance](../PERFORMANCE.md); [scheduling](../LEAD-scheduling.md); [stress loop](../STRESS-LOOP.md).

## Start

1. Owner picks the target (profile captures or the synthetic stress test), the round count, and for captures with rounds > 1 the profile choice: `new` (supply captures each round) or `reuse` (keep existing ones). Unstated: target = supplied captures (stress if none), rounds = 1, profiles = `reuse`. The /goal states these defaults; the lead never asks.
2. Captures: `stilra-profile start --perf`, workload, `stilra-profile stop` (**Super+Shift+F12**). Attach ZIPs from `~/.local/state/stilra/profiles/`; describe workload once.
3. Lead stores ZIPs privately, fills [goal template](#goal-template).

## Rounds

- One round optimizes everything the target shows, up to the stop conditions below. The last round ends the goal.
- Captures, rounds > 1: `new` makes the lead wait silently at each round boundary until the owner attaches captures; `reuse` keeps existing ones.
- Stress: every round starts with a fresh `just stress REF` on current dev; never reuse results.

## Ledger

`just ledger CAPTURE_DIR_OR_ZIP... OUT.md`: a row per entry of every capture, scored by [weights](../PERFORMANCE.md#weights), evidence `cloud`/`owner`. No cutoff; `[agg]` skips shares. Summary: wm RSS, top files, packages; multi-capture: lowest share first. External: "call it less". wm RAM weight: RSS ≥100 MiB. Stress target: fresh stress-batch reports replace captures.

Status: open, in progress; final: accepted, rejected (evidence), no action (reason), owner-only evidence, switch `NAME`. `just ledger-status OUT.md FILE...` merges `id | status | reason` files, listing offenders. Haiku verifies batches; opus marks design-first/local.

## Fix waves

Disjoint share-budgeted packages, larger first. Keep 4 compiling workers on top rows, behind `opt!` (owner=lead). Sonnet per row: targeted tests, `just opt-verify`, `just bench` ([batch measurement](../PERFORMANCE.md#batch-measurement)), land on `dev`. Lag p95 veto; in-package failures go to opus once.

Rotate after ~5 fixes; package closes at 3 fixes or budget; haiku reviews the rest once; findings reopen. Security-sensitive: review first.

Per workload group, haiku measures new switches; only confirmed regressions reject. Entries become rows.

## Research

Beside wave one, non-blocking: read-only sonnet, web. Quick pass per cluster; deep research per row if cost external, fix rejected or stalled twice, or no local idea.

Check [techniques](../../../tools/perf/techniques.toml) first; queries name stack, cost, versions. Findings: technique, source, date, versions, effect, risk, test; each becomes hypothesis and `opt!` switch. Upstream bugs: owner. Track researched vs local acceptance.

## CI speed

Sonnet cuts staging CI push-to-green: ranks jobs and steps, shards, caches, and times every repo tool each job runs (recipes, scripts, harnesses, VM boot), fixing slow or redundant ones. 10 minutes is a ceiling: iterate per [PERFORMANCE.md](../PERFORMANCE.md) until 3 iterations gain <5%. Removals keep coverage or need owner approval. Report before/after per job and tool.

## Owner checkpoint

Accept on local evidence, `just opt-verify`, lag p95 veto. GPU, VRAM never worsen CPU or RAM. Haiku folds accepted, removes rejected.

## Goal template

Fill {TARGET}, {ROUNDS}, {PROFILES} (new or reuse), {CAPTURES} (private, never committed or shared), {LEDGER}, {WORKLOAD}, {DATE}; reply with fenced `/goal`. New captures: fresh /goal.

```
/goal Optimize Stilra from {TARGET} of {DATE}, {ROUNDS} round(s), profiles {PROFILES}. Follow docs/agents/. Captures: {CAPTURES}. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger (stress: the round's reports); integrate finished work; act on BLOCKED.
2. Haiku: `just health` on fresh dev; fix first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; research, CI speed beside them.
5. Measure switches; re-mine (Fix waves).
6. Dev and health passes: advance staging, fix its CI on dev; promote-staging merges green staging.
Round end: next round if any; stress reruns fresh; `new` waits silently for captures.
Run until: every row final or owner-only (GPU, VRAM, latency); two re-mining passes add no row; stilra-wm RSS below 100 MiB or rest attributed outside repo; three staging CI runs in a row ≤10 minutes; CI speed converged; staging merged to main.
Owner-only items and running jobs count as satisfied; wait silently, resume on notification. Final report: gains, rejected rows, owner actions, next checklist.
```
