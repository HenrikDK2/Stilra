# Plan: worker build/gate wall time and cache (BC, 2026-12-09)

Base 3922a13. Plan only; no code/config changed. One cold sample (this session, 4 vCPU/16 GB, flow profile), single runs, no repeats: +-10% noise. Raw: `.target/logs/`, scratchpad.

## Phase table (this session; cold = fresh container, empty `.target`)
| Phase | s | Note |
| --- | --- | --- |
| clone + container | n/m | not visible from inside |
| `cloud-nix-prep` | 72 | re-ran full: store 931 MB after; `.target/dev-env/cloud-nix-prep.stamp` absent at start (gitignored), setup script (prep only) did not short-circuit it |
| first `scripts/dev/dev` (nix print-dev-env) | 42 | store 931 MB -> 8.5 GB (downloads) |
| later `dev` calls / `just start` | 0.1 / 0.2 | |
| `cargo build -p wm` (flow) | 66 | wm 30, wayland-protocols 23, stilra-sys 15, desktop 9, wm-core 7 |
| rest of workspace (flow) | 91 | cum. 157; units: wm 30, files 20, panel 19, wm-portal 16, app 14, sys 14, crypto-bigint 12, files-ops 11, desktop 10, image 7, wm-core 7, ui 7, greeter 7, network 6, dbus 6 |
| link | in unit | mold; no separate unit >1 s seen |
| `just lint` clean tree / after wm edit | 7 / 25 | scoped clippy |
| `just test-crates -p stilra-color / wm-core / wm` cold | 9 / 5 / 50 | wm: nextest build 50, run 0.4 |
| `just journey calibrate` cold | 88 | build phase 86 (bins already built: examples/`-p panel -p wm` set), run 1.5 (sw 0.7, vk 1.5) |
| same, warm | 22 -> 0 build | warm build phase 0 s; run ~1.5 s. 20 s once = leftover rebuild |
| Cold to first green targeted gate (prep+env+wm build+test-crates wm) | ~215 | 72+42+~100 |
| Cold to first journey | ~300 | + journey build 86 |

## Incremental (4 cores, warm `.target`; comment or `pub fn` append, so real edits cost more)
| Touch | build set (bins+examples) s | |
| --- | --- | --- |
| wm `config.rs` | 4.3 | |
| panel `main.rs` | 3.0 | |
| stilra-color lib | 5.5 | 32 dependent crates |
| stilra-sys lib (API append) | 6.2-8.1 | 53 dependents; unit 14 s cold |
| Touch -> gate | s | |
| `test-crates -p wm` after wm touch | 35 | |
| `test-crates -p wm` after color touch | 24 | |
| `test-crates --changed` after color touch | 92 | 32 dependents' tests built+run |
| `just lint` after wm touch | 25 | |
| journey `.py` only, warm | ~0 build + run | no cargo work |

Reverse-dependency closure (workspace crates, of 61): sys 53, os 50, test 46, dbus 32, color 32, log 30, raster 29, trace 27, svg 27, image 26; median 2, mean 10.5. Compile fan-out is absorbed by incremental (3-8 s); the cost is tests of dependents (`--changed`).

## Cores (taskset, `CARGO_BUILD_JOBS` = cpus)
| Case | 2 cpu | 4 cpu | ratio |
| --- | --- | --- | --- |
| clean rebuild wm+sys+core+desktop | 75 s | 43 s | 1.76 |
| sys API change, build set | 14-15 s | 8.1 s | 1.8 |
| cold workspace (4 cpu): CPU 309 s user / 91 s wall | | | 3.4 cores busy of 4 |

4->8 not measurable here. Estimate (unit sum 288 s, longest unit chain ~38 s, ignoring rmeta pipelining): cold workspace 91 -> ~50 s, incremental gains smaller (units serial: sys->...->wm ~30 s). OC and FS already note journey flakes at <=2-3 cpus (OC "run with 3+ CPUs"; FS reproduces under `taskset -c 0-1`): more cores also cut reruns. Cloud docs: 4 vCPU/16 GB/30 GB disk default.

## Disk/RAM
`.target` after flow workspace + tests + examples: 2.6 GB. Nix store 8.5 GB (dev shell). `~/.cargo` 99 MB. RAM 16 GB, `free` never below ~14 GB during builds (not instrumented). Disk 252 GB device, 49 GB free after this run; docs say 30 GB allowance: prebuilt flow target + store (11 GB) fits; a release/LTO target would not be worth caching. Release build ~150 s (verification.md), only for numbers.

## Fleet (list_events `result` only; `tool_use_summary` absent in the newest page, per-command times not recoverable)
`process_turn_states.tool.wall_ms` = tool wall per agent turn. Start-to-first-green not derivable (turns span hours, include research and queueing).
| Session | Turn | Turn s | Tool s (calls) | Tool share | Note |
| --- | --- | --- | --- | --- | --- |
| FS 7tTg | 5 | 175 | 30 (29) | 17% | |
| FS | 6 | 39 | 2.8 (4) | 7% | final report; software repro under `taskset -c 0-1` 5/5 |
| LK A2j5 | 10 | 60 | 29 (6) | 49% | |
| TR AKBm | 0 | 858 | 606 (49) | 71% | journey runs + bisect; "builds too slow for the bisect" |
| TR | 1 | 144 | 108 (6) | 75% | |
| HT 6Dqw | 0 | 208 | 181 (6) | 87% | hdr-banner base-red check on clean checkout |
| HT | 1 | 527 | 478 (12) | 91% | 24 hdr journey runs |
| UD 8FhN | 0 | 220 | 154 (8) | 70% | |
| UD | 1 | 101 | 77 (7) | 76% | lint + test-crates, journeys not run |
| BC (me) | whole | ~1500 | ~1100 | ~75% | |
Gate/build turns: 70-91% of wall is tool time (cargo, gate, journeys), so build/gate time dominates worker wall; model time is the rest. n=5 workers + BC. Reruns: HT ran an extra base checkout to prove base-red; TR/FS repeated runs for flakes. Collect better data: each worker's `.target/logs/timings.tsv` (already written by `scripts/dev/run`: ts name seconds exit) lost on reclaim; ask workers to quote its totals in the handoff (BC1 below).

## Findings
1. Cold start is nix + deps, not product code: 114 s (prep 72 + env 42) before cargo, 157 s cargo workspace (about 66 s for wm alone), 86 s journey build. A worker whose gate is `test-crates -p X` pays ~215 s before its first result.
2. `cloud-nix-prep` is the only setup-script work. Docs: a setup script finishing in ~5 min is snapshotted and reused (about 2 days; rebuilt on script/host-list change), later sessions skip it (https://code.claude.com/docs/en/cloud-environments.md#environment-caching). Here it ran again for 72 s with the stamp missing: either the snapshot was not reused (expired/changed script) or prep did nothing durable. Unverified which; OWNER can see setup logs.
3. Warm incremental builds are cheap (3-8 s); gate cost is test build (24-50 s) and `--changed` fan-out (92 s).
4. Journey run cost is small once built (1.5 s calibrate); the 1901 s merge gate is journey wall, owned by MG/JS, not build.
5. A scratch gate worktree (MG3) is a cold target dir: +157+86 s per merge unless seeded (`scripts/dev/seed-target.py` exists; fingerprints are mtime+path keyed, verify it works for a new path).

## Proposals ranked (saving per worker task unless noted)
| # | Proposal | Saving | Cost | Risk | Who |
| --- | --- | --- | --- | --- | --- |
| 1 | OWNER: setup script warms the cache snapshot: `cloud-nix-prep`; `scripts/dev/dev true` (nix shell, GC-rooted in `.target/dev-env`); `cargo fetch --locked`; `cargo flow-build -p wm` (66 s) in parallel where possible; total ~72+42+66 = 180 s < 300 s limit. Do not add `--workspace` (271 s, near the limit; uncached if exceeded) | 114 s certain (prep+env), +~60-100 s deps/crates not touched by the task, i.e. ~3 min per worker | env edit; snapshot rebuilt ~2 days | `.target` is in the checkout: needs test that snapshot keeps clone+target and that cargo reuses it after the worker's `git checkout <base>` (mtime: only files changed since snapshot rebuild; path /home/user/Stilra unchanged). Worker base may trail main by a few commits: rebuild of touched crates only (~5-30 s) | OWNER applies; BC verifies in a new session |
| 2 | OWNER: 8 vCPU environment | cold workspace ~91 -> ~50 s (est.), 2->4 measured 1.8x; fewer load flakes/reruns; `taskset` reproductions | cost | est. only above 4 | OWNER (ENV item) |
| 3 | `test-crates --changed`: build/run dependents only when the public API changed (or cap depth to direct dependents) on workers; full closure at merge | up to ~60 s on low-level touches (color 92 -> ~30 s), 0 on leaf | script change `scripts/dev/test-crates.py` | misses a dependent's regression until merge; lead gate stays full | lead assigns; not BC |
| 4 | MG3 scratch worktree seeded from main's `.target` (seed-target.py or `cp --reflink`) | per merge +243 s avoided (cold 157+86) | in MG3 | stale fingerprints => rebuild, harmless | MG |
| 5 | BC1: handoff quotes `.target/logs/timings.tsv` totals (build/gate seconds, reruns) | fleet data next time; no saving itself | docs/workflow/worker.md line | none | lead |
| 6 | Keep `[profile.flow]` as is (mold, opt-level 1, cgu 32, debug 0, incremental). No measured headroom here; untested: opt-level 0 for non-hot crates (journeys time-budget, JS owns) | 0 | | | skip |
| 7 | Reject: sccache (incremental flow builds bypass it; cold deps covered by #1; needs remote storage+credentials), shared `CARGO_TARGET_DIR` (one worktree per worker container), nextest (already used), journey binary reuse across sw/vk (already one build phase, warm 0 s), workspace split (incremental absorbs fan-out 3-8 s; cost is tests, see #3) | 0 | | | |

Per lead merge: #4 up to 243 s, #1 does not apply (lead tree persists). Per worker: #1 ~180-270 s, #2 ~40 s on cold, ~10-20 s per incremental test build, #3 ~60 s on low-level touches.

## Comparable projects
- niri `.github/workflows/ci.yml`: `Swatinem/rust-cache@v2` in every Rust job; no sccache, no nextest, `nix flake check` with no cache (https://raw.githubusercontent.com/YaLTeR/niri/main/.github/workflows/ci.yml).
- cosmic-comp `.github/workflows/ci.yml`: `actions-rust-lang/setup-rust-toolchain@v1`, no explicit cache steps (https://raw.githubusercontent.com/pop-os/cosmic-comp/master/.github/workflows/ci.yml); smithay not fetched.
- sccache vs rust-cache on ephemeral CI, GitHub 10 GB repo cache limit: https://depot.dev/blog/sccache-in-github-actions. Relevance: both cache a CI target dir or compiler output keyed by lockfile/rustc, i.e. proposal #1 (snapshot target dir) is the same pattern; sccache is for ephemeral non-incremental CI and gives nothing for incremental flow builds.

## Verification still needed (not done here)
- #1 in a fresh session after an owner script change: time `just test-crates -p wm` from session start; confirm snapshot keeps `.target` and cargo does not rebuild untouched crates.
- 8-core scaling.
- Journey build phase split (86 s: examples vs bins) belongs to JS.
