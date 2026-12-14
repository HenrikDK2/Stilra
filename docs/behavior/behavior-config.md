# Configuration

## Sources and precedence

Edit `~/.config/stilra/config`, or `$XDG_CONFIG_HOME/stilra/config` when set. Stilra creates a default file if it is missing.

With Home Manager, settings are applied in this order: `config.managed`, user choices in `config`, then `config.local`. Edit managed settings through [your Nix configuration](../nix/nix-setup.md).

## Syntax

Settings use `name = value`; related settings live in blocks. Put one setting on each line. For example:

```conf
terminal = foot
gaps {
    inner = 6
    outer = 6
}
output {
    scale = 1.25
}
panel {
    clock = 24h
}
wallpaper {
    path = ~/Pictures/wallpaper.png
    mode = fill
}
theme {
    accent = #3465a4
}
```

Install the configured terminal and choose an existing wallpaper. An `output` block applies to every display; `output DP-1` changes one display.

## Top-level settings

The same file holds desktop, input, panel, wallpaper and app settings. Start with the generated defaults and change only what you need:

```sh
wm --default-config
```

The full example lives in [default.conf](../../packages/wm/wm-core/src/config/default.conf). `@default` leaves a setting at its built-in value. Terminal and launcher commands run directly, without a shell.

## Keybinding rules

Override [default shortcuts](behavior-input.md) in a `keybinds` block:

```conf
keybinds {
    Mod+Return = terminal
    Mod+E = spawn files
    Mod+D = none
}
```

## Application rules

An `app ID` block can choose a workspace, float a window or start an application with the session:

```conf
app firefox {
    workspace = 2
}
```

Rules match native app IDs or X11 classes. Optional permissions for capture, clipboard managers, virtual keyboards and input methods are granted per application; enable them only for the apps that need them.

## Validation and reload

```sh
wm --check-config
wm --check-config /path/to/config
```

Validation reports mistakes without starting the desktop. Valid edits reload automatically. An invalid edit keeps the last working settings; an invalid config at startup falls back to built-in defaults.
