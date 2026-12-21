# Agent harness setup

Stilra pins [agent-harness](https://github.com/HenrikDK2/agent-harness) as a Git submodule. In each new worktree and after pulling a changed pin, run from the repository root:

```sh
git submodule update --init -- .agent-harness
.agent-harness/bin/harness-doctor
python3 bin/tests/branch.py
just check-docs
```

The shims `bin/agent` and `bin/branch` search the current checkout, the main worktree, then the user installation. `bin/peek` is an alias for `bin/agent read`, `find` and `outline`. Successful fallback can hide an uninitialized submodule. Stilra's `check-harness` and documentation checks need a clean local checkout at the recorded revision.

## Working in Stilra

Start at [AGENTS.md](../../AGENTS.md). Read the upstream rules and role, then the [Stilra overlays](../agents/README.md). Keep local additions in the project rules, roles and checklists. Submit reusable changes upstream. Editing the submodule in place interferes with updates.

The lead assigns work and review by band. Workers run cheap checks and provide exact commits to independent reviewers and the runner. The runner batches compiled tests and benchmarks in a warm workspace. See [branch tracking](agent-tools.md), [reading code](context.md) and [quality gates](quality-gates.md).

## Updating the pin

Use `AGENT_HARNESS_NO_SYNC=1` for reproducible sessions. Session-start sync can advance a clean harness checkout. OpenCode skips automatic pulls for submodules. Use `git submodule status -- .agent-harness` to spot drift. A leading `+` means the checkout differs from the index.

For an intentional update, run `.agent-harness/install.sh --update` from a clean project root. Review upstream changes and the refreshed `.opencode/compact/` copy. Check the shims, hooks, profiles and overlays against the new version. Stage the submodule pin and companion changes together, rerun the checks above and `just tool check-harness`, and review the staged diff before committing.
