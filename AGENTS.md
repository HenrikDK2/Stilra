# wm

Read [architecture](docs/architecture.md) before adding files; update it last when structure changes. Behavior spec: `docs/behavior.md`. A new manager starts at [Lead startup](docs/lead.md#startup). Agent instructions contain reusable rules only. Keep session history, assignments, approvals and recovery details out of instruction docs.

## Commands

Prefix `nix develop -c`.
- `just check`: lint + test + release build. Also `just lint|test|build|build-dev|size`.
- `just journey [case...]`: run touched cases on both renderers.
- `just journey-list [hint]`: list cases and coverage without building.
- `just vm-test`: run guest login and session interactions before pushing.
- `just dependents <crate>`: list direct workspace users, including build and dev edges, without building.
- `just bench [quick]`: headless latency/resource report.
- `just robustness [target] [iterations]`: long parser mutation run.
- `just session [start|launch|dump|stop]`: private headless wm.
- `just desktop [--size WxH] [--config F] [--private-bus]` (alias `run`, flake app `nix run .#nested`): whole desktop nested on live session. Humans only.
- `just layout <word>...`: matching architecture Layout rows.
- `just outline <files>`: declarations + line numbers. `just show <file> <name>`: one fn/struct/impl. `just section <doc> <heading>`: one doc section.
- `just read <file> [start] [end]`: files over 150 lines need a range or explicit `--all`.
- `just review [paths...]`: bounded branch diff.
- `just start`: first call for branch, main, changes, CPUs, Nix and render nodes. Skip separate discovery.

## Talk

- Caveman talk in replies, reports, tool notes. Short words and subject-verb-object sentences. No articles, filler, praise, narration, restated brief, bold or headings. Tool notes max 5 words.
- Normal English in code, comments, commits, docs and user-facing strings.
- Message the lead privately only for review, owner decisions or completion. Send one line: `Awaiting owner approval. <artifact>`, review verdict naming the reviewed SHA plus required fix and evidence path, or blocker plus decision needed. For completed changes run `just handoff-ready` after gates and trailers; it delivers its line to the lead. Resend that line only when it prints `Lead delivery failed`. Message agents by Paseo agent ID through Paseo `send_agent_prompt`; Claude `SendMessage` cannot reach other providers. Put supporting detail in the artifact or commit. Coordinate paths and slots directly with their owners. Only the lead contacts the owner or uses user-input tools.

## Rules

- For bug fixes, correctness investigations and security work, follow [issue review](docs/issue-review.md).
- Start in your own worktree at the brief’s verified local merge SHA. Use its binaries and UI captures for design baselines. Never edit main checkout or another agent's worktree. Rebase at handoff, earlier if integration changes your files or rules. For optimization rounds follow the [performance workflow](.claude/skills/perf-phase/SKILL.md). Same conflict twice: report, stop. Fix merge-gate failures routed back.
- One owner per module. Stay in task paths; report needed edits elsewhere. Flow tests/support and one-line hooks into own module allowed.
- Apply main's rule changes immediately (AGENTS.md, code style, quality gates).
- Never test against or send input to live session. Headless only; stop every process you start, by its PID; never `pkill`/`killall` by name or pattern (kills other agents' sessions).
- Dependencies: workspace crates + `wayland-*` only. Never `libc`/`rustix`/others, even transitive. `just lint` enforces.
- Before design or implementation, identify and reuse the native app, service or shared API through its supported interface. Preserve standalone use without optional components.
- No from-scratch rewrites of what an existing tool or service does (subprocess, D-Bus, system helper) unless in-house gives meaningful measured performance; state the win in the brief or report.
- Unsafe: only `libs/platform/sys/`, behind safe wrappers, each block `// SAFETY:` invariants.
- Follow repo conventions. Meet the brief, apply performance rules, report targets and checks. Preserve unrelated behavior; report leftovers.
- Each component builds, installs and runs alone. Flake packages: `wm` (compositor, screenshare portal, wallpaper, calibrate), `panel`, `files`, one per later app; `desktop` bundles all. wm works with components absent, disabling features quietly if binaries are missing. Components depend only on `libs/*/*` and `stilra-sys`, talk via protocols/D-Bus. Lint enforces graph. Small shared crates, one concern, optional heavy parts behind cargo features.
- Keep policy in `packages/`. Build reusable GUI, logic, service and test APIs in `libs/<layer>/<part>` from first use. Supply defaults, builders, few arguments and an example per public type. Record extraction and common caller line counts in the commit.
- Implement each GUI control once as a themed `libs/toolkit/ui` widget. Extract missing app-local controls before use.
- Follow [code style](docs/coding-guidance.md#code-style). Preserve code clarity over prose or token limits.
- Limit files to 300 code lines, excluding blanks/comments. Split by concern in a separate behavior-preserving commit. Exempt files may only shrink. Preserve readability.
- Behavior change: read relevant `docs/behavior.md` section; update it when specified behavior changes.
- Limit visuals to the requested surface. Reuse section content and styling; preserve adjacent layout when adding indicators. Research real DEs and follow [design language](docs/design-language.md). Before each handoff, privately open the exact artifact in its intended viewer in your workspace. Capture every state in one `just journey --captures <dir> <case...>` run, adding `capture()` calls to journey steps, never temporary hooks or zoomed copies; check each against the brief at native size and 2×; exercise paths, focus and dismissal. Label simulations, fix defects and repeat. A new design, or a visual change the owner has not specified, needs owner approval before build-out: send `Awaiting owner approval. <artifact>` with captures or a mockup of each state and stop until the lead relays approval. The lead approves implementation and merge. Journey-test every implemented control.
- Preserve state ownership and event order. Handle partial init, disconnect and teardown. Input/window-event/render: reuse readiness signals and buffers; justify new blocking ops, per-event allocations or wakeups in report.
- Expose every durable Stilra user preference in native config and `programs.stilra.settings`, including ordered lists such as dock pins. Restore it on restart and preserve unrelated settings on save. For each new or changed preference, verify Nix serialization against native config and journey-test the restored behavior after a full process restart; a config reload does not count. Keep credentials, service-owned records and transient state with their owners.
- Read [performance rules](docs/coding-guidance.md#performance) before hot-path features (input/commit/render/effects/event/decode), feature reports, benchmarks or perf work; apply design rules from first version.
- Start every optimization round with fresh primary-source research on the measured cost. Record links, candidates and results with benchmarks. For RAM, research Rust layouts and lossless representations.
- Record verification, optimization entry points, commands, slow spots and a one-line `roadmap:` outcome in the commit or existing results. Lead owns roadmap.md.
- At ≥200k context (~150 calls without meter), finish step, record leftovers in the commit and stop. Use the Talk handoff.
- Keep `Cargo.lock`, `flake.lock` tracked.

## Commits

- Amend or rewrite only your own commits that are not on main. After a rebase leaves nothing new, hand off the merged SHA instead.
- Commit complete changes separately, prep refactors apart from fixes. Include regression coverage with its fix.
- Before commit: `git status --short`, review pending edits in scope, read new files in full. Commit intended paths only (`git commit -- <paths>`; `git add <paths>` first for new files). Never `git add -A` or `git commit -a`. Exclude paths with unrelated edits; report blockers.
- No `Co-Authored-By` or tool attribution in commits, docs, PRs, even tool defaults. Lint rejects it. Install stripping hook: `cp scripts/hooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"`.

## Tests

- All tests and headless runs use scripts/dev/sandbox. Allow renderD* and read-only DRM/PCI sysfs for Mesa; isolate HOME, sessions, card*, input and uinput.
- Journey fails on the first unexpected warn/error log line.

- Exercise real apps with real input through greeter, login and session. Use the same host and VM journey (real greetd/PAM in VM). Assert visible frames, files, process state and logs. Every bug adds a failing-first interaction to an existing flow. Prove failing-first with `just break-check <case...> -- <patch>...`, each patch breaking the asserted behavior in product code; a broken setup, config key or launch proves nothing. Each assertion must fail on frames that lack the target state. When a race cannot be forced, say so in the commit.
- Every new feature or behavior change adds or updates real journey steps in the same branch; keep the journey coverage map current.
- Reserve unit tests for pure parsers, codecs and math hard to exercise interactively. Cover empty, maximum, malformed, boundary and unusual encodings.
- Synthetic clients only for protocol paths no real app reaches; say why. Assert order/exact traces only if specified.
- No sleeps, fixed waits, polling or retries. Block on socket readiness, protocol event or exit; timeout only to fail hangs. Scale product timeouts with `WM_TEST_TIME_SCALE`.
- No network, builds or `nix` in tests. Parallel, private socket/state per flow. Small output. Real Mesa EGL/Vulkan (llvmpipe/lavapipe) for GPU clients; both renderers; include fractional scale.
- Runner allows 0.5 s/flow × `WM_FLOW_BUDGET_SCALE` (default 1). Only for budget overrun, retry once at higher scale. Investigate if repeated at scale 4 or own flow.
- Verify per Work loop. Agents skip full `just check` unless brief asks. Markdown-only change: `just check-docs` only, no tests or builds.
- Benchmarks: batch all tweaks into one candidate, one paired run per round; rerun only flagged rows. One handoff per slice, no partial handoffs.

## Work loop

Brief fields: base SHA, owned paths, exact spec headings, caller entry points, journey steps or docs check, baseline and target if measured, lead contact.
Default 60 calls per slice: 40 planning/review, 10 edits/handoff, 10 verification. Extend and explain when needed to finish the brief.
1. Plan: read the relevant spec and code (`outline`/`show`). In the file-by-file plan, connect each requested outcome to its real entry point, state owner, and observable result. For a bug, identify where actual behavior first diverges and why the proposed change fixes it. Resolve material unknowns with source inspection or a focused base reproduction.
2. Write: whole slice in one pass, journey steps and docs included. Prefer types, exhaustive matches and existing helpers so compiler catches mistakes. No builds, tests or flows while writing.
3. Review: use `just review`. Walk each requested interaction through the diff and its assertion before running the gate. Check callers, event order, error and teardown paths, code style and performance. Derive test inputs from the fixture’s actual state, geometry and readiness. Fix omissions in this pass.
4. Verify with `just lint` and touched journeys in one dev shell per round. Reproduce bugs on base first. After failure, inspect the first unexpected event or frame; distinguish a product defect from a faulty probe or environment. Before rerunning, identify the evidence for the correction and the result it should change. Rerun affected checks until green, preserving visible assertions and required coverage. Escalate only external blockers, scope decisions or unclear intent.
5. Resolve each item the lead returns, or state in the commit why it remains open. Commit, rebase, hand off with SHA. Never start reviewer agents or subagents; step 3 is the author review and the lead reviews the handoff.
Record call counts, verification runs and wall time with results.

## Tokens

Correctness and verification take priority over token limits.

- Search narrow; read relevant parts first, expand for dependencies, constraints, failures. Files over 150 lines: outline, then show or read range. Read each needed function or type once, whole, with `just show`; never step through one file in small ranges. No multi-file dumps or ranges covering whole file. Docs: task-named sections only via `just section`. Use `--all` or guard bypass `# allow-read` only when full file needed. `token-guard.py` blocks unbounded reads and sleep loops.
- No rereads or unchanged read-only reruns. AGENTS.md is already in context. After edit/rebase use `just review` for changed paths. Images once per change, ≤1000 px wide, crop changed region.
- Use Edit for patches after a ranged Read of the target lines (`offset`/`limit`); Edit needs no full-file read. No heredoc rewrites (hook blocks them) or unchanged failed patch retries. Write throwaway scripts to new `/tmp` paths with Write.
- Batch independent read-only commands in one call, e.g. `rg A f; rg B g`. Redirect long output to `/tmp/<name>.log`; use `rg`/`tail` for logs, diffs, tool dumps.
- Run `just lint` once per commit. Batch steps in one `nix develop -c sh -c '…'`.
- Long jobs: `run_in_background`, unique `/tmp/<branch>-<step>.log` captures stdout/stderr and `EXIT=$?`. Read code while running. Wait for notification or poll once per wait with tool max (300 s or more where supported). Codex: `yield_time_ms: 300000` on heavy `exec_command` (just, nix, cargo, journey) and on `write_stdin`/`wait` polls, never 1000. No status-only calls, sleep, until/pgrep loops, Monitor or ScheduleWakeup. After exit, read log once with `rg 'EXIT|error|FAILED|panicked'`.
- State design and coding conventions directly in terms of behavior, appearance or implementation. Keep external brand and code comparisons in research notes. Link each doc from AGENTS.md or architecture Docs. Delete superseded guidance.
- When adding or editing agent instructions, trim the affected section before committing. State each rule once, replace stale wording and link to the rule’s owner. Preserve commands, exceptions and obligations. This applies to agent guidance only; README, user docs and research reports serve their readers.
