# Nix component builds

How each component is packaged so an edit rebuilds only what it must. Run `just explain-package files` for selected crates, resources, fallback reasons,
declared runtime inputs and installer references. [Packages](../../nix/packages.nix)
retain separate Cargo invocations and default features over one build-only dependency
layer (never push it to a cache) and drop Rust toolchain references. This evaluates
metadata, without building or checking the installed closure.

## Source identity

[Source selection](../../nix/lib/component-source.nix) retains every workspace manifest
and the unchanged lockfile. Each component receives:

- its normal/build path dependency closure, including optional and target-specific dependencies;
- complete crate directories, literal included resources and installation data.

Unrelated targets keep their names and fail compilation.

Unsupported globs, unresolved dependencies, missing manifests or target sources
fail evaluation.
Filtering requires audited hashes for Cargo.lock, the revision script and the local
shader and unit-test macros ([pinned](../../nix/lib/audited-hashes.nix)). A stale hash fails evaluation
and `stilra-dev check-audited-hashes` with `FILE audited-hash: …. Fix: …`; it never falls
back to the full source. Review readers and inputs, then re-pin the hash.
Sources broaden for symlinks, external targets, unknown includes, unaudited workspace
procedural macros and unreviewed build scripts.
POSIX classes match brackets and braces. Unsupported tokens, renamed includes, inner path attributes and
conditional attributes beyond existing Debug/PartialEq test derives broaden
sources without whole-file wildcard backtracking.

Development `.cargo` configuration stays outside Nix sources;
packages supply frame pointers and Nix owns the target directory.
Compiler, flags, native inputs and compile-time environment stay in derivation
identity. The revision does not: a stamp step writes it into the finished output,
so a commit rebuilds no Rust.

## Verification

With Nix, `stilra-dev package-scope` checks filtered components against
locked Cargo metadata. For full verification, run `stilra-dev package-source`;
`--identity-report PATH` saves validated identities, excluding graph/build proof.
[Fixtures](../../tools/dev/src/checks/package_source/fixtures.rs) share one snapshot listing.
Edits replace hardlinks. New crates require fresh directories. Graph checks copy writable trees once.
[Assertions](../../tools/dev/src/checks/package_source/assertions.rs) compare exact Nix source/derivation
paths across leaf/shared-source, dependency, build, resource, compiler, flag
and fallback changes, then verify bytes and independent Cargo graphs.
Run package/full-session checks for build evidence.

Read `package-source-timing` rows individually: `parent` and `includes_children` mark
inclusive intervals, never sum them. Check diagnostics with
`cargo test -p stilra-dev -- package_source`.

Measure dependency reuse and VM debug changes while preserving features, paths and diagnostics.
