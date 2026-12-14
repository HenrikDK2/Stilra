# Coding style and implementation rules

Use existing component patterns and the pinned [development environment](dev-shell.md). These rules summarize existing contracts; the linked sources remain authoritative.

## Code and ownership

- Rustfmt owns formatting; run the applicable [checks](checks.md). Keep files ≤300 code lines, functions ≤100, complexity ≤25, nesting ≤6, and arguments ≤6. Split by concern, never compress code to pass a limit. Recorded exceptions may not grow.
- Respect [component boundaries](../architecture/component-boundaries.md): packages own policy, libraries share mechanisms, tools depend only on tools. Keep unsafe in the designated `sys*` wrappers. Do not copy code across components.
- Follow established API/test naming. Prefer typed errors and `io::Result` at I/O edges; use `stilra-log` for operator messages. Observe the existing error/message restrictions and recorded exceptions.
- Register dependency changes under the [dependency policy](../architecture/dependencies.md). Test overrides and virtual clocks require the existing test-switch feature and must stay out of shipped builds.

## Design and interaction

Read the [design language](../architecture/design-language.md), [widget API](../architecture/app-api.md), and relevant [behavior contract](../behavior/behavior.md) for UI work. Reuse shared widgets: `stilra-ui` owns layout, paint, input, focus, selection, and transitions; apps provide state/actions. Use `just ui-catalog` before introducing a component.

Use configured design tokens, regular Inter, shared icons, and the specified spacing. Preserve layout during loading and interaction. Check keyboard focus, cancellation, disabled/error/loading states, reduced motion, narrow/wide layouts, and 1×/1.15×/2× scale. Inspect actual renders; code correctness alone does not establish a visual match. Keep captured evidence under `<target>/journey-shots/`, outside Git.

## Changes and verification

Keep changes scoped; resolve unknowns from source and docs rather than guessing. Pair every code/build/config/test change with relevant docs; internal-only changes use the [development log](development-log.md). Run focused checks, record failures/unrun coverage accurately, and do not weaken baselines or acceptance criteria. The [agent workflow](agent-workflow.md) describes context loading and review gates.
