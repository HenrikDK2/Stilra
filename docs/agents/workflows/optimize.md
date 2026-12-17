# Optimize

[performance](../PERFORMANCE.md); [scheduling](../LEAD-scheduling.md); [stress loop](../STRESS-LOOP.md).

## Start

1. Owner picks target (captures or stress), rounds and, for multi-round captures, profiles: `new` (fresh captures per round, silent wait) or `reuse`. Unstated: captures (stress if none), 1 round, `reuse`.
2. Captures: `stilra-profile start --perf`, workload, `stilra-profile stop` (**Super+Shift+F12**). Attach ZIPs from `~/.local/state/stilra/profiles/`.
3. Lead stores ZIPs privately, fills [goal template](#goal-template).

## Rounds

- One round optimizes everything the target shows; the last ends the goal.
- Stress: fresh `just stress REF` per round on dev; never reuse.

## Ledger

`just ledger CAPTURE_DIR_OR_ZIP... OUT.md`: a row per entry of every capture, scored by [weights](../PERFORMANCE.md#weights), evidence `cloud`/`owner`. No cutoff; `[agg]` skips shares. Summary: wm RSS, top files, packages; multi-capture: lowest share first. External: "call it less". wm RAM weight: RSS ≥100 MiB.

- Ledger accuracy first: a sonnet worker fixes symbols and top-N removal beside the waves.
- Lead turns each capture row into a synthetic stress scenario, so cloud workers measure without private data. Fresh stress-batch reports replace captures.
- A row closes (accepted, client-driven, no-change) only after two or more compositor-side levers were A/B measured; else it stays open.

Status: open, in progress; final: accepted, rejected (evidence), no action (reason), owner-only evidence, switch `NAME`. `just ledger-status OUT.md FILE...` merges `id | status | reason` files. Haiku verifies batches; opus marks design-first/local.

## Research

Lead: beside wave one, non-blocking, read-only sonnet, web. Deep research per row if cost external, fix rejected or stalled twice, or no local idea.
Before coding:

- Read [techniques](../../../tools/perf/techniques.toml) first, then public projects (wlroots, KWin, Mutter, gamescope, Mesa, kernel docs). Queries name stack, cost, versions.
- Record every technique tried, losers included, in techniques.toml.

## Fix waves

Disjoint share-budgeted packages, larger first. Keep 4 compiling workers on top rows, behind `opt!` (owner=lead). Rotate after ~5 fixes; package closes at 3 fixes or budget; haiku reviews the rest once; findings reopen. Security-sensitive: review first. In-package failures go to opus once.

VRAM, GPU work, scanout, frame-pacing and input-to-photon rows are cloud-measurable with the simulation tools: `just stress REF -- --display sim [--gpu-model NAME] [--gpu-seed N]` (pacing), `just stress REF` (`vram.sim.*`, `gpu.sim.*`, input trace), `just bench CRATE FILTER --counters` (`vram_sim`, `gpu.sim.*`). Label results "simulated"; accept on simulated A/B. Only absolute hardware numbers stay owner-only: one calibration capture, listed in the final report.

Models: sonnet for ordinary rows, opus for top-weighted hard rows; haiku runs measurement reruns per workload group; only confirmed regressions reject.

Per row, each fix worker ([performance](../../development/performance.md), [profiling](../../development/profiling.md#stress-a-branch)):

1. Hypotheses start from the row's ledger entry and code: at least 3, each an `opt!` switch. Start `just bench-stress --quick --fixtures DIR` in background; write benches meanwhile (`stilra_fixtures::load(NAME)`). Don't end turns waiting on it.
2. Change behind the switch.
3. Inner A/B: `run_switch(name, "opt-switch", routine)` via `just bench CRATE FILTER --head-only` (one build); keep or revert. Add `--counters` for memory and idle rows. Rerun or discard "contended" rows.
4. Iterate until the [PERFORMANCE.md](../PERFORMANCE.md) stop rule holds: 3 iterations in a row, each under 5%. Only benchmarked A/B levers count.
5. End: `just bench CRATE --base origin/dev` for plain benches. Confirm: fresh `just stress-baseline origin/dev` (cached per SHA); a kept switch gets same-build off/on `just stress REF --switch NAME`; `--against-baseline` stays for multi-change runs.

Never push an unmeasured switch. Targeted tests, `just opt-verify`, `just bench` ([batch measurement](../PERFORMANCE.md#batch-measurement)), land on `dev`.

Lead restarts any worker idle over 15 minutes.

## CI speed

Sonnet cuts staging CI push-to-green: rank, shard and cache jobs; fix slow tools. 10 minutes is a ceiling; iterate per the [fix-worker loop](#fix-waves). Removals keep coverage or need owner approval. Report before/after per job.

## Owner checkpoint

Accept on local evidence, `just opt-verify`, lag p95 veto. GPU, VRAM never worsen CPU or RAM.
## Goal template

Fill {TARGET}, {ROUNDS}, {PROFILES} (new or reuse), {CAPTURES} (private, never committed), {LEDGER}, {WORKLOAD}, {DATE}; reply with fenced `/goal`. New captures: fresh /goal.

```
/goal Optimize Stilra from {TARGET} of {DATE}, {ROUNDS} round(s), profiles {PROFILES}. Follow docs/agents/. Captures: {CAPTURES}. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger (stress: the round's reports); integrate finished work; act on BLOCKED.
2. Haiku: `just health` on fresh dev; fix first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; research, CI speed beside them.
5. Measure switches; re-mine (Fix waves).
6. Dev and health passes: advance staging, fix its CI on dev; promote-staging merges green staging.
Round end: next round if any; `new` waits for captures.
Run until: every row final or owner-only (hardware calibration); two re-mining passes add no row; stilra-wm RSS below 100 MiB or rest attributed outside repo; three staging CI runs in a row ≤10 minutes; CI speed converged; staging merged to main.
Owner-only items and running jobs count as satisfied; resume on notification. Final report: gains, rejected rows, owner actions, next checklist.
```
