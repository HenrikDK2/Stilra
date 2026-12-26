# Retrieve task context

Find and read only the code and docs a task needs. Follow the [agent entrypoint](../../AGENTS.md) and [Stilra overlays](../agents/README.md) after [initializing the harness](agent-harness.md). Open additional pages as needed through the [docs index](../README.md).

## Search before reading

Search first, then narrow the query or read the exact line span. The harness caps output at 8,000 bytes. Reads use inclusive, one-based line numbers.

```sh
bin/agent find damage_decoration packages/stilra-wm
bin/agent outline packages/stilra-wm/main/src/render/damage.rs
bin/agent read packages/stilra-wm/main/src/render/damage.rs 6-10
just run git diff dev -- packages/stilra-wm/main/src/render/damage.rs
```

For definitions, uses and Markdown sections, query the harness index. The first query builds it. Rust needs the parser in the development shell; without it, results are guesses.

```sh
tools/scripts/dev/dev bin/agent symbol damage_decoration . --source
tools/scripts/dev/dev bin/agent around State.lock_surface_id --scope packages/stilra-wm
bin/agent section 'Build profile' docs/development --preview
```

`around` prints a definition and every line that uses it. Methods are named `Type.method`. `bin/agent help` lists the other queries, such as `callers`, `impact` and `diff`. The [upstream guide](https://github.com/HenrikDK2/agent-harness/blob/main/docs/guides/agent/README.md) explains them.

## Branch state and records

- Use `bin/agent branch status` for the current branch's design contract and review history. See the [branch ledger](branch-ledger.md) for other branches.
- Find masked OpenCode output in the main worktree's `target/agent-records/`.
- Check the [session-lock contract](../contracts/session-lock.md) for lock-screen, session-lock and lock-watch changes. For packaging changes in `nix/lib/component-source.nix` or `tools/dev/src/checks/package_source`, check [Nix packaging](nix-packaging.md).

Cargo queries use current workspace members, targets and configuration. The dev shell cache stores environment changes and reconstructs inherited variables from the caller.
