# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `nix/tests/audited_hashes.py`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "ef0474911f590b38ddeb41da173c14613128dc67d7a562294228dc918f6727f5";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "e182d377a4a978848e55eb839de22ab8fafaa2a590b6e5ed3a3a777cbe69f010";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "5b10c1feb34f9104853c8ad7a4f3d55e69fa49045e5f97888307e8cb1356218e";
}
