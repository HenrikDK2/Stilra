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

Start isolated worktrees from fresh `origin/dev`. One authorized integrator pushes checked increments to `dev`. If rejected, fetch, reconcile and retest. Never force-push.

Before review, align local `main` with fresh `origin/main`. Run `just check-docs` for Markdown alone. Release: advance `staging` from `dev`; open PRs only from `staging` to `main` once remote `staging` matches the tested commit. `staging` gates `main`. Coordinate fixes. Keep parallel work local until merge. CI runs only on `staging` pushes; PR checks reuse that run on the same commit.

Require passing checks and approvals on latest revision. Merge by merge commit. Refresh refs. Recreate deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI verification

[Dev checks](../../.github/workflows/dev-checks.yml) runs rustfmt, Python lint and docs on `staging` pushes. [Native CI](ci-performance.md) uses `nix develop .#ci`.

[Agent policy](../../.github/workflows/agent-policy.yml) checks tooling, context, documentation, profiling, stress and branch isolation.

[Portal settings](../../.github/workflows/portal-settings.yml) checks GTK fonts and private D-Bus. Inspect rendering separately.

[DE reliability](../../.github/workflows/de-reliability.yml) checks packages, services and recovery. In Nix, `just smoke-de` checks selected journeys against compiled catalogs using Bubblewrap. CI retains logs and captures. Guide-only pushes skip DE. New runs supersede earlier runs on the same ref. Dispatches stay independent. Cancelled runs verify nothing.

[WM reliability](../../.github/workflows/wm-reliability.yml) checks Clippy, compositor, input, KMS, Vulkan (on Nix Mesa; apt's lacks semaphore fds), geometry and listeners, recording capabilities and skips. [WM pixels](wm-pixels.md) compares frames. Verify scanout on [hardware](testing.md#hardware); owners run [hardware checks](hardware-checks.md).

[Flaky tests](../../.github/workflows/flaky-tests.yml) reruns unit tests nightly on `staging`, non-blocking.

[Agent VM](../../.github/workflows/agent-vm.yml) runs manually or on `staging` pushes. It verifies desktop behavior, packages, Vulkan and NixOS sessions. The [stress VM](testing.md) (branch stress, [hidden windows](hidden-workspaces.md), memory) is not in CI.

[Hardening checks](hardening.md): fuzzing, sanitizers, advisories.

Track subprocess-executing tests to avoid parallel `ETXTBSY` failures.
