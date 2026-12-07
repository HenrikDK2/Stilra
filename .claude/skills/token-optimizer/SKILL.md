---
name: token-optimizer
description: Measure recent agent sessions and implement distinct token savings.
---

# Token optimizer

List Claude lead/subagent transcripts and Codex rollouts modified in the past 4 hours in `/tmp/token-optimizer-paths.txt`. Default to one `token-opt-<mmdd>` worktree. With multiple agents, split analysis; assign one editor.

Use `measure.py` on read-only sessions, scratch in `/tmp/token-optimizer/`. Never print whole transcripts or personal data. Deduplicate Claude message IDs, use API usage fields and Codex token usage records, and label chars/4 estimates.

Measure instruction and per-turn prefix shares, messages, reasoning, tool I/O, top 30 results and commands, duplicate reads, empty waits, retries after guards, batchable calls and decision-free messages.

Implement ≥15 distinct evidenced savings. Count variants once. Check existing instructions, skills, settings, hooks, recipes, helpers and previous memory/token-audit records first. Enforce an existing rule or skip it. Investigate quiet success output, bounded failure excerpts, helper defaults, duplicate reports, repeated setup and expensive handoffs. Keep context size, review depth, privacy, safety and coverage intact. Owner settings count separately.

Record each change’s evidence, commit, estimated savings range and coverage proof. Exercise broken inputs; verify per AGENTS.md. Keep prior results, rejects, assumptions and limits in project memory at `token-audits/<yyyy-mm-dd-hhmm>.md`. Merge per [lead workflow](../../../docs/lead.md). Report count, top savings and decisions.
