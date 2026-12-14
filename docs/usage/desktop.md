# Desktop basics

Stilra is a tiling Wayland desktop with ten workspaces, a [panel](panel.md) and
desktop apps. See [shortcuts](shortcuts.md) for controls.

## Workspaces

Windows tile automatically; each workspace remembers its layout. New windows
receive focus; closing one focuses another. Pointer movement changes focus
unless `focus-follows-mouse = no` is set.

**Mod+W** opens live workspace previews. Select with the mouse or Tab, then release
the opening modifiers. Escape cancels. **Mod+Tab** cycles layouts.

## Floating

**Mod+T** toggles floating. Hold Mod and drag with the left button to move or the
right button to resize. Dialogs and fixed-size windows can float automatically.
During a drag, Shift toggles the tiling preview; dropping there places the window.
Escape cancels.

## Focus indicator

A handle briefly marks the focused window; holding Mod shows it again.
Set `focus-indicator = always` or `off`, or choose `focus-indicator-style = outline`.
Background apps can request attention but cannot freely steal focus.

## Window states

**Mod+F** toggles fullscreen. Restore minimized windows from the dock or Alt+Tab.
Leaving fullscreen or floating restores previous placement where possible.

## XWayland

X11 apps share workspaces and window controls with Wayland apps. XWayland starts
on demand by default. Clipboard support is shared; clipboard managers need
[application permission](configuration.md#application-rules).
