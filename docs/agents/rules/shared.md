# Shared rules

- **Communication.** Work silently between tool calls unless higher-priority host instructions require updates or interaction. Keep required updates brief.
- **Scope.** Follow the brief. Workers may delegate only with explicit authorization in the brief and host permission. Report missing external facts as `BLOCKED <question>`. For shared audits or research, follow [external reports](reports.md).
- **State.** Keep each worktree's contract and rounds in `target/stilra/branch.json` via `bin/branch`. Finish, commit work in progress or hand off before the host context limit. Check [OpenCode](../providers/opencode.md) for plugin behavior. Other hosts may truncate output, compact differently or omit archives.
- **Review.** Never approve your own changes. Reviewers leave the submitted worktree and reports untouched. Run checks and reversions in isolated scratch worktrees.
- **Consistency.** Search the repository for changed rules, decisions, names or numbers. Update every mention together. Escalate protected files to `lead`.
