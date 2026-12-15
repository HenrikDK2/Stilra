# Nix component builds

[Packages](../../nix/packages.nix) retain separate Cargo invocations and default
features. Wrappers, compile-time paths, release profiles and debug outputs remain
component-specific.

## Source identity

[Source selection](../../nix/component-source.nix) retains every workspace manifest
and the unchanged lockfile. Components receive their normal/build path dependency closure,
including optional and target-specific dependencies, complete crate directories,
literal included resources and installation data. Unrelated targets retain names
but contain compile errors, preventing unexpected dependencies producing replacement executables.
Each recursive walk shares its directory listing; separate source evaluations remain independent.

Unsupported member globs, unresolved local dependencies, missing member manifests
or missing declared target sources fail evaluation.
Filtering requires the audited Cargo.lock hash. Lockfile changes retain the complete
workspace until external macro readers are reviewed.
Symlinks, external targets, unknown includes, workspace procedural macros and
unreviewed build scripts also broaden sources. The revision script and local
shader macro have audited hashes; changes remove exemptions. Review readers and inputs
before updating hashes in [input discovery](../../nix/source-inputs.nix)
or source selection. POSIX expressions use character classes for brackets
and braces. Unsupported tokens, renamed includes, inner path attributes and
conditional attributes beyond existing Debug/PartialEq test derives broaden
sources without whole-file wildcard backtracking.

Development `.cargo` configuration stays outside Nix sources;
packages supply frame pointers and Nix owns the target directory.
Compiler, flags, native inputs and compile-time environment stay in derivation
identity. Shipping revision stamps still invalidate release packages across commits;
fixed-revision `vmtest` packages can reuse unaffected outputs.

## Verification

With Nix, run `python3 nix/tests/package-source.py`;
`--identity-report PATH` saves validated identities, excluding graph/build proof.
[Fixtures](../../nix/tests/package_source_fixtures.py) share one snapshot listing.
Edits replace hardlinked files.
[Assertions](../../nix/tests/package_source_assertions.py) compare exact Nix source/derivation
paths across leaf/shared-source, dependency, build, resource, compiler, flag
and fallback changes, then verify bytes and independent Cargo graphs.
Run package/full-session checks afterward. Identities alone cannot prove builds.
Nix failures retain error context.

Flushed `package-source-timing` rows separate preparation, Nix evaluation, tool
realization and component graph phases. `parent` and `includes_children` identify
inclusive intervals: never sum parents with descendants. Failure rows preserve
exceptions without command/environment dumps. Check diagnostics with
`python3 nix/tests/package_source_timing_test.py`.
The outer interval includes temporary-tree cleanup.

Dependency reuse and VM debug-output changes require measurements preserving
independent features, embedded paths and diagnostics.
