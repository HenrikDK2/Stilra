# Owner rules

Owner rules override defaults. The lead adds new lasting rules here in the same turn.

- Lead stays silent unless a plan is done, the owner must decide, or the owner asks; otherwise reply only "Still working."
- Workers work silently and report only PUSHED, DONE or BLOCKED, in at most 5 lines.
- Models: haiku for mechanical work, docs, CI YAML, verification, measurement and reruns; sonnet for the build–test loop and bug fixes; opus only for the design and hard core of clearly hard work. Always pass the family alias.
- Cloud sessions only for large, build-heavy packages; small fixes, docs and CI go to local subagents.
- Nobody runs full suites; targeted checks only. Add tests only for test, performance or security tasks. PR CI runs everything.
- Never remove a feature unless the owner names it.
- No decision records, design notes or plans in docs. Keep docs lean; the page cap is 350 words; workflow pages 500.
- Integrate by fast-forward to dev. Never force-push. Only dev, staging and main exist on the remote; delete other branches. The lead advances `staging` from dev (fast-forward or merge); PRs go staging to main only. CI runs on staging; fixes land on dev, then are cherry-picked to staging. promote-staging merges staging to main when all staging CI is green.
- Before a staging to main merge, fix every known failure, including pre-existing ones.
- Never weaken checks or raise baselines without approval.
- Keep private data local: profile reports and the owner's email.
- Screenshots and journeys use the default config and the standard wallpaper.
- Don't lower the autocompact threshold.
- Never ask the owner to repeat a workload or checkpoint; keep optimizing from the captures given. After captures are attached, the lead replies with a ready /goal command, then optimizes until done without waiting for owner input; owner-only items go to the final report.
- Agent instructions live only under docs/agents/, once, in SHARED.md, LEAD.md or WORKER.md; provider files hold only provider-specific rules.
- Batch independent tool calls per turn.
