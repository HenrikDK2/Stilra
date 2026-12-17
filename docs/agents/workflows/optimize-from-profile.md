# Optimize from profile

Method: [performance](../PERFORMANCE.md); convergence: [scheduling](../LEAD-scheduling.md).

## Start

The lead sends the owner these steps:

1. Run `stilra-profile start --perf`, do the workload, then `stilra-profile stop` (or **Super+Shift+F12** to start/stop).
2. Attach ZIPs from `~/.local/state/stilra/profiles/`.
3. Describe the workload once.
4. When ZIPs arrive, the lead stores them privately, fills [optimize-goal](optimize-goal.md) and replies with a fenced `/goal …` command to paste; then optimizes unattended.

Captures stay with the lead.

## Ledger

A sonnet agent ranks captures into one ledger.

- Row: one per measurable entry in every capture: each stack or function with self time, allocation site, GPU pass, latency stage, memory class and wakeup source. Columns: function, owning file, cost per resource, evidence source (`cloud` or `owner`).
- No top-N and no share cutoff: every entry gets a row.
- Score: every area's weight in [weights](../PERFORMANCE.md#weights). With several captures, rank by lowest share (ordering only; none dropped).
- External rows (kernel, driver, client) only get "call it less".
- Target: stilra-wm RSS below 100 MiB; the wm RAM weight applies while it is above.
- Status: open, in progress, switch `NAME`, accepted, rejected (with evidence), no action (with reason) or owner-only evidence; every row ends with one.

Haiku verifies rows in batches; opus marks each design-first or local.

## Fix waves

The lead splits ranked files into disjoint share-budgeted packages, larger first; none is dropped.

Sonnet workers run the cycle per row. Each fix sits behind `opt!`, passes targeted tests and `just opt-verify`, lands on `dev`. Workers use `just bench`; measurement follows [batch measurement](../PERFORMANCE.md#batch-measurement). The lag p95 veto guards latency. Rows that cannot land in-package go to opus once.

Rotate after ~5 fixes. A package closes after 3 fixes or its budget; haiku then reviews each remaining function on its stacks once; any finding reopens it.

## Research

Runs beside the first fix wave, never blocking it. One read-only sonnet agent with web access; it edits nothing.

- Quick pass: one per cluster, grouped by component (wm module, Mesa/radv, kernel DRM, client).
- Deep research per row when the cost is mostly external (kernel, driver, client), a fix was rejected or stalled twice, or no local idea exists.
- Queries name the stack, cost and versions.
- Check [techniques](../../../tools/perf/techniques.toml) first and reuse known entries.
- Each finding records technique, source URL, date, versions, predicted effect, risk and test (switch name and workload). It enters the ledger as a hypothesis and becomes an `opt!` switch measured by stress-batch.
- A match to a known upstream bug goes on the owner list as "report or track upstream".
- Store each new finding in techniques.toml with status accepted, rejected or untested. Track researched vs local acceptance rates.

## Owner checkpoint

Switches are accepted on local evidence plus `just opt-verify` and the lag p95 veto. GPU and VRAM never worsen to save CPU or RAM.

Haiku folds accepted switches, removes rejected ones. New owner captures rebuild the ledger.

## Stop

The goal's done-when list in [optimize-goal](optimize-goal.md). Security-sensitive fixes need review first.
