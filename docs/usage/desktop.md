# Desktop basics

Windows, workspaces and focus. See also [panel](panel.md) and [shortcuts](shortcuts.md).

Changing [HDR](display.md#hdr) preserves other monitors’ runtime reference white.

Desktop probes check popup scaling, capture resizing, delayed releases, selection transfers and per-window feedback.

## Workspaces

Windows tile automatically across ten workspaces, which remember their layouts. Minimized windows stay with their assigned workspace.

- Hovering a window focuses it after 28 ms. `focus-follows-mouse = no` turns this off, across monitors too.
- Hold **Mod+W** for previews, select by mouse or Tab, then release. Escape cancels.
- **Mod+Tab** cycles layouts.

## Input safety

Text fields recognize Ctrl+C, Ctrl+X and Ctrl+V with Caps Lock on. Cut keeps the selection if the clipboard request fails. In wrapped filenames, End stops on the current line and Shift+End selects to that edge.

A drag keeps its grab outside the window until release; hiding or closing the window cancels it. Pointer locks stop on lost focus or unusable content, and persistent ones can resume. Keys and buttons release when the last device lets go or disconnects. Locking and session handoff cancel grabs and reset input.

## Floating

- **Mod+T** toggles floating. Hold Mod and drag with the left button to move, the right to resize. Shift shows a tiling preview; drop to tile, or Escape to cancel.
- Dialogs and fixed-size windows may float; oversized ones keep their top visible.
- **Mod+F** toggles fullscreen and hides the panel on that output.
- Restore minimized windows from the dock or Alt+Tab. Leaving fullscreen or floating restores the previous placement where possible.

## Focus indicator

With several windows, keyboard and pointer changes fade in a handle on the focused one; hold Mod to keep it. Set `focus-indicator = always` or `off`, or `focus-indicator-style = outline`. Background apps can request attention without stealing focus.

## XWayland

XWayland starts on demand and shares workspaces, controls and the clipboard until its owner exits. A focused X11 app receives text restored by an [authorized clipboard manager](configuration.md#application-rules), subject to lock and clipboard rules. Exclusive prompts block shortcuts and X11 keys and buttons.

## Search and apps

Earlier application directories win for matching IDs (`vendor/editor.desktop` becomes `vendor-editor`), and menus honor `OnlyShowIn` and `NotShowIn`. Calculator results beyond exact decimals use floating point.

A debugger can attach only after the compositor drops its privilege, and never to the greeter. The panel fades in at login (300 ms) and unlock (260 ms); `animations = off` skips both.
