# Design language

Use configured tokens, frosted surfaces, restrained color (default orange accent), regular Inter, shared icons, symmetric 4/8 px spacing and ≥24 px label–shortcut gaps.

## Owner approval

Run isolated reusable standalone native mockups using Stilra [widgets](architecture.md#app-api), tokens, layout, rendering and fixtures. No HTML or substitutes.

Leads immediately share only reviewed, verified mockups. Require explicit owner approval before production assignments, implementation or wiring. Requests and silence never qualify. Record scope, brief workers and reconfirm material changes.

## Desktop consistency

Before sketching inspect contracts, renders, consumers and `just ui-catalog`. Map controls to shared widgets and tokens. Justify departures from shared widgets and interactions beforehand. Apps own state, content and actions.

Streamline primary actions with actionable status and contextual guidance. Pair sidebar entries and destinations above footer metadata and capacity. Keep IDs and diagnostics in details.

Reveal tree levels instantly through indentation, distinct headings and group spacing. Align siblings, edges, headers, icons, labels, values and chevrons. Keep rows consistent, controls near labels, secondary text and long names readable.

Details inherit parent hierarchy and rhythm. Distinguish headers from rows instantly. Align compact back/title groups with content. Avoid stacked padding. Preserve hit areas.

Reuse rows for equivalent read-only properties. Show Copy on hover/focus. Exclude secrets.

Prevent loading and hover shifts. Prioritize selection over meters and accents. Ensure keyboard access. Distinguish active, offline, unknown, errors, selection, progress and proportionate focus beyond color.

Respond immediately with brief smooth transitions respecting reduced motion. Stop idle drawing. Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

Anchor popovers to triggers. Use familiar labels, preserve input, offer recovery beside errors, prefer undo and flag irreversible actions.

## Visual verification

Before sharing, critique rendered mockups and implementations against the closest native peer. Match behavior, hierarchy, steps, layout, trees, details, surfaces, typography, icons, placement, switches, focus, shortcuts, hover, motion and scrolling. Justify departures.

Check cancellation, disabled, error and loading states, reduced motion and narrow/wide layouts at 1×, 1.15× and 2×. Render in `<target>/journey-shots/`, outside Git.

Document problems, fix, rerender, recheck. Submit comparisons and fixes. Immediately flag reviews missing evidence as incomplete.
