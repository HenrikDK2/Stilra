# Coding style and implementation rules

Use existing component patterns and the pinned [development environment](README.md). Linked sources define the contracts.

## Code and ownership

- Rustfmt owns formatting. Keep files ≤300 code lines, functions ≤100, complexity ≤25, nesting ≤6 and arguments ≤6. Split by concern; never compress code to pass limits. Recorded exceptions cannot grow.
- Respect [component contracts](architecture.md#contracts). Keep unsafe in designated `sys*` wrappers; never copy code across components.
- Follow established API/test naming. Prefer typed errors and `io::Result` at I/O edges; use `stilra-log` for operator messages. Observe existing error/message restrictions and exceptions.
- Register [dependency changes](architecture.md#contracts). Test overrides and virtual clocks require the existing test-switch feature and must stay out of shipped builds.

## Design and interaction

Read [design](design.md), [app API](architecture.md#app-api) and relevant [usage contracts](../README.md) for UI work. Reuse `stilra-ui` widgets; apps provide state/actions. Use `just ui-catalog` before introducing a component.

Use configured design tokens, regular Inter, shared icons and specified spacing. Preserve layout during loading/interaction. Check keyboard focus, cancellation, disabled/error/loading states, reduced motion, narrow/wide layouts and 1×/1.15×/2× scale. Inspect actual renders; code correctness cannot establish visual agreement. Keep captures under `<target>/journey-shots/`, outside Git.

## Changes and verification

Keep changes scoped; resolve unknowns from source/docs. Follow mandatory [documentation maintenance](documentation.md): pair every code/build/config/test change with relevant docs; internal-only changes use the [development log](development-log.md). Run focused [checks](checks.md), record failures/unrun coverage accurately, and never weaken baselines or acceptance criteria.
