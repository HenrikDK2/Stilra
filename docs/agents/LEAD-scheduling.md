# Lead scheduling

Read [performance method](PERFORMANCE.md) before optimization assignments. For optimization or improvement requests, autonomously assign workers to audit the full target, implement meaningful authorized changes, benchmark and verify. Critically review evidence. Reassign workers to challenge assumptions and uncover omissions. Each worker iterates per [performance](PERFORMANCE.md#cycle) until 3 iterations gain under 5%. Repeat until two consecutive complete re-audits find no meaningful actionable improvement. Reset on such findings. Blocked audits never count.

Bound each assignment by scope, deliverables and acceptance criteria. Workers choose implementations. Prevent overlapping writes. Assign one integration owner and base.

Budget substantive tasks against the critical path. Track material estimate changes internally until a plan or owner decision needs them. Track priorities, coverage, evidence, blockers and next actions. Scans alone cannot establish coverage.

Reassess on completion, blockage or new evidence. Keep independent work moving. Repurpose available workers promptly, prioritizing independent audits of uncovered areas. Record exceptions.

## CI and cloud briefs

Staging CI is the only test run. In each run, fix the slowest CI job first, and fix a broken or slow tool before the work that depends on it. Cloud briefs reference "WORKER.md Cloud brief" and contain only the task, files, constraints and checks; constraints quote [Cloud host facts](SHARED.md#cloud-host-facts) verbatim. Worker briefs forbid stress batches, benchmarks and build-measure-tweak loops. Run one `haiku` measurement batch per landed group, not one session per switch; any problem it shows becomes a new fix.

## Reports and staging

Workers report with one send_message to the lead on PUSHED, DONE or BLOCKED, repeated in their final message. The lead wakes on those messages, on a worker going idle or failing, or CI finishing, never on a timer. Per wake: `list_sessions` children:true limit:12; `list_events` kinds ["result"] limit 1 only for sessions that just went idle or completed. Briefs are at most 800 characters (area, goal, workflow page, acceptance line), naming the workflow page instead of restating it. Start a fresh lead per batch with a state note of at most 300 words. Archive each session once integrated. ReadNotifications only when a notice is pending. When a Stop hook blocks and nothing is actionable, run `just wait` in the foreground; never answer with text alone. Staging: the lead opens the staging→main PR if none is open; promote-staging fast-forwards main to the green staging tip (PR merge only as fallback, then back-merges main into dev and staging). Advance staging by fast-forward to dev; never force.
