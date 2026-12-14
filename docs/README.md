# Stilra: project tour

Six scenes connect the desktop to its implementation.

| Scene | What happens | Reference |
| --- | --- | --- |
| **1. Desktop** | Apps share tiling workspaces, a panel and common controls. | [Behavior](behavior/behavior.md) |
| **2. Design** | Frosted surfaces, shared spacing and consistent interaction states give the desktop its visual language. | [Design language](architecture/design-language.md), [widget API](architecture/app-api.md) |
| **3. Session** | Login loads the environment, settings and companions. Lock protects the session; logout or shutdown ends it. | [Session](behavior/behavior-session.md), [configuration](behavior/behavior-config.md) |
| **4. Frame** | Input and client commits update compositor state; Vulkan renders for KMS or a headless target. | [Runtime](architecture/architecture.md#wm-notes), [rendering](behavior/behavior-rendering.md) |
| **5. Components** | Desktop components own policy; layered libraries share mechanisms. | [Architecture and source map](architecture/architecture.md) |
| **6. Diagnostics** | Logs, traces and profiler reports expose runtime events and resource costs. | [Diagnostics](behavior/behavior-diagnostics.md), [profiler](architecture/profiler.md), [trace format](architecture/trace-contract.md) |

[Install with Nix](nix/nix.md) · [Development](development/dev-shell.md) · [Build and checks](development/checks.md) · [Journeys](testing/journey.md) · [Hardware coverage](testing/hardware-test.md) · [Known limitations](architecture/limitations.md)

[Coding style](development/coding-style.md) · [Agent workflow and scoped context](development/agent-workflow.md) · [Development log](development/development-log.md)
