# Maintaining documentation

Required for every documentation edit; automatically included in agent context.

## Structure

`README.md` introduces Stilra; [docs/README.md](../README.md) routes readers by task.

| Home | Purpose |
| --- | --- |
| `docs/usage/` | Installation, everyday commands and desktop behavior |
| `docs/development/` | Contributing, testing and maintenance |
| `docs/agents/` | AI instructions and launcher workflow |
| `docs/reference/` | Exact data consumed by tools |
| `docs/contracts/` | Observable behavior and invariants |
| `docs/decisions/` | Durable rationale and reconsideration conditions |
| `docs/vision.md` | Owner-approved product principles |

Distinguish contracts, behavior, rationale and proposals. Give each topic one owning page. Link to it instead of repeating its instructions. Combine overlapping pages; add a page only for a distinct reader task.

## Style and size

- Start with the purpose or action. Use plain language, short paragraphs and descriptive headings.
- Keep common commands and short examples needed for the task. Link to source for exhaustive options, schemas and implementation details.
- Preserve prerequisites, limitations and details needed to use a feature correctly.
- Aim for 100–250 words; retain precise contracts and evidence limits. `just check-docs` caps guides at **350 whitespace-separated words**, including Markdown and code. This guards size, not tokens.
- Cut repetition and obsolete detail. Do not cram text, invent abbreviations or split pages merely to pass the limit.

Only [source map](../reference/source-map.md), [trace format](../reference/trace.md), [profiler rules](../reference/profiler-rules.md) and [benchmark weights](../reference/benchmark-weights.md) are exempt because tools read their data. Preserve their formats and consumers; the reference directory is not a general exemption.

## Update and review

1. Update the owning guide with the change; remove outdated instructions.
2. If paths or headings change, update links, source/test references, agent routes and consuming tools together.
3. Keep every page reachable from the docs index. Load only relevant guides or sections into agent context.
4. Check commands and configuration examples against their owning source. Run `just check-docs` and targeted tests for changed consumers.
5. Review clarity, duplication and scope before acceptance. Review aggregate context cost; keep the size guard unless a distinct contract requires a justified exception.
