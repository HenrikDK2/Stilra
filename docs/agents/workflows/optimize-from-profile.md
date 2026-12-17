# Optimize from profile

[performance](../PERFORMANCE.md); [scheduling](../LEAD-scheduling.md).

## Start

1. `stilra-profile start --perf`, workload, `stilra-profile stop` (**Super+Shift+F12**).
2. Attach ZIPs from `~/.local/state/stilra/profiles/`; describe workload once.
3. Lead stores ZIPs privately, fills [goal template](#goal-template).

## Ledger

`just ledger CAPTURE_DIR_OR_ZIP... OUT.md`: a row per entry of every capture, scored by [weights](../PERFORMANCE.md#weights), evidence `cloud`/`owner`. No cutoff; `[agg]` skips shares. Summary: wm RSS, top files, packages; several captures: lowest share first. External: "call it less". wm RAM weight: RSS ≥ 100 MiB.

Status: open, in progress; final: accepted, rejected (evidence), no action (reason), owner-only evidence, switch `NAME`. `just ledger-status OUT.md FILE...` merges `id | status | reason` files, listing offenders. Haiku verifies batches; opus marks design-first or local.

## Fix waves

Disjoint share-budgeted packages, larger first. Up to 4 compiling workers on top rows, behind `opt!` (owner=lead). Sonnet per row: targeted tests, `just opt-verify`, `just bench` ([batch measurement](../PERFORMANCE.md#batch-measurement)), land on `dev`. Lag p95 veto; in-package failures go to opus once.

Rotate after ~5 fixes; package closes at 3 fixes or budget; then haiku reviews rest once; findings reopen. Security-sensitive fixes: review first.

Per workload group, one haiku measures new switches; only confirmed regression rejects. Entries become rows.

## Research

Beside wave one, non-blocking: read-only sonnet with web. Quick pass per cluster; deep research per row if cost external, fix rejected or stalled twice, or no local idea.

Check [techniques](../../../tools/perf/techniques.toml) first; queries name stack, cost, versions. Findings: technique, source, date, versions, effect, risk, test; each becomes hypothesis and `opt!` switch. Upstream bugs: owner. Track researched vs local acceptance.

## CI speed

Sonnet cuts staging CI push-to-green: ranks jobs and steps, speeds tools, shards, caches. 10 minutes is a ceiling, not a stop: iterate per [PERFORMANCE.md](../PERFORMANCE.md) until 3 consecutive iterations gain <5%. Removals keep coverage or need owner approval. Report before/after per job.

## Owner checkpoint

Accept on local evidence, `just opt-verify`, lag p95 veto. GPU, VRAM never worsen CPU or RAM. Haiku folds accepted, removes rejected.

## Goal template

Fill {CAPTURES} (private, never committed or shared), {LEDGER}, {WORKLOAD}, {DATE}; reply with fenced `/goal`. New captures: fresh /goal.

```
/goal Optimize Stilra from {WORKLOAD} captures of {DATE} until nothing is left. Follow docs/agents/. Captures: {CAPTURES}. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger; integrate finished work; act on BLOCKED.
2. Haiku: `just health` on fresh dev; fix first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; research, CI speed beside them.
5. Measure switches; re-mine (Fix waves).
6. Dev new and health passes: advance staging, fix its CI on dev; promote-staging merges green staging.
Run until: every row final or owner-only evidence (GPU, VRAM, latency); two re-mining passes add no row; stilra-wm RSS below 100 MiB or rest attributed outside repo; three staging CI runs in a row ≤10 minutes and CI speed converged (3 iterations <5% gain); staging merged to main.
Owner-only items and running jobs count as satisfied; wait silently, resume on notification. Final report: gains, rejected rows, owner actions, next checklist.
```