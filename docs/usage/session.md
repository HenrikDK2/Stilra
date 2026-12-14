# Sessions

## Session environment

Follow [installation](install.md) to start the desktop. The session starts the
compositor and enabled components, then stops them on logout.
Use **Mod+Shift+E** to log out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor uses normal scheduling (`SCHED_OTHER`) and requests nice `-5`
through RTKit or the kernel when permitted. If neither grants the boost, it
continues at its existing priority. Set `STILRA_REALTIME=1` in the session
launch environment to opt into minimum-priority `SCHED_RR`. Realtime can
trigger a kernel CPU-time-limit kill; leave it disabled unless testing latency.
SIGXCPU demotion failures are reported if the event loop survives.

## State across restarts

Settings, dock pins, input preferences and display configuration persist.
Open windows, active workspace and temporary UI state do not restore as a saved session.

## Idle and power

Configure idle actions in [the shared config](configuration.md):

```conf
idle {
    dim = 4m
    lock = 5m
    screen-off = 10m
    suspend = off
}
```

Visible Wayland surfaces can inhibit idle actions. An inhibitor created after an
idle action waits for the next wake and cannot wake the session itself. Input-only
idle notifications continue to track user input while inhibition is active.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

## Session lock

**Mod+L** locks. Unlocking requires the `stilra-lock` PAM service. NixOS configures
it; standalone and Home Manager installations must configure
`/etc/pam.d/stilra-lock` and verify it with `pamtester` before locking.

Nix packages provide the recovery lock binary. Standalone installs need a trusted
binary at `/usr/libexec/stilra/lock`, or the absolute build-time
`STILRA_LOCK_RECOVERY` path. A failed lock process keeps the desktop hidden.

## Greeter

The optional greetd greeter selects users and sessions. Enable it through
[NixOS](nix.md#nixos).
Failed sign-in keeps its error message and permits retry in the same greeter.
Failed cancellation requires a fresh connection. Journeys verify that retry.

## Polkit agent

`stilra-polkit` handles administrator prompts. Standalone installs require host
Polkit and its authentication helper; Task Manager also needs the host `pkexec`
wrapper. NixOS supplies this integration.

## NetworkManager secret agent

Network credentials can be saved through Secret Service. Password login should
unlock the keyring through PAM. Without protected storage, credentials can be used
for the current connection without saving.

Stored usernames accompany saved credentials. Automatic identity restoration
finishes before its form appears. Identical pending requests share one prompt;
requests with different identities or credential policies remain separate.
