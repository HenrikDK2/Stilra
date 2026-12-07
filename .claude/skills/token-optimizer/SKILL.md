---
name: token-optimizer
description: Measure recent agent sessions and implement distinct token savings.
---

# Token optimizer

Default window 4 hours. List modified Claude lead/subagent transcripts and Codex rollouts in `/tmp/token-optimizer-paths.txt`. Use one `token-opt-<mmdd>` worktree unless owner specifies a count. With multiple agents, split read-only analysis and give edits to one owner.

Use `measure.py` on read-only sessions, scratch in `/tmp/token-optimizer/`. Never print whole transcripts or personal data. Deduplicate Claude message IDs, use API usage fields and Codex token usage records, and label chars/4 estimates.

Measure instruction and per-turn prefix shares, messages, reasoning, tool I/O, top 30 results and commands, duplicate reads, empty waits, retries after guards, batchable calls and decision-free messages.

Implement ≥15 distinct evidenced savings. Count variants once. Check existing instructions, skills, settings, hooks, recipes, helpers and previous memory/token-audit records first. Enforce an existing rule or skip it. Investigate quiet success output, bounded failure excerpts, helper defaults, duplicate reports, repeated setup and expensive handoffs. Keep context size, review depth, privacy, safety and coverage intact. Owner settings count separately.

For each change record evidence, commit, estimated savings range and coverage proof. Exercise broken input for changed checks. Verify per AGENTS.md. Store detailed audit under `token-audits/<yyyy-mm-dd-hhmm>.md` in the project memory directory, including prior results, skipped ideas, assumptions and limits. Merge per [lead workflow](../../../docs/lead.md). Owner gets count, top savings and any needed decision.
