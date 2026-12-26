# Maintaining documentation

Rules for writing and updating these pages.

## Structure

`README.md` introduces Stilra. Link each guide from the [docs index](../README.md), directly or through its section. Under `docs/`: `usage/` (installing and using), `development/` (contributors), `agents/` ([harness extensions](agent-harness.md)), `reference/` (machine inputs), `contracts/` (observable guarantees). [Vision](../vision.md) records owner-approved principles.

## Rules

- Give each topic one owning page. Link to it, for example [design](design.md); never restate it.
- Replace a rule that a check enforces with a pointer to that check.
- Omit history, changelog prose and rationale essays. No decision records, design notes or "not implemented" plans: rationale goes in commit messages; unimplemented work is done, not documented.
- Delete stale or duplicated text in touched pages. Add pages only for distinct tasks.

## Style and size

Lead with the action. Use plain, short sentences and descriptive headings. Keep common commands, examples and limitations; link details.

Caps are maximums, not targets: aim for 100–250 words, warn at 340, maximum **400 whitespace-separated words** including code and Markdown (see `.agent-harness/docs/agents/rules/doc-audit.md`). The exemptions are the [audit roadmap](../roadmap.md) and three tool inputs, [source map](../reference/source-map.md), [trace format](../reference/trace.md) and [profiler rules](../reference/profiler-rules.md). Only the exact path `docs/roadmap.md` is exempt for the audit. Link and reachability checks still apply. `just doc-budget <path>` shows words left.

Never cram or invent abbreviations. At 340 words, compress or split into a focused sibling page; index lines name each section's purpose.

## Update and review

- Update owning guides alongside every code, build, configuration or test change. Log internal changes in the [development log](development-log.md).
- Update references, links, agent routes and consuming tools together. `check-docs` matches the [Nix guide](../usage/nix.md)'s unfree list to `flake.nix`. Run `just check-docs` and focused consumer tests.
- The lead reviews clarity, duplication, scope, context cost and whether behavior or only internals changed.

## Preview a review

`just review-size` compares staged Rust changes to HEAD. Use `--base main` when main is an ancestor to include branch changes. Renames count as deletion plus addition. Test paths include `tests/`, `tests.rs` and `*_tests.rs`. Inline tests count with their production files. Components are `packages/` subdirectories.

`Development-Log:` commit trailers suggest entries; `--message-file PATH` adds a proposed message. The JSON preview never edits files or satisfies the manual log requirement.
