# wm

Structure, where features go: [docs/architecture.md](docs/architecture.md) (read before adding file; update when structure changes). Behavior spec: `docs/phase1.md`.

## Commands

Prefix `nix develop -c`.
- `just check`: lint + test + release build. Also `just lint|test|build|build-dev|size`.
- `just flow <name>...`: build once, run named flows.
- `just bench [quick]`: latency/resource report, private headless sessions. Each bench claims a pinned CPU slot (`scripts/lib/bench_slot.py`); concurrent benches use free slots, queue when all taken. `WM_BENCH_SLOT=none`: exclusive machine.
- `just session [start|launch|dump|stop]`: private headless wm.
- `just desktop [--size WxH] [--config F] [--private-bus]` (alias `run`, flake app `nix run .#nested`): whole desktop nested on live session. Humans only.
- `just outline <files>`: declarations + line numbers. `just show <file> <name>`: one fn/struct/impl. `just section <doc> <heading>`: one doc section.

## Talk

- Caveman talk, always: replies, reports, notes between tool calls. Short words. Short sentence. Subject verb thing. No articles, filler, praise, narration, restated brief, bold, headings.
- Bad: "Split complete on `x`, rebased on `main`, worktree clean. Public paths and flow assertions preserved." Good: "Split done. Rebased. Clean. API same."
- Between tool calls: silent, or max 5 words.
- Final report max 15 lines (+ handoff when rule asks). Table only for 3+ measured rows. Passing checks: one word, "check ok". No file/line-count lists; lead reads `git diff --stat`.
- Outcome first. Keep exact: numbers, paths, symbols, commands, error text. Keep failures, skipped steps, tradeoffs, measurements.
- Normal English for: code, comments, commit messages, docs, strings users see.

## Rules

- Own git worktree + branch. Never edit main checkout or another agent's worktree. Lead merges.
- Stay in task's paths; one owner per module. Change needed elsewhere: report, don't make. No need to ask for: flow tests + support code; one-line hooks calling your module.
- Branch from current `main` tip. Rebase on `main` once, at end (earlier only if main touches your files or rules); `just check` passes on your branch alone. Edit hot docs (`architecture.md`, `roadmap.md`) last. Same conflict twice: report, don't loop.
- Rule change on main (`AGENTS.md`, `docs/code-style.md`, quality gates): follow it at once for all remaining work, no waiting for the final rebase.
- Never test against or send input to live session. Headless only; stop every process you start, by its PID; never `pkill`/`killall` by name or pattern (kills other agents' sessions).
- Dependencies: workspace crates + `wayland-*` only. Never `libc`/`rustix`/others, even transitive. `just lint` enforces.
- Unsafe: only `libs/sys/`, behind safe wrappers, each block `// SAFETY:` invariants.
- Repo conventions. Smallest complete change. Behavior outside scope unchanged.
- Modular, like KDE packages: each component builds, installs and runs alone. Flake packages: `wm` (compositor, screenshare portal, wallpaper, calibrate), `panel`, `files`, later apps one each; `desktop` bundles all. wm runs fine with any component missing (absent binary = feature off, no error spam). Components depend only on `libs/*` and `stilra-sys`, never on each other; they talk via protocols/D-Bus. Shared crates stay small, one concern; optional heavy parts behind cargo features. `just lint` enforces the crate graph.
- Reuse: GUI components (widgets, popups, menus, dialogs, theme, text, icons) and any self-contained logic other crates could use live in `libs/<part>/`; apps compose them. Shared APIs are high-level and friendly: sensible defaults, builders, few required args, hard to misuse, doc example per public type; an app gets a feature by declaring it, not reimplementing it; goal is less app code for same behavior. Check shared crates before writing. Extraction slices report app code lines before -> after. Generic code you write inside an app: own module, no app-state deps, inputs via params and theme tokens; list it in report for extraction.
- Code style: `docs/code-style.md`; `Talk`/`Tokens` terseness applies to prose only, never code.
- Code quality outranks every size limit and token saving. Human-readable: descriptive names, one statement per line, blank lines between logical blocks, comments where intent is not obvious.
- Source file limit counts 300 code lines only (blank and comment lines excluded), one concern; `just lint` enforces. Growing past: split by concern in this session (own commit, no behavior change). Never compress to fit: no joined statements, cramming, shortened names, removed blank lines or comments. `scripts/checks/line-limit-exempt` files may shrink, never grow.
- Behavior change: read relevant `docs/phase1.md` section; update it when specified behavior changes.
- Keep state ownership and event ordering. Lifecycle changes handle partial init, disconnect, teardown.
- Input, window-event, render paths: reuse existing readiness signals and buffers; no new blocking op, per-event allocation or wakeup without a reason in the report.
- Before done: `just lint`, `just test`.
- Feature slices run no benchmarks (brief may override). Hot path touched: add or extend a bench row, smoke-test it only (`--smoke`); numbers come from the optimization phase.
- Optimization and perf slices: before/after once, on fixed base (note SHA); after rebase re-measure only if main changed measured paths. Bench fails on known bug: report, no rerun. Smoke-test edited scenario before full run.
- Feature on input/commit/render/effects/event/decode path: read `docs/performance.md` first; apply it in first version.
- Feature report: checklist answers; bench rows added.
- New feature: optimization phase after it works and is committed, by fresh agent lead starts: profile, measure (latency, CPU, memory, wakeups, binary size), cut waste. Each kept change own commit with before/after numbers; report table + rejected tries.
- Optimization stop rule: work in rounds (several tweaks each). Sum of % gains over all metrics (latency, CPU time, RAM, GPU time, wakeups, binary size) vs round start < 10%: area optimized; report, move to next area.
- Every performance finding that can be made generic goes into `docs/performance.md` (new rule, evidence, or disproved rule), from any slice incl. rejected tries. Write it as a principle any component can apply, no file or function names; extend an existing rule's evidence before adding a line. Commits with a measured change state before -> after with unit (`9.95 -> 1.85 ms`); `just lint` then requires a branch commit touching `docs/performance.md` or trailer `Perf-doc: <why not generic>`. Report line: `perf doc: <SHA | reason>`.
- Feature report ends with handoff for that agent, max 15 lines: files, entry points, how to run and measure (repo commands, not /tmp scripts), known slow spots.
- Slice done: `docs/roadmap.md`: remove from Now, one line in Done, leftovers to Next or Blocked.
- Scope is the brief. Done = brief met, `docs/performance.md` applied, targets reported, checks pass. No extra polish; list leftovers in the report for other agents.
- Session cap: context ≥ 200k (no context meter: ~150 tool calls): finish step, commit, report done + leftovers + handoff, stop. Lead stops agents past 250k. Commit each complete step as you go. Late in session: no new tries. On lead stop: commit, report done + leftovers. Lead re-cuts the rest for fresh agents.
- Keep `Cargo.lock`, `flake.lock` tracked.

## Commits

- Commit by default: each logical change once complete and checks pass. Task-specific commit instructions win.
- Small, focused, independently reviewable and revertible. Prep refactor separate from fix; fix with its regression test.
- Before commit: `git status --short`; review `git diff HEAD -- <paths>`; read each new file in full. Only intended changes.
- Explicit paths (`git commit -- <paths>`); new files: `git add <paths>` first. Never `git add -A`, `git commit -a`. Leave out paths with unrelated edits; report if blocked.
- Message: clear, says what changed.
- No `Co-Authored-By` or tool attribution in commits, docs, PRs; overrides tool defaults. Hook strips it (install: `cp scripts/hooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"`); `just lint` rejects it.

## Tests

- Whole interaction flows only, never per-function: start headless `wm`, drive like user, assert trace events, frame dumps, exit status.
- No sleeps, fixed waits, polling, retries. Block on event (socket ready, protocol event, process exit); timeouts only fail hung tests.
- No network, builds, `nix` in tests. Private socket + state dir per test (parallel). Small output. Lightest client; real terminal only when it is the subject.
- Never wait on product timeouts in real time. Use `WM_TEST_TIME_SCALE`.
- Runner enforces 0.5 s per flow. Loaded machines: `WM_FLOW_BUDGET_SCALE` multiplies budgets (default 1). Budget overrun only: rerun once at higher scale; investigate only if it repeats at scale 4 or the flow is yours.
- Iterate with `just flow <name>` or `cargo clippy -p <crate>`; full `just check` at slice end and after final rebase, never twice in a row on unchanged code; no `just lint` right before `just check`. Prefer extending existing flows.
- Bug fix: add or extend flow failing before fix, passing after. Reuse existing flow when it can hit the regression.
- Assert specified outcome. Event order or exact trace contents only when spec requires.

## Tokens

- Search narrow. Read relevant parts first. Expand for dependencies, constraints, failures.
- Files over 150 lines: `just outline`, then `just show` or `sed -n 'A,Bp'`. No whole-file `cat`, no multi-file `cat`, no ranges summing to whole file. Docs (incl. `architecture.md`): only sections task names (`just section`). Hook `token-guard.py` blocks these and sleep loops; `# allow-read` only when whole file needed.
- No re-reads. After edit or rebase: `git diff` the file.
- Read-only command with unchanged state: never rerun. Images: view once per change, ≤1000 px wide, cropped to the changed region.
- Patches: Edit tool. No heredoc rewrite scripts (`.claude/settings.json` hook blocks them); never repeat a failed patch unchanged.
- Long output: redirect to `/tmp/<name>.log`, print tail or `grep`. Batch independent commands in one call.
- Never Read whole `/tmp` diffs, logs or tool-result dumps: `rg`, `tail`.
- `just lint` and `check-quality.py --fix` once per commit, not per edit. Chain steps in one `nix develop -c sh -c '…'`.
- Long job: `cmd >/tmp/<branch>-<step>.log 2>&1; echo EXIT=$? >>/tmp/<branch>-<step>.log` (unique name: agents share /tmp); wait with long yield (60 s); no status-only calls; read log once after exit with `rg 'EXIT|error|FAILED|panicked'`. Use `run_in_background`, then wait for its notification; no `sleep`, `until`/`pgrep` poll loops, Monitor or ScheduleWakeup. Read code while it runs.
- AGENTS.md already in context: never cat it.
- Correctness and verification outrank token savings.
- Every `docs/` file stays linked from AGENTS.md or architecture.md (Docs section). Delete docs when their content is done or superseded (git keeps history). `just lint` enforces.
- Agent-read docs (this file, `docs/` except `research/` and dated reports): terse, one fact once, no rationale, link not repeat.
