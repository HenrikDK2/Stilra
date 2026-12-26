# Monitors

A new monitor joins on the right, with its own workspace, wallpaper and panel. Small pointer movements accumulate across display edges, including at fractional scales.

## Name a monitor

Use its connector or make, model and serial to follow it between ports. `stilra output` lists both.

```conf
output DP-1 {
    scale    = 1.5
    position = 2560,0
}
output "DEL U2720Q 8B7Q2H3" {
    primary = yes
}
```

Monitor settings override connector settings individually, including HDR and variable refresh. Returning monitors inherit unset settings from their current port.

## Wallpaper and panel

```conf
wallpaper DP-1 {
    path = ~/Pictures/second.jpg
}
panel {
    outputs = primary
}
```

The rest comes from `wallpaper`. `outputs` takes `all`, `primary` or names.

## Workspaces

```conf
output {
    workspaces = numbered
}
```

| Setting | Meaning |
| --- | --- |
| `free` | Any monitor shows any workspace (default). |
| `numbered` | Monitor 1 owns workspace 1, monitor 2 workspace 2, and so on. |
| `workspaces = 1 4 7` in a named block | This monitor owns these workspaces, in either mode. |

An owned workspace only opens on its monitor: **Mod+2** goes to monitor 2 from anywhere. Workspaces nobody owns open on the focused monitor.

The primary monitor is 1. Others follow left-to-right at login, then in connection order. Disconnected monitors retain their numbers. Connecting a `primary = yes` monitor shifts others up.

If one claims every workspace, others borrow. If two claim the same one, the first block wins and a banner says so.

## Primary monitor

Without `primary = yes`, it is the laptop's own screen, else the monitor that was connected first. While the chosen one is away, the next stands in. X11 games open there. Only it shows the lock and login controls; the others show their own wallpaper, blurred.

## Unplug and return

Windows stay on their workspaces, which open on any other monitor. Pointer and focus go to the nearest. A returning monitor shows the workspace it had before unless another shows that now. Owned workspaces always return.

At most ten monitors work at once, one per workspace.

## Commands

```sh
stilra output off HDMI-A-1
stilra output scale 1.25 DP-1
stilra output position 0,1440 DP-1
stilra output primary DP-1 --persist
```

Also `mode 2560x1440@144`. Changes last until you edit the `output` blocks; `--persist` saves them.
