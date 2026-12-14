# Sessions

## Session environment

Start the desktop with `stilra-session`, or select Stilra in your display manager after enabling its [NixOS module](../nix/nix-nixos.md). The session starts the compositor and enabled desktop components, then stops them on logout.

**Mod+Shift+E** logs out. **Ctrl+Alt+Backspace** exits an unlocked session. Keep another TTY or SSH connection available while testing.

## State across restarts

Settings such as theme, dock pins, input preferences and display configuration persist. Open windows, active workspace, popovers and other temporary session state do not restore as a saved desktop session.

## Idle and power

Idle settings can dim the display, lock, turn the screen off or suspend:

```conf
idle {
    dim = 4m
    lock = 5m
    screen-off = 10m
    suspend = off
}
```

The power menu (**Mod+Escape**) offers lock, logout, suspend, restart and power off.

## Session lock

**Mod+L** locks the session. Unlocking uses the `stilra-lock` PAM service. NixOS configures it automatically; standalone and Home Manager installations need `/etc/pam.d/stilra-lock` configured and verified with `pamtester` before locking.

Packaged Nix installations provide the recovery lock binary. Standalone installs also need a trusted binary at `/usr/libexec/stilra/lock`, or the absolute build-time `STILRA_LOCK_RECOVERY` path. A failed lock process keeps the desktop hidden.

## Greeter

The optional greetd greeter provides user and session selection. Enable it through the [NixOS integration](../nix/nix-nixos.md).

## Polkit agent

`stilra-polkit` handles administrator authentication prompts. Standalone installations need host Polkit and its authentication helper; Task Manager also needs the host `pkexec` wrapper. NixOS supplies the integration.

## NetworkManager secret agent

Network prompts can remember credentials through the system Secret Service. Password login should unlock the keyring through PAM. If protected storage is unavailable, credentials can be used for the current connection without saving them.
