# Coding style and implementation rules

Use existing component patterns and the pinned [development environment](README.md).

## Code and ownership

[Readability checks](clarity.md)

- Rustfmt owns formatting. Keep files ≤300 code lines (`just tool check-lines`), functions ≤100, complexity ≤25, nesting ≤6 and arguments ≤6. Split by concern; never compress code to pass limits. Recorded exceptions cannot grow.
- Unit tests use one layout: `#[cfg(test)] mod tests;` in `foo.rs` with code in `foo/tests.rs`. `just tool check-structure` keeps `#[path]` out of product modules. `stilra-wm` gates them `#[cfg(feature = "unit-tests")]` and marks them [`#[stilra_unit::test]`](../../libs/support/unit/src/lib.rs); they run from `--test unit`, so an edit compiles the crate once.
- Follow [component contracts](architecture.md#contracts), including dependency registration.
- Before editing, locate the owner, inspect nearby APIs and find similar callers across the workspace. Reuse shared logic. Extract duplicated behavior into the appropriate [`libs/` tier](architecture.md#contracts) and migrate applicable callers. Keep application policy local.
- Apply the [first-use UI rule](design.md#desktop-consistency) even for a single consumer. Reuse or extend the highest suitable shared component. Otherwise expose a minimal shared API for the new element’s layout, painting and interaction and use it immediately. Avoid speculative frameworks.
- Test parity across migrated callers, including failures and fallbacks. Document intentional differences and their rationale in the owning contract.
- Follow established API/test naming. Prefer typed errors and `io::Result` at I/O edges. Observe existing error/message restrictions and exceptions.

## Design and interaction

For UI work, follow the [design rules](design.md), [app API](architecture.md#app-api) and relevant [usage guides](../README.md#usage).

- Verify behavior, hierarchy, steps, layout, surfaces, typography, icons, placement, switches, focus, shortcuts, hover and scrolling. Test expansion/collapse, cancellation, disabled/error/loading states and narrow/wide layouts at 1×, 1.15× and 2×. Render in `<target>/journey-shots/`, outside Git.
- Use shared feedback primitives. Check [motion](design.md#motion) at start, midpoint, interruption, reversal and completion. Verify immediate reduced-motion equivalents and no idle frames. Exercise pointer and keyboard input during transitions. Keep authentication boundaries opaque to sensitive content.
- Share painted geometry and enabled checks across cursor, hover and activation. Preserve press and release semantics. Check stationary pointers after keyboard, focus, layout, scrolling, enablement and overlay changes.
- `just tool check-ellipsis` fails on literals ending in “…” missing from `tools/scripts/checks/baselines/ellipsis-allowlist`.
- Warnings, `dead_code` included, fail every workspace build; delete dead code, never allow it. `just tool check-dead-pub` fails on a `pub` fn or type named nowhere else.

## Changes and verification

Keep changes scoped. Run focused [checks](checks.md). Record failures and unrun coverage accurately; never weaken baselines.
