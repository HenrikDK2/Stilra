# Agent guide

Use the role assigned by the launcher or brief. Read [shared rules](rules/shared.md) and the matching role. The lead uses this index for routing.

## Roles (`roles/`)

| Role | Use for |
| --- | --- |
| [lead](roles/lead.md) | Planning, briefs, acceptance, final reporting |
| [runner](roles/runner.md) | Mechanical edits, reruns, collecting results, docs-only writing |
| [scout](roles/scout.md) | Web, docs and code lookups |
| [worker](roles/worker.md) | Fixes, features, tests, docs inside a code change |
| [worker-big](roles/worker.md) | Multi-crate features, design-heavy changes, rejected-branch takeovers |
| [worker-top](roles/worker.md) | Takeovers after repeated rejects; concurrency, crafted-input, flaky-timing |
| [researcher](roles/researcher.md) | Claims that could change a decision |
| [reviewer](roles/reviewer.md) | Breaking risky changes |
| [reviewer-light](roles/reviewer-light.md) | Small code branches |
| [reviewer-docs](roles/reviewer-docs.md) | Docs-only review and doc-health audits |

Use available effort settings. Default to high for `worker`, extra high for `worker-big`, medium otherwise and low for trivial work. Without a middle model use medium for Band 2. **Security work always requires high effort** (greeter/login, lock/DPMS, Polkit, portal, Wayland/IPC parsing, Files share-guard, `CAP_SYS_NICE`, cache trust, `unsafe`, Nix service units).

## Structure

- **Rules.** [Shell](rules/shared-shell.md), [external reports](rules/reports.md), [token-quality](rules/token-quality.md), [doc-audit](rules/doc-audit.md).
- **Checklists:** [failure checklists](checklists/README.md), [common rejects](checklists/rejects.md).
- **Providers.** [OpenCode tool limits and compaction](providers/opencode.md), [Anthropic](providers/anthropic.md), [Codex and OpenAI](providers/openai.md), [Google](providers/google.md).

## Flow & limits

Investigate, brief, report `DONE` or `BLOCKED`, then review independently. Follow the [lead workflow](roles/lead.md#workflow) for parallel work and integration. After a fix, a scout searches for the same mistake elsewhere.

Review, explicit approval and staging CI remain required. Change the [CPU cap](../development/cpu-cap.md) only via `bin/cpu-cap`.
