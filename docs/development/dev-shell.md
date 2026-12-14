# Development

Use x86_64 Linux with Nix and the `nix-command` and `flakes` features enabled. The [flake](../../flake.nix) supplies Rust, Just and the build and runtime dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
just doctor
just build-dev
```

Run commands from the repository root. `just doctor` checks the toolchain and local dependencies; `just build-dev` builds the development compositor.

## Everyday workflow

1. Make a focused change in `packages/`, `libs/` or `tools/`.
2. Run `just verdict` for the affected build and tests.
3. Run `just gate --changed` before submitting a code change. For Markdown-only changes, use `just check-docs`.

Use `just --list` to discover commands. To run one without entering the shell:

```sh
scripts/dev/dev just verdict
```

For an isolated headless compositor:

```sh
just session start
just session dump
just session stop
```

`dump` prints the captured frame's path. These sessions need the [test sandbox prerequisites](../testing/journey.md#harness).

See [checks](checks.md) for test choices, [journeys](../testing/journey.md) for desktop tests, and [the project overview](../architecture/architecture.md) for the code structure.

## CI verification

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks development tooling, agent context and documentation on every pull request.

The [Agent VM workflow](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It checks desktop behavior, packages and a NixOS session. Full session coverage requires KVM; physical graphics need separate [hardware testing](../testing/hardware-test.md).
