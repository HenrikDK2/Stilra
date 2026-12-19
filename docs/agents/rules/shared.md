# Shared rules

Applies to every agent.

- **Silent tools:** emit no text between tool calls; write only the final report (owner).
- **Memory & 200k limit:** older bulky tool outputs are masked in outgoing context (full outputs live in `target/agent-records/`). Auto-compaction triggers at 200k (`input + cache.read + cache.write`). Finish, commit WIP, or hand off via `target/stilra/branch.json` before hitting it.
- **Scope:** stay inside the brief. If an external fact is missing, report `BLOCKED <question>`.
- **No stale mentions:** when a rule, decision, name, or number changes, search the whole repo and update every mention in the same change. Never ask the owner; send protected files to `lead`.
