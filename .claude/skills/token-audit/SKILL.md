---
name: token-audit
description: Token audit phase. Owner says "run the token audit/token phase" or "/token-audit [hours]". Measures recent lead, subagent and Codex worker sessions and implements safe token savings. Default window 4 hours.
---

# Token audit phase

Goal: find distinct, actionable changes that cut token usage without hurting answer quality, accuracy, safety or privacy.

## Lead steps

0. Ask the owner how many agents to use (AskUserQuestion: 1 (Recommended), 2, 3, 4). Go on once answered.
   - 1 agent: it runs the whole brief.
   - N agents: N-1 read-only measurement agents get disjoint session groups (lead plus subagents, then the Codex workers split evenly) and return findings with evidence. The last agent writes the report and implements safe recommendations. Spawn the measurement agents in one message.
1. Window: the argument in hours (default 4). Find the sessions modified within it:
   - lead and subagent transcripts: `~/.claude/projects/-home-henrik-Documents-DE/**/*.jsonl`
   - Codex worker rollouts: `~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-*.jsonl`
   Use `find -mmin -<minutes> -printf '%s %p\n'`. Pass the exact path list to the agent.
2. Read the newest earlier report in `~/.claude/projects/-home-henrik-Documents-DE/token-audits/`, if there is one. The agent must score which of its recommendations were applied and what changed.
3. Spawn background `general-purpose` agents with `model: sonnet` and the brief below. Do no analysis inline: the transcripts are far too large for lead context.
4. When the report arrives:
   - Save it as `token-audits/<yyyy-mm-dd-hhmm>.md` in the memory project directory, not in the repo.
   - Give the owner the summary, the shortlist and the estimate. Keep the full list in the file.
   - Review the audit branch and its SHA before batch-merging. Route owner-level settings to the owner.

## Agent brief (fill in the paths and the window)

Implementation follow-up brief: fill AGENTS.md Work loop fields, including exact spec headings, owned paths, caller entry points and journey steps or docs check.

Keep source sessions read-only. Scratch space is `/tmp/token-audit/`. Measurement agents stop after returning findings.

- Measure with `python3 -I` or `jq`. Never read a whole transcript.
- Reuse `.claude/skills/token-audit/measure.py`: `python3 -I measure.py --since <UTC ISO prefix> --paths <path list file>` prints JSON for lead (de-duplicated by message ID; forked transcripts replay history, so always pass `--since`) and per-Codex-session totals. Extend it in place, keep it one file under 300 lines with a usage docstring.
- Lead and subagent usage: use the API `usage` fields (cache read, cache creation, input, output). De-duplicate by message ID. Codex: use `token_usage_record`. Elsewhere, chars/4, flagged as approximate.

Measure for every session:

- Shares by role and item: instructions, injected reminders, user, assistant text, reasoning, tool calls, tool results.
- The fixed prefix per turn: system prompt, tool schemas, skill listings, memory, AGENTS.md.
- Context size over time, and how much was spent above 150k / 200k / 250k.
- Turns triggered by notifications or agent messages, split by kind, and how many led to no tool call.
- The largest tool results, repeated identical reads, reads of the same file after compaction, and polling calls with empty output.
- Single-tool turns that could have been batched.
- Guard or hook blocks, and the retries that followed them.
- Lead-to-agent and agent-to-lead messages that carried no decision.

Return:

1. A summary of 8 lines or fewer, with measured shares.
2. Numbered recommendations, as many as the data supports and no padding. Each one gives:
   - the pattern, with evidence (session, counts, sizes);
   - the change;
   - where it applies (lead, workers, AGENTS.md, memory, hooks, Paseo settings, scripts);
   - savings as a range, with its basis;
   - trade-offs and safeguards.
   Variants of one idea count once.
3. Follow-up on the previous report: applied or not, and the measured effect.
4. A top-5 shortlist ranked by savings against ease.
5. An overall estimate with its assumptions and no false precision.
6. Limits: what could not be read or measured.

Describe patterns abstractly. Never quote emails, names or other personal data.

The audit agent implements every safe recommendation in its own worktree branch from main. Follow AGENTS.md and commit each change. Skip and report changes that could lower code-output quality, including correctness, required reading or review depth. Ask the owner only when genuinely uncertain. Verify per AGENTS.md Work loop (no own full `just check`) and hand the final SHA to the lead with the applied and skipped recommendations.
