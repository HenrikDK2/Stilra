# Component boundaries

Each desktop component owns its behavior. Shared libraries provide the mechanisms used across components. See the [source overview](architecture.md#layout) to find the right home for a change.

## Constraints

- Packages use their own component and shared libraries.
- Libraries use their own or lower layers; tools depend on other tools. The [crate check](../../tools/dev/src/checks/crates.rs) defines the exact rules and test exceptions.
- Reusable controls belong in `stilra-ui`; app state and actions stay in the app.
- Unsafe system access stays behind the existing `sys*` wrappers. Test-only switches must stay out of shipped builds.
- New dependencies follow the [dependency policy](dependencies.md).

## Source checks

Run the [development checks](../development/checks.md) before submitting a change. They cover formatting, dependency boundaries, code size, naming, error handling and stored artifacts. Existing limits and exceptions live in [`scripts/checks/`](../../scripts/checks/) and the [check implementation](../../tools/dev/src/checks/).

Use `stilra-log` for operator messages and keep generated captures in the target directory.

## Preferences

Save durable preferences in the shared configuration or Home Manager settings. Keep credentials and temporary service state with the service that owns them. See [configuration](../behavior/behavior-config.md).
