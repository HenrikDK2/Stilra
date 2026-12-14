# Maintaining documentation

Required for documentation edits; included in agent context.

## Structure

`README.md` introduces Stilra; [docs index](../README.md) routes tasks.

| Home | Purpose |
| --- | --- |
| `docs/usage/` | Installation, everyday commands and desktop behavior |
| `docs/development/` | Contributing, testing and maintenance |
| `docs/agents/` | AI instructions and launcher workflow |
| `docs/reference/` | Exact data consumed by tools |
| `docs/contracts/` | Observable behavior and invariants |
| `docs/decisions/` | Durable rationale and reconsideration conditions |
| `docs/vision.md` | Owner-approved product principles |

Distinguish contracts, behavior, rationale and proposals. One page owns each topic; link instead of repeating. Combine overlaps; add pages only for distinct reader tasks.

## Style and size

- Lead with purpose or action. Use plain language, short paragraphs and descriptive headings.
- Keep common commands, short examples, prerequisites, limitations and details needed for correct use. Link to source for exhaustive options, schemas and implementation details.
- Aim for 100–250 words, preserving precise contracts and evidence limits. `just check-docs` caps guides at **350 whitespace-separated words**, including Markdown and code. This measures words, not tokens.
- Remove repetition and obsolete detail. Never cram text, invent abbreviations or split pages merely to pass.

Only [source map](../reference/source-map.md), [trace format](../reference/trace.md), [profiler rules](../reference/profiler-rules.md) and [benchmark weights](../reference/benchmark-weights.md) are exempt: tools read their data. Preserve formats and consumers; `docs/reference/` is not generally exempt.

## Update and review

1. Every code/build/config/test change must update its owning guide in the same change set. Cover each changed path using source routes; record internal-only changes in the [development log](development-log.md). Remove outdated instructions.
2. Update links, source/test references, agent routes and consuming tools together when paths or headings change.
3. Keep pages reachable from the docs index; load only relevant guides or sections into context.
4. Verify commands and configuration examples against owning source. Run `just check-docs` and targeted tests for changed consumers.
5. Review clarity, duplication, scope and aggregate context cost before acceptance. The lead verifies relevance and distinguishes behavior from internal changes; passing checks cannot replace review. Keep the size guard unless a distinct contract requires a justified exception.
