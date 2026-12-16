# Maintaining documentation

## Structure

`README.md` introduces Stilra. Link each guide from the [docs index](../README.md), directly or through its section.

Under `docs/`, use `usage/` for installation and desktop behavior, `development/` for contributors, `agents/` for agent workflows, `reference/` for machine inputs, `contracts/` for observable guarantees. [Vision](../vision.md) records owner-approved principles.

## Rules

- Give each topic one owning page; link it, including [design](design.md), never restate.
- Replace a rule that a check enforces with a pointer to that check.
- Omit history, changelog prose and rationale essays. No decision records, design notes or "not implemented" plans: rationale goes in commit messages; unimplemented work is done, not documented.
- Delete stale or duplicated text in every page you touch. Add pages only for distinct tasks.

## Style and size

Lead with the action or purpose. Use plain language, short imperative sentences and descriptive headings. Keep common commands, examples, prerequisites and limitations. Link exhaustive details.

Caps are maximums, not targets: aim for 100–250 words, maximum **350 whitespace-separated words** including code and Markdown. Only tool inputs [source map](../reference/source-map.md), [trace format](../reference/trace.md) and [profiler rules](../reference/profiler-rules.md) are exempt. Preserve formats and consumers. Run `just doc-budget <path>` to see words left.

Never cram or invent abbreviations. At the cap, split into an on-demand page; index lines name each section's purpose.

## Update and review

- Update owning guides alongside every code, build, configuration or test change. Cover each path via source routes. Record internal changes in the [development log](development-log.md).
- Update references, links, agent routes and consuming tools together. Verify examples against source; `check-docs` matches the [Nix guide](../usage/nix.md)'s unfree list to `flake.nix`. Run `just check-docs` and focused consumer tests.
- The lead reviews clarity, duplication, scope, context cost and whether behavior or only internals changed.

## Preview a review

Run `just review-size` to compare staged Rust changes with HEAD. Use `--base main` when main is an ancestor to include branch changes. Renames count as deletion and addition. Test paths include `tests/`, `tests.rs` and `*_tests.rs`. Inline tests count with their production files. Components are directories directly under `packages/`.

Optional `Development-Log:` commit trailers suggest entries. Use `--message-file PATH` to include a proposed message. The JSON preview never edits files or satisfies the manual log requirement.
