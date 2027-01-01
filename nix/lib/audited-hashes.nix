# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `stilra-dev check-audited-hashes`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "059dde4a44da8292106a3279c98cf5e2dd6524be39b3f6777c12bdc39c9aa2c2";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "a60e6ef73738bfcf434003f2de22ba84cc295f0f9d7f5e440dfd8047f3569722";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "dd5cc97e45819e663db939e5333e6b23b728131ae5822bbd96dfc93fa9fb0ebe";
  # The unit-test macro only rewrites its own tokens and reads no files.
  "libs/support/unit-macros/src/lib.rs" = "227ae54d64b7186d505f9c57c9f15a05db9ef1b1ebdcc89324022b34513a8259";
}
