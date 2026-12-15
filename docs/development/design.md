# Design language

Use theme tokens, frost, restrained color, orange default accent, regular Inter, shared icons, symmetric 4/8 px spacing and ≥24 px label–shortcut gaps.

## Owner approval

Before sketching inspect contracts, renders, consumers and `just ui-catalog`. Distinguish supported and hypothetical fallbacks.

Run isolated reusable standalone native mockups with Stilra [widgets](architecture.md#app-api), tokens, layout, rendering and fixtures. No HTML or substitutes.

Leads immediately present reviewed, verified comparisons inline. Require explicit owner approval before production assignments, implementation or wiring. Requests and silence never qualify. Record approved revisions, scope, states, exclusions and changes. Brief workers. Reconfirm material changes.

## Desktop consistency

Reuse or extend the highest suitable shared component for layout/paint/input. Justify exceptions beforehand. Apps own state, content and actions.

Group primary actions, actionable status and contextual guidance. Pair sidebar entries and destinations above footer metadata and capacity. Keep diagnostics/IDs in details.

Indent trees. Differentiate headings from selectable rows. Align siblings, edges, headers, icons, labels, values and chevrons. Use consistent rows, adjacent labels and readable secondary text and long names.

Details inherit parent hierarchy and rhythm. Align compact back/title groups without stacked padding or shrinking targets. Read-only property rows share hover/focus Copy. Exclude secrets.

Prioritize selection over meters and accents. Ensure keyboard access. Distinguish active, offline, unknown, errors, selection, progress and proportionate focus beyond color.

Share wheel, touchpad, fling and keyboard scrolling. Keep focus visible and text clear of edges and pinned controls.

Anchor popovers to triggers. Preserve input. Prefer familiar labels, inline recovery and undo. Flag irreversible actions.

## Motion

Animate every interactive change desktop-wide with brief, smooth shared transitions. Include hover, press, focus, selection, toggles, loading, menus, disclosures/accordions, role switches and login/unlock into sessions. Never delay input, shift targets or reveal sensitive frames. Give immediate equivalents under reduced motion. Stop idle drawing.

Match cursors to live hit tests. Use pointers for enabled clickable controls, default for disabled/inert content, I-beams for text and appropriate resize/drag cursors. Refresh on hover and state changes.

## Visual verification

Before sharing, [verify](coding-style.md#design-and-interaction) mockups against native peers and integrated results against approvals. Document issues, fix, rerender and recheck. Immediately flag evidence or review gaps.
