# Measure CI costs

Follow [performance methodology](performance.md) and [coverage contracts](checks.md).
Match workloads, compilers, CPUs, renderers and inputs;
distinguish cold and warm runs.

Native CI uses `nix develop .#ci` for build tools and private fixtures.
The default shell adds browsers, terminals, nested compositors and profilers.
Staging jobs target ten minutes: Agent VM splits desktop, packages,
tooling, nixchecks, and a session pipeline; DE journeys shard four ways (`de-smoke --shard I/N`) compiling once per job.
The session pipeline builds the component closure in four parallel `components` shards
(flake checks `vmtest-components-a` to `-d`, which must cover every stilra component of the
driver), ships each as a `file://` NAR (`session-store`) cached under the commit, and the
`session` job imports them, builds the small driver and runs the KVM session.
Selected steps use mold; profiles, features, filters stay. Session tests await Polkit prompt readiness before typing.

## Command measurements

CI measures phases including DMA-BUF setup with `tools/scripts/dev/run --tee NAME -- COMMAND...`. Logs retain live output. Failures and signals propagate.
It preserves `.target/logs/timings.tsv` and appends
`command-metrics.jsonl` with wall time, child CPU time, largest child RSS, CPU
availability and the Actions revision.

`stilra-dev ci-summary` renders measurements; agent-policy adds non-blocking crate and cache reports.
The `command-costs-*` artifacts preserve measurements and logs, including failures,
Cargo compilation durations, test counts, ignores, skips and Nix build output.

Launcher fixtures record group/call wall times (null when unavailable), Cargo
operation counts and Cargo timings. Source proofs retain identities and timings.
Sharing directory listings preserved outputs without reliable speedup.

Session reports include bounded runtime-reference fragments. Incomplete collection
emits a warning and cannot establish a dependency's file-level cause.

Largest child RSS is not simultaneous aggregate memory. Nested and concurrent phases overlap;
do not sum their wall or child CPU times. Obtain queue time, execution time and
aggregate runner minutes from Actions job metadata. Compilation time reported by
Cargo includes coordination and linking; it is not pure compiler CPU time.

## Acceptance

Measure cache restoration, preparation and publication as part of the total cost.
A cache hit never establishes a passing test. Check source, dependencies, compiler,
features, flags, build scripts, included resources, branch changes, concurrent
access and interrupted preparation before accepting reuse.

Keep shipping and test configurations distinct. Independent default-feature
checks catch dependencies hidden by feature unification.
Cargo honors `CARGO_BUILD_JOBS` or configured jobs.
Retain required workloads and visible-result assertions. Cancellation stays within
each workflow and ref; cancelled runs do not establish successful checks.
