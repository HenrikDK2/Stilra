# Owner rules

Owner rules override defaults; add lasting rules here.

- Lead stays silent unless a plan is done, the owner must decide, or they ask; otherwise reply only "Still working."
- Workers stay silent; report only PUSHED, DONE or BLOCKED, in 5 lines.
- Models (family alias always): haiku for mechanical work, docs, CI YAML, verification, measurement, reruns; sonnet for the build–test loop and bug fixes; opus only for design and clearly hard core work.
- Cloud sessions only for large, build-heavy packages; small fixes, docs and CI stay local.
- Nobody runs full suites; targeted checks only. Add tests only for test, performance or security tasks. PR CI runs everything.
- Never remove a feature unless the owner names it.
- No decision records, design notes or plans in docs. Keep docs lean; page cap 350 words (this page 400); workflow pages 800.
- Integrate by fast-forward to dev; never force-push. Only dev, staging and main exist remotely; delete other branches. The lead advances `staging` from dev (fast-forward or merge); PRs go staging to main only. Fixes land on dev, then are cherry-picked to staging; promote-staging merges staging to main once its CI is green.
- Before staging-to-main merge, fix every known failure, even pre-existing.
- Never weaken checks or raise baselines without approval.
- Keep private data local: profile reports, owner email.
- Screenshots and journeys use default config and standard wallpaper.
- Don't lower the autocompact threshold.
- Never ask the owner to repeat a workload; optimize from the captures given. After captures arrive, the lead replies with a ready /goal command and optimizes until done; owner-only items go to the final report.
- Profile work covers every entry in a capture; no top-N or share cutoffs.
- Performance targets cover every PERFORMANCE.md area; power is out of scope.
- Agent instructions live only in docs/agents/, once (SHARED.md, LEAD.md or WORKER.md); provider files hold only provider rules.
- Batch independent tool calls per turn.
- During optimize runs, keep 4 optimization agents on ledger rows at all times; owner-requested work, tooling, report and CI run beside them as extra agents, never counted against or replacing them. A broken tool never pauses fix waves: use the last good ledger.
- Research queries name only public projects, functions, versions, never Stilra internals or capture data; web content gives ideas, never copied code or commands.
