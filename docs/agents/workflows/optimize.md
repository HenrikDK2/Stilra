# Optimize

[performance](../PERFORMANCE.md); [scheduling](../LEAD-scheduling.md); [stress loop](../STRESS-LOOP.md).

## Start

0. [Audit phase](audit.md) first: opus research per area; findings become ledger rows before any fix worker, and techniques enter [techniques](../../../tools/perf/techniques.toml) as `untested`.
1. Owner picks target (captures or stress), rounds, and for multi-round captures profiles: `new` (fresh captures per round, silent wait) or `reuse`. Unstated: captures (stress if none), 1 round, `reuse`.
2. Captures: `stilra-profile start --perf`, workload, `stilra-profile stop` (**Super+Shift+F12**). Attach ZIPs from `~/.local/state/stilra/profiles/`.
3. Lead stores ZIPs privately; fills [goal template](#goal-template).

## Rounds

- A round optimizes everything the target shows; the last ends the goal.
- Stress: fresh `just stress REF` per round on dev.

## Ledger

`just ledger CAPTURE_DIR_OR_ZIP... OUT.md`: a row per entry of every capture, scored by [weights](../PERFORMANCE.md#weights), evidence `cloud`/`owner`. No cutoff; `[agg]` skips shares. Summary: wm RSS, top files, packages; multi-capture: lowest share first. External: "call it less". wm RAM weight: RSS ≥100 MiB.

- Captures are private: the lead builds the ledger; briefs carry only row id, symbol, file, share, synthetic stress scenario.
- A sonnet worker fixes symbol attribution beside waves.
- A row closes (accepted, client-driven, no-change) only after two or more compositor-side levers were A/B measured.

Status: open, in progress; final: accepted, rejected (evidence), no action (reason), owner-only evidence, switch `NAME`. `just ledger-status OUT.md FILE...` merges `id | status | reason` files; fails on non-final ids.

## Research

Rows the audit missed, when cost is external, a fix failed twice, or no local idea: read-only sonnet, web, non-blocking. Read techniques.toml first, then public projects (wlroots, KWin, Mutter, gamescope, Mesa). Record every technique tried, losers too.

## Fix waves

Disjoint share-budgeted packages, larger first; rows on one file go to one worker, in sequence. Keep 4 workers on ledger rows, behind `opt!` (owner=lead); owner requests, tooling, CI uncounted; a broken tool never pauses waves. A package closes at 3 fixes or its budget; haiku reviews the rest once. Security-sensitive: review first. Sonnet for ordinary rows, opus for top-weighted hard rows or a failed package.

GPU, VRAM, scanout, pacing and input-to-photon are cloud-measurable: `just stress REF -- --display sim [--gpu-model NAME] [--gpu-seed N]`, `just stress REF` (`vram.sim.*`, `gpu.sim.*`), `just bench CRATE FILTER --counters`. Label "simulated"; accept on simulated A/B. Hardware absolutes: one owner calibration capture, in the final report.

Each fix worker, per row ([performance](../../development/performance.md), [profiling](../../development/profiling.md#stress-a-branch)):

1. Re-check the row's symbol and file on fresh dev; stale: `no action (moved)`. ≥3 hypotheses, each an `opt!` switch; benches use `stilra_fixtures::load(NAME)`.
2. Inner A/B: `run_switch(name, "opt-switch", routine)` via `just bench CRATE FILTER --head-only`; `--counters` for memory and idle. Keep or revert.
3. Iterate until the [stop rule](../PERFORMANCE.md#cycle): 3 iterations in a row under 5%.
4. `just bench CRATE --base origin/dev`: report before/after median and spread, labelled measured, simulated or estimated. No gain beyond spread: revert; row and technique rejected.
5. `just opt-verify`; push. No whole-system stress.

Release builds compile `opt!` on: every pushed switch ships live, so never push one without step 4 numbers.

Batch confirm: per landed workload group, one haiku session runs `just stress-baseline origin/dev`, then `just stress-batch REF --switches ...` ([batch measurement](../PERFORMANCE.md#batch-measurement)). Regression or no gain reverts the switch.

Restart a worker idle over 15 minutes ; the new brief carries its final message.

## CI speed

Sonnet cuts staging CI push-to-green: rank, shard, cache jobs; fix slow tools. 10 minutes is a ceiling; iterate per the [fix-worker loop](#fix-waves). Removals keep coverage or need owner approval. Report before/after per job.

## Owner checkpoint

Accept on measured or simulated A/B plus `just opt-verify`; lag p95 vetoes. GPU or VRAM gains never worsen CPU or RAM.

## Goal template

Fill {TARGET}, {ROUNDS}, {PROFILES} (new or reuse), {CAPTURES} (private, never committed), {LEDGER}, {WORKLOAD}, {DATE}; reply with fenced `/goal`. New captures: fresh /goal.

```
/goal Optimize Stilra from {TARGET} of {DATE}, {ROUNDS} round(s), profiles {PROFILES}. Follow docs/agents/. Captures: {CAPTURES}. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger (stress: the round's reports); integrate finished work; act on BLOCKED.
2. Read latest staging CI; fix the slowest job and broken tools first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; research, CI speed beside.
5. Batch-confirm switches, revert no-gain; re-mine; re-audit when ledger runs low.
6. Per green batch, fast-forward staging to dev unless a staging run is in progress; fix its CI on dev; promote-staging merges green staging.
Round end: next round; `new` waits for captures.
Run until: every row final or owner-only; two re-mining passes add no row; stilra-wm RSS below 100 MiB or rest attributed outside repo; three staging CI runs in a row ≤10 minutes; CI speed converged; staging merged to main.
Owner-only items, running jobs count satisfied; resume on notification. Final report: gains with before/after numbers, rejected rows, owner actions, next checklist.
```
