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

- Row: function, owning file, cost per resource, evidence source (`cloud` or `owner`).
- Score: latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, others ×1. With several captures, rank by lowest share.
- External rows (kernel, driver, client) only get "call it less".
- Target: stilra-wm RSS below 100 MiB. While a capture shows wm RSS above it, wm RAM rows score ×4 instead of ×1.
- Status: open, in progress, switch `NAME`, accepted, no action (reason) or later.

Haiku verifies the top 10 rows; opus marks each design (work should not run; first) or local.

## Fix waves

The lead splits ranked files into disjoint packages budgeted by share; under-1% packages wait.

Sonnet workers run the cycle per row. Each fix sits behind `opt!`, passes targeted tests and `just opt-verify`, lands on `dev`. Workers use `just bench`; measurement follows [batch measurement](../PERFORMANCE.md#batch-measurement). The lag p95 veto guards latency. Rows that cannot land in-package go to opus once.

Rotate after ~5 fixes. A package closes after 3 fixes under 1% or its budget; haiku then reviews every remaining function on its stacks once; findings over 1% reopen it.

## Owner checkpoint

Switches are accepted on local evidence plus `just opt-verify` and the lag p95 veto. GPU and VRAM never worsen to save CPU or RAM.

Haiku folds accepted switches, removes rejected ones. New owner captures rebuild the ledger.

## Stop

The goal's done-when list in [optimize-goal](optimize-goal.md). Security-sensitive fixes need review first.
