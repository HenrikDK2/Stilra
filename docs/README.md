# Documentation

Find the guide for a task. See also the [project overview](../README.md), [product vision](vision.md) and [documentation rules](development/documentation.md).

## Usage

- Install and log in: [installation](usage/install.md), [NixOS / Home Manager](usage/nix.md)
- Use commands: [CLI](usage/cli.md)
- Customize the desktop: [configuration](usage/configuration.md), [shortcuts](usage/shortcuts.md)
- Work with windows and apps: [desktop](usage/desktop.md), [Files](usage/files.md), [panel](usage/panel.md) and [app volume](usage/panel-sound.md), [utilities](usage/apps.md)
- Search, capture or share the screen: [Seek and capture](usage/capture.md)
- Set up hardware and sessions: [display](usage/display.md), [monitors](usage/monitors.md), [sessions](usage/session.md), [greeter](usage/greeter.md), [greeter handoff](usage/display-handoff.md)
- Diagnose a problem: [troubleshooting](usage/troubleshooting.md)

## Development

- Review findings and proposed checks in the [audit roadmap](roadmap.md).
- Take a change from setup to the gate: [work on a change](development/working.md)
- Find a tool for a task: [tool index](development/tool-index.md)
- Prepare the environment: [get started](development/README.md), [developer launchers](development/launchers.md), [developer tools](development/devtools.md), [CPU cap](development/cpu-cap.md)
- Find components and APIs: [architecture](development/architecture.md)
- Find source and load scoped context: [context commands](development/context.md)
- Implement code and interactions: [coding style](development/coding-style.md), [design](development/design.md)
- Choose and run checks: [checks](development/checks.md), [agent tools](development/agent-tools.md), [branch ledger](development/branch-ledger.md), [quality gates](development/quality-gates.md), [what CI runs](development/ci.md)
- Test journeys and hardware: [testing](development/testing.md), [quick tests](development/quick-tests.md), [code clarity](development/clarity.md)
- Check compositor output: [WM pixels](development/wm-pixels.md)
- Package components: [Nix source and build contracts](development/nix-packaging.md)
- Measure [edit-to-answer time](development/iteration.md) and [crate boundaries](development/thin-crates.md).
- Choose [foundation](development/foundation-crates.md), [widget](development/widget-crates.md) or [compositor](development/wm-crates.md) imports.
- Optimize resource use: [methodology](development/performance.md), [measuring](development/measuring.md), [stress loop](development/stress-loop.md), [profiling](development/profiling.md), [CI costs](development/ci-performance.md), [CI cache](development/ci-cache.md)
- Maintain documentation: [documentation rules](development/documentation.md)
- Record internal changes: [development log](development/development-log.md)

## AI agents

[Agent setup, project overlays and optional audit workflows](agents/README.md)

## Contracts

[Behavior contracts](contracts/README.md)

## Reference

Exact data for implementation work: [source map](reference/source-map.md), [trace format](reference/trace.md) and [profiler rules](reference/profiler-rules.md).
