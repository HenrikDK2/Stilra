# Dev shell

- `scripts/dev/dev <cmd>` runs `<cmd>` in the flake dev shell from a cached `nix print-dev-env` (`.target/dev-env/<key>.sh`, GC-rooted); key = flake.nix, flake.lock, `nix/`, and the shell's mold-linker. First call or after a key change regenerates (one flake evaluation, about 3 s warm); later calls start in about 0.05 s. `STILRA_DEV_REFRESH=1` forces regeneration; no arguments prints the env file path.
- `nix develop -c <cmd>` stays equivalent and valid (about 2.5-3 s of flake evaluation per call); inside an entered shell commands run directly.
- Look (gpui, built from source) is not in the shell. build it on demand with `nix build .#look` (store-cached after the first build).
- Benches, `just session` and live checks build the `bench-fast` profile (about 6 s incremental `wm`, release 152 s); `STILRA_BENCH_PROFILE=release` opts back for final numbers. See [build profile](verification.md#build-profile).
- Cloud containers: the environment setup script runs `scripts/dev/cloud-setup` at boot (prep, mtimes, dev env, cargo fetch, flow build of workspace and tests, `test-crates -p wm`; per-step seconds, log `.target/logs/cloud-setup.log`, always exit 0). Agents call neither it nor `cloud-nix-prep`: `scripts/dev/dev` runs the prep itself when Nix cannot download, and `just start` syncs `main`. Rerun `scripts/dev/cloud-setup` to re-warm after a rebase.
