# Design language

Use configured tokens, frosted surfaces, restrained color (default orange accent), regular Inter, shared icons and symmetric 4/8 px spacing. Leave ≥24 px between labels and shortcuts.

## Owner approval

For designs, redesigns and features requiring new visuals, build standalone, runnable native mockups using Stilra’s toolkit, [widgets](architecture.md#app-api), tokens, layout and rendering code. Use fixture data. Isolate reusable code from production. No HTML or substitutes.

Share each immediately after [visual verification](#visual-verification). Never batch reviews.

Require explicit owner approval before implementing, wiring or assigning production changes. Requests and silence grant none. Record approved scope, inform workers and reconfirm material changes.

## Desktop consistency

Before sketching, inspect contracts, current renders, `just ui-catalog` and consumers. Map controls to shared widgets and tokens. Match the closest native peer’s hierarchy, placement and interactions. Use Wi-Fi’s header toggle pattern for equivalent binary actions. Preserve behavior and justify departures.

Reuse or extend shared widgets and interaction helpers. Explain why neither fits before adding components. Apps own state, content and actions.

## Principles

Prioritize user tasks. Group related actions with actionable status. Minimize navigation. Give contextual guidance. Keep IDs and diagnostics in details.

Align edges, headers and icon, label, value and chevron columns. Keep controls near labels and long names readable. Reserve loading space. Prevent hover shifts.

Ensure keyboard access and proportionate visible focus. Distinguish active, offline, unknown, error, focus, selection and progress beyond color.

Respond immediately with short, smooth transitions. Respect reduced motion. Stop drawing when idle.

Anchor popovers to openers. Use familiar labels, preserve input and offer recovery beside errors. Prefer undo. Flag irreversible actions.

Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

## Visual verification

Compare mockup and implementation renders alongside current Stilra peers. Inspect hierarchy, task steps, surfaces, layout, typography, icons, focus, shortcuts, hover, motion and scrolling. Code and click tests alone cannot verify appearance.

Check cancellation, disabled, error and loading states, reduced motion, narrow and wide layouts at 1×, 1.15× and 2×. Store captures under `<target>/journey-shots/`, outside Git.

Provide comparison evidence with approval requests. Report missing evidence immediately and mark review incomplete.
