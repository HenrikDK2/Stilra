# Stilra documentation

Start here for human navigation. Agents should continue to follow [AGENTS.md](../AGENTS.md) and use the existing task router; this page is optional, not mandatory context.

| Area | Start here | Contents |
| --- | --- | --- |
| Behavior | [Desktop specification](behavior/behavior.md) | Configuration, input, windowing, rendering, session, apps and diagnostics |
| Architecture | [Architecture](architecture/architecture.md) | Layout, ownership, coding guidance, design language and client API |
| Workflow | [Task routing](workflow/task-routing.md) | Lead/worker roles, assignment, acceptance and documentation maintenance |
| Testing | [Desktop journeys](testing/journey.md) | Case notes, coverage maps, VM and hardware acceptance |
| Performance | [Performance](performance/performance.md) | Profiling, trace contracts and resource evidence |
| Nix | [Nix configuration](nix/nix.md) | Setup, Home Manager and NixOS |
| Research | [Performance rationale](research/performance-rationale.md) | Supporting research, lookup only |

Machine-readable routing: [context-index.json](context-index.json). Contract IDs and headings are unchanged.

From a checkout: `nix develop -c just check` runs lint, tests and a release build; `nix develop -c just flow NAME` runs a named headless flow.
