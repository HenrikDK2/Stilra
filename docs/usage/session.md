# Sessions

## Session environment

Follow [installation](install.md) to start the compositor and enabled components.
Logout stops them.
Use **Mod+Shift+E** to log out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor normally uses `SCHED_OTHER` and requests nice `-5` through RTKit
or the kernel, keeping its priority if unsuccessful.
Set `STILRA_REALTIME=1` in the session launch environment to opt into
minimum-priority `SCHED_RR`. Realtime risks a kernel CPU-time-limit kill;
leave it disabled unless testing latency.
SIGXCPU demotion failures are reported if the event loop survives.

## State across restarts

Settings, dock pins, input preferences and display configuration persist.
Open windows, active workspace and temporary UI state do not restore.

## Idle and power

Configure idle actions in [shared config](configuration.md):

```conf
idle {
    dim = 4m
    lock = 5m
    screen-off = 10m
    suspend = off
}
```

Visible Wayland surfaces can inhibit idle actions. An inhibitor created after an
idle action waits for the next wake; it cannot wake the session. Input-only
idle notifications track user input during inhibition.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

## Session lock

**Mod+L** locks. Unlocking requires the `stilra-lock` PAM service, configured by
NixOS. Standalone and Home Manager installs must configure
`/etc/pam.d/stilra-lock` and verify it with `pamtester` before locking.

Nix packages provide the recovery lock binary. Standalone installs need a trusted
binary at `/usr/libexec/stilra/lock` or the absolute build-time
`STILRA_LOCK_RECOVERY` path. A failed lock process keeps the desktop hidden.

## Greeter

Enable the optional greetd greeter through [NixOS](nix.md#nixos) to select users
and sessions.
Failed sign-in retains its error and allows retry in the same greeter.
Failed cancellation requires a fresh connection. Journeys verify that retry.

## Polkit agent

`stilra-polkit` handles administrator prompts. Standalone installs require host
Polkit and its authentication helper; Task Manager also requires host `pkexec`.
NixOS supplies this integration.

## NetworkManager secret agent

Network credentials can use Secret Service storage; password login should unlock
the keyring through PAM. Without protected storage, credentials work for the
current connection without saving.

Stored usernames accompany saved credentials. Automatic identity restoration
completes before the form appears. Identical pending requests share one prompt;
different identities or credential policies remain separate.
