# Stilra documentation

Project behavior, architecture, development and testing references.

| Area | Start here | Contents |
| --- | --- | --- |
| Behavior | [Desktop specification](behavior/behavior.md) | Config, input, windows, rendering, session, apps, diagnostics |
| Architecture | [Architecture](architecture/architecture.md) | Layout, ownership, coding, design, client API |
| Development | [Dev shell](workflow/dev-shell.md), [verification](workflow/verification.md), [project findings](workflow/handoff.md) | Build tools, checks, profiles and unresolved findings |
| Testing | [Desktop journeys](testing/journey.md) | Cases, VM/hardware checks |
| Performance | [Performance](performance/performance.md) | Profiling, trace, resource evidence |
| Nix | [Nix configuration](nix/nix.md) | Setup, Home Manager, NixOS |

From checkout: `nix develop -c just check` (lint, tests, release build); `nix develop -c just flow NAME` (named headless flow).
