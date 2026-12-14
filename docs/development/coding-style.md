# Coding style and implementation rules

Use existing component patterns and the pinned [development environment](README.md). Linked sources define the contracts.

## Code and ownership

- Rustfmt owns formatting. Keep files ≤300 code lines, functions ≤100, complexity ≤25, nesting ≤6 and arguments ≤6. Split by concern; never compress code to pass limits. Recorded exceptions cannot grow.
- Follow [component contracts](architecture.md#contracts), including dependency registration.
- Follow established API/test naming. Prefer typed errors and `io::Result` at I/O edges. Observe existing error/message restrictions and exceptions.

## Design and interaction

For UI work, follow the [design rules](design.md), [app API](architecture.md#app-api) and relevant [usage guides](../README.md#usage).

## Changes and verification

Keep changes scoped; resolve unknowns from source/docs. Follow mandatory [documentation maintenance](documentation.md#update-and-review) and run focused [checks](checks.md). Record failures and unrun coverage accurately; never weaken baselines or acceptance criteria.
