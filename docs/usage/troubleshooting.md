# Troubleshooting

## First checks

| Problem | Check |
| --- | --- |
| Desktop will not start | Read `stilra-session.log` and `wm.log`. |
| Settings do not apply | [Validate configuration](configuration.md#validation-and-reload). |
| App will not open | Confirm its configured command is installed. |
| Graphics fail | Check Vulkan and [renderer options](display.md#renderer-selection-and-recovery). |

## Logs

Logs live in `~/.local/state/stilra/logs`, or `$XDG_STATE_HOME/stilra/logs` when set.
Set `STILRA_LOG=debug` before starting a session for more detail. Old logs rotate
automatically.

## Issue report

Run `stilra report` or press **Mod+Shift+F11**. It saves a diagnostic ZIP in your
home directory and reports its location. The command also works from saved logs
after the desktop stops.

Reports contain selected logs, configuration and system facts. Review the ZIP
before [filing an issue](https://github.com/HenrikDK2/Stilra/issues). Include what
happened, reproduction steps, hardware and the current commit you tested.
For performance problems, see [profiling](../development/profiling.md).

## Known limitations

Stilra is early software; check [display limitations](display.md) when diagnosing
hardware problems. Headless and software-rendering tests cannot establish physical
display latency or hardware GPU behavior. Recheck problems on the current revision;
earlier captures do not establish current behavior.
