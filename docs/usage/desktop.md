# Desktop basics

Stilra offers Wayland tiling, ten workspaces, a [panel](panel.md) and
apps. See [shortcuts](shortcuts.md). Subsurface stacking follows placement order at parent commit.

Login fades in 300 ms, unlock 260 ms (including the panel); `animations = off` makes them immediate.
Debuggers attach after the privilege drop, never greeter.

## Workspaces

Windows tile automatically; each workspace remembers its layout. New windows
receive focus; closing one focuses another. `focus-follows-mouse = no` disables hover focus across windows and monitors. Otherwise window focus waits briefly (flushed by click/scroll/key).

Pointer grabs last through the final button release, even outside the window. Hiding or closing it cancels the gesture and suppresses remaining releases.

Pointer locks and confinement stop when their window loses focus or usable content.
Persistent constraints can resume when the window becomes eligible again.

Held inputs stay pressed until all devices release them. Disconnect releases that device’s input. Session handoff and locking cancel window and drag-and-drop grabs and reset held input. Input methods share held keys with focused app shortcuts without duplicate presses.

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

**Mod+F** toggles fullscreen, hiding the panel on its output. Restore minimized windows from the dock or Alt+Tab.
Leaving fullscreen or floating restores previous placement where possible.

## XWayland

XWayland starts on demand. X11 apps share Wayland workspaces, controls and clipboard. Focused X11 apps receive text restored by [authorized clipboard managers](configuration.md#application-rules) under normal lock and clipboard rules. Exclusive prompts inhibit shortcuts and block X11 keys and buttons.

Wayland XML bindings (blur, panel, launcher) are generated in `libs/protocol/protocols`.

## Editing and viewing

Fields reveal text and mask dots as space grows. Ellipses preserve emoji. Sliders round percentages. Long filters have page buttons. The viewer reserves Ctrl+wheel for zoom while loading and keeps panoramas visible.
