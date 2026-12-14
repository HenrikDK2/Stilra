# Desktop tests

Journeys exercise input and visible desktop behavior in isolated sessions. Run them from the repository root in the [development environment](../development/dev-shell.md).

## Commands

| Command | Purpose |
| --- | --- |
| `just test-crates -p PACKAGE -- TEST_NAME` | Run a package test or matching journey. |
| `just journey` | Run the standard desktop session tests. |
| `just journey CASE` | Run a named session case. |
| `just journey --full` | Include the slower session cases. |

For day-to-day changes, `just verdict` and `just gate --changed` select relevant tests automatically. See [checks](../development/checks.md#checks).

## Harness

The sandbox requires Linux with working user namespaces and Bubblewrap, supplied by the development shell. Build output stays in the worktree's `.target/` directory. Initial dependency downloads need network access; the tests themselves use private homes, sockets, services and network namespaces.

Package journeys live in `tests/journey_*.rs`. Start from a nearby example, such as [launcher typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs) or [Files grid behavior](../../packages/file-manager/files/tests/journey_grid_names.rs). Session cases are registered in the [session harness](../../libs/support/journey-boot/src/gate.rs).

Check the visible result of a user action and keep waits bounded. Use the existing harness and fixtures for repeatable tests.

## Other coverage

[NixOS VM tests](journey-nixos-vm.md) cover real login, authentication and locking. [Hardware testing](hardware-test.md) covers physical displays, GPUs and input devices; passing headless tests does not establish hardware support.
