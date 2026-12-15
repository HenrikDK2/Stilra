# Design language

Stilra uses frosted surfaces, restrained color and consistent spacing. The default accent is orange.

Use configured design tokens, regular Inter, shared icons and symmetric 4/8 px spacing; leave at least 24 px between a label and its shortcut.

See the [app API](architecture.md#app-api) for widgets and [visual verification](#visual-verification) for review.

## Owner approval

For every design, redesign or feature requiring new visuals, present a reviewable proposal before implementation. Investigation and standalone mockups may proceed. Wait for explicit project owner approval, record the approved scope and share it with workers. Reconfirm material changes. A request or silence alone grants no approval.

## Desktop consistency

Equivalent interactions must look and feel consistent across apps, panels and dialogs. Compare layout, typography, focus, shortcuts, hover, motion and scrolling with existing consumers. Document necessary differences.

## Principles

- **Reuse controls.** Check `just ui-catalog` and existing consumers. Prefer extending shared widgets and interaction helpers. Explain why reuse or extension cannot fit before adding a component. Apps own state, content and actions.
- **Keep the main action clear.** Group related choices.
- **Keep layouts steady.** Reserve space when loading, align edges and prevent hover shifts.
- **Make state visible.** Show focus, selection, progress and errors clearly, with more than color alone.
- **Respond immediately.** Use short, smooth transitions. Respect reduced motion and stop drawing when idle.

## Popovers and dialogs

Keep popovers anchored to their opener. Use familiar labels, show recovery beside errors and preserve input. Prefer undo for destructive actions; make irreversible actions explicit.

## Lists, tables and settings

Align headers and values, keep common controls close to their labels, and make long names readable. Layouts should work in narrow windows and at fractional scale. Every action needs keyboard access and visible focus.

## Scroll behavior

Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

## Visual verification

Check keyboard focus, cancellation, disabled, error and loading states, reduced motion, narrow and wide layouts, and 1×, 1.15× and 2× scale.

Inspect actual renders. Keep captures under `<target>/journey-shots/`, outside Git.
