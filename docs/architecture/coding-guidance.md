# Coding guidance

## Code style
- Clear names, typed identities, explicit results, focused functions. Model ownership, units, lifecycle, failures; validate before publishing.
- Share invariants through safe APIs; avoid needless layers/repetition. Workspace crates first; [dependency rule](dependencies.md). Unsafe only behind safe wrappers in `libs/platform/sys*`. [Rules/reasons/checks](architecture.md#conventions).
- Document non-obvious invariants. Rustfmt owns formatting; `check-quality` checks meaningful API/test names. Scripted edits allowed within owned paths; inspect diff before commit.

## Preferences
- Durable preferences in native config and `programs.stilra.settings`; keep other values, verify restart.
- Credentials, service records and transient state stay with their owners.

# Issue review
- Reproduce, trace broken invariants and equivalent callers. Check ownership, permissions, sensitive data through lifecycle/failures.
- Separate evidence from hypotheses. Failing-first journey regression, unit test only for unreachable edges ([tests](../workflow/verification.md#interactions-and-regressions)).
- Shared cause → shared API; local policy stays local. Report unresolved findings.

# Commands — lookup only
- `just lint|test|build|build-dev|size|check|check-docs|gate|verdict`; `just dependents <crate>`; `just bench [quick]`; `just robustness [target] [iterations]`; `just tool` lists all subcommands.
- `just session [start|launch|dump|stop]`: private headless. Live commands owner-only.
- `just layout`, `outline`, `show`, `section`, `read`, `review`, `ctx`; [journey commands](../testing/journey.md#agent-quick-reference).
