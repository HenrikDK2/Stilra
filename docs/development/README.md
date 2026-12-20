# Development

On x86_64 Linux enable Nix features `nix-command` and `flakes`. The [flake](../../flake.nix) supplies dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
git switch dev
git submodule update --init -- .agent-harness
nix develop
just doctor
just build-dev
```

## Everyday workflow

Read [style](coding-style.md), [architecture](architecture.md), [usage](../README.md) and [documentation rules](documentation.md). Use [checks](checks.md), [context](context.md), [performance methodology](performance.md), [`just stress main`](profiling.md#stress-a-branch) and `just --list`.

Start isolated worktrees from fresh `origin/dev`. Initialize the [pinned agent harness](agent-harness.md) in each. One authorized integrator pushes checked increments to `dev`. If rejected, fetch, reconcile and retest. Never force-push.

Before review, align local `main` with fresh `origin/main`. Run `just check-docs` for Markdown alone. Release: advance `staging` from `dev`; open PRs only from `staging` to `main` once remote `staging` matches the tested commit. `staging` gates `main`. Coordinate fixes. Keep parallel work local until merge. CI runs only on `staging` pushes; PR checks reuse that run on the same commit.

Require passing checks and approvals on latest revision. Merge by merge commit. Refresh refs. Recreate deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI verification

[CI](../../.github/workflows/ci.yml) is one pipeline on `staging` pushes and manual dispatch; [its jobs and costs](ci-performance.md) use `nix develop .#ci` where needed. Jobs cover docs, policy, lints, tool and desktop tests, packages, portal settings, `just smoke-de` journeys in Bubblewrap, compositor reliability (Vulkan on Nix Mesa; apt's lacks semaphore fds), [WM pixels](wm-pixels.md), NixOS sessions, advisories and fuzzing. Verify scanout on [hardware](testing.md#hardware); owners run [hardware checks](hardware-checks.md).

A daily [drift run](upstream-pins.md) checks hand-written upstream ABIs against newer nixpkgs. Docs-only pushes run only the docs checks. A running pipeline is never cancelled: a newer push waits and replaces any older waiting one. The final `ci` job gates promotion to main.

[Flaky tests](../../.github/workflows/flaky-tests.yml) reruns unit tests nightly on `staging`, non-blocking.

The [stress VM](testing.md) (branch stress, [hidden windows](hidden-workspaces.md), memory) is not in CI.

[Hardening checks](hardening.md): fuzzing, sanitizers, advisories.

[Build speed ledger](build-speed.md): measured linker, profile and debug-info options.

Track subprocess-executing tests to avoid parallel `ETXTBSY` failures.
