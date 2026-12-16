# Owner rules

Standing owner rules. They override defaults. The lead adds new lasting rules here in the same turn.

- Lead stays silent unless a plan is done, the owner must decide, or the owner asks. Otherwise reply only "Still working." No status updates, no CI narration.
- Workers work silently and report only PUSHED, DONE or BLOCKED, in at most 5 lines.
- Models: haiku for mechanical work, docs, CI YAML, verification, measurement and reruns; sonnet for the build–test loop and bug fixes; opus only for the design and hard core of clearly hard work. Always pass the family alias.
- Cloud sessions only for large, build-heavy packages. Small fixes, docs and CI go to local subagents.
- Nobody runs full suites. Use targeted checks only; add tests only for test, performance or security tasks. PR CI runs everything; fix issues there.
- Never remove a feature unless the owner names it. "Do that" never authorises removals.
- No decision records, design notes or plans in docs. Keep docs lean; the page cap is 350 words.
- Integrate by fast-forward to dev. Never force-push. Only dev, staging and main exist on the remote. Never push any other branch; delete any that appear. The lead advances `staging` from dev (fast-forward or merge); PRs go staging to main only. CI runs on staging; fixes land on dev, then are cherry-picked to staging. The owner approves; auto-merge merges when green.
- Before any staging to main merge, fix every known failure first: CI failures and failures found locally, including ones that predate the change.
- Never weaken checks or raise baselines without owner approval.
- Keep private data local: profile reports and the owner's email.
- Screenshots and journeys use the default config and the standard wallpaper.
- Don't lower the autocompact threshold.
- Never ask the owner to repeat a workload or checkpoint; keep optimizing from the captures given.
- All agent instructions live under docs/agents/. Other docs hold project reference only; provider files (CLAUDE.md etc.) hold only provider-specific rules. Tool-agnostic rules live once in SHARED.md, LEAD.md or WORKER.md.
- Batch independent tool calls in one turn; never send a turn only to say a job is still running. A turn guard reminds you.
