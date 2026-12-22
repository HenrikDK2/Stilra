# Desktop basics

Windows, workspaces and focus. See also [panel](panel.md), [shortcuts](shortcuts.md).

The panel fades in once on screen (login 300 ms, unlock 260 ms); `animations = off` skips both. Debuggers attach only after the privilege drop, never to the greeter.

## Application search

Earlier application directories win for matching XDG IDs (`vendor/editor.desktop` becomes `vendor-editor`). Menus honor `OnlyShowIn` and `NotShowIn`. Search rechecks nested directories and other launchers’ catalog updates. Partial sorting preserves ties for large unordered results.

Calculator remainders use exact decimals within bounds. Oversized values and nonterminating quotients use floating point.

## Workspaces

Windows tile automatically across ten workspaces, which remember layouts. Opening and closing windows moves focus.

Hover focuses after 28 ms within a window, even during motion. Clicks, scrolls and keys act immediately. `focus-follows-mouse = no` disables hover, across monitors too. Hold **Mod+W** for previews; select by mouse or Tab, then release. Escape cancels. **Mod+Tab** cycles layouts.

Grabs persist outside windows until release. Hiding or closing cancels grabs and suppresses remaining releases. Pointer locks and confinement stop on lost focus or unusable content; persistent constraints can resume. Held keys and buttons release after the last device lets go, and a disconnect releases its input. Lock and session handoff cancel grabs and reset input. Input methods and shortcuts share held keys without duplicates.

## Floating

**Mod+T** toggles floating. Hold Mod and drag left to move, right to resize. Dialogs and fixed-size windows may float; oversized ones keep their top visible. Shift toggles a tiling preview; drop to tile. Escape cancels.

## Focus indicator

With multiple windows, input-driven changes fade in the handle. Hold Mod to keep it visible.
Set `focus-indicator = always` or `off`, or choose `focus-indicator-style = outline`.
Background apps can request attention without stealing focus.

## Window states

**Mod+F** toggles fullscreen, hiding the panel on its output. Restore minimized windows from the dock or Alt+Tab.
Leaving fullscreen or floating restores previous placement where possible.

## XWayland

On-demand XWayland shares workspaces, controls and clipboard until its owner exits. Focused X11 apps receive text restored by [authorized clipboard managers](configuration.md#application-rules), under lock and clipboard rules. Exclusive prompts block shortcuts and X11 keys and buttons.

## Editing and viewing

Text fields reveal more text and mask dots as space grows; ellipses preserve emoji. Sliders round percentages and long filters have page buttons. The image viewer reserves Ctrl+wheel for zoom while loading and keeps panoramas visible. Files handles **Open** when installed.
