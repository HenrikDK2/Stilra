# Desktop basics

Stilra offers Wayland tiling, ten workspaces, a [panel](panel.md) and
apps. See [shortcuts](shortcuts.md). Subsurface stacking follows placement order at parent commit.

Login fades in 300 ms, unlock 260 ms (including the panel); `animations = off` makes them immediate.
Debuggers attach after the privilege drop, never greeter.

## Application search

Installed entries use XDG desktop IDs. For example, `vendor/editor.desktop` has ID `vendor-editor`. Earlier application directories win. Menus respect `OnlyShowIn` and `NotShowIn` for the current desktop. Search rechecks nested directories and picks up a catalog refreshed by another launcher.

Application search sorts only the requested prefix on large, unordered result sets. Equal folded names and IDs retain the full ranking order.

The calculator carries exact decimal operands through bounded arithmetic for remainders. Very large values and nonterminating quotients use floating point.

## Workspaces

Windows tile automatically; each workspace remembers its layout. New windows
receive focus; closing one focuses another. `focus-follows-mouse = no` disables hover focus across windows and monitors. Otherwise window focus waits briefly (flushed by click/scroll/key).

An app keeps pointer input until its last pressed mouse button is released, even
when the pointer leaves its window. Closing or hiding that surface cancels the
gesture; later releases reach no other app.

Pointer locks and confinement stop when their window loses focus or usable content.
Persistent constraints can resume when the window becomes eligible again.

Keys and buttons held by several devices stay pressed until the last device
releases them. Disconnecting a device releases its own input. Session handoff
and session lock cancel active window and drag-and-drop grabs and reset held
input. Input-method forwarding shares held keys with focused app shortcuts
without duplicating presses.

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

X11 apps share workspaces and window controls with Wayland apps. XWayland starts
on demand by default. Clipboard support is shared; clipboard managers need
[application permission](configuration.md#application-rules).
Text restored by an authorized clipboard manager is available to focused X11 apps,
subject to the same lock and clipboard permissions as other native text.
Exclusive overlay prompts (such as authentication dialogs) inhibit shortcuts and
block X11 key and button forwarding while mapped.

Wayland XML bindings (blur, panel, launcher) are generated in `libs/protocol/protocols`.
