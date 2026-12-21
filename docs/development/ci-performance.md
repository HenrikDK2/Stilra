# Measure CI costs

Follow [performance methodology](performance.md) and [coverage contracts](checks.md).
Match workloads, compilers, CPUs, renderers and inputs;
distinguish cold and warm runs.

Native CI uses `nix develop .#ci` for build tools and private fixtures.
The default shell adds browsers, terminals, nested compositors and profilers.
`ci.yml` has a needs-graph; the critical path targets eight minutes and a docs-only push three.
`tools` builds `stilra-dev` once (cached on its sources) and every job downloads it as `STILRA_DEV_BIN`.
`dev-build`, `lint` and `flow-build` compile once and save `.target`; test jobs restore it and
`stilra-dev stamp-sources` marks files unchanged since the cached build as old, so Cargo
rebuilds only changed crates. DE journeys shard four ways (`de-smoke --shard I/N`) and build what the restored cache lacks; shard 2 also builds and runs the boot library checks.
The four `components` shards (flake checks `vmtest-components-a` to `-d`, covering all
stilra components of the driver) build only what no binary cache holds;
Cachix carries outputs to `session`, which substitutes the closure and runs the KVM session.
`repo-tools` runs tool tests beside flow jobs.
Tests use nextest, one filterset run per step; doctests `cargo test --doc`.
Selected steps use wild (dev profile) or mold; profiles, features, filters stay.

## Command measurements

CI measures phases including DMA-BUF setup with `tools/scripts/dev/run --tee NAME -- COMMAND...`. Logs retain live output. Failures and signals propagate.
It preserves `.target/logs/timings.tsv` and appends
`command-metrics.jsonl` with wall time, child CPU time, largest child RSS, CPU
availability and the Actions revision.

`stilra-dev ci-summary` renders measurements; the `policy` job adds non-blocking crate and cache reports.
The `ci` job merges per-job measurements into one `command-costs` artifact; logs upload only on failure.
They cover compilation durations, test counts, ignores and skips.

Launcher fixtures record group/call wall times (null when unavailable), Cargo
operation counts and Cargo timings.

Session reports include bounded runtime-reference fragments. Incomplete collection
emits a warning and cannot establish a dependency's file-level cause.

Largest child RSS is not aggregate memory. Never sum overlapping wall or CPU times.
Obtain queue time and runner minutes from Actions job metadata.

## Acceptance

Count cache restoration, preparation and publication in the total cost.
A cache hit never establishes a passing test. Check source, dependencies, compiler,
features, flags, build scripts, included resources, branch changes, concurrent
access and interrupted preparation before accepting reuse.

Keep shipping and test configurations distinct. Independent default-feature
checks catch dependencies hidden by feature unification.
Retain required workloads and visible-result assertions. A running pipeline is never
cancelled; cancelled runs do not establish successful checks.
