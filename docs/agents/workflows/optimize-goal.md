# Optimize goal

Template. Fill {CAPTURES} (private scratchpad path, never committed or shared), {LEDGER}, {WORKLOAD}, {DATE}; reply with it as one fenced `/goal` command.

```
/goal Optimize Stilra from the {WORKLOAD} captures of {DATE} until nothing is left.
Follow docs/agents/. Captures: {CAPTURES}. Ledger: {LEDGER}. Never ask the owner to repeat a workload or for input; owner-only items go to the final report.

Each pass:
1. Read the ledger; integrate finished work; act on BLOCKED reports.
2. Haiku runs `just health` on fresh dev; fix failures before fanning out.
3. Re-rank open rows by all areas' weights in docs/agents/PERFORMANCE.md (Weights); with several captures rank by lowest share. Tag evidence cloud or owner.
4. Fix waves: up to 4 compiling workers on the top rows, behind opt! with an owner=lead tag. A read-only research agent runs beside wave one, never blocking it, and one CI-speed agent runs beside the waves (see optimize-from-profile.md).
5. Per workload group, one haiku session measures all new switches. Only a confirmed regression rejects a switch; others stay on and are remeasured.
6. Re-mine the captures for hotspots the fixes exposed; every new entry becomes a row, no share cutoff.
7. If dev has new work and health passes, advance staging, fix CI failures on dev, then let promote-staging merge green staging to main.

Run pass after pass until every condition holds:
- Every row has a final status: accepted, rejected with evidence, no action with reason, or owner-only evidence (GPU, VRAM, latency).
- Two consecutive re-mining passes add no new row.
- stilra-wm RSS is below 100 MiB, or every remaining MiB is attributed outside the repo.
- Three staging CI runs in a row finish in 10 minutes or less, with no coverage lost without owner approval.
- Staging is merged to main by promote-staging.
Owner-only items and running background jobs count as satisfied while waiting. Waiting is not done: end the turn with no text and resume on the job's notification. Then send the final report: gains per row, rejected rows, owner-side actions, next capture checklist.
```

New captures restart with a fresh /goal.
