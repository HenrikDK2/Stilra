# Design language

Use configured tokens, frosted surfaces, restrained color with default orange accent, regular Inter, shared icons, symmetric 4/8 px spacing and ≥24 px label–shortcut gaps.

## Owner approval

Prototype new and revised visuals in standalone runnable native code using Stilra [widgets](architecture.md#app-api), tokens, layout, rendering and fixtures. Isolate reusable code from production. No HTML or substitutes.

Leads withhold unreviewed work and share each verified mockup immediately. Require explicit owner approval before assigning, implementing or wiring production changes. Requests and silence grant none. Record scope, brief workers and reconfirm material changes.

## Desktop consistency

Before sketching, inspect contracts, renders, consumers and `just ui-catalog`. Map controls to shared widgets and tokens. Reuse or extend widgets and interactions unless justified beforehand. Apps own state, content and actions.

Simplify primary tasks by grouping actions with actionable status and contextual guidance. Lead sidebars with navigation. Group entry points with destinations above footer metadata and capacity. Keep diagnostics and IDs in details.

Space headings by level and rows consistently. Align edges, headers, icons, labels, values and chevrons. Keep controls near labels, secondary text and long names readable. Prevent loading and hover shifts.

Emphasize selection over meters and accents. Support keyboard access. Distinguish active, offline, unknown, error, selection, progress and proportionate focus beyond color.

Respond immediately with brief smooth transitions respecting reduced motion. Stop idle drawing. Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

Anchor popovers to triggers. Use familiar labels, preserve input, offer recovery beside errors, prefer undo and flag irreversible actions.

## Visual verification

Before sharing, critique your rendered mockups and implementations beside the closest native peer. Preserve behavior and justify departures. Match hierarchy, steps, layout, surfaces, typography, icons, control placement and interactions including switches, focus, shortcuts, hover, motion and scrolling.

Check cancellation, disabled, error and loading states, reduced motion and narrow/wide layouts at 1×, 1.15× and 2×. Tests alone cannot verify appearance. Store captures in `<target>/journey-shots/`, outside Git.

Record specific problems, fix them, rerender and recheck. Submit comparisons and fixes. Immediately flag missing evidence and mark reviews incomplete.
