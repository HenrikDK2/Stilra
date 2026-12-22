# Monitors

Plug in a monitor and it works: it joins on the right, with its own workspace, wallpaper and panel.

## Name a monitor

Settings for one monitor go in a block with its connector or with its make, model and serial. The second form follows the monitor to another port or dock. `stilra output` lists both.

```conf
output DP-1 {
    scale    = 1.5
    position = 2560,0
}
output "DEL U2720Q 8B7Q2H3" {
    primary = yes
}
```

If two blocks match, the one that names the monitor wins, setting by setting.

## Workspaces

```conf
output {
    workspaces = numbered
}
```

| Setting | Meaning |
| --- | --- |
| `free` | Any monitor shows any workspace. The default. |
| `numbered` | Monitor 1 owns workspace 1, monitor 2 owns workspace 2, and so on. |
| `workspaces = 1 4 7` in a named block | This monitor owns these workspaces, in either mode. |

An owned workspace only opens on its monitor: **Mod+2** goes to monitor 2 from anywhere. Workspaces nobody owns open on the focused monitor.

The primary monitor is number 1. The others count from left to right at login, then in the order you plug them in. A monitor keeps its number while it is away. One with `primary = yes` becomes number 1 when it is plugged in, and the others move up.

If one monitor claims every workspace, others borrow one until needed. If two claim the same one, the first block wins and a banner says so.

## Primary monitor

Without `primary = yes`, it is the laptop's own screen, else the monitor that was connected first. While the chosen one is away, the next stands in. X11 games open there.

## Unplug and return

Windows stay on their workspaces, and you can open those on any other monitor. Pointer and focus go to the nearest. A returning monitor shows the workspace it had before unless another shows that now. Owned workspaces always return.

At most ten monitors work at once, one per workspace.

## Commands

`stilra output` lists the monitors with number, workspace, mode, scale and position.

```sh
stilra output off HDMI-A-1
stilra output scale 1.25 DP-1
stilra output position 0,1440 DP-1
stilra output primary DP-1 --persist
```

`mode 2560x1440@144` works the same way. Changes last until you edit the `output` blocks; `--persist` saves them.
