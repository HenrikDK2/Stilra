# wm

Read [architecture](docs/architecture.md) before adding files; update it last when structure changes. Behavior spec: `docs/behavior.md`. Lead reads [lead](docs/lead.md). No private agent memory; durable facts go in repo docs.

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
- `just layout <word>...`: architecture Layout rows for a crate or component, to place files without reading the whole tree.
- `just outline <files>`: declarations + line numbers. `just show <file> <name>`: one fn/struct/impl. `just section <doc> <heading>`: one doc section.
- `just read <file> [start] [end]`: files over 150 lines need a range or explicit `--all`.
- `just review [paths...]`: bounded branch diff.
- `just start`: first call; branch, HEAD, main tip, dirty files, CPUs, nix, render nodes. No separate status/log/worktree/taskset discovery calls.

## Talk

- Caveman talk in replies, reports, tool notes. Short words and subject-verb-object sentences. No articles, filler, praise, narration, restated brief, bold or headings. Tool notes max 5 words.
- Normal English in code, comments, commits, docs and user-facing strings.
- Message lead once when action is needed. Use exactly `Merge ready. <final SHA>` after all gates and trailers, or `Awaiting owner approval. <artifact>`. For a blocker, send one question privately to the lead agent ID in your brief. Only lead contacts the owner or uses user-input tools. If lead contact is missing, use the parent handoff. Keep evidence, limitations and measurements in the commit or artifact. Stay silent on retries, discarded trials and focus changes. Coordinate paths and slots with owners.

## Rules

- Branch from current `main` tip in own worktree. Never edit main checkout or another agent's worktree. Rebase once at end, earlier if main touches your files or rules. Optimization agents also rebase between rounds per docs/performance.md. Same conflict twice: report, stop. Fix merge-gate failures routed back.
- One owner per module. Stay in task paths; report needed edits elsewhere. Flow tests/support and one-line hooks into own module allowed.
- Apply main's rule changes immediately (AGENTS.md, code style, quality gates).
- Never test against or send input to live session. Headless only; stop every process you start, by its PID; never `pkill`/`killall` by name or pattern (kills other agents' sessions).
- Dependencies: workspace crates + `wayland-*` only. Never `libc`/`rustix`/others, even transitive. `just lint` enforces.
- Before designing or implementing a feature, check which native app, service or shared API already handles the task. Reuse it when it fits, through its supported interface. Preserve standalone behavior when an optional component is absent.
- No from-scratch rewrites of what an existing tool or service does (subprocess, D-Bus, system helper) unless in-house gives meaningful measured performance; state the win in the brief or report.
- Unsafe: only `libs/platform/sys/`, behind safe wrappers, each block `// SAFETY:` invariants.
- Follow repo conventions. Make smallest complete change, preserving out-of-scope behavior. Done means brief met, performance rules applied, targets reported, checks passed. Skip extra polish; report leftovers for other agents.
- Each component builds, installs and runs alone. Flake packages: `wm` (compositor, screenshare portal, wallpaper, calibrate), `panel`, `files`, one per later app; `desktop` bundles all. wm works with components absent, disabling features quietly if binaries are missing. Components depend only on `libs/*/*` and `stilra-sys`, talk via protocols/D-Bus. Lint enforces graph. Small shared crates, one concern, optional heavy parts behind cargo features.
- `packages/` holds policy only. Build every feature on high-level `libs/` APIs from the first version; if one is missing, add it in `libs/` first (builder, defaults), then call it. No low-level wiring in apps.
- Put reusable GUI, logic, service and test helpers in `libs/<layer>/<part>` from first use. Apps keep policy. Prefer cohesive high-level APIs with defaults, builders, few arguments and an example per public type. Record extraction and common caller line counts in the commit.
- Implement each GUI control once as a themed `libs/toolkit/ui` widget. Extract missing app-local controls before use.
- Follow `docs/code-style.md`. Prose limits stop at code. Quality beats size/token limits: descriptive names, one statement per line, logical blank lines, comments for unclear intent.
- Limit files to 300 code lines, excluding blanks/comments. Split by concern in a separate behavior-preserving commit. Exempt files may only shrink. Preserve readability.
- Behavior change: read relevant `docs/behavior.md` section; update it when specified behavior changes.
- Limit visuals to the requested surface. Reuse section content and styling for independent opening. Preserve neighboring layout when adding indicators. Follow [design language](docs/design-language.md), research real DEs, review your own final mockup in your workspace before every handoff. Open the exact artifact in the intended viewer, inspect every state at native size and 2× against the brief and design language, and exercise each depicted path, including focus and dismissal where applicable. Fix defects and repeat privately. Send only the passing artifact for independent review before build-out. Identify simulated states in the artifact. Exercise every implemented control in a journey.
- Preserve state ownership and event order. Handle partial init, disconnect and teardown. Input/window-event/render: reuse readiness signals and buffers; justify new blocking ops, per-event allocations or wakeups in report.
- Save every user-controlled setting intended to survive restart in the owning component's config. Restore it on startup, preserve unrelated config on save and cover the round trip in the journey. Keep service-owned settings with their service.
- Read [performance rules](docs/performance.md) before hot-path features (input/commit/render/effects/event/decode), feature reports, benchmarks or perf work; apply design rules from first version.
- Every optimization round starts with fresh online research into the measured cost. Use primary sources and record links, candidate choices and results with benchmark evidence. For RAM, research Rust memory layouts and lossless representations.
- performance.md: rules only, one line each; evidence in commits/benchmarks.
- Record verification, optimization entry points, commands, slow spots and a one-line `roadmap:` outcome in the commit or existing results. Lead owns roadmap.md.
- At ≥200k context (~150 calls without meter), finish step, record leftovers in the commit and stop. Use the Talk handoff.
- Keep `Cargo.lock`, `flake.lock` tracked.

## Commits

- Commit each complete change separately. Split prep refactors from fixes. Include regression coverage with the fix. Verify per Work loop.
- Before commit: `git status --short`, review pending edits in scope, read new files in full. Commit intended paths only (`git commit -- <paths>`; `git add <paths>` first for new files). Never `git add -A` or `git commit -a`. Exclude paths with unrelated edits; report blockers.
- No `Co-Authored-By` or tool attribution in commits, docs, PRs, even tool defaults. Lint rejects it. Install stripping hook: `cp scripts/hooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"`.

## Tests

- All tests and headless runs use scripts/dev/sandbox. Allow renderD* and read-only DRM/PCI sysfs for Mesa; isolate HOME, sessions, card*, input and uinput.
- Journey fails on the first unexpected warn/error log line.

- Exercise real apps with real input through greeter, login and session. Use the same host and VM journey (real greetd/PAM in VM). Assert visible frames, files, process state and logs. Every bug adds a failing-first interaction to an existing flow.
- Every new feature or behavior change adds or updates real journey steps in the same branch; keep the journey coverage map current.
- Unit tests minimal: only pure parsers, codecs and math hard to reach by interaction; for those, cover edge cases (empty, max, malformed, boundary, odd encodings) to catch weird bugs.
- Synthetic clients only for protocol paths no real app reaches; say why. Assert order/exact traces only if specified.
- No sleeps, fixed waits, polling or retries. Block on socket readiness, protocol event or exit; timeout only to fail hangs. Scale product timeouts with `WM_TEST_TIME_SCALE`.
- No network, builds or `nix` in tests. Parallel, private socket/state per flow. Small output. Real Mesa EGL/Vulkan (llvmpipe/lavapipe) for GPU clients; both renderers; include fractional scale.
- Runner allows 0.5 s/flow × `WM_FLOW_BUDGET_SCALE` (default 1). Only for budget overrun, retry once at higher scale. Investigate if repeated at scale 4 or own flow.
- Verify per Work loop. Agents skip full `just check` unless brief asks. Markdown-only change: `just check-docs` only, no tests or builds.
- Benchmarks: batch all tweaks into one candidate, one paired run per round; rerun only flagged rows. One handoff per slice, no partial handoffs.

## Work loop

Brief fields: base SHA, owned paths, exact spec headings, caller entry points, journey steps or docs check, baseline and target if measured, lead contact.
Budget per slice: 60 tool calls by default (40 for planning and review, 10 for edits and handoff, 10 for verification). Use scope from the brief. Raise the target when required work needs it; report why. Target never cuts scope: finish the whole brief before handoff.
1. Plan: read brief's spec sections and code (`outline`/`show`), trace callers, state ownership, event order and teardown. Write file-by-file plan before editing.
2. Write: whole slice in one pass, journey steps and docs included. Prefer types, exhaustive matches and existing helpers so compiler catches mistakes. No builds, tests or flows while writing.
3. Review: `just review`, then check diff against brief, spec, code style, performance rules, error/teardown paths. Fix all findings before running anything.
4. Verify with `just lint` and touched journeys (bug fix: the new step fails on base first). Share one dev shell per round. Diagnose failures, fix in-scope causes and rerun affected checks autonomously until they pass. This includes correcting a faulty test assumption while preserving the user-visible assertion. Verification has no round cap or approval step. Escalate only when progress needs an external fix, a scope decision or clarification of intended behavior.
5. Commit, rebase, hand off with SHA.
Record call counts, verification runs and wall time with results.

## Tokens

- Search narrow; read relevant parts first, expand for dependencies, constraints, failures. Files over 150 lines: outline, then show or read range. No multi-file dumps or ranges covering whole file. Docs: task-named sections only via `just section`. Use `--all` or guard bypass `# allow-read` only when full file needed. `token-guard.py` blocks unbounded reads and sleep loops.
- No rereads or unchanged read-only reruns. AGENTS.md is already in context. After edit/rebase use `just review` for changed paths. Images once per change, ≤1000 px wide, crop changed region.
- Use Edit for patches; no heredoc rewrites (hook blocks them) or unchanged failed patch retries.
- Batch independent read-only commands in one call, e.g. `rg A f; rg B g`. Redirect long output to `/tmp/<name>.log`; use `rg`/`tail` for logs, diffs, tool dumps.
- Run `just lint` once per commit. Batch steps in one `nix develop -c sh -c '…'`.
- Long jobs: `run_in_background`, unique `/tmp/<branch>-<step>.log` captures stdout/stderr and `EXIT=$?`. Read code while running. Wait for notification or poll once per wait with tool max (300 s or more where supported). Codex: `yield_time_ms: 300000` on heavy `exec_command` (just, nix, cargo, journey) and on `write_stdin`/`wait` polls, never 1000. No status-only calls, sleep, until/pgrep loops, Monitor or ScheduleWakeup. After exit, read log once with `rg 'EXIT|error|FAILED|panicked'`.
- Correctness and verification beat token limits. Lint requires each doc linked from AGENTS.md or architecture Docs. Delete done/superseded docs. Agent docs terse, one fact once, no rationale; link instead of repeat. Research and dated reports exempt.
