# wm

Read [architecture](docs/architecture.md) before adding files; update it last when structure changes. Behavior spec: `docs/behavior.md`. Lead starts at [Lead startup](docs/lead.md#startup). Instruction docs hold reusable rules only, no session history, assignments, approvals or recovery details.

## Commands

Prefix `nix develop -c`. Batch steps in one `nix develop -c sh -c '…'`. Cloud containers (proxy CA at `/root/.ccr/ca-bundle.crt`): run `scripts/dev/cloud-nix-prep` once before the first `nix develop`; it trusts the proxy CA in Nix builds and fills GitHub sources from git, since the proxy refuses archive downloads. No `/dev/dri`: Vulkan runs on lavapipe (`WM_VK_RENDER_NODE=0`); see [performance audit renderers](docs/performance-audit.md#measurement-catalogue).
- `just start`: first call; prints branch, main, changes, CPUs, Nix, render nodes.
- `just check` (lint + test + release build); `just lint|test|build|build-dev|size`; `just check-docs` for markdown-only changes.
- `just journey [--captures <dir>] [case...]`, `just journey-list [hint]`, `just break-check <case...> -- <patch>...`, `just frame`: see [journey quick reference](docs/journey.md#agent-quick-reference).
- `just vm-test` before pushing guest/session changes. `just dependents <crate>`. `just bench [quick]`. `just robustness [target] [iterations]`. `just session [start|launch|dump|stop]`: private headless wm.
- `just desktop` (alias `run`, `nix run .#nested`): nested on live session, humans only.
- Reading: `just layout <word>...`, `just outline <files>`, `just show <file> <name>`, `just section <doc> <heading>`, `just read <file> [start] [end]`, `just review [paths...]`.

## Talk

- Caveman talk in replies, reports, tool notes: short subject-verb-object, no articles, filler, praise, narration, restated brief, bold or headings. Tool notes ≤5 words. Normal English in code, comments, commits, docs, UI strings.
- Message lead privately only, one line: `Awaiting owner approval. <artifact>`; review verdict with reviewed SHA, required fix, evidence path; or blocker plus decision needed. Completion: `just handoff-ready` after gates and trailers delivers the line; resend only on `Lead delivery failed`. Details go in artifact or commit.
- Reach agents by Paseo ID via `send_agent_prompt` (Claude `SendMessage` cannot cross providers). Coordinate paths and slots with their owners. Only lead contacts owner or uses user-input tools.
- Never start reviewer agents or subagents. Author reviews with `just review`; lead reviews handoff and approves implementation and merge.

## Rules

- Bugs, correctness, security: follow [issue review](docs/issue-review.md).
- Work in own worktree at brief's verified local merge SHA; use its binaries and captures as design baselines. Never edit main checkout or another agent's worktree. Rebase at handoff, earlier if integration touches your files or rules; apply main's rule changes at once. Same conflict twice: report, stop. Fix merge-gate failures routed back.
- One owner per module. Stay in owned paths; report needed edits elsewhere. Flow tests/support and one-line hooks into own module allowed.
- Headless only: never test against or send input to live session. Stop every process you start by PID; never `pkill`/`killall` by name or pattern.
- Dependencies: workspace crates + `wayland-*` only (lint). Unsafe only in `libs/platform/sys/` behind safe wrappers, each block `// SAFETY:`.
- Reuse native app, service or shared API through its supported interface; keep standalone use without optional components. No in-house rewrite of an existing tool or service unless measured win; state it.
- Components build, install and run alone; depend only on `libs/*/*` and `stilra-sys`; talk via protocols/D-Bus (lint enforces graph). Flake packages: `wm` (compositor, screenshare portal, wallpaper, calibrate), `panel`, `files`, one per later app, `desktop` bundles all. wm disables features quietly when binaries are missing.
- Policy in `packages/`. Reusable GUI, logic, service and test APIs in `libs/<layer>/<part>` from first use, small crates, one concern, heavy parts behind features; defaults, builders, few arguments, example per public type. Each GUI control once as themed `libs/toolkit/ui` widget; extract app-local controls first. Record extraction and caller line counts in commit.
- Follow [code style](docs/coding-guidance.md#code-style); clarity over token limits. ≤300 code lines per file; split by concern in separate behavior-preserving commit; exempt files only shrink.
- Behavior change: read and update the relevant `docs/behavior.md` section.
- Preserve unrelated behavior, state ownership and event order; handle partial init, disconnect, teardown. Report leftovers.
- Hot paths (input/commit/render/effects/event/decode), benchmarks, perf work: read [performance](docs/coding-guidance.md#performance) first and apply from first version; justify new blocking ops, per-event allocations or wakeups.
- Durable user preferences: follow [preferences](docs/coding-guidance.md#preferences).
- Visuals: limit to requested surface, follow [design language](docs/design-language.md) (layout stability included) and its [review evidence](docs/design-language.md#review-evidence). New design or unspecified visual change: send `Awaiting owner approval. <artifact>` with captures or mockup of each state and stop until lead relays owner approval. Journey-test every implemented control.
- Record verification, entry points, commands, slow spots, call counts, wall time and one-line `roadmap:` outcome in commit. Lead owns roadmap.md.
- Budget: 60 calls per slice (40 plan/review, 10 edit/handoff, 10 verify); extend with reason. At ≥200k context (~150 calls), finish step, record leftovers in commit, hand off. Performance audits have no budget ([performance audit](docs/performance-audit.md#setup)).
- Agent guidance edits: trim affected section, state each rule once at its owner, link it, delete superseded wording; keep commands, exceptions, obligations. Link each doc from AGENTS.md or architecture Docs.

## Commits

- Amend/rewrite only own commits not on main. Rebase leaves nothing new: hand off merged SHA.
- Separate complete changes; prep refactors apart from fixes; fix ships with regression coverage.
- Before commit: `git status --short`, review in-scope edits, read new files fully. `git commit -- <paths>` (`git add` new files first); never `-A`/`-a`. Keep `Cargo.lock`, `flake.lock` tracked.
- No `Co-Authored-By` or tool attribution anywhere (lint). Hook: `cp scripts/hooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"`.

## Tests

- Run tests and headless sessions in `scripts/dev/sandbox` (renderD* and read-only DRM/PCI sysfs allowed; HOME, sessions, card*, input, uinput isolated). No network, builds or `nix` inside tests. Private socket/state per flow.
- Journey: real apps, real input, greeter through session, same host and VM journey. Assert visible frames, files, process state, logs; each assertion fails on frames lacking target state. Fails on first unexpected warn/error line. Both renderers, fractional scale, real Mesa (llvmpipe/lavapipe).
- Each bug adds failing-first interaction to existing flow, proven with `just break-check` patches that break product code (setup/config/launch breaks prove nothing). Unforceable race: say so in commit. Each feature or behavior change adds journey steps and updates coverage map.
- No sleeps, fixed waits, polling or retries; block on readiness, protocol event or exit; timeouts only fail hangs. Scale product timeouts by `WM_TEST_TIME_SCALE`. Flow budget 0.5 s × `WM_FLOW_BUDGET_SCALE`; on overrun retry once at higher scale; investigate repeats at 4.
- Unit tests only for pure parsers, codecs, math: cover empty, max, malformed, boundary, unusual encodings. Synthetic clients only for protocol paths no real app reaches; say why. Assert exact order only if specified.
- Verify per Work loop; skip full `just check` unless brief asks.

## Work loop

Brief: base SHA, owned paths, spec headings, entry points, journey steps or docs check, baseline/target if measured, lead contact.
1. Plan: read spec and code. Map each outcome to entry point, state owner, observable result. Bug: find first divergence and why fix works. Resolve unknowns by source or base repro.
2. Write whole slice in one pass with journey steps and docs. Prefer types, exhaustive matches, existing helpers. No builds or runs while writing.
3. Review with `just review`: walk each interaction through diff and assertion; check callers, event order, errors, teardown, style, perf; derive test inputs from fixture state.
4. Verify: `just lint` once per commit plus touched journeys, one dev shell per round. Reproduce bugs on base first. On failure inspect first unexpected event or frame; separate product defect from probe or environment; name expected change before rerun. Escalate only external blockers, scope or unclear intent.
5. Resolve lead returns or record why open. Commit, rebase, hand off with SHA.

## Tokens

Correctness beats token limits. Tool and read rules: [agent tooling](docs/coding-guidance.md#agent-tooling); hooks enforce bounded reads, no sleep loops, no heredoc patches. Read each needed part once, docs via `just section`, files over 150 lines via outline/show/range. No rereads; after edits use `just review`. Batch independent reads; redirect long output to `/tmp/<name>.log`.
