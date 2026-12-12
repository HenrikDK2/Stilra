# Dev shell

- `scripts/dev/dev <cmd>`: cached flake shell (`nix print-dev-env`, `.target/dev-env/<key>.sh`, GC-rooted). Key: flake.nix/lock, `nix/`, mold-linker. First/changed key ~3 s warm; cached ~0.05 s. `STILRA_DEV_REFRESH=1` regenerates; no args prints env path.
- `nix develop -c <cmd>` same (~2.5–3 s eval/call); inside shell run directly.
- Look (gpui, source build) outside shell; `nix build .#look` on demand, store-cached.
- Bench/session/live checks use `bench-fast` (~6 s incremental wm vs release 152 s); `STILRA_BENCH_PROFILE=release` for final numbers. [Build profile](verification.md#build-profile).
- Cloud boot runs `scripts/dev/cloud-setup`: prep, mtimes, env, cargo fetch, workspace flow build/tests, `test-crates -p wm`; per-step seconds, `.target/logs/cloud-setup.log`, always exit 0. Normally skip cloud-setup/cloud-nix-prep: dev handles failed Nix downloads, just start syncs main. Rerun cloud-setup to warm after rebase.

## Agent verification

- On GitHub, pushes to WIP, agent-vm and agent-vm-* run Agent VM on the pushed commit. For an assigned verification branch use `git push origin HEAD:refs/heads/agent-vm-NAME`. Check the exact revision with `gh run list --commit "$(git rev-parse HEAD)"`, then `gh run watch RUN_ID --exit-status` and `gh run view RUN_ID --log-failed` on failure.
- Desktop runs the WM library suite (including shared memory) and 20 Files viewer runs with the locked Rust toolchain and Mesa lavapipe. Packages verifies tooling/policies and builds the archiver, greeter and configuration checks. Session runs the NixOS test driver with KVM and rejects reduced coverage. Use agent-vm-stress-NAME for 20 consecutive full KVM sessions, stopping at the first failure. All three evaluate the locked flake. Other assigned [gates](verification.md) still apply.
- On a Debian 13 amd64 agent missing process_vm support, `scripts/dev/agent-shm` runs the WM regression under QEMU TCG without root or KVM. Requires the pinned Rust toolchain, build dependencies and Debian mirror access. The temporary guest has no network or host shares.
