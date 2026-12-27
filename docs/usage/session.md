# Sessions

Power, locking, agents.

## Session environment

Start components through [installation](install.md); logout stops them.
**Mod+Shift+E** logs out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor requests nice `-5` via RTKit or the kernel without retaining the [wrapper’s `CAP_SYS_NICE`](cli.md#renderer-selection-and-recovery). Default policy is `SCHED_OTHER`. For latency tests only, `STILRA_REALTIME=1` requests minimum-priority `SCHED_RR`, risking CPU-time-limit termination. Surviving loops report SIGXCPU demotion failures.

## State across restarts

Settings, dock pins, input preferences and display configuration persist.
Windows, workspace selection and temporary UI state reset.

## Idle and power

Set in [config](configuration.md):

```conf
idle {
    dim = 4m
    lock = 5m
    screen-off = 10m
    suspend = off
}
```

Screen-off blanks, then powers displays down; input wakes them, lock first
when locked. Displays stay on, black, while captured. Monitors dropping off in standby
keep their place. Hidden programs draw once a second.

Visible surfaces can inhibit idle actions; inhibitors created afterward wait
for next wake. Input-only notifications track input during inhibition.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

## Session lock

**Mod+L** locks. Enter or keypad Enter submits. Only the primary shows prompt and clock. Its timezone refreshes every minute. Content rises over an opaque cover and fades on unlock, matching [login](greeter.md#motion).

Password errors shake at animation speed. Disabling animations preserves error text and color without shaking. Transparent wallpaper reveals the [configured background color](greeter.md#wallpaper).

NixOS configures `stilra-lock` PAM. Standalone and Home Manager users must configure `/etc/pam.d/stilra-lock` and verify with `pamtester` before locking.

Nix supplies lock recovery. Standalone installs need a trusted `/usr/libexec/stilra/lock` or absolute build-time `STILRA_LOCK_RECOVERY` binary. Lock failures keep the desktop hidden.

## Greeter

The NixOS greetd [login screen](greeter.md) selects users and sessions. Scroll for more. IDs distinguish duplicate names. The [journal](display-handoff.md#read-the-log) records sign-in appearance.

## Polkit agent

`stilra-polkit` asks for administrator passwords. **Details** reveals the request. Use ↑/↓ or **Next page** for longer lists.
Standalone installs need Polkit, its helper and `pkexec` (Task Manager); NixOS supplies them.

Failed agents restart once; clean exits stay stopped. Exported reports keep timing, level, component, category, reason code, SHM step, static message and system facts (reading `/proc/cpuinfo` `model name` with whitespace before `:`).

## NetworkManager secret agent

Network credentials can use Secret Service storage; password login should unlock
the keyring through PAM. Without protected storage, credentials last only
for the current connection.

Saved credentials keep their usernames; identities restore before
prompting. Identical pending requests share one prompt; others stay separate.
