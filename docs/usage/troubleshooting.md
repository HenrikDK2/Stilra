# Troubleshooting

Diagnose and report.

## First checks

| Problem | Check |
| --- | --- |
| Desktop will not start | Read `stilra-session.log` and `wm.log`. |
| Settings do not apply | [Validate configuration](configuration.md#validation-and-reload). |
| App will not open | Confirm its configured command is installed. |
| Graphics fail | Check Vulkan and [renderer options](cli.md#renderer-selection-and-recovery). |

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

For missing Windows servers, check Network discovery and File and printer sharing
on the trusted network. ZeroTier membership alone cannot advertise shares.
Multicast and replies must pass both firewalls. Try **Enter address** with
`smb://192.0.2.1/Projects`, substituting the server’s virtual IP and share.

## Disk images

Files reports the first mismatched byte after writing a disk image. If the drive service disconnects, reopen the dialog before retrying or ejecting.

## Issue report

Run `stilra report` or press **Mod+Shift+F11** to save a ZIP in your home directory.
The command works after logout. Crash reports exclude later sessions.

Reports count consecutive identical events per process before redaction.
Paired `protocol` and `shm` warnings in `wm.log` can describe one disconnect.
Reports retain known shared-memory errors. `*REDACTED*` marks private fields and unknown messages.

Review logs, configuration and system facts before
[filing an issue](https://github.com/HenrikDK2/Stilra/issues). Include symptoms,
steps, hardware and tested commit. See [profiling](../development/profiling.md)
for performance issues.

## Known limitations

Stilra is early software; check [display limitations](display.md) for hardware
problems. Headless and software-rendering tests cannot establish physical
display latency or hardware GPU behavior. Recheck problems on the current revision;
earlier captures do not establish current behavior.
