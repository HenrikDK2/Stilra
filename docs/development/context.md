# Retrieve task context

Start with the [agent entrypoint](../../AGENTS.md), [shared rules](../agents/rules/shared.md), and your role prompt in [agent guide](../agents/README.md). Open additional pages only as needed through the [docs index](../README.md).

## Peek before reading

Use `bin/peek` and `bin/diff` ([developer tools](devtools.md)) instead of reading whole files:

```sh
bin/peek outline packages/stilra-wm/main/src/render
bin/peek symbol Compositor::render
bin/peek uses Compositor::render
bin/peek find "damage rect"
bin/peek section docs/development/checks.md Checks
bin/diff dev packages/stilra-wm/main/src/render/mod.rs
```

- Search first, then read tight line ranges (`offset`/`limit`). Never read a file >400 lines whole or reread an unchanged file.
- `bin/peek` output is capped (`cut:` marks omissions); narrow the query or read the exact line span.

## Branch state and records

- Track per-worktree branch state and design contracts in `target/stilra/branch.json` via `bin/branch` ([agent tools](agent-tools.md)) instead of forwarding raw transcripts.
- Bulky tool outputs masked from model context remain searchable on disk in `target/agent-records/`.
- Lock-screen, session-lock, and lock-watch changes must check the [session-lock contract](../contracts/session-lock.md); packaging changes (`nix/lib/component-source.nix`, `tools/dev/src/checks/package_source`) must check [Nix packaging](nix-packaging.md).
