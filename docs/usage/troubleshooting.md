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

## Network folders and sign-in

Files logs mount phases, sign-in prompts, listing counts, cancellation and failures
in `files.log`. For detail, launch
`env STILRA_LOG=network=debug files` from your desktop session and reproduce once.
Include that log and the visible error in reports.
Network diagnostics omit passwords, usernames, addresses and server response text.

Failures appear in the Network dialog and a desktop notification when
the session bus is available. The dialog keeps the reason and retry action if
notifications fail. A quoted or missing session-bus address is
reported separately; correct the session environment and sign in again.

For backend failures, also inspect
`journalctl --user -b -u gvfs-daemon.service`.
SMB server sign-in uses the Network dialog. Local administrator approval uses
[Polkit](session.md#polkit-agent); its registration and restart diagnostics are
in `stilra-polkit.log` and the session logs.

Discovery needs server advertisements on the selected network. Files keeps
looking briefly for late advertisements; use Refresh to start again. A reachable
SMB address can still be absent from discovery. See [network folders](files.md).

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
