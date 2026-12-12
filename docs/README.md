# Stilra documentation

Human index; optional for agents ([AGENTS.md](../AGENTS.md), task router).

| Area | Start here | Contents |
| --- | --- | --- |
| Behavior | [Desktop specification](behavior/behavior.md) | Config, input, windows, rendering, session, apps, diagnostics |
| Architecture | [Architecture](architecture/architecture.md) | Layout, ownership, coding, design, client API |
| Workflow | [Task routing](workflow/task-routing.md), [active handoff](workflow/handoff.md) | Roles, active work, acceptance, doc upkeep |
| Testing | [Desktop journeys](testing/journey.md) | Cases, VM/hardware checks |
| Performance | [Performance](performance/performance.md) | Profiling, trace, resource evidence |
| Nix | [Nix configuration](nix/nix.md) | Setup, Home Manager, NixOS |

Machine routing: [context-index.json](context-index.json).

From checkout: `nix develop -c just check` (lint, tests, release build); `nix develop -c just flow NAME` (named headless flow).
