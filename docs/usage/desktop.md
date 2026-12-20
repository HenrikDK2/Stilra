# Desktop basics

Wayland tiling includes ten workspaces, a [panel](panel.md), apps and [shortcuts](shortcuts.md). Subsurface stacking follows placement order at parent commit.

Login fades in 300 ms, unlock 260 ms (including the panel); `animations = off` makes them immediate.
Debuggers attach after the privilege drop, never greeter.

## Application search

Earlier application directories win for matching XDG IDs (`vendor/editor.desktop` becomes `vendor-editor`). Menus honor `OnlyShowIn` and `NotShowIn`. Search rechecks nested directories and other launchers’ catalog updates. Partial sorting preserves ties for large unordered results.

Calculator remainders use exact decimals within bounds. Oversized values and nonterminating quotients use floating point.

## Workspaces

Windows tile automatically. Workspaces remember layouts. New windows take focus. Closing one focuses another. `focus-follows-mouse = no` disables hover focus across windows and monitors. Otherwise hover waits briefly. Clicks, scrolling or keys focus immediately.

Pointer grabs persist outside windows until final release. Hiding or closing cancels grabs and suppresses remaining releases.

Pointer locks and confinement stop on lost focus or unusable content. Persistent constraints can resume.

Held keys and buttons release when every device lets go. Disconnect releases that device’s input. Lock and session handoff cancel window and drag-and-drop grabs and reset input. Input methods share held keys with shortcuts without duplicate presses.

Hold **Mod+W** for live previews. Choose by mouse or Tab and release opening modifiers. Escape cancels. **Mod+Tab** cycles layouts.

## Floating

**Mod+T** toggles floating. Hold Mod and drag left to move or right to resize. Dialogs and fixed-size windows may float automatically. Shift toggles a tiling preview during drags. Drop to tile. Escape cancels.

## Focus indicator

Mod reveals the brief window focus handle.
Set `focus-indicator = always` or `off`, or choose `focus-indicator-style = outline`.
Background apps can request attention but cannot freely steal focus.

## Window states

**Mod+F** toggles fullscreen, hiding the panel on its output. Restore minimized windows from the dock or Alt+Tab.
Leaving fullscreen or floating restores previous placement where possible.

## XWayland

On-demand XWayland shares workspaces, controls and clipboard. Focused X11 apps receive [authorized clipboard managers’](configuration.md#application-rules) restored text under normal lock and clipboard rules. Exclusive prompts inhibit shortcuts and block X11 keys and buttons.

Wayland generates blur, panel and launcher bindings in `libs/protocol/protocols`.

## Editing and viewing

Fields reveal text and mask dots as space grows. Ellipses preserve emoji. Sliders round percentages. Long filters have page buttons. The viewer reserves Ctrl+wheel for zoom while loading and keeps panoramas visible. Files handles **Open** when installed.
