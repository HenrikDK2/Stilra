# Desktop basics

Wayland tiling includes ten workspaces, a [panel](panel.md), apps and [shortcuts](shortcuts.md). Parent commits apply subsurface stacking order.

Panel fades start at presentation (login 300 ms, unlock 260 ms). `animations = off` skips both.
Debuggers attach after the privilege drop, never greeter.

## Application search

Earlier application directories win for matching XDG IDs (`vendor/editor.desktop` becomes `vendor-editor`). Menus honor `OnlyShowIn` and `NotShowIn`. Search rechecks nested directories and other launchers’ catalog updates. Partial sorting preserves ties for large unordered results.

Calculator remainders use exact decimals within bounds. Oversized values and nonterminating quotients use floating point.

## Workspaces

Windows tile automatically. Workspaces remember layouts. Opening and closing windows transfers focus. Hover focuses after 28 ms within a window, even during motion. Clicks, scrolls and keys act immediately. `focus-follows-mouse = no` disables hover across monitors too.

Grabs persist outside windows until release. Hiding or closing cancels grabs and suppresses remaining releases.

Pointer locks and confinement stop on lost focus or unusable content. Persistent constraints can resume.

Held keys and buttons release after the last device lets go. Disconnect releases its input. Lock and session handoff cancel grabs and reset input. Input methods and shortcuts share held keys without duplicate presses.

Hold **Mod+W** for previews. Select by mouse or Tab, then release modifiers. Escape cancels. **Mod+Tab** cycles layouts.

## Floating

**Mod+T** toggles floating. Hold Mod and drag left to move or right to resize. Dialogs and fixed-size windows may float automatically. Shift toggles a tiling preview during drags. Drop to tile. Escape cancels.

## Focus indicator

With multiple windows, input-driven changes fade in the handle. Hold Mod to keep it visible.
Set `focus-indicator = always` or `off`, or choose `focus-indicator-style = outline`.
Background apps can request attention without stealing focus.

## Window states

**Mod+F** toggles fullscreen, hiding the panel on its output. Restore minimized windows from the dock or Alt+Tab.
Leaving fullscreen or floating restores previous placement where possible.

## XWayland

On-demand XWayland shares workspaces, controls and clipboard until its owner exits. Focused X11 apps receive [authorized clipboard managers’](configuration.md#application-rules) restored text under lock and clipboard rules. Exclusive prompts block shortcuts, X11 keys and buttons.

Wayland generates blur, panel and launcher bindings in `libs/protocol/protocols`.

## Editing and viewing

Fields reveal text and mask dots as space grows. Ellipses preserve emoji. Sliders round percentages. Long filters have page buttons. The viewer reserves Ctrl+wheel for zoom while loading and keeps panoramas visible. Files handles **Open** when installed.
