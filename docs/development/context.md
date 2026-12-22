# Retrieve task context

Find and read only the code and docs a task needs. Follow the [agent entrypoint](../../AGENTS.md) and [Stilra overlays](../agents/README.md) after [initializing the harness](agent-harness.md). Open additional pages as needed through the [docs index](../README.md).

## Search before reading

Search first, then narrow the query or read the exact line span. The harness caps output at 8,000 bytes. Reads use inclusive, one-based line numbers.

```sh
bin/agent find damage_decoration packages/stilra-wm
bin/agent outline packages/stilra-wm/main/src/render/damage.rs
bin/agent read packages/stilra-wm/main/src/render/damage.rs 6-10
bin/diff dev packages/stilra-wm/main/src/render/damage.rs
```

For repeated questions, build the harness index with `bin/agent index refresh .`, then use `symbol`, `section`, `context` and `callers`. See `.agent-harness/docs/guides/agent/README.md`.

Use [Stilra's Rust tool](devtools.md) for indexed definitions, references and Markdown sections.

```sh
tools/devtools/dev-env peek symbol damage_decoration
tools/devtools/dev-env peek uses damage_decoration
tools/devtools/dev-env peek section docs/development/checks.md Checks
```

## Branch state and records

- Use `bin/branch status` for the current branch's design contract and review history. See [agent tools](agent-tools.md) for other branches.
- Find masked OpenCode output in the main worktree's `target/agent-records/`.
- Check the [session-lock contract](../contracts/session-lock.md) for lock-screen, session-lock and lock-watch changes. For packaging changes in `nix/lib/component-source.nix` or `tools/dev/src/checks/package_source`, check [Nix packaging](nix-packaging.md).
