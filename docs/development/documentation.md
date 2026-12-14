# Maintaining documentation

These rules are required for every edit to `README.md` or `docs/`. Agent context includes this guide automatically.

## Structure

`README.md` introduces Stilra; [docs/README.md](../README.md) routes readers by task.

| Home | Purpose |
| --- | --- |
| `docs/usage/` | Installation, everyday commands and desktop behavior |
| `docs/development/` | Contributing, testing and maintenance |
| `docs/reference/` | Exact data consumed by tools |

Give each topic one owning page. Link to it instead of repeating its instructions. Combine overlapping pages; add a page only for a distinct reader task.

## Style and size

- Start with the purpose or action. Use plain language, short paragraphs and descriptive headings.
- Keep common commands and short examples needed for the task. Link to source for exhaustive options, schemas and implementation details.
- Preserve prerequisites, limitations and details needed to use a feature correctly.
- Aim for 100–250 words. `just check-docs` caps guides at **350 whitespace-separated words**, including Markdown and code. This is a simple size guard, not an exact token count.
- Cut repetition and obsolete detail. Do not cram text, invent abbreviations or split pages merely to pass the limit.

Only [source map](../reference/source-map.md), [trace format](../reference/trace.md), [profiler rules](../reference/profiler-rules.md) and [benchmark weights](../reference/benchmark-weights.md) are exempt because tools read their data. Preserve their formats and consumers; the reference directory is not a general exemption.

## Update and review

1. Update the owning guide with the change; remove outdated instructions.
2. If paths or headings change, update links, source/test references, agent routes and consuming tools together.
3. Keep every page reachable from the docs index. Load only relevant guides or sections into agent context.
4. Check commands against source. Run `just check-docs` and targeted tests for changed consumers.
5. Review clarity, duplication and scope before acceptance. Passing the size check alone does not establish useful documentation.
