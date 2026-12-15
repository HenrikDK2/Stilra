# Design language

Stilra uses frosted surfaces, restrained color and consistent spacing. The default accent is orange. Shared widgets keep the desktop feeling like one project.

Use configured design tokens, regular Inter, shared icons and symmetric 4/8 px spacing; leave at least 24 px between a label and its shortcut.

See the [app API](architecture.md#app-api) for widgets and [visual verification](#visual-verification) for review.

## Owner approval

For every design, redesign or feature requiring new visuals, present a reviewable proposal before implementation. Investigation and standalone mockups may proceed. Wait for explicit project owner approval, record the approved scope and share it with workers. Reconfirm material changes. A request or silence alone grants no approval.

## Principles

- **Reuse controls.** Reuse `stilra-ui` widgets and its layout, painting, focus and interaction support; apps supply state, content and actions. Use `just ui-catalog` before introducing a component.
- **Keep the main action clear.** Group related choices and reveal extra detail when needed.
- **Keep layouts steady.** Preserve layout during loading and interaction: reserve content space, align shared edges and avoid movement on hover.
- **Make state visible.** Show focus, selection, progress and errors clearly, with more than color alone.
- **Respond immediately.** Use short, smooth transitions, respect reduced motion and stop drawing when idle.

## Popovers and dialogs

Keep popovers anchored to their opener. Use familiar action labels, put recovery beside the problem and preserve entered values. Prefer undo for destructive actions; make irreversible actions explicit.

## Lists, tables and settings

Align headers and values, keep common controls close to their labels, and make long names readable. Layouts should work in narrow windows and at fractional scale. Every action needs keyboard access and visible focus.

## Scroll behavior

Use shared scrolling helpers so mouse, touchpad and keyboard behavior stays consistent. Keep focused items visible and text clear of clipped edges and pinned controls.

## Visual verification

Check keyboard focus, cancellation, disabled, error and loading states, reduced motion, narrow and wide layouts, and 1×, 1.15× and 2× scale.

Inspect actual renders; code correctness cannot establish visual agreement. Keep captures under `<target>/journey-shots/`, outside Git.
