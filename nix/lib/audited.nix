# Audited-file hash verification. A mismatch throws; it never falls back to the
# unfiltered source.
{ root }:
let
  hashes = import ./audited-hashes.nix;
  verify = path:
    let actual = builtins.hashFile "sha256" (root + "/${path}");
    in if actual == hashes.${path} then true
    else throw "${path} audited-hash: sha256 is ${actual}, expected ${hashes.${path}}. Fix: review the change to ${path}, then re-pin its hash in nix/lib/audited-hashes.nix";
in {
  inherit hashes verify;
  # True when every audited file matches; throws on the first stale hash.
  checked = builtins.all verify (builtins.attrNames hashes);
}
