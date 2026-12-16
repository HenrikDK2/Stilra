# Nix component builds

Run `just explain-package files` for selected crates, resources, fallback reasons,
declared runtime inputs and installer references. [Packages](../../nix/packages.nix)
retain separate Cargo invocations and default features, but reuse one dependency layer:
third-party crates compile once from stub workspace members (each component's own
features, `feature-unification = package`) and every component restores that target
directory. The layer is build-only: never push it to a cache. Installed outputs drop every Rust toolchain
reference (`remove-references-to`), so the toolchain is not part of any runtime closure. This evaluates metadata,
without building or checking the installed closure.

## Source identity

[Source selection](../../nix/lib/component-source.nix) retains every workspace manifest
and the unchanged lockfile. Components receive their normal/build path dependency closure,
including optional and target-specific dependencies, complete crate directories,
literal included resources and installation data. Unrelated targets retain names and fail compilation.

Unsupported member globs, unresolved local dependencies, missing member manifests
or missing declared target sources fail evaluation.
Filtering requires audited hashes for Cargo.lock, the revision script and the local
shader macro ([pinned](../../nix/lib/audited-hashes.nix)). A stale hash fails evaluation
and `python3 nix/tests/audited_hashes.py` with `FILE audited-hash: …. Fix: …`; it never falls
back to the full source. Review readers and inputs, then re-pin the hash.
Symlinks, external targets, unknown includes, workspace procedural macros and
unreviewed build scripts broaden sources.
POSIX classes match brackets and braces. Unsupported tokens, renamed includes, inner path attributes and
conditional attributes beyond existing Debug/PartialEq test derives broaden
sources without whole-file wildcard backtracking.

Development `.cargo` configuration stays outside Nix sources;
packages supply frame pointers and Nix owns the target directory.
Compiler, flags, native inputs and compile-time environment stay in derivation
identity. The revision does not: Rust compiles a fixed-width placeholder and a stamp
step copies the output, writes the revision (and relocates the output path), so a
commit rebuilds only the stamp. Compile-time paths of sibling components are relinked there.

## Verification

With Nix, `python3 nix/tests/package_scope.py` checks filtered components against
locked Cargo metadata. For full verification, run `python3 nix/tests/package-source.py`;
`--identity-report PATH` saves validated identities, excluding graph/build proof.
[Fixtures](../../nix/tests/package_source_fixtures.py) share one snapshot listing.
Edits replace hardlinks. New crates require fresh directories. Graph checks copy writable trees once.
[Assertions](../../nix/tests/package_source_assertions.py) compare exact Nix source/derivation
paths across leaf/shared-source, dependency, build, resource, compiler, flag
and fallback changes, then verify bytes and independent Cargo graphs.
Run package/full-session checks for build evidence.
Nix failures retain error context.

Read `package-source-timing` rows individually. `parent` and `includes_children` identify
inclusive intervals: never sum parents with descendants. Failure rows preserve
exceptions without command/environment dumps. Check diagnostics with
`python3 nix/tests/package_source_timing_test.py`.

Measure dependency reuse and VM debug changes while preserving features, paths and diagnostics.
