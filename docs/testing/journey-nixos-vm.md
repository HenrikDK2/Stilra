# NixOS VM tests

Use the VM tests for changes to login, authentication, locking or session integration. Run from the repository root in the [development environment](../development/dev-shell.md):

```sh
just vm-test
```

Full coverage requires usable `/dev/kvm`. Without it, the command can exit successfully with `vm-test REDUCED`; that result only proves the greeter boots. The [CI session job](../development/dev-shell.md#ci-verification) requires full KVM coverage.

## What it covers

The VM exercises greetd and PAM login, wrong-password rejection, keyboard and pointer input, the login keyring, Polkit authorization, locking and unlocking, logout, and switching to another desktop session.

The [test definition](../../nix/tests/session.nix) contains the current cases. Results and failures are recorded in `.target/logs/vm-test.log`.

These tests use the `vmtest` [build profile](../development/checks.md#build-profile). Use [desktop journeys](journey.md) for application behavior and [hardware testing](hardware-test.md) for physical graphics and display support.
