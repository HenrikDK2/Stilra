# Design language

Use configured tokens, frosted surfaces, restrained color (default orange accent), regular Inter, shared icons and symmetric 4/8 px spacing. Leave 24 px minimum between labels and shortcuts.

## Owner approval

For every design, redesign or feature requiring new visuals, prepare a standalone mockup following this guide. Share each immediately after [visual verification](#visual-verification). Never batch reviews or wait for unrelated work.

Require explicit owner approval before implementing or delegating implementation. Requests and silence grant no approval. Record approved scope, share with workers and reconfirm material changes.

## Desktop consistency

Before sketching, inspect relevant contracts, current Stilra renders, `just ui-catalog` and existing consumers. Match equivalent interactions across apps, panels and dialogs. Map controls to [shared widgets](architecture.md#app-api) and actual tokens. Preserve established behavior. Identify and justify proposed departures explicitly.

## Principles

- Reuse or extend shared widgets and interaction helpers. Explain why neither fits before adding components. Apps own state, content and actions.
- Group related choices around the primary action. Reveal details as needed.
- Reserve loading space, align edges and prevent hover shifts.
- Show focus, selection, progress and errors beyond color alone.
- Respond immediately with short, smooth transitions. Respect reduced motion and stop drawing when idle.

## Popovers and dialogs

Anchor popovers to openers. Use familiar labels, preserve input and offer recovery beside errors. Prefer undo. Flag irreversible actions.

## Lists, tables and settings

Align headers and values. Keep controls near labels, long names readable and every action keyboard accessible with visible focus.

## Scroll behavior

Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

## Visual verification

Inspect mockup and implementation renders beside current Stilra references. Compare surfaces, layout, typography, icons, focus, shortcuts, hover, motion and scrolling. Code and click tests alone cannot establish visual agreement.

Check cancellation, disabled, error and loading states, reduced motion, narrow and wide layouts at 1×, 1.15× and 2×. Keep captures under `<target>/journey-shots/`, outside Git.

Provide comparison evidence with approval requests. If blocked, report missing evidence immediately and mark review incomplete.
