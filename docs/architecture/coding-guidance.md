# Coding guidance

## Code style
- Clear names, typed identities, explicit results, focused functions. Model ownership, units, lifecycle and failures; validate before publishing.
- Share invariants via safe APIs; avoid needless layers/repetition. Workspace crates first ([dependencies](dependencies.md)); unsafe only in `libs/platform/sys*` behind safe wrappers ([conventions](architecture.md#conventions)).
- Document non-obvious invariants. Rustfmt formats; `check-quality` checks meaningful API/test names. Scripted edits allowed on owned paths; inspect diff before commit.

## Preferences
- Durable preferences: native config and `programs.stilra.settings`; preserve other values, verify restart. Credentials, service records and transient state stay with their owners.

# Issue review
- Reproduce; trace broken invariants/equivalent callers. Check ownership, permissions and sensitive data through lifecycle/failures.
- Separate evidence from hypotheses. Failing-first journey regression; unit tests only for unreachable edges ([tests](../workflow/verification.md#interactions-and-regressions)).
- Shared cause → shared API; local policy stays local. Report unresolved findings.

# Commands — lookup only
- `just lint|test|build|build-dev|size|check|check-docs|gate|verdict`; `just dependents <crate>`; `just bench [quick]`; `just robustness [target] [iterations]`; `just tool` lists all subcommands.
- `just session [start|launch|dump|stop]`: private headless; live commands owner-only.
- `just layout`, `outline`, `show`, `section`, `read`, `review`, `ctx`; [journey commands](../testing/journey.md#agent-quick-reference).
