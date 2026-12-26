# Reviewed files whose exact bytes keep Nix source filtering enabled. A stale hash
# fails evaluation (see audited.nix) and `stilra-dev check-audited-hashes`: review the
# change to the file, then re-pin its hash here. Keep one `"path" = "sha256";` per line.
{
  # Registry procedural macros can read arbitrary caller resources.
  "Cargo.lock" = "b518a44347de005fd4864be36efc1f42676bdce4d72adc80832028e036b5964a";
  # The log script uses the explicit Nix revision.
  "libs/support/log/build.rs" = "a60e6ef73738bfcf434003f2de22ba84cc295f0f9d7f5e440dfd8047f3569722";
  # The private shader macro embeds only files in its own directory.
  "libs/platform/sys-vulkan/shaders/mod.rs" = "c8fb34e6656465f3e6e1a7e4ee41bb86f9f398b3380610c5a16bc1224df9fee4";
  # The unit-test macro only rewrites its own tokens and reads no files.
  "libs/support/unit-macros/src/lib.rs" = "227ae54d64b7186d505f9c57c9f15a05db9ef1b1ebdcc89324022b34513a8259";
}
