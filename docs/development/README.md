# Development

Set up a checkout and follow the branch and CI rules. You need x86_64 Linux with the Nix features `nix-command` and `flakes`; the [flake](../../flake.nix) supplies dependencies.

## Get started

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
git switch dev
nix develop
just doctor
just build-dev
```

Use `just --list` for everyday commands and `just commands` for the full catalog. Run `just affected` after editing to test the change.

When entering a worktree, `nix develop` skips Cargo cache seeding if the linker path depends on the checkout. Otherwise [seed-target](../../tools/scripts/dev/seed-target) stages each donor separately and installs only reusable units.

## Before you change code

Read [style](coding-style.md), [architecture](architecture.md), [usage](../README.md) and [documentation rules](documentation.md). Commands: [tool index](tool-index.md).

## Branches and pushing

- Start isolated worktrees from fresh `origin/dev`.
- One authorized integrator pushes checked increments to `dev`. If a push is rejected, fetch, reconcile and retest. Never force-push.
- Keep parallel work local until merge. Coordinate fixes.

## Review and release

- Before review, align local `main` with fresh `origin/main`. For Markdown-only changes, run `just check-docs`.
- Release: advance `staging` from `dev`. `staging` gates `main`.
- Open PRs only from `staging` to `main`, once remote `staging` matches the tested commit.
- Require passing checks and approvals on the latest revision. Merge by merge commit, then refresh refs.
- Recreate a deleted `dev` at `origin/main` or fast-forward it. If `dev` advanced, merge `origin/main` and retest.

[Sandbox sessions](testing.md#harness) use `just session start`, `just session dump` (frame path) and `just session stop`.

## CI

[What CI runs](ci.md) on `dev` and `staging`. See also [hardening checks](hardening.md) and the [build speed ledger](build-speed.md).

Track subprocess-executing tests to avoid parallel `ETXTBSY` failures.
