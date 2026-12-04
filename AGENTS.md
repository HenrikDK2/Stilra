# wm

Structure and where features go: `docs/architecture.md` (read before adding a file; update it when structure changes). Behavior spec: `docs/phase1.md`.

## Commands

Prefix with `nix develop -c`.
- `just check`: lint + test + release build
- `just lint`, `just test`, `just build`, `just build-dev`, `just size`
- `just bench [quick]`: latency/resource report from private headless sessions
- `just session [start|launch|dump|stop]`: private headless wm
- `just run`: nested wm on the live desktop, Alt shortcuts; humans only
- `just outline <files>`: declarations with line numbers. `just show <file> <name>`: one fn/struct/impl. `just section <doc> <heading>`: one doc section.

## Rules

- Work in your own git worktree and branch; never edit the main checkout or another agent's worktree. The lead merges.
- Stay in the paths your task names; one owner per module at a time. Need a change elsewhere: report it, do not make it. Exceptions, no need to ask: flow tests and their support code; one-line hooks that call into your module.
- New feature: gets an optimization phase after it works and is committed, run by a fresh agent the lead starts: profile, measure (latency, CPU, memory, wakeups, binary size), remove waste. Each kept change is its own commit with before/after numbers; report the table and what was rejected.
- Feature report ends with a handoff for that agent, max 15 lines: files and entry points, how to run and measure it, known slow spots.
- Rebase on `main` before reporting done; `just check` must pass on your branch alone.
- Never test against or send input to the live session. Use headless; stop every process you start.
- Dependencies: workspace crates and `wayland-*` only, never `libc`/`rustix`/others even if transitive. `just lint` enforces.
- Unsafe: only in `crates/wm/sys/`, behind safe wrappers, each block with `// SAFETY:` invariants.
- Follow repo conventions. Smallest complete change. Preserve behavior outside scope.
- Source files stay under 300 lines, one concern each; split a file you are growing past that (own commit, no behavior change).
- Behavior changes: read the relevant `docs/phase1.md` section; update it when specified behavior changes.
- Keep existing state ownership and event ordering. Lifecycle changes handle partial initialization, disconnect and teardown.
- Input, window-event and render paths: reuse existing readiness signals and buffers. New blocking operations, per-event allocations or wakeups need before/after measurements.
- Before reporting done: `just lint` and `just test`. Changes to input, window-event, render or other latency/resource paths: before/after `just bench quick`.
- Keep `Cargo.lock` and `flake.lock` tracked.

## Commits

- Commit by default: each logical change as soon as it is complete and its relevant checks pass. Task-specific commit instructions win.
- Small and focused: every commit independently reviewable and revertible. Separate a preparatory refactor from the fix it enables; keep a fix and its regression test together.
- Before committing: `git status --short`; review `git diff HEAD -- <paths>` and read each new file in full. Only intended changes.
- Commit by explicit path (`git commit -- <paths>`), never `git add -A` or `git commit -a`. Leave out paths with unrelated edits; report if that blocks the commit.
- Message: clear, describes what changed.

## Tests

- Whole interaction flows only, never per-function: start headless `wm`, drive it like a user, assert on trace events, frame dumps, exit status.
- No sleeps, fixed waits, polling or retries. Block on the event (socket ready, protocol event, process exit); timeouts only fail hung tests.
- No network, builds or `nix` calls in tests. Private socket and state dir per test (parallel). Small output. Lightest client; a real terminal only when it is the subject.

- Bug fixes: add or extend a flow that fails before the fix and passes after; reuse an existing flow when it can exercise the regression.
- Assert the specified outcome; event order or exact trace contents only when the spec requires them.

## Working style

- Reply: outcome first, brief, no filler or narration. Keep failures, skipped steps, tradeoffs, measurements.
- Tokens: search narrowly, read relevant sections first, trim tool output (log tails). Expand for dependencies, constraints, failures.
- Files over 150 lines: `just outline`, then `just show` for the item or `sed -n 'A,Bp'` for the range; no whole-file `cat` and no ranges that add up to the whole file. Docs: only the sections your task names (`just section`).
- Do not re-read what you already read; after edits or a rebase, `git diff` the file instead.
- Long output: redirect to `/tmp/<name>.log`, print the tail or a `grep`. Batch independent commands in one call.
- Correctness and verification outrank token savings.
- Docs agents read (this file and `docs/` except `research/` and dated reports): terse, one fact once, no rationale prose, link instead of repeating.
