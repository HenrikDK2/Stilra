# Design language

Stilra uses frosted surfaces, restrained color, regular Inter type and consistent spacing. The default accent is orange. Shared widgets keep the desktop feeling like one project.

Use symmetric 4/8 px spacing and leave at least 24 px between a label and its shortcut.

## Principles

- **Reuse controls.** Use `stilra-ui` for layout, painting, focus and interaction; apps supply content and actions.
- **Keep the main action clear.** Group related choices and reveal extra detail when needed.
- **Keep layouts steady.** Reserve room for loading content, align shared edges and avoid movement on hover.
- **Make state visible.** Show focus, selection, progress and errors clearly, with more than color alone.
- **Respond immediately.** Use short, smooth transitions, respect reduced motion and stop drawing when idle.

## Popovers and dialogs

Keep popovers anchored to their opener. Use familiar action labels, put recovery beside the problem and preserve entered values. Prefer undo for destructive actions; make irreversible actions explicit.

## Lists, tables and settings

Align headers and values, keep common controls close to their labels, and make long names readable. Layouts should work in narrow windows and at fractional scale. Every action needs keyboard access and visible focus.

## Scroll behavior

Use shared scrolling helpers so mouse, touchpad and keyboard behavior stays consistent. Keep focused items visible and text clear of clipped edges and pinned controls.

See the [app API](architecture.md#app-api) for widgets and [coding style](coding-style.md#design-and-interaction) for visual verification.
