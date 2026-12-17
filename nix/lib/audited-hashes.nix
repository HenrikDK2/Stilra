# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `stilra-dev check-audited-hashes`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "199ae85c31a8064eecc19eeecfa07c9cde02ce9a5f821eb396b4c03d895f9c87";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "2eb47be84661416895897733d3ea522e6c2928073f7423ca5baf3b9e82246803";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "56a1e84756ce4f5439f6c302bc7f5022a6c9dbabc85a17c0c70116a65039e556";
}
