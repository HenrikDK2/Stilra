# Diagnostics

## Troubleshooting

| Problem | First check |
| --- | --- |
| Desktop will not start | Read `stilra-session.log` and `wm.log`. |
| Settings do not apply | Run `wm --check-config`. |
| An app will not open | Check that its configured command is installed. |
| Graphics fail | Check the Vulkan driver; see [backend options](behavior-backends.md). |

## Logs

Session logs are in `~/.local/state/stilra/logs`, or `$XDG_STATE_HOME/stilra/logs` when set. Set `STILRA_LOG=debug` before starting a session for more detail. Old logs are rotated automatically.

## Issue report

Run this command, or press **Mod+Shift+F11**:

```sh
stilra report
```

It saves a diagnostic ZIP in your home directory and prints or notifies you of its location. Reports include selected logs, configuration and system facts. Review the ZIP before sharing it.

When [reporting an issue](https://github.com/HenrikDK2/Stilra/issues), include what happened, how to reproduce it, your hardware and the commit you tested. For performance problems, see the [profiling guide](../architecture/profiler.md).
