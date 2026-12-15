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

Run commands from the repository root. Interactive `nix develop` terminals show common commands. `just doctor` checks dependencies; `just build-dev` builds the development compositor.

For repeated branch measurements, use `just stress main`; see [stress profiling](profiling.md#stress-a-branch) for options and saved results.

## Everyday workflow

1. Read [coding style](coding-style.md), [architecture](architecture.md) and relevant [usage guides](../README.md).
2. Make a focused change and follow [documentation maintenance](documentation.md).
3. Run `just verdict` while iterating and `just gate --changed` before submitting code. Markdown-only changes require `just check-docs`.

Use [checks](checks.md), [context retrieval](context.md) and `just --list` for guidance. Optimization follows [performance methodology](performance.md). Outside the shell, use `scripts/dev/dev just verdict`.

For an isolated headless compositor:

```sh
just session start
just session dump
just session stop
```

`dump` prints the captured frame's path. Sessions require [sandbox prerequisites](testing.md#harness).

## CI verification

Native workflows use `nix develop .#ci`; the default shell retains interactive and
stress tools. See [CI costs](ci-performance.md) for measurements and scope.

[Agent policy](../../.github/workflows/agent-policy.yml) checks tooling, agent context, documentation, profiling contracts, stress fixtures, branch isolation and startup diagnostics.

[Portal settings](../../.github/workflows/portal-settings.yml) verifies GTK font responses and private D-Bus. Rendering needs visual inspection.

[DE reliability](../../.github/workflows/de-reliability.yml) checks desktop packages, services, file recovery, archive retry, screenshot cancellation and priority reporting. Private Vulkan journeys use Ubuntu's Bubblewrap and `apparmor-profiles`; every selected case runs, retaining logs and captures. Physical devices and real PAM/session integration need separate validation.

[WM reliability](../../.github/workflows/wm-reliability.yml) runs Clippy and compositor, input, KMS, Vulkan, geometry and listener tests on native Linux/Mesa, including operations restricted locally. Logs record capabilities and skips; physical scanout remains unverified.

[Agent VM](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It checks desktop behavior, packages, Vulkan accounting and NixOS sessions. Four-core guests verify branch stress, [hidden-window lifecycle](hidden-workspaces.md) and memory evidence using seeded sources, realized shell closures and serial Cargo builds. KVM is required; physical graphics need [hardware testing](testing.md#hardware).

Track subprocess test scripts as executables. Generating them during parallel tests risks inherited writers and `ETXTBSY`.
