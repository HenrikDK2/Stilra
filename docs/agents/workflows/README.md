# Workflows

The owner starts one by name: "run workflow NAME". The lead opens `NAME.md` and follows it with the [lead policy](../LEAD.md).

- `optimize`: optimize from owner profile captures or the synthetic stress test, over chosen rounds, until done; the /goal is filled per run. [Details](optimize.md)
- `harden`: fix security and bug rows from agent audit, owner reports, fuzz/sanitizer runs and CI, until done; the /goal is filled per run. [Details](harden.md)
- `iteration-speed`: cut iteration time of tools, compile, tests, CI and agent turns, in measured rounds; ledger local. [Details](iteration-speed.md)

All start with the [audit phase](audit.md): opus research agents per area, before any fix worker.
