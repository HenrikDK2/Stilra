# Development

Set up a checkout and follow the branch and CI rules. You need x86_64 Linux with the Nix features `nix-command` and `flakes`; the [flake](../../flake.nix) supplies dependencies.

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

## Before you change code

Read [style](coding-style.md), [architecture](architecture.md), [usage](../README.md) and [documentation rules](documentation.md). The [tool index](tool-index.md) lists commands for checks, tests and performance.

## Branches and pushing

- Start isolated worktrees from fresh `origin/dev`. Initialize the [pinned agent harness](agent-harness.md) in each.
- One authorized integrator pushes checked increments to `dev`. If a push is rejected, fetch, reconcile and retest. Never force-push.
- Keep parallel work local until merge. Coordinate fixes.

## Review and release

- Before review, align local `main` with fresh `origin/main`. For Markdown-only changes, run `just check-docs`.
- Release: advance `staging` from `dev`. `staging` gates `main`.
- Open PRs only from `staging` to `main`, once remote `staging` matches the tested commit.
- Require passing checks and approvals on the latest revision. Merge by merge commit, then refresh refs.
- Recreate a deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI verification

[CI](../../.github/workflows/ci.yml) is one pipeline, run on `staging` pushes and manual dispatch; PR checks reuse that run on the same commit. [Its jobs and costs](ci-performance.md) use `nix develop .#ci` where needed.

Jobs cover docs, policy, lints, tool and desktop tests, packages, portal settings, `just smoke-de` journeys in Bubblewrap, compositor reliability (Vulkan on Nix Mesa; apt's lacks semaphore fds), [WM pixels](wm-pixels.md), NixOS sessions, advisories and fuzzing.

- Docs-only pushes run only the docs checks.
- A running pipeline is never cancelled: a newer push waits and replaces any older waiting one.
- The final `ci` job gates promotion to main.

Outside this pipeline:

- Verify scanout on [hardware](testing.md#hardware); owners run [hardware checks](hardware-checks.md).
- A daily [drift run](upstream-pins.md) checks hand-written upstream ABIs against newer nixpkgs.
- [Flaky tests](../../.github/workflows/flaky-tests.yml) reruns all tests nightly on `staging`, non-blocking.
- The [stress VM](testing.md) (branch stress, [hidden windows](hidden-workspaces.md), memory) is not in CI.

See also [hardening checks](hardening.md) (fuzzing, sanitizers, advisories) and the [build speed ledger](build-speed.md) (measured linker, profile and debug-info options).

Track subprocess-executing tests to avoid parallel `ETXTBSY` failures.
