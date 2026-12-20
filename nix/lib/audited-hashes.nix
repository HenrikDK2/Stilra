# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `stilra-dev check-audited-hashes`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "ccb0b5b1a8cf5ae321feb676ed4d0322c353203c155ffd2329c7b6d05a0240b5";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "2eb47be84661416895897733d3ea522e6c2928073f7423ca5baf3b9e82246803";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "56a1e84756ce4f5439f6c302bc7f5022a6c9dbabc85a17c0c70116a65039e556";
  # The unit-test macro only rewrites its own tokens and reads no files.
  "libs/support/unit-macros/src/lib.rs" = "227ae54d64b7186d505f9c57c9f15a05db9ef1b1ebdcc89324022b34513a8259";
}
