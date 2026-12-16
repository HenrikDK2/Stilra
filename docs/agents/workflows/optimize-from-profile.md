# Optimize from profile

Input: one or more owner captures of any workload; they stay local, agents get ledger rows. Method: [performance](../PERFORMANCE.md); convergence: [scheduling](../LEAD-scheduling.md). Cloud agents run lavapipe: only owner checkpoints prove GPU, VRAM and latency.

## Ledger

A sonnet agent ranks the captures into one ledger; the lead reads its summary.

- Row: function, owning file, cost per resource, evidence label.
- Score: latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, others ×1. With several captures, rank by the lowest share.
- External rows (kernel, driver, client) only get "call it less".
- Status: open, in progress, switch `NAME`, accepted, no action (reason) or later.

Opus checks the top 10 rows against the code, marking design (work should not run, first) or local.

## Fix waves

The lead cuts ranked files into disjoint packages; shared helpers get one owner. Workers and token budgets follow share, at most 4 compiling; packages under 1% wait.

Sonnet workers run the cycle per row. Each fix sits behind `opt!`, passes targeted tests and `just opt-verify`, and lands on `dev`. Local evidence (`just bench`, `just stress-batch`) is simulated; the lag p95 veto guards latency. Rows that cannot land in-package go to opus once. Patterns go to all workers and check-perf. Report one ledger line: row, switch, gains, commit.

Rotate after about 5 fixes with a 5-line handoff. A package closes after 3 fixes under 1% or its budget; haiku then reviews every remaining function on its stacks once, and findings over 1% reopen it.

## Owner checkpoint

Every 8–16 pending switches the owner repeats the workload twice all-on, twice all-off. A pass accepts all; otherwise halve the set until the culprit is found.

- Latency, median and slowest 1% (input-to-present and frame pacing), worsens no more than run noise, 2% or 0.1 ms.
- GPU and VRAM never worsen to save CPU or RAM.

Haiku folds accepted switches, removes rejected ones; captures rebuild the ledger.

## Stop

Three checkpoints gaining under 5% weighted, every row final, and two re-audits finding nothing. Security-sensitive fixes get a review before landing.
