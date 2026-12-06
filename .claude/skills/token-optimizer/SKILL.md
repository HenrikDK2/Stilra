---
name: token-optimizer
description: Token optimizer phase. Owner says "run the token optimizer/token phase" or "/token-optimizer [hours]". Measures recent lead, subagent and Codex worker sessions, finds new savings and implements at least 15 of them. Default window 4 hours.
---

# Token optimizer phase

Goal: cut token usage with implemented changes, not advice. Answer quality, accuracy, review depth, safety and privacy stay the same.

## Hard rules

- Implement. Every saving the agent finds is a commit on its branch. A recommendation without a commit counts only if it needs an owner-level setting, and those never count toward the minimum.
- Minimum 15 distinct implemented changes per run. Variants of one idea count once. If measurement shows fewer than 15 real savings, the agent keeps digging (see "Where to dig") until it has 15, and reports which areas it searched.
- No repeats. Before proposing anything, read the current state and drop every idea that already exists or was already applied:
  - AGENTS.md, `docs/code-style.md`, `.claude/skills/*/SKILL.md`, `.claude/settings*.json`;
  - `scripts/hooks/*` (token-guard, no-heredoc-patch, commit-msg), `scripts/dev/*`, `.justfile`;
  - the memory index and files in `~/.claude/projects/-home-henrik-Documents-DE/memory/`;
  - every earlier report in `~/.claude/projects/-home-henrik-Documents-DE/token-audits/`.
  An existing rule that is not followed is not a new idea. Make it enforceable instead (hook, script, default flag), or skip it.
- Banned recommendations: lowering the context window, an earlier compaction threshold, "start fresh sessions sooner", or any other cap on context size. Fewer tools or skills for the lead count only as owner-level notes, never toward the minimum.
- Never lower code-output quality: required reading, review, verification, journey coverage, merge gate and safety rules stay. Skip and report any change that could.

## Lead steps

1. Window: argument in hours (default 4). Collect sessions modified within it:
   - lead and subagent transcripts: `~/.claude/projects/-home-henrik-Documents-DE/**/*.jsonl`;
   - Codex worker rollouts: `~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-*.jsonl`.
   Use `find -mmin -<minutes> -printf '%s %p\n'` and write the list to `/tmp/token-optimizer-paths.txt`.
2. Spawn one agent unless the owner names a count: a worktree branch `token-opt-<mmdd>` from the main tip, model per the delegate-models memory, brief below. With N agents, N-1 split the session list read-only and send findings to the last one, which implements.
3. On handoff: save the report as `token-audits/<yyyy-mm-dd-hhmm>.md` in the memory project directory, merge the branch with `scripts/dev/lead-merge`, give the owner the change count, the top changes by measured saving and the owner-level notes.

## Agent brief

Keep source sessions read-only. Scratch is `/tmp/token-optimizer/`. Measure with `.claude/skills/token-optimizer/measure.py` (extend it in place, keep it under 300 lines). Never read a whole transcript.

### Measure

Use API `usage` fields for Claude (cache read, cache creation, input, output; dedup by message ID) and `token_usage_record` for Codex; elsewhere chars/4, flagged approximate. For each session:
- shares by item: instructions, injected reminders, user, assistant, reasoning, tool calls, tool results;
- the fixed prefix per turn and what it is made of;
- top 30 tool results by size, with the command that produced them;
- repeated identical reads and re-reads of unchanged files;
- polls and waits with empty output; guard blocks and the retry that followed;
- single-tool turns that could have been batched;
- messages between lead and agents that carried no decision;
- per-command token cost: which `just`, `git`, `rg`, `sed`, `cat`, `nix` or script invocations produce the most output tokens in total.

### Where to dig

Go past behavior rules. Most real savings are in what tools print:
- Script and recipe output: quiet success paths ("check ok" plus counts), failures printed once with the first error and a log path, no progress bars, no repeated banners. Check every `just` recipe, `scripts/dev/*`, `scripts/checks/*`, journey runner, lead-merge and the cargo/clippy wrappers.
- Default flags: `--quiet`, `--message-format=short`, `-q` on git/cargo/nix where output is unused; capped `git log`/`diff`/`status` defaults in helpers.
- Read helpers: `just read/show/outline/section/review` output size, line-number noise, duplicate headers, diff context width.
- Hooks: token-guard and no-heredoc-patch block messages that name the right command so the retry is one call; new guards for measured waste patterns.
- Logs: journey and gate logs that agents must read; one summary line per case, failures with only the relevant excerpt.
- Docs agents must read: duplicated facts across AGENTS.md, docs and skills; long sections that `just section` returns whole.
- Agent briefs and skills: fixed text sent to every agent; templates that repeat AGENTS.md.
- Codex worker defaults: wait/yield patterns, exec output limits, repeated environment discovery at session start (provide one command that prints what they need).
- Lead workflow scripts: anything the lead runs repeatedly by hand that a script could do in one call with one line of output.

### Each change

- Evidence: sessions, counts, sizes.
- The commit: what changed, where.
- Saving as a range, with its basis.
- Coverage proof: same checks, same failures still caught (show one broken input still failing where a check is touched).

### Verify

AGENTS.md Work loop. `just lint`; `just check-docs` for docs-only; touched journey cases if runner output changes. No own full `just check`. CPUs 0 and 8 are reserved.

### Report

1. Summary, 8 lines or fewer, with measured shares.
2. Implemented changes, numbered (15 or more), each with evidence, commit SHA, saving and proof.
3. Follow-up on the previous report: measured effect of its applied changes.
4. Owner-level notes (settings only the owner can change), not counted.
5. Skipped ideas and why.
6. Estimate with assumptions, no false precision.
7. Limits.
8. Final SHA and a `roadmap:` line.

Describe patterns abstractly. Never quote emails, names or other personal data.
