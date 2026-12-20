# Sessions

## Session environment

Start components through [installation](install.md); logout stops them.
Use **Mod+Shift+E** to log out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor uses `SCHED_OTHER` and requests nice `-5` through RTKit
or the kernel, never holding the [wrapper's `CAP_SYS_NICE`](cli.md#renderer-selection-and-recovery).
`STILRA_REALTIME=1` enables minimum-priority `SCHED_RR`, risking a
CPU-time-limit kill (latency tests only). SIGXCPU demotion failures are reported if the loop survives.

## State across restarts

Wallpaper publishers save each output’s latest slide under a shared directory lock.

Settings, dock pins, input preferences and display configuration persist.
Windows, workspace selection and temporary UI state reset.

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

Screen-off blanks, then powers displays down; input wakes them, lock first
when locked. Captured displays stay on, black. Monitors dropping off in standby
keep their place.

Visible surfaces can inhibit idle actions; an inhibitor created after one waits
for the next wake. Input-only notifications track input during inhibition.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

Volume and brightness keys received as an indicator fades are processed before the indicator closes.

## Session lock

**Mod+L** locks. Press Enter or keypad Enter to submit your password. The clock refreshes its time zone each minute. Content rises in over an opaque cover and fades out on unlock, as in the [login screen](greeter.md#motion).
NixOS configures the required `stilra-lock` PAM service. Standalone and Home Manager installs must configure
`/etc/pam.d/stilra-lock` and verify it with `pamtester` before locking.

Nix provides the recovery lock binary. Standalone installs need a trusted
binary at `/usr/libexec/stilra/lock` or the absolute build-time
`STILRA_LOCK_RECOVERY` path. A failed lock process keeps the desktop hidden.

## Greeter

The NixOS greetd [login screen](greeter.md) selects the user and session.

## Polkit agent

`stilra-polkit` activates the installed authority. **Details** reveals the request.
Standalone installs need Polkit, its helper and `pkexec` (Task Manager); NixOS supplies them.

Agents restart once after unexpected failure; clean exits stay stopped. Logs
record role, status and retry. Polkit restarts re-register. Exported reports keep only timing, level, component, category, reason code and static message.

## NetworkManager secret agent

Network credentials can use Secret Service storage; password login should unlock
the keyring through PAM. Without protected storage, credentials last only
for the current connection.

Saved credentials keep their usernames; identities restore before
prompting. Identical pending requests share one prompt; others stay separate.
