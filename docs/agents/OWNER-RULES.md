# Owner rules

Standing rules from the owner. They override defaults. When the owner gives a lasting rule in chat, the lead adds it here in the same turn.

- Lead stays silent unless a plan is done, a decision is needed from the owner, or the owner asks. Otherwise reply only "Still working." No status updates, no CI narration.
- Workers report in at most 5 lines.
- Models: haiku for mechanical work, docs and CI YAML; sonnet by default, including bug fixes; opus only for clearly hard work. Always pass the family alias.
- Cloud sessions only for large, build-heavy packages. Small fixes, docs and CI go to local subagents.
- Nobody runs full suites. Use targeted checks only; add tests only for test, performance or security tasks. PR CI runs everything; fix issues there.
- Never remove a feature unless the owner names it. "Do that" never authorises removals.
- No decision records, design notes or plans in docs. Keep docs lean; the page cap is 350 words.
- Integrate by fast-forward to dev. Never force-push. PRs go from dev to main only; the owner merges.
- Never weaken checks or raise baselines without owner approval.
- Keep private data local: profile reports and the owner's email.
- Screenshots and journeys use the default config and the standard wallpaper.
- Don't lower the autocompact threshold.
- Provider files hold only rules specific to that provider: CLAUDE.md for Claude, and the equivalent file for Codex (or any other agent tool) for that tool. Every tool-agnostic rule lives once in SHARED.md, LEAD.md or WORKER.md.
