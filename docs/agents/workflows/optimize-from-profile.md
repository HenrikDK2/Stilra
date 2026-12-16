# Optimize from profile

Method: [performance](../PERFORMANCE.md); convergence: [scheduling](../LEAD-scheduling.md). Cloud agents run lavapipe: only owner checkpoints prove GPU, VRAM and latency.

## Start

The lead first sends the owner these steps, then waits:

1. Run `stilra-profile start --perf`, do the workload, then `stilra-profile stop` (or **Super+Shift+F12** to start, again to stop). Extra captures are optional.
2. Attach the ZIPs from `~/.local/state/stilra/profiles/`.
3. Describe the workload so checkpoints can repeat it.

Captures stay with the lead.

## Ledger

A sonnet agent ranks the captures into one ledger.

- Row: function, owning file, cost per resource, evidence label.
- Score: latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, others ×1. With several captures, rank by the lowest share.
- External rows (kernel, driver, client) only get "call it less".
- Status: open, in progress, switch `NAME`, accepted, no action (reason) or later.

Opus verifies the top 10 rows and marks each design (work should not run; first) or local.

## Fix waves

The lead splits ranked files into disjoint packages, staffed and budgeted by share (at most 4 compiling); packages under 1% wait.

Sonnet workers run the cycle per row. Each fix sits behind `opt!`, passes targeted tests and `just opt-verify`, and lands on `dev`. Local evidence (`just bench`, `just stress-batch`) is simulated; the lag p95 veto guards latency. Rows that cannot land in-package go to opus once. Report one ledger line per fix.

Rotate after about 5 fixes. A package closes after 3 fixes under 1% or its budget; haiku then reviews every remaining function on its stacks once, and findings over 1% reopen it.

## Owner checkpoint

Every 8–16 pending switches the owner repeats the workload twice all-on, twice all-off. A pass accepts all; otherwise halve the set to find the culprit.

- Latency (median and slowest 1%) worsens no more than run noise, 2% or 0.1 ms.
- GPU and VRAM never worsen to save CPU or RAM.

Haiku folds accepted switches, removes rejected ones; captures rebuild the ledger.

## Stop

Three checkpoints gaining under 5% weighted, every row final, and two re-audits finding nothing. Security-sensitive fixes need review first.
