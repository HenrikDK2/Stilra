# Design language

Use configured tokens, frosted surfaces, restrained color with default orange accent, regular Inter, shared icons, symmetric 4/8 px spacing and ≥24 px label–shortcut gaps.

## Owner approval

Before sketching inspect contracts, renders, consumers and `just ui-catalog`. Separate supported fallbacks from hypothetical states.

Run isolated reusable standalone native mockups using Stilra [widgets](architecture.md#app-api), tokens, layout, rendering and fixtures. No HTML or substitutes.

Leads immediately present each reviewed, verified comparison inline. Require explicit owner approval before production assignments, implementation or wiring. Requests and silence never qualify. Record approved artifact revisions, scope, states, exclusions and changes. Brief workers. Reconfirm material changes.

## Desktop consistency

Reuse or extend the highest suitable shared component including layout, paint and input. Justify exceptions beforehand. Apps own state, content and actions.

Group primary actions, actionable status and contextual guidance. Pair sidebar entries and destinations above footer metadata and capacity. Keep diagnostics and IDs in details.

Distinguish group headings from selectable rows through consistent typography and spacing.

Indent tree levels. Align siblings, edges, headers, icons, labels, values and chevrons. Keep rows consistent, controls near labels, secondary text and long names readable.

Details inherit parent hierarchy and rhythm. Align compact back/title groups with content. Avoid stacked padding or smaller targets.

Read-only property rows share hover/focus Copy. Exclude secrets.

Prevent loading and hover shifts. Prioritize selection over meters and accents. Ensure keyboard access. Distinguish active, offline, unknown, errors, selection, progress and proportionate focus beyond color.

Respond immediately with brief smooth transitions respecting reduced motion. Stop idle drawing. Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

Anchor popovers to triggers. Use familiar labels, preserve input, offer recovery beside errors, prefer undo and flag irreversible actions.

## Visual verification

Before sharing, critique renders against native peers and integrated results against approvals. Match behavior, hierarchy, steps, layout, surfaces, typography, icons, placement, switches, focus, shortcuts, hover, motion and scrolling.

Check expanded/collapsed hierarchy, cancellation, disabled/error/loading states, reduced motion and narrow/wide layouts at 1×, 1.15× and 2×. Render in `<target>/journey-shots/`, outside Git.

Document issues, fix, rerender and recheck. Immediately flag evidence or review gaps.
