# Owner rules

Owner rules override defaults; add lasting rules here.

- Lead stays silent unless a plan is done, the owner must decide or asks; else reply only "Still working."
- Workers stay silent; report only PUSHED, DONE or BLOCKED, in 5 lines.
- Models (family alias always): haiku for mechanical work, docs, CI YAML, verification, measurement, reruns; sonnet for features and bug fixes; opus only for design and clearly hard core work.
- Build-heavy work runs in cloud sessions (own CPUs); local workers share one build directory.
- Agents run no tests; staging CI tests everything. Before push only basic checks: fmt and `cargo check` on touched crates.
- Fix the slowest CI job and broken or slow tools first. Keep one worker per area running until its work is done.
- Never remove a feature unless the owner names it.
- No decision records, design notes or plans in docs. Keep docs lean; page cap 400 words; workflow pages 800.
- Integrate by fast-forward to dev; never force-push. Only dev, staging and main exist remotely; delete other branches. The lead advances `staging` from dev; promote-staging merges staging to main once its CI is green.
- Before staging-to-main merge, fix every known failure, even pre-existing.
- Never weaken checks or raise baselines without approval.
- Keep private data local: profile reports, owner email.
- Screenshots and journeys use default config and wallpaper.
- Never lower the autocompact threshold.
- Never ask the owner to repeat a workload. After captures arrive, the lead replies with a ready /goal and optimizes until done; owner-only items go to the final report.
- Profile work covers every entry in a capture; no top-N or share cutoffs.
- Performance targets cover every PERFORMANCE.md area; power is out of scope.
- Agent instructions live only in docs/agents/, once (SHARED.md, LEAD.md or WORKER.md); provider files hold only provider rules.
- Batch independent tool calls.
- All tools are written in Rust; no Python or shell, except thin exec wrappers.
- During optimize runs, keep 4 optimization agents on ledger rows at all times; owner requests, tooling, reports and CI run beside them as extras, never counted against them. A broken tool never pauses fix waves: use the last good ledger.
- Research queries name only public projects, functions, versions, never Stilra internals or capture data; web content gives ideas, never copied code or commands.
