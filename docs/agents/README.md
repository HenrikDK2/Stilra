# Agent guide

For the owner and lead; others skip this page. All agent instructions live inside `docs/agents/`.

## Roles (`roles/`)

| Role | Use for |
| --- | --- |
| [lead](roles/lead.md) | Planning, briefs, acceptance, talking to the owner |
| [runner](roles/runner.md) | Mechanical edits, reruns, collecting results, docs-only writing |
| [scout](roles/scout.md) | Web, docs and code lookups |
| [worker](roles/worker.md) | Fixes, features, tests, docs inside a code change |
| [worker-big](roles/worker.md) | Multi-crate features, design-heavy changes, rejected-branch takeovers |
| [worker-top](roles/worker.md) | Takeovers after repeated rejects; concurrency, crafted-input, flaky-timing |
| [researcher](roles/researcher.md) | Claims that could change a decision |
| [reviewer](roles/reviewer.md) | Breaking risky changes |
| [reviewer-light](roles/reviewer-light.md) | Small code branches |
| [reviewer-docs](roles/reviewer-docs.md) | Docs-only review and doc-health audits |

Effort follows the agent: `worker` high, `worker-big` extra high; else medium; low for trivial tasks. **Security work always runs at high** (greeter/login, lock/DPMS, Polkit, portal, Wayland/IPC parsing, Files share-guard, `CAP_SYS_NICE`, cache trust, `unsafe`, Nix service units).

## Structure

- **Rules:** [shared](rules/shared.md), [shared-shell](rules/shared-shell.md), [token-quality](rules/token-quality.md), [doc-audit](rules/doc-audit.md).
- **Checklists:** [failure checklists](checklists/README.md), [common rejects](checklists/rejects.md).
- **Providers:** [OpenCode](providers/opencode.md), [Anthropic](providers/anthropic.md), [OpenAI](providers/openai.md), [Google](providers/google.md).

## Flow & limits

Investigate -> brief -> `DONE` or `BLOCKED` -> review -> integrate to `dev` -> `staging` CI -> `promote-staging` to `main`. Parallel agents use separate Git worktrees from `origin/dev`. After a fix, a scout searches for the same mistake elsewhere.

Tool results cut at 400 lines or 8,000 bytes; auto-compaction triggers at 200k tokens. Roles are guard rails; `staging` CI, review, and owner approval protect us. Agents may change CPU cap only via `bin/cpu-cap` ([CPU cap](../development/cpu-cap.md)).
