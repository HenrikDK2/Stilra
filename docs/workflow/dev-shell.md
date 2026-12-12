# Dev shell

- `scripts/dev/dev <cmd>`: cached flake dev env (`nix print-dev-env`, `.target/dev-env/<key>.sh`, GC-rooted). Key: flake.nix/lock, `nix/`, mold-linker. First/changed key ~3 s warm; cached ~0.05 s. `STILRA_DEV_REFRESH=1` regenerates; no args prints env path.
- `nix develop -c <cmd>` equivalent (~2.5–3 s eval/call); entered shell runs directly.
- Look (gpui, source build) outside shell; `nix build .#look` on demand, store-cached.
- Bench/session/live checks use `bench-fast` (~6 s incremental wm vs release 152 s); `STILRA_BENCH_PROFILE=release` for final numbers. [Build profile](verification.md#build-profile).
- Cloud boot runs `scripts/dev/cloud-setup`: prep, mtimes, env, cargo fetch, workspace flow build/tests, `test-crates -p wm`; per-step seconds, `.target/logs/cloud-setup.log`, always exit 0. Agents call neither it nor cloud-nix-prep normally: dev preps failed Nix downloads, just start syncs main. Rerun cloud-setup to rewarm after rebase.

## Agent verification

- On GitHub, pushes to WIP, agent-vm and agent-vm-* run Agent VM on the pushed commit. For an assigned verification branch use `git push origin HEAD:refs/heads/agent-vm-NAME`. Check the exact revision with `gh run list --commit "$(git rev-parse HEAD)"`, then `gh run watch RUN_ID --exit-status` and `gh run view RUN_ID --log-failed` on failure.
- Desktop runs the shared-memory regression and Files viewer journey with the locked Rust toolchain and Mesa lavapipe. Packages builds the archiver, greeter and configuration checks. Session runs the NixOS test driver with KVM and rejects reduced coverage. All three evaluate the locked flake. Other assigned [gates](verification.md) still apply.
- On a Debian 13 amd64 agent missing process_vm support, `scripts/dev/agent-shm` runs the WM regression under QEMU TCG without root or KVM. Requires the pinned Rust toolchain, build dependencies and Debian mirror access. The temporary guest has no network or host shares.
