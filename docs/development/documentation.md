# Maintaining documentation

## Structure

`README.md` introduces Stilra. Link each guide from the [docs index](../README.md), directly or through its section.

Under `docs/`, use `usage/` for installation and desktop behavior, `development/` for contributors, `agents/` for agent workflows, `reference/` for machine inputs, `contracts/` for observable guarantees. [Vision](../vision.md) records owner-approved principles.

Give each topic one home. Link [design](design.md) rules instead of repeating them. Add pages only for distinct tasks. No decision records, design notes or "not implemented" plans. Rationale goes in commit messages; unimplemented work is done, not documented.

## Style and size

Lead with the action or purpose. Use plain language, short sections and descriptive headings. Keep common commands, examples, prerequisites and limitations. Link exhaustive details.

Aim for 100–250 words. Maximum **350 whitespace-separated words** including code and Markdown. Only tool inputs [source map](../reference/source-map.md), [trace format](../reference/trace.md) and [profiler rules](../reference/profiler-rules.md) are exempt. Preserve formats and consumers. Before editing a capped page run `just doc-budget <path>` to see words left.

Remove repetition and stale instructions. Never cram or invent abbreviations. At the cap, split into an on-demand page instead of dropping facts; index lines name each section's purpose so agents open only what they need.

## Update and review

- Update owning guides alongside every code, build, configuration or test change. Cover each path via source routes. Record internal changes in the [development log](development-log.md).
- Update references, links, agent routes and consuming tools together. Verify examples against source; `check-docs` matches the [Nix guide](../usage/nix.md)'s unfree list to `flake.nix`. Run `just check-docs` and focused consumer tests.
- The lead reviews clarity, duplication, scope, context cost and whether behavior or only internals changed. Preserve precise contracts and evidence limits.

## Preview a review

Run `just review-size` to compare staged Rust changes with HEAD. Use `--base main` when main is an ancestor to include branch changes. Renames count as deletion and addition. Test paths include `tests/`, `tests.rs` and `*_tests.rs`. Inline tests count with their production files. Components are directories directly under `packages/`.

Optional `Development-Log:` commit trailers suggest entries. Use `--message-file PATH` to include a proposed message. The JSON preview never edits files or satisfies the manual log requirement.
