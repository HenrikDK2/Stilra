# Windows

Windows tile automatically within each workspace. See [shortcuts](behavior-input.md) for the main controls.

## Floating

**Mod+T** toggles floating. Hold **Mod** and drag with the left mouse button to move a window, or the right button to resize it. Dialogs and fixed-size windows can float automatically.

During a drag, **Shift** toggles the tiling preview. Drop into the preview to place the window; Escape cancels the drag.

## Focus indicator

A small handle marks the focused window briefly after focus changes. Holding Mod shows it again. Choose `focus-indicator = always` to keep it visible, `off` to hide it, or `focus-indicator-style = outline` for a border instead.

## Window states

**Mod+F** toggles fullscreen. Minimized windows can be restored from the dock or with Alt+Tab. Returning from fullscreen or floating restores the previous placement where possible.

## Activation

Launching an app normally gives it focus. Background apps cannot freely steal focus; they can request attention instead.

## XWayland

X11 apps run alongside native Wayland apps with the same workspaces and window controls. XWayland starts on demand by default. Clipboard support is shared; clipboard managers need explicit [application permission](behavior-config.md#application-rules).
