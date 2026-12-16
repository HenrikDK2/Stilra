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

Start isolated worktrees from fresh `origin/dev`. Confirm focused tests run. Agents run only targeted local checks; [checks](checks.md) lists what PR CI runs. One authorized integrator pushes checked increments to `dev`. If rejected, fetch, reconcile and retest. Never force-push.

Before review, align local `main` with fresh `origin/main`. Run `just check-docs` for Markdown alone. Open PRs only from `dev` to `main` once remote `dev` matches the tested commit. Coordinate fixes. Keep parallel work local until merge. Each push retriggers applicable PR checks, including on drafts.

Require passing checks and approvals on the latest revision. Merge by merge commit. Refresh refs. Recreate deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI verification

Verify workflows exclude `dev` pushes. [Native CI](ci-performance.md) uses `nix develop .#ci`.

[Agent policy](../../.github/workflows/agent-policy.yml) checks tooling, context, documentation, profiling, stress, branch isolation and startup diagnostics.

[Portal settings](../../.github/workflows/portal-settings.yml) checks GTK fonts and private D-Bus. Inspect rendering separately.

[DE reliability](../../.github/workflows/de-reliability.yml) checks packages, services and recovery. In Nix, `just smoke-de` checks selected journeys against compiled catalogs using Bubblewrap. `--list` previews candidates. CI retains logs and captures. Guide-only pushes skip DE on `de-review-*`. New runs supersede branch or PR checks. Dispatches stay independent. Cancelled runs do not verify revisions.

[WM reliability](../../.github/workflows/wm-reliability.yml) checks Clippy, compositor, input, KMS, Vulkan, geometry and listeners, recording capabilities and skips. [WM pixels](wm-pixels.md) compares frames. Verify scanout on [hardware](testing.md#hardware); release owners run [hardware checks](hardware-checks.md).

[Flaky tests](../../.github/workflows/flaky-tests.yml) reruns unit tests nightly, non-blocking.

[Agent VM](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm` and `agent-vm-*` pushes. It verifies desktop behavior, packages, Vulkan accounting and NixOS sessions. Four-core KVM guests check branch stress, [hidden windows](hidden-workspaces.md) and memory with seeded sources, realized shell closures and serial Cargo builds.

Track executable subprocess tests to avoid parallel `ETXTBSY` failures.
