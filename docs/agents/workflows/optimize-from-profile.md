# Optimize from profile

Method: [performance](../PERFORMANCE.md); convergence: [scheduling](../LEAD-scheduling.md).

## Start

The lead sends the owner these steps:

1. Run `stilra-profile start --perf`, do the workload, then `stilra-profile stop` (or **Super+Shift+F12** to start/stop).
2. Attach ZIPs from `~/.local/state/stilra/profiles/`.
3. Describe the workload once.
4. When the ZIPs arrive, the lead stores them in its scratchpad, fills [optimize-goal](optimize-goal.md) and replies with one fenced `/goal …` command to paste; it then optimizes until done without waiting for input.

Captures stay with the lead.

## Ledger

A sonnet agent ranks captures into one ledger.

- Row: one per measurable entry in every capture: each stack or function with self time, allocation site, GPU pass, latency stage, memory class and wakeup source. Columns: function, owning file, cost per resource, evidence source (`cloud` or `owner`).
- No top-N and no share cutoff: every entry gets a row.
- Score: latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, others ×1. With several captures, rank by lowest share (ordering only; nothing is dropped).
- External rows (kernel, driver, client) only get "call it less".
- Target: stilra-wm RSS below 100 MiB. While a capture shows wm RSS above it, wm RAM rows score ×4 instead of ×1.
- Status: open, in progress, switch `NAME`, accepted, rejected (with evidence), no action (with reason) or owner-only evidence. Every row ends with one final status.

Haiku verifies every row, batched; opus marks each design (work should not run; first) or local.

## Fix waves

The lead splits ranked files into disjoint packages budgeted by share. Larger packages run first; small packages run after them. None is dropped.

Sonnet workers run the cycle per row. Each fix sits behind `opt!`, passes targeted tests and `just opt-verify`, lands on `dev`. Workers use `just bench`; measurement follows [batch measurement](../PERFORMANCE.md#batch-measurement). The lag p95 veto guards latency. Rows that cannot land in-package go to opus once.

Rotate after ~5 fixes. A package closes after 3 fixes or its budget; haiku then reviews every remaining function on its stacks once; any finding reopens it.

## Owner checkpoint

Switches are accepted on local evidence plus `just opt-verify` and the lag p95 veto. GPU and VRAM never worsen to save CPU or RAM.

Haiku folds accepted switches, removes rejected ones. New owner captures rebuild the ledger.

## Stop

The goal's done-when list in [optimize-goal](optimize-goal.md). Security-sensitive fixes need review first.
