# Coding guidance

## Code style
- Clear names, typed identities, explicit outcomes, cohesive functions. Model ownership, units, lifecycle and failures; validate before publication.
- Share invariants via safe APIs; avoid needless abstraction/duplication. Workspace crates first; [dependency rule](dependencies.md). Unsafe only behind safe wrappers in `libs/platform/sys*`. Rules/reasons/checks: [conventions](architecture.md#conventions).
- Document non-obvious invariants. Scoped formatting: `stilra-dev check-quality --fix <changed files>`.

## Preferences
- Durable preferences in native config and `programs.stilra.settings`; preserve unrelated values, verify restart.
- Credentials, service records and transient state stay with their owners.

# Issue review
- Reproduce, trace broken invariants and equivalent callers. Check ownership, permissions and sensitive data through lifecycle/failures.
- Separate evidence/hypotheses. Failing-first journey regression, unit test only for unreachable edges ([tests](../workflow/verification.md#interactions-and-regressions)).
- Shared cause → shared API; local policy stays local. Report unresolved findings.

# Commands — lookup only
- `just lint|test|build|build-dev|size|check|check-docs|gate|verdict`; `just dependents <crate>`; `just bench [quick]`; `just robustness [target] [iterations]`; `just tool` lists all subcommands.
- `just session [start|launch|dump|stop]`: private headless. Live commands owner-only.
- `just layout`, `outline`, `show`, `section`, `read`, `review`, `ctx`; [journey commands](../testing/journey.md#agent-quick-reference).
