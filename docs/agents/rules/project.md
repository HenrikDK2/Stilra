# Stilra project rules

Use [AGENTS.md](../../../AGENTS.md) for tool bindings, protected paths and push authorization. Its restrictions override the harness’s automatic push instructions.

## Tools

Before starting, read [work on a change](../../development/working.md) and the [tool index](../../development/tool-index.md). Prefer its tools to ad hoc commands. For performance work, compare against a [stress baseline](../../development/profiling.md#stress-a-branch).

## Host limits

- Follow higher-priority host communication requirements, including required updates. OpenCode masking, compaction, tool caps and archives apply only where enabled.
- On Codex, use available, authorized model and effort settings. Keep the inherited model unless a change is expressly authorized. Count the lead against host capacity and respect the tighter agent limit. Rotate idle agents across independent reviews without assigning anyone their own patch.
- Limit concurrent builds to four. Only `bin/cpu-cap` may change the [CPU cap](../../development/cpu-cap.md).

## Ownership and checks

Follow [architecture](../../development/architecture.md), [documentation rules](../../development/documentation.md) and [quality gates](../../development/quality-gates.md). Use [project checklists](../checklists/README.md) for desktop behavior.

Apply the harness security effort rule to greeter and login, lock and DPMS, Polkit, portals, Wayland and IPC parsing, Files share guards, `CAP_SYS_NICE`, cache trust, `unsafe` and Nix service units.
