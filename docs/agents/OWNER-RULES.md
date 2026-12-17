# Owner rules

Owner rules override defaults. The lead adds lasting rules here that turn.

- Lead stays silent unless a plan is done, the owner must decide, or the owner asks; otherwise reply only "Still working."
- Workers stay silent; report only PUSHED, DONE or BLOCKED, in 5 lines max.
- Models: haiku for mechanical work, docs, CI YAML, verification, measurement and reruns; sonnet for the build–test loop and bug fixes; opus only for design and hard core of clearly hard work. Always pass family alias.
- Cloud sessions only for large, build-heavy packages; small fixes, docs and CI go to local subagents.
- Nobody runs full suites; targeted checks only. Add tests only for test, performance or security tasks. PR CI runs everything.
- Never remove a feature unless the owner names it.
- No decision records, design notes or plans in docs. Keep docs lean; page cap 350 words; workflow pages 500.
- Integrate by fast-forward to dev. Never force-push. Only dev, staging and main exist on the remote; delete other branches. The lead advances `staging` from dev (fast-forward or merge); PRs go staging to main only. CI runs on staging; fixes land on dev, then are cherry-picked to staging. promote-staging merges staging to main when all staging CI is green.
- Before staging-to-main merge, fix every known failure, including pre-existing ones.
- Never weaken checks or raise baselines without approval.
- Keep private data local: profile reports, owner email.
- Screenshots and journeys use default config and standard wallpaper.
- Don't lower the autocompact threshold.
- Never ask the owner to repeat a workload; keep optimizing from the captures given. After captures are attached, the lead replies with a ready /goal command, then optimizes until done; owner-only items go to the final report.
- Profile work covers every entry in a capture; no top-N or share cutoffs.
- Performance targets cover every area in PERFORMANCE.md; power is out of scope.
- Agent instructions live only under docs/agents/, once, in SHARED.md, LEAD.md or WORKER.md; provider files hold only provider rules.
- Batch independent tool calls per turn.
