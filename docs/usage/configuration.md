# Configuration

Change settings and app behavior.

## Sources and precedence

Edit `~/.config/stilra/config`, or `$XDG_CONFIG_HOME/stilra/config` when set.
Stilra creates defaults if the file is missing. A non-regular file, such as a pipe, is rejected without blocking.
When starting from the installed default, Stilra watches both paths. Creating a user copy switches to it, and removing the copy restores the default.

With Home Manager, settings apply in order: `config.managed`, user choices in
`config`, then `config.local`. Edit managed settings through [Nix](nix.md#home-manager).
HDR changes saved with `--persist` edit the matching output blocks together. Managed settings go to `config.local`. Changes to a system default create a writable user copy.

## Syntax

Use `name = value`, one setting per line, with related settings in blocks:

```conf
terminal = foot
gaps {
    inner = 6
    outer = 6
}
output {
    scale = 1.25
}
```

Install the terminal. Commands run directly, without a shell.
An `output` block applies to every display; `output DP-1` targets one. `wallpaper DP-1` works the same way. See [monitors](monitors.md).

## Defaults

Run `stilra config default` or read [default.conf](../../packages/stilra-wm/settings/src/config/default.conf)
for desktop, input and app settings. `@default` restores a setting's built-in value. Per-monitor wallpaper blocks inherit omitted settings. Resets override shared `path`, `mode`, `color`, `interval`, `order`, `transition` or `duration`. For `do-not-disturb`, the last `notifications` value overrides legacy `panel` settings.

## Keybinding rules

Override [shortcuts](shortcuts.md) in `keybinds`; `none` removes a binding:

```conf
keybinds {
    Mod+Return = terminal
    Mod+E = spawn stilra-files
    Mod+D = none
}
```

## Application rules

An `app ID` block matches native app IDs or X11 classes and can select a workspace,
float a window or start an app with the session:

```conf
app firefox {
    workspace = 2
}
```

Grant capture, clipboard-manager, virtual-keyboard and input-method permissions
only to apps needing them.

## Validation and reload

`stilra config check [PATH]` validates settings without starting the desktop.

- Valid edits reload automatically; invalid edits keep the working settings.
- An invalid configuration at startup falls back to built-in defaults.
- Files keeps the last working preferences if it cannot read a new snapshot or a Files setting is invalid. At startup, invalid settings use defaults.

With a reduced `on-battery` idle multiplier, power supply events recalculate idle deadlines without resetting the last input time. A battery that charges, is full or holds its level counts as plugged in.

The profile key shows "Profiling…"; pressing it again, or `stilra-profile stop`, stops and saves.
