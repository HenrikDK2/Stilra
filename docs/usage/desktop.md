# Desktop basics

See [panel](panel.md) and [shortcuts](shortcuts.md).

Changing [HDR](display.md#hdr) preserves other monitors’ white and refreshes shadows and readbacks; previews and captures keep HDR off fallback.

Desktop probes check popup scaling, capture resizing, delayed releases, selection transfers and per-window feedback.

## Workspaces

Windows tile across ten workspaces, keeping layouts and minimized windows while evicting idle off-workspace GPU imports. Growing tiles repeat edge pixels until clients respond.

- Hover focuses after 28 ms; `focus-follows-mouse = no` disables across monitors.
- Hold **Mod+W** for previews, pick by mouse/Tab, then release; Escape cancels.
- **Mod+Tab** cycles layouts.

Per-monitor [wallpaper settings](configuration.md#defaults) apply on startup/reload. Stop rotation with `interval = @default` or `stilra-wallpaper -o DP-1 --reset interval`.

## Input safety

Ctrl+C, Ctrl+X and Ctrl+V work with Caps Lock. Cut preserves selections if clipboard access fails. In wrapped filenames, End stops on that line; Shift+End selects to its edge.

Drags retain grabs outside windows until release. Hiding or closing cancels them. Pointer locks stop on lost focus or unusable content, and persistent ones can resume. Keys and buttons release on final release or disconnect. Locking and session handoff cancel grabs and reset input.

## Floating

- **Mod+T** toggles floating. Hold Mod and drag with the left button to move, the right to resize. Shift shows a tiling preview; drop to tile, or Escape to cancel.
- Dialogs and fixed-size windows may float; oversized ones keep their top visible.
- **Mod+F** toggles fullscreen, hiding that output’s panel.
- Restore minimized windows from the dock or Alt+Tab. Leaving fullscreen or floating restores prior placement where possible.

## Focus indicator

With several windows, keyboard or pointer focus reveals a fading handle inside the top edge. Hold Mod to keep it. Set `focus-indicator = always` or `off`, or `focus-indicator-style = outline`. Background apps can request attention without stealing focus.

## XWayland

XWayland starts on demand and shares workspaces, controls and the clipboard until its owner exits. A focused X11 app receives text restored by an [authorized clipboard manager](configuration.md#application-rules), subject to lock and clipboard rules. Exclusive prompts block shortcuts and X11 keys and buttons.

## Search and apps

Earlier application directories win for matching IDs (`vendor/editor.desktop` becomes `vendor-editor`), and menus honor `OnlyShowIn` and `NotShowIn`. Calculator results beyond exact decimals use floating point.

Debuggers can attach only after the compositor drops privileges, never to the greeter. The panel fades at login (300 ms) and unlock (260 ms); `animations = off` skips both.
