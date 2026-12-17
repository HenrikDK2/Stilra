# Retrieve task context

Use this workflow to give an agent the guidance for its task. Start with the
[agent entrypoint](../../AGENTS.md); use only its assigned role.

## Choose what to read

```sh
just agent-context worker --list packages/stilra-wm/main/src/render
just agent-context worker --explain packages/stilra-wm/main/src/render
```

`--list` identifies required documents; it does not prove they were read.
`--explain` shows selection reasons, fingerprints and aggregate costs. Bytes and
words are size measures, not model token counts.

Choose precise source paths. Directory selectors include descendant routes and
can pull in large reference tables. Add `--area ui` for visual or interaction
work and `--area performance` for optimization; recompute whenever scope changes. Use `just layout WORD`, `just ctx` (`show NAME` is the definition lookup, `impact NAME` the callers) and
`just section FILE HEADING` for further retrieval instead of following every link.

Exact source routes add owning guides without replacing directory guidance;
`nix/lib/component-source.nix` and `tools/dev/src/checks/package_source` also select
[Nix packaging](nix-packaging.md).

Lock-screen, session-lock and lock-watch routes also select the
[session-lock contract](../contracts/session-lock.md).

## Supply the first packet

```sh
just agent-context worker --session render-a \
  --manifest .target/agent-context/render-a.json \
  packages/stilra-wm/main/src/render
```

Supply the complete output as instructions. The manifest records the exact
source fingerprints; saving it cannot establish that the agent received or read
the output. Keep manifest files under `.target/agent-context/`.

## Continue the same task

After confirming delivery and reading, reuse that agent's session label and
manifest:

```sh
just agent-context worker --session render-a \
  --since .target/agent-context/render-a.json \
  --manifest .target/agent-context/render-a.json \
  packages/stilra-wm/main/src/render
```

Every required source is checked again. Only new or changed documents are emitted;
earlier guidance remains required. Keep the updated manifest for later scope
changes. `--since` with `--explain` previews the costs without updating it.

Use a fresh packet and session label for another agent/task or when compaction
has discarded the earlier bodies. Every new user request still requires fresh
initialization; a manifest does not replace it.

To bound delivery, add `--max-bytes N`. It counts the complete emitted UTF-8 packet,
including headings, and fails instead of truncating guidance. Metadata modes
(`--list`, `--explain`) cannot write manifests or enforce this delivery limit.
