@AGENTS.md

## Agent model selection

When launching agents, workers included, choose the model automatically from the task. Always pass the family alias so the latest version is used; never pin a model ID or version. Never leave the model unset, since agents otherwise inherit the launcher's model.

- `haiku`: automation and mechanical work: running scripts, routine checks, formatting, renames, and documentation or instruction edits.
- `sonnet`: the default for everyday work: bug fixes, including finding their cause, small features and well-scoped code changes.
- `opus`: only clearly hard work: large or cross-component redesigns, architecture and design, full audits, and bugs a `sonnet` attempt failed to fix.

Pick the lowest level that can do the task. When unsure, use `sonnet`.
