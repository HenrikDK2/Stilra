# Shared rules

Applies to every agent.

- **Silent tools:** emit no text between tool calls; write only the final report.
- **Memory & 200k limit:** older bulky tool outputs are masked in outgoing context (full outputs live in `target/agent-records/`). Auto-compaction triggers at 200k (`input + cache.read + cache.write`). Finish, commit WIP, or hand off via `target/stilra/branch.json` before hitting it.
- **Scope:** stay inside the brief. Workers do not spawn sub-helpers unless explicitly authorized in their brief; `lead` sizes shards upfront. If an external fact is missing, report `BLOCKED <question>`.
- **No stale mentions:** when a rule, decision, name, or number changes, search the whole repo and update every mention in the same change. Escalate protected files to `lead`.
