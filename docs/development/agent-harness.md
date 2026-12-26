# Agent harness setup

Install and update the shared agent rules. Stilra pins [agent-harness](https://github.com/HenrikDK2/agent-harness) as a Git submodule. In each new worktree and after pulling a changed pin, run from the repository root:

```sh
git submodule update --init -- .agent-harness
.agent-harness/bin/agent harness doctor
python3 tools/devtools/tests/branch.py
just check-docs
```

`bin/agent` is the only project shim. It locates the harness in this worktree, the main checkout or the user configuration. Successful fallback can hide an uninitialized submodule. Stilra's `check-harness` and documentation checks need a clean local checkout at the recorded revision.

## Working in Stilra

Start at [AGENTS.md](../../AGENTS.md). Read the upstream rules and role, then the [Stilra overlays](../agents/README.md). Keep local additions in the project rules, roles and checklists. Submit reusable changes upstream. Editing the submodule in place interferes with updates.

The lead assigns work and review by band. Workers run cheap checks and provide exact commits to independent reviewers and the runner. The runner batches compiled tests and benchmarks in a warm workspace. See [branch tracking](branch-ledger.md), [reading code](context.md) and [quality gates](quality-gates.md).

T3 Code reads `worktreeSubmodules` in `t3.json` to populate the harness in new worktrees and loads `grill-me` from `.agents/skills/grill-me`. Claude Code loads role shims in `.claude/agents/` that point to shared rules and Stilra overlays.

## Updating the pin

Use `AGENT_HARNESS_NO_SYNC=1` for reproducible sessions. The Claude session-start hook fetches a missing checkout first, as in fresh cloud clones. Session-start sync can advance a clean harness checkout. OpenCode skips automatic pulls for submodules. Use `git submodule status -- .agent-harness` to spot drift. A leading `+` means the checkout differs from the index.

For an intentional update, run the current upstream `install.sh --update` from a clean project root. It moves the pin, refreshes `.opencode/compact/` and reports drift. Review upstream changes and check `lib/requirements.txt` against the development shell's Rust parser versions. Stage the pin and companion files together, then run `just tool check-harness`, which also runs the pinned doctor. Stilra’s agent guides follow the [documentation limit](documentation.md#style-and-size).
