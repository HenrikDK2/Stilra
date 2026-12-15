# Sessions

## Session environment

Start components through [installation](install.md); logout stops them.
Use **Mod+Shift+E** to log out; **Ctrl+Alt+Backspace** exits an unlocked session.

## Scheduling

The compositor normally uses `SCHED_OTHER` and requests nice `-5` through RTKit
or the kernel, keeping its priority if unsuccessful.
`STILRA_REALTIME=1` in the session launch environment enables
minimum-priority `SCHED_RR`. Realtime risks a CPU-time-limit kill;
leave disabled unless testing latency.
SIGXCPU demotion failures are reported if the event loop survives.

## State across restarts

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

Visible Wayland surfaces can inhibit idle actions. An inhibitor created after an
idle action waits for the next wake; it cannot wake the session. Input-only
idle notifications track user input during inhibition.

**Mod+Escape** opens lock, logout, suspend, restart and power-off actions.

## Session lock

**Mod+L** locks. The clock updates each minute, including at midnight.
NixOS configures the required `stilra-lock` PAM service. Standalone and Home Manager installs must configure
`/etc/pam.d/stilra-lock` and verify it with `pamtester` before locking.

Nix provides the recovery lock binary. Standalone installs need a trusted
binary at `/usr/libexec/stilra/lock` or the absolute build-time
`STILRA_LOCK_RECOVERY` path. A failed lock process keeps the desktop hidden.

## Greeter

Enable greetd through [NixOS](nix.md#nixos) for user and session selection.
Failed sign-in retains its error and allows retry in the same greeter.
Failed cancellation requires a fresh connection.
Accounts with the same display name also show their login name.
Before sign-in the greeter reads an account's wallpaper with its own privileges, so it
accepts only regular files owned by that account inside its home (links leading out are
refused) and sources up to 16 megapixels; the lock screen, running as you, follows links.

## Polkit agent

`stilra-polkit` activates the installed authority. **Details** reveals the request.
Standalone installs need Polkit and its helper. Task Manager needs `pkexec`.
NixOS supplies these.

Polkit and NetworkManager agents restart once after unexpected failure.
Clean exits stay stopped; logs record role, status and retry.

## NetworkManager secret agent

Network credentials can use Secret Service storage; password login should unlock
the keyring through PAM. Without protected storage, credentials work for the
current connection without saving.

Stored usernames accompany saved credentials. Identities restore
before prompting. Identical pending requests share one prompt;
different identities or credential policies remain separate.
