# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `nix/tests/audited_hashes.py`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "38e9aaf15d3b2cc1771bf3640faab33b866d9dcfebb0099baf08b9da7942e52e";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "e182d377a4a978848e55eb839de22ab8fafaa2a590b6e5ed3a3a777cbe69f010";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "56a1e84756ce4f5439f6c302bc7f5022a6c9dbabc85a17c0c70116a65039e556";
}
