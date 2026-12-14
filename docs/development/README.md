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

Run commands from the repository root. `just doctor` checks dependencies;
`just build-dev` builds the development compositor.

For repeated branch measurements, use `just stress main`; see [stress profiling](profiling.md#stress-a-branch) for refs, options and saved results.

## Everyday workflow

1. Read the [coding style](coding-style.md), [architecture](architecture.md) and relevant [usage guide](../README.md).
2. Make a focused change and update its documentation. Follow the mandatory [documentation maintenance rules](documentation.md).
3. Run `just verdict` while iterating and `just gate --changed` before submitting code. For Markdown-only changes, run `just check-docs`.

Use [checks](checks.md) to choose coverage, [context retrieval](context.md) to find guidance, and `just --list` to discover commands. For optimization, follow [performance methodology](performance.md). Run outside the shell with `scripts/dev/dev just verdict`.

For an isolated headless compositor:

```sh
just session start
just session dump
just session stop
```

`dump` prints the captured frame's path. These sessions require the [test sandbox prerequisites](testing.md#harness).

## CI verification

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks tooling, agent context, documentation, profiling contracts, stress fixtures, branch isolation and startup diagnostics on pull requests.

The [Portal settings workflow](../../.github/workflows/portal-settings.yml) tests GTK font settings and private D-Bus responses. Rendering needs visual inspection.

The [DE reliability workflow](../../.github/workflows/de-reliability.yml) checks desktop
packages, shared services, file recovery, archive retry, screenshot cancellation
and priority reporting. Private Vulkan journeys use
Ubuntu's Bubblewrap and `apparmor-profiles` policy; all cases run, preserving logs
and available captures.
Physical devices and real PAM/session integration need separate validation.

The [Portal settings workflow](../../.github/workflows/portal-settings.yml) verifies GTK font responses and the private D-Bus journey. Application rendering needs visual inspection.

The [WM reliability workflow](../../.github/workflows/wm-reliability.yml) runs Clippy and compositor, input, KMS, Vulkan, geometry and listener tests on native Linux with Mesa. It covers operations restricted in agent sandboxes. Logs retain device capabilities and skips; physical scanout remains separate.

The [Agent VM workflow](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It checks desktop behavior, packages, Vulkan accounting and a NixOS session. A four-core VM verifies branch stress, [hidden-window lifecycle](hidden-workspaces.md) and memory evidence. Guests use seeded sources, realized shell closures and serial Cargo builds. CI requires KVM; physical graphics require [hardware testing](testing.md#hardware).

Subprocess test scripts are tracked executables. Avoid generating them during parallel tests: another child can temporarily inherit a writer and cause `ETXTBSY`.
