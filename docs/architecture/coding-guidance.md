# Coding guidance

## Code style
- Prefer clear names, typed identities, explicit outcomes and cohesive functions.
- Model ownership, units, lifecycle and failure explicitly; validate before publication.
- Share invariants behind safe APIs; avoid unnecessary abstraction and duplication. Use workspace crates; third-party crates follow the [dependency rule](dependencies.md). Isolate unsafe code in the `libs/platform/sys*` crates behind safe wrappers. Each rule with its reason and check: [conventions](architecture.md#conventions).
- Document non-obvious invariants. Use `stilra-dev check-quality --fix <changed files>` for scoped formatting.

## Preferences
- Expose durable preferences in native config and `programs.stilra.settings`; preserve unrelated values and verify restart.
- Keep credentials, service records and transient state with their owners.

# Issue review
- Reproduce defects, trace broken invariants and inspect equivalent callers.
- Verify ownership, permissions and sensitive data across lifecycle and failure paths.
- Distinguish evidence from hypotheses; add failing-first regression coverage as a journey flow, or an edge-case unit test only where no interaction reaches the path ([tests](../workflow/verification.md#interactions-and-regressions)).
- Fix shared causes in shared APIs; keep local policy local. Report unresolved findings.

# Commands — lookup only
- `just lint|test|build|build-dev|size|check|check-docs|gate|verdict`; `just dependents <crate>`; `just bench [quick]`; `just robustness [target] [iterations]`; `just tool` lists every `stilra-dev` subcommand.
- `just session [start|launch|dump|stop]` is private headless. Live desktop commands are owner-only.
- `just layout`, `outline`, `show`, `section`, `read`, `review`, `ctx`; [journey commands](../testing/journey.md#agent-quick-reference).
