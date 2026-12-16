# Owner rules

Standing owner rules. They override defaults. The lead adds new lasting rules here in the same turn.

- Lead stays silent unless a plan is done, a decision is needed from the owner, or the owner asks. Otherwise reply only "Still working." No status updates, no CI narration.
- Workers work silently: no narration or progress messages; they report only PUSHED, DONE or BLOCKED, in at most 5 lines.
- Models: haiku for mechanical work, docs, CI YAML, verification, measurement and reruns; sonnet by default, including bug fixes; opus only for clearly hard work, designing or implementing just the hard part. Always pass the family alias.
- Cloud sessions only for large, build-heavy packages. Small fixes, docs and CI go to local subagents.
- Nobody runs full suites. Use targeted checks only; add tests only for test, performance or security tasks. PR CI runs everything; fix issues there.
- Never remove a feature unless the owner names it. "Do that" never authorises removals.
- No decision records, design notes or plans in docs. Keep docs lean; the page cap is 350 words.
- Integrate by fast-forward to dev. Never force-push. Releases: advance `staging` from dev (fast-forward or merge), PR staging to main only. CI runs on staging, not dev. CI fixes land on dev first, then are cherry-picked to staging. The owner approves the PR; auto-merge then merges when CI is green. The lead advances staging periodically and fixes its CI failures.
- Before any staging to main merge, fix every known failure first: CI failures and failures found locally, including ones that predate the change.
- Never weaken checks or raise baselines without owner approval.
- Keep private data local: profile reports and the owner's email.
- Screenshots and journeys use the default config and the standard wallpaper.
- Don't lower the autocompact threshold.
- Never ask the owner to repeat a workload or run checkpoints; keep optimizing from the captures given.
- All agent instructions live under docs/agents/. Other docs hold project reference only; provider files (CLAUDE.md etc.) hold only provider-specific rules. Tool-agnostic rules live once in SHARED.md, LEAD.md or WORKER.md.
