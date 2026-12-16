# Long workloads

Builds and stress runs take minutes. Keep the machine busy and measure only what matters. Method is in [performance method](PERFORMANCE.md); commands are in [profiling](../development/profiling.md#stress-a-branch).

## Waiting

- Run long builds and measurements in the background. Wait for a completion notification; never poll with sleep loops.
- While a run measures, prepare the next change in a second worktree.

## Planning

- Before any measurement, write a short ranked list of hypotheses with expected gains.
- Skip any hypothesis predicted to fall under the noise floor.
- Push each accepted improvement to `dev` at once, so later work starts from it.

## Compile time

- Measure incremental compile time: make a one-line edit in a hot crate.
- Run cold builds only for final evidence; lanes keep warm builds between commits.
- At most 4 agents compile at once; at most one of them runs a heavy job (full build, stress run, cold timing).

## Stress runs

- Iterate in a build lane with `bench-fast`, quick mode and opt switches; confirm once per batch with a release run. Steps and acceptance rule are in [stress loop](STRESS-LOOP.md).
- Measure base and head on the same machine. Use three or more runs only near the noise floor.
