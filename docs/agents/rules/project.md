# Stilra project rules

Use [AGENTS.md](../../../AGENTS.md) for tool bindings, protected paths and push authorization.

## Tools

Before starting, read [work on a change](../../development/working.md) and the [tool index](../../development/tool-index.md). Prefer its tools to ad hoc commands. For performance work, compare against a [stress baseline](../../development/profiling.md#stress-a-branch).

## Host limits

- Follow higher-priority host communication requirements, including required updates.
- On Codex, use available, authorized model and effort settings. Keep the inherited model unless a change is expressly authorized. Count the lead against host capacity and respect the tighter agent limit. Rotate idle agents across independent reviews without assigning anyone their own patch.
- Limit concurrent builds to four. Only `just cpu-cap` may change the [CPU cap](../../development/cpu-cap.md).

## Ownership and checks

Follow [architecture](../../development/architecture.md), [documentation rules](../../development/documentation.md) and [quality gates](../../development/quality-gates.md). Use [project checklists](../checklists/README.md) for desktop behavior.

Use high reasoning effort for [security-sensitive areas](../../development/hardening.md#security-sensitive-areas) when authorized. Flag unavailable review capacity to the lead.
