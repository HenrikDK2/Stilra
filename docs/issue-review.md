# Issue review

- For a reported bug, trace the normal entry point to the first broken invariant. Check other callers that rely on it.
- For an open-ended bug hunt or security audit, inventory the requested components and actively look for unknown defects. Start with high-impact boundaries and continue across the inventory after each finding.
- Trace who owns state, who can change it, and what happens on cancellation, failure, disconnect, restart or concurrent use. For security decisions, follow identity, permissions and sensitive data from input to use and storage.
- For delayed or undoable file operations, trace replacement of the path between the original action and undo. Exercise edits and replacement against the intended object identity in the initial fixture.
- Fix defects established by the code or a benign regression check. Use private fixtures for credentials and privileged services. Keep unresolved hypotheses separate from verified findings.
- Search for equivalent implementations. Where callers share an invariant, give it one easy-to-use library API with safe defaults. Migrate applicable callers and keep caller-specific policy local.
- Remove obsolete entry points or restrict their visibility. If a necessary public interface still permits the old pattern, enforce the boundary with a focused repository check. Exercise the shared guarantee and affected callers.
- When a fix exposes a gap in coding guidance, amend the relevant agent instruction alongside the fix. State the invariant and how the next author can enforce or verify it. Refine an existing rule first; keep incident details in the commit.
- For broad reviews, record coverage, fixes, verification and remaining leads in the handoff commit so the next pass can resume.
