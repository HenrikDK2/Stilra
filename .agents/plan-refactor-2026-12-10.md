# Stilra: iteration speed, token usage, big refactor

## 1. Context
Iteration is slow everywhere (worker loop, merge gate, cloud start) and agent sessions are expensive (12-09:
workers $369/day, lead about $125/day). The owner wants one big refactor, done once, protected by checks so it
need not be repeated. Order is strict: Phase 1 speed, Phase 2 tokens (lowers the cost of Phase 3), Phase 3
refactor. The owner approves before each phase; each phase gate is a question round for the next phase based on
what was learned. Online research is allowed in every phase; each brief names what to look up.

## 2. Owner decisions (2026-12-10, binding; 60 answers condensed)
Process
- Phases 1-2 merge to main step by step. Phase 3 collects on one pushed branch `refactor` (storage only), main
  untouched, switched in one step when the full suite is green. Green suite is the only criterion.
- Owner installs nothing until all phases are done. The old "pending owner checks" list is dropped.
- Max 3 concurrent workers. No spending cap. Effort medium everywhere. Compaction window stays 300K; context
  handling untouched. Models: top tier for compositor, low-level/unsafe and security review; cheaper tiers elsewhere.
- Reports: milestones and decisions only. Phase gate = next-phase questions. New requests queued unless blocking.
- Agents build and test only the fastest-to-build profile. Owner's NixOS/Home Manager build stays full release.
- Nix is the only supported install path. Cloud: setup script may change, machine stays 4 vCPU.
- Old `worker/*` branches on GitHub are deleted after the Phase 1 landing; afterwards each branch on merge/close.
Phase 1
- Targets (4 vCPU): warm edit-to-verdict < 60 s; merge to main < 5 min; full suite < 8 min including VM boots,
  real-app runs and performance cases (what cannot fit is cut down or dropped); first command of a new session
  to first verdict < 2 min.
- Merge gate: lint + affected crate tests + mapped end-to-end cases. Full suite at phase ends, stage ends and
  before any owner build; failures bisected.
- Known-red list empty and every flaky case 20/20 before Phase 1 ends (fix causes, no retries).
- Renderer: in Phase 1 the tests stop running the CPU compose path (small CPU set kept for the three CPU-only
  features); the code is removed in Phase 3.
- End-to-end harness rewritten in Rust now. Fresh sandbox + compositor per case, direct session boot (greeter only
  in greeter/login cases). Test builds get a test-only control channel: state and input through the channel,
  looks through pixels. Port by risk; lead decides drops, one-line reason each. Per merge: small stand-in clients;
  real browsers only in the full suite. Performance cases full suite only. NixOS VM tests in the full suite and
  on changes to Nix packaging or display backend.
- Nothing visual is stored: no screenshots, reference images, plans or dumps in git. Shots on demand into the
  untracked build dir, sent in chat for visible design changes.
- Open branches: land what passes after rebase, drop the rest.
Phase 3
- Goals: structure, duplication, simplify/delete, tests and tooling, remove what the owner never uses. Behavior,
  config format and Nix options may change (migration list). Performance regressions do not block.
- Stay: all packages, Xwayland, HDR, capture/sharing, `stilra hdr`, `stilra shortcuts`, profiler, ssh-askpass.
- Delete: compositor CPU renderer, nested backend, most benchmarks, `.agents/` plans/audit/dumps, `shots/`,
  hand-maintained catalogs (or generate them).
- Vulkan only. No-GPU machines of any kind must work properly on lavapipe, shipped by the Nix package, proven by
  the VM test. GPU loss: continue on lavapipe, return to the GPU when it recovers. Mixed HDR+SDR monitors,
  capture with veil/excluded windows and the translucent HDR pointer are rebuilt on Vulkan first.
- Split `wm` and `stilra-sys` into crates; other large crates (files, panel, portal, ui, app) where analysis
  shows a one-way seam; purposeless tiny crates merged back.
- Third-party crates allowed from now on, lead decides and records, never where own code is or can be faster.
  The 37k lines of own protocol/format code are each evaluated with measurements and replaced where the library wins.
- 500-line file limit. Lead decides internal conventions, written down with reasons, enforced by checks.
- Test-only switches compiled out of release builds. Unit tests reviewed and pruned under "no test without a
  named risk". Behavior docs stay the contract and are updated; each case names the section it protects.
- All Python becomes Rust except a tiny bootstrap (dev-shell entry, cloud prep, hook launcher). Profile
  analysis: slim to what was used, port, no longer installed on the owner's system.
- Removal inventory per area with keep/delete suggestion and reason; owner corrects in batches.
- Issue report: hotkey next to the profile key + `stilra report`; one zip in HOME named
  `stilra-report-2026-12-10-14.32.zip`; whole current session, deduplicated logs + system facts (build commit,
  GPU/driver, kernel, monitors, HDR state, config); no screenshot, no trace, no prompt; older logs stay 7 days on
  disk and never enter a report; crashes write the same zip. Profile key writes the same slim content plus the
  recording, same naming.
- Structure protected afterwards by automated checks; a violating change needs owner approval.
- Every UI component lives in one shared crate (`stilra_ui`); none in `stilra_app` or app crates. Design work reuses
  existing components before adding new ones. Phase 3: one agent goes through all UI components across the DE,
  moves the strays into `stilra_ui`, merges those that can be merged into one, and leaves a documented component
  library every surface reuses; then a check forbids components elsewhere.

## 3. Facts the plan rests on (measured; sources in commit bodies, timings.tsv, surveys of 12-10)
Speed
- Full gate 1544 s mean: build 408 s (two differing flow builds + up to three nix builds, serial) + suite 1003 s.
  62 cases, 145 runs; summed run time 742 s CPU path + 929 s Vulkan; 2 desktops in parallel.
- Every case boots greeter -> session -> logout. State is read from pixels and log lines; 79 fixed sleeps; a new
  process per injected pointer command; frames are 6 MB PPM files watched by inotify; pure-Python pixel loops.
- Virtual clock exists product-side (`libs/platform/sys/src/vclock.rs`); 4 cases use it; quiescence is found by
  scanning /proc twice 30 ms apart.
- `scripts/journey/journey-paths.toml` sends every `libs/` and `packages/wm/` change to all cases.
- Cold worker 215 s to first gate; setup script reruns per boot, its stamps do not survive. Warm: build 3-8 s,
  wm tests 35 s, `--changed` after a colour-crate touch 92 s, lint 7-25 s (clippy up to 374 s cold).
- Reusable Rust pieces: `packages/wm/wm/tests/support` test client (12.7k lines, about 45 client modules),
  `packages/panel/panel/examples/panel-fixtures` (fake NetworkManager/BlueZ/power/MPRIS), `wm-bench` virtual
  keyboard/pointer clients, `libs/support/test` (sandbox dirs, watchdog), `libs/protocol/x11`, `stilra-dbus`
  object server. Python-only fakes to port: greetd, polkit, keyring, network secrets, udisks, pulse (about 1.9k lines).
Renderer
- The CPU path is the `None` branch of `State.gpu`, not a separate renderer: about 3.1k lines certain, 8-10k
  with entangled files. Capture already reads Vulkan frames back; test frame dumps work on Vulkan.
- CPU-only today: mixed HDR/SDR output, capture with veil/exclusions, translucent HDR pointer, device-loss
  continuation, KMS dumb-buffer fallback when Vulkan targets cannot be scanned out. No Vulkan-to-dumb-buffer
  readback exists yet. Auto selects Vulkan only on the real display backend. Nix modules ship no lavapipe.
  `nix/tests/session.nix` relies on the CPU fallback.
Structure
- `stilra-sys` 29.5k lines: Vulkan 14k (used only by `wm` and `wm-bench`), DRM/device 2.7k (same), memory 4.2k,
  event/time 2.2k, OS 2.4k, colour kernels 1.7k, profiling 1.8k. 33 of 35 dependents use neither Vulkan nor DRM.
- `wm`: binary-only crate, 85k lines + 12.7k test client. `State` has 121 fields; 172 files contain `impl State`;
  `Surface` has 124 fields. Bins `stilra` and `stilra-session` share no code with it.
- Layer order with fewest violations: platform < support < protocol < toolkit < services < facade; three edges
  to fix (`ui`->`config`, `icons`->`desktop`, `share-protocol`->`image`).
- Duplication: three incompatible modifier-bit encodings; five `Color` types; four hex parsers; three ad-hoc
  socket protocols; error styles mixed (151 `Box<dyn Error>`, 67 `Result<_, String>`).
- Python: dev 4.7k, checks 3.3k, hooks 2.1k, benches 15.7k (none gated; 50 files unreferenced), wm-bench drivers
  5k, profile analysis 14.5k (the only Python shipped to the owner). `stilra-logs`/`stilra-crash-report` are bash.
Tokens
- Cost = calls x resident context. Cache reads 62 %. Fixed prefix 32-46K tokens, about 65 % tool schemas.
  3-4 hook refusals per worker session. Lead in two days: 292 handoff commits, 312 notification reads, 69 Stop
  refusals. Resuming a worker idle > 1 h rewrites 1.7-1.9x its context.

## 4. Step 0 (before Phase 1)
- Close the last live worker (panel-dashboard flakes): merge if gated, else keep its findings in the commit body; archive.
- Record this plan's decisions in handoff Decisions and its work packages in Queued; delete the finished plan
  file from `~/.claude/plans` (it is re-injected otherwise).

## 5. Phase 1: iteration speed (on main)
Every WP reports before/after on a named SHA with the measuring command. Tier: B basic, W worker, H hard.

| WP | Work | Paths | Tier | Acceptance |
|---|---|---|---|---|
| 1.0 Baseline + research | 3 runs each on one SHA: cold-start phases, warm verdict for a leaf/colour/wm touch, one merge with and without seeded scratch target, full suite, `cargo build --timings`, whether the cloud machine has KVM (VM test time), lavapipe thread behaviour with 3 parallel desktops. Research: rustc/cargo compile-time practice, how Smithay/cosmic-comp, wlroots, KWin, Mutter, Weston test headless (control protocols, virtual time), lavapipe tuning | none | W | table min/median/max in the commit body |
| 1.1 Build settings | One build invocation for the suite (merge the two flow builds, no nix eval on the hot path); experiments on the flow profile (CGUs, dependency opt-level, incremental, linker); `cargo check` verdict path; doctests only at merge; `stilra` and `stilra-session` bins and the test client moved out of the `wm` crate (they share no code; cuts relink and test-build time) | `Cargo.toml`, `.cargo/config.toml`, `.justfile`, `scripts/dev/test-crates.py`, `packages/wm` | W | each kept change >= 10 % on a touch point |
| 1.2 Selection | Cases and crate tests chosen by reverse dependencies of what a case boots plus per-case path tags for compositor modules; replaces "all" for `libs/` and `packages/wm/` | `scripts/journey/journey_paths.py`, `journey-paths.toml`, `scripts/dev/gate_journeys.py` (later the harness metadata) | W | colour-crate touch selects < 40 % of cases; warm verdict < 60 s for the three touch points |
| 1.3 Cold start | Find why prep stamps vanish; setup script proposal for the owner (prep, dev env, cargo fetch, flow build of workspace + test binaries), idempotent, fail-soft, safe to rerun per boot | `scripts/dev/cloud-nix-prep`, `scripts/dev/dev`, `scripts/dev/sandbox` | W | first command to first verdict < 120 s in 3 fresh sessions |
| 1.4 Merge pipeline | Targeted gate at merge; `full` command = whole suite + VM tests + real apps with bisect; scratch-worktree cache kept only if 1.0 shows hits, else shared target | `scripts/dev/lead_merge.py`, `gate.py`, `gate_cache.py` | W | median merge < 300 s over 10 merges |
| 1.5 Open branches | Rebase, gate, land or drop with a note: bd-bookmarks-dnd, fc2-files-caption, ht-hdr-tools, NT notification design, lk-lock-idle, H7 (6f46da5), pd flakes, dp-dock-peek. Then delete all `worker/*` branches | per branch | W | each landed or closed; branch list empty |
| 1.6 Tests off the CPU path | Default renderer list becomes Vulkan (lavapipe); a small CPU set remains only for mixed HDR, veiled capture, translucent HDR pointer, CPU fallback boot; known-red entries for the CPU leg removed | `scripts/journey/suite.py`, `nix/tests/journey.nix`, `scripts/dev/known_red.py` | W | suite run count about halves; CPU set listed with reasons |
| 1.7 Test control channel | Test-build-only channel in the compositor (and app framework where needed): window list/geometry/focus, animation and frame state, input injection, frame fetch from memory, clock advance with idle acknowledgement (the /proc scan stays only for cases with third-party clients). Thin module behind one interface so Phase 3 can move it | `packages/wm/wm/src` (new module), `libs/facade/app`, `libs/platform/sys/src/vclock.rs` | H | queries answer in < 1 ms; absent from a build without the test feature; security review by lead |
| 1.8 Harness core + pilot | New harness crate: bwrap sandbox (flags ported from `scripts/dev/sandbox`), private buses, direct session boot, virtual clock for every case except tagged real-time ones, event-driven waits (no sleeps), numeric frame assertions with tolerances calibrated on lavapipe, `shot()` on demand to `.target`, scheduler with CPU-1 desktops and capped lavapipe threads, per-case metadata next to the case (risk, behavior-doc section, packages/paths, clock, boot mode, full-suite-only). Pilot: one panel/launcher case, one files visual case, one compositor drag case | new `libs/support/journey`; cases beside their package | H | each pilot case < 4 s, 20/20, fails on the same injected fault as the Python case; lead reviews design before mass port |
| 1.9 Fakes and stand-ins | Port Python fakes (greetd, polkit, keyring, network secrets, udisks, pulse) onto `stilra-dbus`; raw X11 clients onto `libs/protocol/x11`; stand-in clients for the browser-specific protocol behavior (dmabuf RGBA, file chooser, activation) | harness crate fixtures | W | cases using them pass 20/20 |
| 1.10 Port by risk | Order: crash/device loss, lock/greeter/polkit, compositor input and drag, capture/HDR/colour, files/dock/panel, visual polish. Three workers on disjoint areas. Tracking table (untracked, summarised in commit bodies): case, claimed risk, ported or why dropped, covering test. Both suites run until the table is complete, then `scripts/journey` and its checks are deleted | cases per area | W; H for compositor cases | all cases ported or dropped with reason; Python suite gone |
| 1.11 Red and flaky | Empty `scripts/dev/known-red.toml`, then delete the tolerated-red mechanism; each flaky case classified (timing -> virtual clock/channel, product race -> fix, bad assertion -> rewrite) | product + cases | W/H | zero known-red; 20/20 per case |
| 1.12 Fit the 8 minutes | Trim what remains: VM tests (subtests merged, only run when the machine can accelerate them, else reduced to the boot proofs), real-app runs in parallel, performance cases shortened to the minimum window that still detects the fault | harness, `nix/tests` | W | full suite < 8 min, everything included; each cut listed with reason |
| 1.13 Test policy | Instructions: a test names its risk; behavior through harness cases, unit tests only where no interaction reaches; nothing visual stored; lint check for stored images/dumps | `docs/workflow/verification.md`, `AGENTS.md`, `scripts/checks` | lead | checks pass and fail on a planted violation |
| 1.14 Re-measure | 1.0 commands on the final SHA | none | W | four targets met or the gap explained; Phase 1 gate |

Waves: 1.0 | 1.1 + 1.2 + 1.3 | 1.5 + 1.6, then 1.7 + 1.4 | 1.8 with 1.9 | 1.10 (three areas) + 1.11 | 1.12, 1.13, 1.14.
Phase 1 gate to owner: results in two lines, then the Phase 2 question round.

## 6. Phase 2: token usage (on main)
Levers left under the constraints: fewer calls, smaller fixed prefix, fewer cache rewrites, cheaper lead bookkeeping.

| WP | Work | Acceptance |
|---|---|---|
| 2.0 Baseline | `scripts/dev/transcript-stats.py` over Phase 1 sessions: cost, calls, first-call tokens, refusals, cost per merged change, per tier. Carry the still-valid items of the two `.agents` token plans into `docs/workflow` (they are deleted in Phase 3). Research: current Claude Code guidance on prompt caching, tool schema cost, hooks | numbers per tier |
| 2.1 Fixed prefix | Fresh-session check of which tool schemas still load at call 1 and 2; deny what no role uses in `.claude/settings.json`; mandatory docs stay inside the byte budgets enforced by `scripts/checks/check-context-budget.py` | first call < 30K tokens |
| 2.2 Fewer calls | One verdict verb for workers (build + affected tests + mapped cases, five-line result, logs on disk); token-guard false positives on commit messages and heredoc bodies fixed (`scripts/hooks/token-guard.py`); every refusal names the working alternative; Stop hooks give one precise reason; unused helper mentions removed from `docs/workflow/worker.md` | refusals < 1 per session; median calls per task -20 % |
| 2.3 Lead bookkeeping | Handoff file committed per milestone, events in an untracked journal pushed with it (removes 290 commits per two days and the top conflict file); one-line wrappers around archive and notification handling; brief template holding task facts only | lead calls per merged change -30 % |
| 2.4 Session rules | Worker idle > 1 h replaced by a fresh session with a delta brief; refactor work packages sized to one deliverable; tier table (top: compositor, low-level, security review; Sonnet: the rest; Haiku: measurements and inventories); briefs name the research to do | written in `docs/workflow/lead.md` |
| 2.5 Proof | Six pinned tasks (two per tier) before/after: cost, calls, gate green at first merge | cost per task -25 % with equal gate results; Phase 2 gate |

Waves: 2.0 | 2.1 + 2.2 + 2.3 | 2.4, 2.5. Phase 2 gate: the Phase 3 question round (first inventory batch included).

## 7. Phase 3: refactor (on `refactor`)
Rules: blocking fixes land on main and are merged into `refactor` by the lead the same day. Each stage ends with the
full suite green on `refactor`. Conventions are decided by the lead at the start of the stage that needs them and
written into `docs/architecture/architecture.md` with their reason.

S1 Inventory (B, read-only; parallel with S2). Per area (compositor, panel, files, session/greeter/lock, portal,
notifications/OSD, tools/CLI): config options, key actions, widgets, D-Bus interfaces, environment switches, debug
tools; each with keep/delete and one line why. Owner corrects in batches of about 40. Nothing is deleted without
the batch answer.

S2 Deletions first (W, three areas). `.agents/` plans/audit/dumps/profiles, `shots/`, unreferenced benchmarks (50
files) and competitor benches, nested backend (2.6k lines), retired flow fixtures, dead dependencies, then the
confirmed inventory deletions. Kept benchmarks listed by the lead with reasons (candidates: idle, startup,
frame/latency compare).

S3 Renderer to Vulkan only (H). In order, each with its case first:
1. Mixed HDR/SDR outputs on the GPU path; 2. capture with veil and exclusions on the GPU path; 3. translucent HDR
pointer parity; 4. Vulkan frame readback into dumb buffers for display hardware that cannot scan out lavapipe
images (the "any PC" path); 5. renderer selection: GPU if usable, else lavapipe, on every backend; user-visible
notice when on lavapipe; 6. device loss: rebuild the renderer on lavapipe, return to the GPU on recovery;
7. delete the CPU compose path, CPU blur cache and software-only tests; 8. Nix package and modules ship the
lavapipe driver and point the compositor at it; `nix/tests/session.nix` boots without a GPU on lavapipe.
Paths: `packages/wm/wm/src/render`, `backend/kms`, `render/gpu/lost.rs`, `nix/packages.nix`, `nix/nixos.nix`, `nix/tests`.

S4 Low-level split (H). `stilra-sys` becomes: core (syscalls, event loop, time/clock, memory, OS helpers; about
8k), Vulkan (14k, with the allocator and shaders), display (DRM, device discovery, evdev; 3k), profiling (1.8k);
colour kernels move beside `libs/toolkit/color` if the unsafe rule can be kept there, else a small kernel crate.
Unsafe stays confined to these crates (lint). 33 dependents then build without Vulkan or DRM code.

S5 Layers (W). Order platform < support < protocol < toolkit < services < facade enforced in the crate check
(replacing `scripts/checks/check-crates.py` logic); the three violating edges removed by passing theme/config data,
a desktop-lookup interface and dropping the image dependency of the share protocol. Tiny wrapper crates merged.

S6 Compositor split (H). Preparation: `State` and `Surface` broken into domain structs owned by the root, extracted
code receives narrow context types instead of `&mut State` (172 files touched mechanically, in slices). Extraction
order by fewest back-references: output scaling (pure leaf), Xwayland, input, session, profile, capture, KMS
backend, GPU renderer, effects; protocol handlers and the composition root stay in `wm`. `wm-core` stays the pure
model and grows the shared data types. The first two extractions are time-boxed and prove the approach; if they
fail, the lead brings the owner options. Then two extractions run in parallel.

S7 Other large crates (W). Files app, panel, portal, UI widgets, app framework: mapped like the compositor; split
only at one-way seams (candidates: portal picker 7k, panel dashboard 6.7k, files operations UI 4k, app-framework
screenshot and lock-screen modules).

S8 Duplication and conventions (W, three disjoint areas after S6). One modifier encoding; one `Color` type and hex
parser; one error convention; one framing for the private sockets (ctl, profile control, app command socket);
hand-rolled INI-style parsers unified; logging/trace/diagnostics boundary drawn.

S9 Own code versus libraries (W; H for PipeWire). Each of image decoders, PipeWire client, D-Bus, fonts, keyboard
layouts, SVG, X11 client: measured comparison (speed, memory, build time, binary size, lines, security history);
replaced only where the library is not slower; result recorded in a dependency register that the dependency check reads.

S10 Test switches (H). All `WM_TEST_*`/`STILRA_*` test switches, the control channel and the virtual clock behind one
test-build feature; release builds contain none; the VM tests run the real package and prove it starts without them.

S11 Tests (W). Unit tests reviewed per crate under the named-risk rule, deletions listed with reasons; every
end-to-end case carries its behavior-doc section; `docs/behavior` updated for every behavior change so far.

S12 Python to Rust (W). One dev tool binary: checks, gate, merge, watch, handoff tools, kept benchmarks, wm-bench
drivers, table generators (keysyms, filename folding), profile analysis (slimmed first, drops listed). Bootstrap
scripts remain: dev-shell entry, cloud prep, hook launcher (runs the built tool; until it exists it enforces the
git safety guards itself). Claude and Codex hook configs point at the launcher. Python leaves the Nix package.

S13 Issue report and profile zip (W). `stilra report` + hotkey beside the profile key; shared writer with the
profiler and crash path (`packages/wm/wm/src/profile`, `src/bin/stilra-session/crash_bundle.rs`); log retention 7
days; naming and content as decided; `stilra-logs` and `stilra-crash-report` scripts removed. Runs parallel to S12.

S14 Generated, not maintained (W). File ownership map, context index, coverage map, format lists and baselines
generated on demand or dropped.

S15 Guard rails (W). Checks for: layer order, crate size ceiling (set by the lead from the post-split
distribution, recorded), 500-line files, unsafe confined to the low-level crates, dependency register, named risk
per test, no stored evidence/plans/dumps, no test switches in release builds. Each check is proven by a planted violation.

S16 Docs and instructions (lead). Architecture doc with conventions and reasons, workflow docs, third-party rule,
test policy, config and Nix option migration list for the owner.

S17 Switch. Full suite green on `refactor`; main is moved to it by a normal merge (no force push); owner gets the
commit, the migration list and the deleted/dropped lists.

Stage order and concurrency: S1 + S2 | S3 (one H worker, renderer items in sequence; S4 in parallel since paths
differ except shader/Vulkan bindings, which S3 owns until item 7) | S5 | S6 | S7 + S8 | S9 + S10 | S11 + S12 + S13 |
S14, S15, S16 | S17.

## 8. Risks and handling
- Harness rewrite loses coverage: both suites run until the tracking table is complete; a port is accepted only
  if it fails on the same injected fault as the old case.
- Control channel makes tests see a different program than the owner runs: VM tests use the real package; the
  channel only reads state and injects input, it never changes behavior paths (reviewed).
- Lavapipe differs from real GPUs: tolerances calibrated on lavapipe; real-GPU behavior is unproven until the
  owner's final build, stated in each affected commit body.
- Parallel lavapipe desktops oversubscribe 4 CPUs: thread cap measured in 1.0, set by the scheduler.
- Virtual time hides timing bugs: tagged real-time cases remain, listed with reasons.
- No KVM in the cloud: VM tests reduced to the boot proofs or the 8-minute target is reported as missed with numbers.
- Harness built in Phase 1 on code that Phase 3 moves: the channel sits behind one interface; cases use only the harness API.
- `refactor` diverges from main: main takes blocking fixes only, merged across the same day.
- `State` break stalls: time-boxed first extractions, options to the owner.
- No-GPU real hardware cannot be proven in the cloud: VM test with a real kernel display device (owner chose VM only).
- Deleting something needed: inventory batches answered by the owner; benches and analysis drops listed.
- Rust dev tool missing in a fresh session: launcher keeps the git safety guards.

## 9. Verification
- Phase 1: WP 1.14 table against the four targets; known-red empty; 20/20 per case; tracking table complete
  before the Python suite is deleted; planted-violation proof for the new checks.
- Phase 2: WP 2.5 before/after with `scripts/dev/transcript-stats.py` on pinned tasks.
- Phase 3, every merge to `refactor`: lint, affected crate tests, mapped cases. Every stage end and S17: full
  suite including VM tests (package starts, session boots without GPU on lavapipe, release contains no test
  switches), each guard-rail check fails on its planted violation, a `stilra report` case asserts zip name,
  contents, deduplication and that an 8-day-old log is absent and a previous-session log is not included.
- Each phase gate: two-line result, then the next phase's questions; work continues only after the owner's answers.
