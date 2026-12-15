# Design language

Use configured tokens, frosted surfaces, restrained color (default orange accent), regular Inter, shared icons and symmetric 4/8 px spacing. Leave 24 px minimum between labels and shortcuts.

## Owner approval

For designs, redesigns and features requiring new visuals, build standalone, runnable native mockups with Stilra’s actual toolkit, [widgets](architecture.md#app-api), tokens, layout and rendering code. Use fixture data. Isolate reusable mockup code from production. Never use HTML or substitute interfaces.

Share each immediately after [visual verification](#visual-verification). Never batch or delay reviews.

Require explicit owner approval before implementing, wiring or assigning production changes. Requests and silence grant no approval. Record approved scope, inform workers and reconfirm material changes.

## Desktop consistency

Before sketching, inspect contracts, current Stilra renders, `just ui-catalog` and consumers. Map controls to shared widgets and tokens. Match interactions across apps, panels and dialogs. Preserve behavior and justify departures.

## Principles

- Reuse or extend shared widgets and interaction helpers. Explain why neither fits before adding components. Apps own state, content and actions.
- Group choices around primary actions. Reveal details as needed.
- Reserve loading space, align edges and prevent hover shifts.
- Show focus, selection, progress and errors beyond color alone.
- Respond immediately with short, smooth transitions. Respect reduced motion and stop drawing when idle.

## Popovers and dialogs

Anchor popovers to openers. Use familiar labels, preserve input and offer recovery beside errors. Prefer undo. Flag irreversible actions.

## Lists, tables and settings

Align headers and values. Keep controls near labels and long names readable. Ensure keyboard access and visible focus.

## Scroll behavior

Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

## Visual verification

Inspect mockup and implementation renders beside current Stilra references. Compare surfaces, layout, typography, icons, focus, shortcuts, hover, motion and scrolling. Code and click tests alone cannot verify appearance.

Check cancellation, disabled, error and loading states, reduced motion, narrow and wide layouts at 1×, 1.15× and 2×. Keep captures under `<target>/journey-shots/`, outside Git.

Provide comparison evidence with approval requests. If blocked, report missing evidence immediately and mark review incomplete.
