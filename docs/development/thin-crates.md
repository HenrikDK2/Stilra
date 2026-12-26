# Thin crates

`just tool check-crates` checks the same graph as lint. A crate above 5,000 Rust lines with over 50,000 downstream lines needs a paired package called `NAME-api`. Put that package in the owner's `api/` directory. Put only shared contracts and small direct operations there. Keep existing public import paths by reexporting. Avoid dynamic dispatch on hot paths.

The check counts lines under each workspace member's `src/`, including inline tests. The deepest member owns a nested path. It follows normal Cargo dependencies including optional ones. Shared downstream crates count once. Dev and build edges do not count.

- An API crate cannot exceed 5,000 lines or depend even indirectly on its implementation.
- Libraries should depend directly on the API. A binary may link the implementation if all its transitive callers are also programs.
- The [debt ledger](../../tools/scripts/checks/baselines/thin-crates.tsv) records exact sizes and nonfinal callers still needing separation. Reduce the size entry after a reduction and delete resolved rows. New entries and increases fail against the ledger in HEAD and the comparison revision where present. CI supplies the previous push tip or pull-request base through `STILRA_CHECK_BASE`. Locally the guard uses a shared development base, HEAD for pending work, or the parent of a clean tip. Missing requested history fails the check. This is separate from the 25,000-line advisory review.

## What changed

OS callers using XDG paths, atomic writes, random bytes, scaled time or private sockets can now use `stilra-os-api`. File URI edits no longer rebuild tracing through OS. Network secret-agent imports desktop parsing through `stilra-desktop-api`, which uses the same key-file reader as icons via `stilra-icons-api`. Desktop implementation edits no longer reach network that way. These cuts reduced normal transitive dependents of file URI from 67 to 33 and desktop from 25 to 21.

We compared isolated checkouts of `18537f5bc` and the new graph on four EPYC threads with nightly-2026-12-04. Build `stilra-file-uri`, `stilra-trace`, `stilra-test` and `stilra-image` together with `stilra-image/slideshow`. Insert one to six changing black-box calls at the start of `encode`, rebuilding after each edit. Discarding the first sample, median wall time went from 1.132 s to 0.198 s. Cargo reported one rebuilt unit instead of five. This measures a narrow warm path. Applications using full file handling still need OS.

See [iteration](iteration.md) for measurement and [the source map](../reference/source-map.md) for owners.
