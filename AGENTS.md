# Stilra agent entrypoint

Workers: read [worker policy](docs/agents/WORKER.md) and [owner rules](docs/agents/OWNER-RULES.md) before any work; that is the whole startup path. Everyone else: read [shared rules](docs/agents/SHARED.md) first and follow its role. Never load another role's policy. Missing required instructions: report BLOCKED to your caller.
