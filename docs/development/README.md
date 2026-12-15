# Development

On x86_64 Linux enable Nix features `nix-command` and `flakes`. The [flake](../../flake.nix) supplies dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
git switch dev
nix develop
just doctor
just build-dev
```

## Everyday workflow

Read [style](coding-style.md), [architecture](architecture.md), [usage](../README.md) and [documentation rules](documentation.md). Use [checks](checks.md), [context](context.md), [performance methodology](performance.md), [`just stress main`](profiling.md#stress-a-branch) and `just --list`.

Start isolated worktrees from fresh `origin/dev`. Confirm focused tests run. Use `just verdict` during code changes or `scripts/dev/dev just verdict` outside Nix. One authorized integrator pushes checked increments to `dev`. If rejected, fetch, reconcile and retest. Never force-push.

Before review, align local `main` with fresh `origin/main`. Run `just gate --changed` on integrated code or `just check-docs` for Markdown alone. Open PRs only from `dev` to `main` once remote `dev` matches the tested commit. Coordinate fixes. Keep parallel work local until merge. Each push retriggers applicable PR checks, including on drafts.

Require passing checks and approvals on the latest revision. Merge by merge commit. Refresh refs. Recreate deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI verification

Verify workflows exclude `dev` pushes. [Native CI](ci-performance.md) uses `nix develop .#ci`.

[Agent policy](../../.github/workflows/agent-policy.yml) checks tooling, context, documentation, profiling, stress, branch isolation and startup diagnostics.

[Portal settings](../../.github/workflows/portal-settings.yml) checks GTK fonts and private D-Bus. Inspect rendering separately.

[DE reliability](../../.github/workflows/de-reliability.yml) tests packages, services and recovery. Vulkan journeys use Bubblewrap and `apparmor-profiles`, retaining logs and captures. On `de-review-*`, guide-only pushes skip DE. Mixed changes and machine-readable references still run. New runs supersede earlier runs per branch or PR. Dispatches remain independent. Cancelled runs never verify a revision.

[WM reliability](../../.github/workflows/wm-reliability.yml) checks Clippy, compositor, input, KMS, Vulkan, geometry and listeners, recording capabilities and skips. [WM pixels](wm-pixels.md) compares frames. Verify scanout on [hardware](testing.md#hardware).

[Agent VM](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It verifies desktop behavior, packages, Vulkan accounting and NixOS sessions. Four-core KVM guests check branch stress, [hidden windows](hidden-workspaces.md) and memory with seeded sources, realized shell closures and serial Cargo builds.

Track executable subprocess tests to avoid parallel `ETXTBSY` failures.
