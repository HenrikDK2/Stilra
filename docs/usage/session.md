# Sessions

## Session environment

Start components through [installation](install.md); logout stops them.
Use **Mod+Shift+E** to log out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor requests nice `-5` via RTKit or the kernel without retaining the [wrapper’s `CAP_SYS_NICE`](cli.md#renderer-selection-and-recovery). Default policy is `SCHED_OTHER`. For latency tests only, `STILRA_REALTIME=1` requests minimum-priority `SCHED_RR`, risking CPU-time-limit termination. Surviving loops report SIGXCPU demotion failures.

## State across restarts

Wallpaper publishers save each output’s latest slide under a shared directory lock.

Settings, dock pins, input preferences and display configuration persist.
Windows, workspace selection and temporary UI state reset.

## Idle and power

The panel tracks pending logind brightness changes until the last reply, including rejected writes, then rereads the hardware level.

Configure in [shared config](configuration.md):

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
keep their place. Hidden programs keep drawing once a second.

Visible surfaces can inhibit idle actions; an inhibitor created after one waits
for the next wake. Input-only notifications track input during inhibition.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

Fading indicators process new volume and brightness keys before closing.

## Session lock

**Mod+L** locks. Enter or keypad Enter submits your password. The clock refreshes its zone every minute. Content rises over an opaque cover and fades on unlock, matching [login](greeter.md#motion).

NixOS configures `stilra-lock` PAM. Standalone and Home Manager users must configure `/etc/pam.d/stilra-lock` and verify with `pamtester` before locking.

Nix supplies lock recovery. Standalone installs need a trusted `/usr/libexec/stilra/lock` or absolute build-time `STILRA_LOCK_RECOVERY` binary. Lock failures keep the desktop hidden.

## Greeter

The NixOS greetd [login screen](greeter.md) selects the user and session.

## Polkit agent

`stilra-polkit` activates the installed authority. **Details** reveals the request.
Standalone installs need Polkit, its helper and `pkexec` (Task Manager); NixOS supplies them.

Agents restart once after unexpected failure; clean exits stay stopped. Logs
record role, status and retry. Polkit restarts re-register. Exported reports keep only timing, level, component, category, reason code, SHM import step and static message.

## NetworkManager secret agent

Network credentials can use Secret Service storage; password login should unlock
the keyring through PAM. Without protected storage, credentials last only
for the current connection.

Saved credentials keep their usernames; identities restore before
prompting. Identical pending requests share one prompt; others stay separate.
