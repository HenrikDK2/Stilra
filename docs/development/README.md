# Development

Use x86_64 Linux with Nix and the `nix-command` and `flakes` features enabled. The [flake](../../flake.nix) supplies Rust, Just and build/runtime dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
just doctor
just build-dev
```

Run commands from the repository root. `just doctor` checks the toolchain and local dependencies; `just build-dev` builds the development compositor.

For repeated branch measurements, use `just stress main`; see [stress profiling](profiling.md#stress-a-branch) for refs, options and saved results.

## Everyday workflow

1. Read the [coding style](coding-style.md), [architecture](architecture.md) and relevant [usage guide](../README.md).
2. Make a focused change and update its documentation. Follow the mandatory [documentation maintenance rules](documentation.md).
3. Run `just verdict` while iterating and `just gate --changed` before submitting code. For Markdown-only changes, run `just check-docs`.

Use [checks](checks.md) to choose further coverage and `just --list` to discover commands. Run outside the shell with `scripts/dev/dev just verdict`.

For an isolated headless compositor:

```sh
just session start
just session dump
just session stop
```

`dump` prints the captured frame's path. These sessions require the [test sandbox prerequisites](testing.md#harness).

## CI verification

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks development tooling, agent context, documentation, branch-runner isolation and startup diagnostics on pull requests.

The [Portal settings workflow](../../.github/workflows/portal-settings.yml) runs the GTK font-settings dispatch regression and private D-Bus journey for related changes. It verifies portal responses; actual application rendering still needs visual inspection.

The [Agent VM workflow](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It checks desktop behavior, packages, memory profiling contracts, Vulkan allocation accounting and a NixOS session. A separate VM with four cores exercises the branch stress runner and verifies memory evidence inside its ZIP, preserving the two cores reserved for the desktop. The guest reconstructs derivations from seeded sources and realized shell closures; serial Cargo builds fit its memory budget. It explicitly requires KVM despite the test driver's default; physical graphics require separate [hardware testing](testing.md#hardware).

Subprocess test scripts are tracked executables. Avoid generating them during parallel tests: another child can temporarily inherit a writer and cause `ETXTBSY`.
