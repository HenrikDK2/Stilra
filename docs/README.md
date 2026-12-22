# Documentation

[Project overview](../README.md) · [Product vision](vision.md) · [Required documentation rules](development/documentation.md)

## Usage

| Task | Guide |
| --- | --- |
| Install and log in | [Installation](usage/install.md), [NixOS / Home Manager](usage/nix.md) |
| Use commands | [CLI](usage/cli.md) |
| Customize the desktop | [Configuration](usage/configuration.md), [shortcuts](usage/shortcuts.md) |
| Work with windows and apps | [Desktop](usage/desktop.md), [Files](usage/files.md), [panel](usage/panel.md), [utilities](usage/apps.md) |
| Search, capture or share | [Seek and capture](usage/capture.md) |
| Set up hardware and sessions | [Display](usage/display.md), [monitors](usage/monitors.md), [sessions](usage/session.md), [greeter](usage/greeter.md), [greeter handoff](usage/display-handoff.md) |
| Diagnose a problem | [Troubleshooting](usage/troubleshooting.md) |

## Development

| Task | Guide |
| --- | --- |
| Take a change from setup to the gate | [Work on a change](development/working.md) |
| Find a tool for a task | [Tool index](development/tool-index.md) |
| Prepare the development environment | [Get started](development/README.md), [developer launchers](development/launchers.md), [developer tools](development/devtools.md), [CPU cap](development/cpu-cap.md) |
| Find components and APIs | [Architecture](development/architecture.md) |
| Implement code and interactions | [Coding style](development/coding-style.md), [Design](development/design.md) |
| Choose and run checks | [Checks](development/checks.md), [agent tools](development/agent-tools.md), [quality gates](development/quality-gates.md) |
| Test journeys and hardware | [Testing](development/testing.md) |
| Check compositor output | [WM pixels](development/wm-pixels.md) |
| Package components | [Nix source and build contracts](development/nix-packaging.md) |
| Optimize resource use | [Methodology](development/performance.md), [measuring](development/measuring.md), [stress loop](development/stress-loop.md), [profiling](development/profiling.md), [CI costs](development/ci-performance.md), [CI cache](development/ci-cache.md) |
| Load scoped context and find source | [Context commands](development/context.md) |
| Maintain documentation | [Documentation rules](development/documentation.md) |
| Record internal changes | [Development log](development/development-log.md) |

## AI agents

[Agent setup, project overlays and optional audit workflow](agents/README.md)

## Contracts

[Behavior contracts](contracts/README.md)

## Reference

Exact data for implementation work: [source map](reference/source-map.md),
[trace format](reference/trace.md) and [profiler rules](reference/profiler-rules.md).
