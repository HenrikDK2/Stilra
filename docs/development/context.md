# Retrieve task context

Find the owning crate in the [source map](../reference/source-map.md). Check its guide in the [docs index](../README.md) and the [layer contracts](architecture.md#contracts).

## Search before reading

Search tracked files for a symbol, narrow to declarations, then inspect the relevant lines and their callers. Use your editor’s Rust language server to distinguish methods with the same name.

```sh
git grep -n -w damage_decoration -- packages/stilra-wm
git grep -n 'fn damage_decoration' -- '*.rs'
sed -n '6,10p' packages/stilra-wm/main/src/render/damage.rs
git grep -n '^## Build profile' -- docs/development
```

## Branch state and records

Use `git status --short --branch` for local edits and `git worktree list` for active checkouts. Compare committed changes with `git diff origin/dev...HEAD`. Include staged and unstaged edits with `git diff origin/dev` when the branch contains the current base. Inspect untracked files separately.

Check the [session-lock contract](../contracts/session-lock.md) for lock-screen, session-lock and lock-watch changes. For packaging changes in `nix/lib/component-source.nix` or `tools/dev/src/checks/package_source`, check [Nix packaging](nix-packaging.md).

Cargo queries use current workspace members, targets and configuration. The dev shell cache stores environment changes and reconstructs inherited variables from the caller.
