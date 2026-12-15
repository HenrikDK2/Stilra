@AGENTS.md

## Agent model selection

When launching agents, workers included, choose the model automatically from the task. Always pass the family alias so the latest version is used; never pin a model ID or version. Never leave the model unset, since agents otherwise inherit the launcher's model.

- `haiku`: automation and simple mechanical work: running scripts, routine checks, formatting, renames and simple documentation changes.
- `sonnet`: easy tasks that need some judgment: small, well-scoped code changes and bug fixes with a known cause.
- `opus`: harder tasks: unknown causes, cross-component changes, design, audits and reviews.

Pick the lowest level that can do the task reliably.
