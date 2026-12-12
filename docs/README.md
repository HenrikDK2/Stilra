# Stilra documentation

Human index. Agents: [AGENTS.md](../AGENTS.md) and task router; optional page.

| Area | Start here | Contents |
| --- | --- | --- |
| Behavior | [Desktop specification](behavior/behavior.md) | Configuration, input, windowing, rendering, session, apps and diagnostics |
| Architecture | [Architecture](architecture/architecture.md) | Layout, ownership, coding guidance, design language and client API |
| Workflow | [Task routing](workflow/task-routing.md), [active handoff](workflow/handoff.md) | Roles, current work, acceptance and documentation maintenance |
| Testing | [Desktop journeys](testing/journey.md) | Case notes, VM and hardware acceptance |
| Performance | [Performance](performance/performance.md) | Profiling, trace contracts and resource evidence |
| Nix | [Nix configuration](nix/nix.md) | Setup, Home Manager and NixOS |

Machine routing: [context-index.json](context-index.json).

From a checkout: `nix develop -c just check` runs lint, tests and a release build; `nix develop -c just flow NAME` runs a named headless flow.
