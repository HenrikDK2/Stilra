# Dev shell

- `scripts/dev/dev <cmd>`: cached flake dev env (`nix print-dev-env`, `.target/dev-env/<key>.sh`, GC-rooted). Key: flake.nix/lock, `nix/`, mold-linker. First/changed key ~3 s warm; cached ~0.05 s. `STILRA_DEV_REFRESH=1` regenerates; no args prints env path.
- `nix develop -c <cmd>` equivalent (~2.5–3 s eval/call); entered shell runs directly.
- Look (gpui, source build) outside shell; `nix build .#look` on demand, store-cached.
- Bench/session/live checks use `bench-fast` (~6 s incremental wm vs release 152 s); `STILRA_BENCH_PROFILE=release` for final numbers. [Build profile](verification.md#build-profile).
- Cloud boot runs `scripts/dev/cloud-setup`: prep, mtimes, env, cargo fetch, workspace flow build/tests, `test-crates -p wm`; per-step seconds, `.target/logs/cloud-setup.log`, always exit 0. Agents call neither it nor cloud-nix-prep normally: dev preps failed Nix downloads, just start syncs main. Rerun cloud-setup to rewarm after rebase.
