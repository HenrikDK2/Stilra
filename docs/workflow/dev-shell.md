# Dev shell

- `scripts/dev/dev <cmd>` runs `<cmd>` in the flake dev shell from a cached `nix print-dev-env` (`.target/dev-env/<key>.sh`, GC-rooted); key = flake.nix, flake.lock, `nix/`, the shell's mold-linker and journey C source. First call or after a key change regenerates (one flake evaluation, about 3 s warm); later calls start in about 0.05 s. `STILRA_DEV_REFRESH=1` forces regeneration; no arguments prints the env file path.
- `nix develop -c <cmd>` stays equivalent and valid (about 2.5-3 s of flake evaluation per call); inside an entered shell commands run directly.
- Look (gpui, built from source) is not in the shell. `just journey` (all cases or `launcher`) runs `nix build .#look` on demand (store-cached after the first build) and passes it as `JOURNEY_LOOK`; with no Look the Look placement check prints `look placement skipped: ...` and the rest passes.
- Benches, `just session` and live checks build the `bench-fast` profile (about 6 s incremental `wm`, release 152 s); `STILRA_BENCH_PROFILE=release` opts back for final numbers. See [build profile](verification.md#build-profile).
- Cloud containers: run `scripts/dev/cloud-nix-prep` once before the first Nix call; it writes `.target/dev-env/cloud-nix-prep.stamp` and returns immediately silent on rerun.
