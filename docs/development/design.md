# Design language

Use theme tokens, frost, restrained color, orange default accent, regular Inter, shared icons, symmetric 4/8 px spacing and ≥24 px label–shortcut gaps.

## Owner approval

Before sketching inspect contracts, renders, consumers and `just ui-catalog`. Distinguish supported and hypothetical fallbacks.

Run isolated reusable native mockups with Stilra [widgets](architecture.md#app-api), tokens, layout, rendering and fixtures. No HTML or substitutes.

Leads immediately present reviewed comparisons inline. Require explicit owner approval before production assignments, implementation or wiring. Requests and silence never qualify. Record approved revisions, scope, states, exclusions and changes. Brief workers. Reconfirm material changes.

## Desktop consistency

Reuse or extend shared UI first. New elements start in `libs/`, even for one app. Apps own screen composition, state, data and actions. Reuse `StackBuf` (`stilra-os-api`).

Group primary actions, actionable status and contextual guidance. Pair sidebar entries and destinations above footer metadata and capacity. Keep diagnostics/IDs in details.

Indent trees. Differentiate headings from selectable rows. Align siblings, edges, headers, icons, labels, values and chevrons. Use consistent rows, adjacent labels and readable secondary text, long names.

Details inherit parent hierarchy and rhythm. Align compact back/title groups without stacked padding or shrinking targets. Read-only property rows share hover/focus Copy. Exclude secrets.

Prioritize selection over meters and accents. Ensure keyboard access and visible focus. Distinguish active, offline, unknown, errors, selection, progress and proportionate focus beyond color.

Share wheel, touchpad, fling and keyboard scrolling. Keep text clear of edges and pinned controls.

Anchor popovers to triggers. Preserve input. Prefer familiar labels, inline recovery and undo. Flag irreversible actions.

Clickable labels (menus, rows, buttons) end in “…” only when truncated.

Use shared list and tile icon sizes. Retry theme candidates within preview limits. Charge SVG thumbnails by raster size. Revalidate font files on load. Publish wallpaper paths only after successful placement.

## Motion

Animate every interactive change with brief shared transitions: hover, press, focus, selection, toggles, loading, menus, disclosures/accordions, list entries, role switches and login/unlock. Never delay input, shift targets or reveal sensitive frames. Give immediate equivalents under reduced motion. Stop idle drawing.

Match cursors to live hit tests: pointers on enabled controls, default on disabled/inert content, I-beams on text, resize/drag on edges; refresh on state changes. Repaint only changed regions: `ImageView::take_changed`, focus rings, and disjoint `NamedView` partial damage (such as notification timer bars).

## Visual verification

Before sharing, [verify](coding-style.md#design-and-interaction) mockups against native peers and integrated results against approvals. Document issues, fix, rerender and recheck. Immediately flag gaps.
