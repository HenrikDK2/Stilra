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
- Outcome first. Final max 15 lines plus required handoff. Tables only for 3+ measured rows. "check ok" for passes. Skip file/line-count lists; lead reads diff stat. Keep exact numbers, paths, symbols, commands and errors. Report failures, skips, tradeoffs and measurements.
- Normal English in code, comments, commits, docs and user-facing strings.
- Message lead only for a decision, blocker or one final handoff with SHA.

## Rules

- Branch from current `main` tip in own worktree. Never edit main checkout or another agent's worktree. Rebase once at end, earlier only if main touches your files or rules. Same conflict twice: report, stop. Fix merge-gate failures routed back.
- One owner per module. Stay in task paths; report needed edits elsewhere. Flow tests/support and one-line hooks into own module allowed.
- Apply main's rule changes immediately (AGENTS.md, code style, quality gates).
- Never test against or send input to live session. Headless only; stop every process you start, by its PID; never `pkill`/`killall` by name or pattern (kills other agents' sessions).
- Dependencies: workspace crates + `wayland-*` only. Never `libc`/`rustix`/others, even transitive. `just lint` enforces.
- No from-scratch rewrites of what an existing tool or service does (subprocess, D-Bus, system helper) unless in-house gives meaningful measured performance; state the win in the brief or report.
- Unsafe: only `libs/platform/sys/`, behind safe wrappers, each block `// SAFETY:` invariants.
- Follow repo conventions. Make smallest complete change, preserving out-of-scope behavior. Done means brief met, performance rules applied, targets reported, checks passed. Skip extra polish; report leftovers for other agents.
- Each component builds, installs and runs alone. Flake packages: `wm` (compositor, screenshare portal, wallpaper, calibrate), `panel`, `files`, one per later app; `desktop` bundles all. wm works with components absent, disabling features quietly if binaries are missing. Components depend only on `libs/*/*` and `stilra-sys`, talk via protocols/D-Bus. Lint enforces graph. Small shared crates, one concern, optional heavy parts behind cargo features.
- `packages/` holds policy only. Build every feature on high-level `libs/` APIs from the first version; if one is missing, add it in `libs/` first (builder, defaults), then call it. No low-level wiring in apps.
- Check shared crates first. Put reusable GUI and self-contained logic in `libs/<layer>/<part>/`; apps compose features declaratively with less code. Shared APIs: high-level, sensible defaults, builders, few required args, hard to misuse, example per public type. Report extraction app lines before -> after. New code a second component could use (widget, layout, repaint/damage, client/surface glue, D-Bus client, service model, parser, math, test helper): write it in `libs/` from the start, never app-first; app keeps only its policy. Unsure: `libs/`. Report new shared APIs. Hide complexity: common case in fewest caller lines, no boilerplate; group related parts into one cohesive API rather than types callers must wire. Report caller lines for common case.
- Every GUI control (checkbox, toggle, button, field, dropdown, tabs, dialog, form row, list row, menu, tooltip, slider) lives once in `libs/toolkit/ui` as a high-level themed widget; `packages/` never draws controls. Missing or app-local one: extract or add it to `libs/` first, then use it.
- Follow `docs/code-style.md`. Prose limits stop at code. Quality beats size/token limits: descriptive names, one statement per line, logical blank lines, comments for unclear intent.
- Lint caps files at 300 code lines (exclude blanks/comments), one concern. Split over-limit files by concern this session in separate behavior-preserving commit. Never cram, join statements, shorten names or strip blanks/comments to fit. `scripts/checks/line-limit-exempt` files may only shrink.
- Behavior change: read relevant `docs/behavior.md` section; update it when specified behavior changes.
- Visual/design change: first send lead mockup screenshots (crop ≤1000 px), then wait. Crops are unresampled physical pixels: crop, never resize or rescale (resampling breaks outlines and text). Overviews and 2× details come from captures at output scale 1 and 2; fractional-scale checks are native 1.15 crops labeled as such. Owner approval precedes build-out, polish and handoff.
- Designs and crops use only theme tokens from config defaults (`Theme`, orange accent); never hardcoded colors or journey fixture colors (blue wallpaper, pink `#fd13b7` outline). Backdrops from real current UI. Polish matches GNOME/KDE/Windows 11: settings as menu rows (label left, value/control right), regular-weight Inter, no stacked outlined buttons, no "Label · Value" buttons, no heavy accent blocks, no single-option choices. Progressive disclosure everywhere (screenshot tool pattern): at a glance only the main choice and primary action; secondary settings, metadata and modes behind an Options popover or disclosure. Controls behave as they look: down chevron opens a dropdown anchored below the field; side flyouts only for right chevrons.
- Before sending any mockup or visual handoff, research real DEs, then inspect own crops at 2× and fix: edges not aligned to a shared line (popover/menu edges with their trigger and the content column or grid, row text with column text), uneven padding/spacing (4/8 px grid), clipping at 1.15, mismatched sizes/weights, Unicode or tofu glyphs as icons (use shared vector icon set), heavy boxes/outlines, fallback fonts. Inside compound controls: split/icon+label padding L/R, icon-label gap, gaps both sides of dividers, square chevron segment; label-to-shortcut gap ≥24 px; primary buttons same height and weight as peers; sparing accent. Every visible control works (click it in a journey). Report measured audit (padding/gaps px per side).
- Preserve state ownership and event order. Handle partial init, disconnect and teardown. Input/window-event/render: reuse readiness signals and buffers; justify new blocking ops, per-event allocations or wakeups in report.
- Read [performance rules](docs/performance.md) before hot-path features (input/commit/render/effects/event/decode), feature reports, benchmarks or perf work; apply design rules from first version.
- performance.md: rules only, one line each; evidence in commits/benchmarks.
- End feature report with optimization handoff before roadmap line, max 15 handoff lines: files, entry points, repo run/measure commands, known slow spots.
- End slice report with `roadmap:` (one-line Done text, leftovers for Next/Blocked). Never edit roadmap.md.
- At ≥200k context (~150 calls without meter), finish step, commit, report done/leftovers/handoff, stop. No new tries late. If stopped, commit and report done/leftovers.
- Keep `Cargo.lock`, `flake.lock` tracked.

## Commits

- Commit each complete logical change; checks run per Work loop, not per commit; task instructions win. Keep commits small, focused, independently reviewable/revertible, with clear change messages. Separate prep refactor from fix; include regression test with fix.
- Before commit: `git status --short`, review pending edits in scope, read new files in full. Commit intended paths only (`git commit -- <paths>`; `git add <paths>` first for new files). Never `git add -A` or `git commit -a`. Exclude paths with unrelated edits; report blockers.
- No `Co-Authored-By` or tool attribution in commits, docs, PRs, even tool defaults. Lint rejects it. Install stripping hook: `cp scripts/hooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"`.

## Tests

- All tests and headless runs use scripts/dev/sandbox. Allow renderD* and read-only DRM/PCI sysfs for Mesa; isolate HOME, sessions, card*, input and uinput.
- Journey fails on the first unexpected warn/error log line.

- Testing stance (owner, permanent): tests are interaction flows, not function tests. One real journey: greeter -> login -> session, then real-world interactions inside it with real apps (ours: panel, files, greeter, screenshot…; third-party: Alacritty, foot, GTK, Qt, Firefox) driven by real input. Host run `just journey`; same journey in NixOS VM with real greetd/PAM `just vm-test`. Assert user-visible outcomes: frames, files, process state, logs.
- Every bug, from any source, adds a real interaction step to the journey that fails before the fix. Never a function test as the regression test; no new standalone flows.
- Every new feature or behavior change adds or updates real journey steps in the same branch; keep the journey coverage map current.
- Unit tests minimal: only pure parsers, codecs and math hard to reach by interaction; for those, cover edge cases (empty, max, malformed, boundary, odd encodings) to catch weird bugs.
- Synthetic clients only for protocol paths no real app reaches; say why. Assert order/exact traces only if specified.
- No sleeps, fixed waits, polling or retries. Block on socket readiness, protocol event or exit; timeout only to fail hangs. Scale product timeouts with `WM_TEST_TIME_SCALE`.
- No network, builds or `nix` in tests. Parallel, private socket/state per flow. Small output. Real Mesa EGL/Vulkan (llvmpipe/lavapipe) for GPU clients; both renderers; include fractional scale.
- Runner allows 0.5 s/flow × `WM_FLOW_BUDGET_SCALE` (default 1). Only for budget overrun, retry once at higher scale. Investigate if repeated at scale 4 or own flow.
- Verify per Work loop. Agents skip full `just check` unless brief asks. Markdown-only change: `just check-docs` only, no tests or builds.
- Benchmarks: batch all tweaks into one candidate, one paired run per round; rerun only flagged rows. One handoff per slice, no partial handoffs.

## Work loop

Tools run only to verify finished code; reading and reasoning replace trial runs.
Brief fields: base SHA, owned paths, exact spec headings, caller entry points, journey steps or docs check, baseline and target if measured, lead contact.
Budget per slice: 60 tool calls by default (40 for planning and review, 10 for edits and handoff, 10 for verification). Use scope from the brief. Raise the target when required work needs it; report why. Target never cuts scope: finish the whole brief before handoff.
1. Plan: read brief's spec sections and code (`outline`/`show`), trace callers, state ownership, event order and teardown. Write file-by-file plan before editing.
2. Write: whole slice in one pass, journey steps and docs included. Prefer types, exhaustive matches and existing helpers so compiler catches mistakes. No builds, tests or flows while writing.
3. Review: `just review`, then check diff against brief, spec, code style, performance rules, error/teardown paths. Fix all findings before running anything.
4. Verify, max 3 rounds: `just lint` fixes changed-file spacing and Rust format and runs scoped Clippy. Use `cargo clippy -p <crate>` for explicit crate-only checks. Run touched journey cases once (bug fix: new case or step fails on base first). Share one dev shell per round. Read failures once, fix all, rerun failed items or checks with changed inputs. Report round 3 blockers.
5. Commit, rebase, hand off with SHA.
Track runs; handoff gives planning/review, edit/handoff and verify call counts, build/test runs, and verification wall time.

## Tokens

- Search narrow; read relevant parts first, expand for dependencies, constraints, failures. Files over 150 lines: outline, then show or read range. No multi-file dumps or ranges covering whole file. Docs: task-named sections only via `just section`. Use `--all` or guard bypass `# allow-read` only when full file needed. `token-guard.py` blocks unbounded reads and sleep loops.
- No rereads or unchanged read-only reruns. AGENTS.md is already in context. After edit/rebase use `just review` for changed paths. Images once per change, ≤1000 px wide, crop changed region.
- Use Edit for patches; no heredoc rewrites (hook blocks them) or unchanged failed patch retries.
- Batch independent read-only commands in one call, e.g. `rg A f; rg B g`. Redirect long output to `/tmp/<name>.log`; use `rg`/`tail` for logs, diffs, tool dumps.
- Run `just lint` once per commit. Batch steps in one `nix develop -c sh -c '…'`.
- Long jobs: `run_in_background`, unique `/tmp/<branch>-<step>.log` captures stdout/stderr and `EXIT=$?`. Read code while running. Wait for notification or poll once per wait with tool max (300 s or more where supported). Codex: `yield_time_ms: 300000` on heavy `exec_command` (just, nix, cargo, journey) and on `write_stdin`/`wait` polls, never 1000. No status-only calls, sleep, until/pgrep loops, Monitor or ScheduleWakeup. After exit, read log once with `rg 'EXIT|error|FAILED|panicked'`.
- Correctness and verification beat token limits. Lint requires each doc linked from AGENTS.md or architecture Docs. Delete done/superseded docs. Agent docs terse, one fact once, no rationale; link instead of repeat. Research and dated reports exempt.
