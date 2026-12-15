# Development

On x86_64 Linux, enable Nix features `nix-command` and `flakes`. The [flake](../../flake.nix) supplies dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
just doctor
just build-dev
```

Work from the repository root. Check dependencies before building the compositor.

Measure branches with [`just stress main`](profiling.md#stress-a-branch).

## Everyday workflow

1. Read [coding style](coding-style.md), [architecture](architecture.md) and relevant [usage guides](../README.md).
2. Make a focused change. Follow [documentation maintenance](documentation.md). Confirm targeted filters run the intended tests.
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

[DE reliability](../../.github/workflows/de-reliability.yml) checks desktop packages, services and recovery. Private Vulkan journeys use Ubuntu Bubblewrap and `apparmor-profiles`, retaining logs and captures for every case.

On `de-review-*`, guide-only pushes skip DE. Mixed changes and machine-readable references still run. New runs supersede older ones on the same branch or PR. Manual dispatches stay independent. Cancellation never verifies a revision.

[WM reliability](../../.github/workflows/wm-reliability.yml) runs Clippy and compositor, input, KMS, Vulkan, geometry and listener tests on native Linux/Mesa, including operations restricted locally. Logs record capabilities and skips; physical scanout remains unverified.

[Agent VM](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It checks desktop behavior, packages, Vulkan accounting and NixOS sessions. Four-core guests verify branch stress, [hidden-window lifecycle](hidden-workspaces.md) and memory evidence using seeded sources, realized shell closures and serial Cargo builds. KVM is required; physical graphics need [hardware testing](testing.md#hardware).

Track subprocess test scripts as executables. Generating them during parallel tests risks inherited writers and `ETXTBSY`.
