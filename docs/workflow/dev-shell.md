# Dev shell

- `scripts/dev/dev <cmd>`: cached, GC-rooted flake shell (`nix print-dev-env`, `.target/dev-env/<key>.sh`). Key: flake.nix/lock, `nix/`, mold-linker. First/changed key ~3 s warm, cached ~0.05 s. `STILRA_DEV_REFRESH=1` regenerates; no args prints env path.
- `nix develop -c <cmd>`: same shell (~2.5–3 s eval/call); inside, run directly.
- Look (gpui, source build): outside shell; `nix build .#look` on demand, store-cached.
- Bench/session/live checks: `bench-fast` (~6 s incremental wm vs release 152 s); `STILRA_BENCH_PROFILE=release` for final numbers ([Build profile](verification.md#build-profile)).
- Cloud boot: `scripts/dev/cloud-setup` (prep, mtimes, env, cargo fetch, workspace flow build/tests, `test-crates -p wm`); per-step seconds in `.target/logs/cloud-setup.log`, always exit 0. Normally skip cloud-setup/cloud-nix-prep: dev handles failed Nix downloads, just start syncs main. Rerun cloud-setup after rebase to warm.

## Agent verification

- GitHub pushes to WIP, agent-vm and agent-vm-* run Agent VM on that commit. Assigned verification branch: `git push origin HEAD:refs/heads/agent-vm-NAME`. Check exact revision: `gh run list --commit "$(git rev-parse HEAD)"`, then `gh run watch RUN_ID --exit-status`; on failure, `gh run view RUN_ID --log-failed`.
- Desktop: WM library suite (including shared memory), Files viewer journey once, locked Rust toolchain, Mesa lavapipe. Packages: verifies tooling/policies and builds the archiver, greeter and configuration checks. Session: NixOS test driver with KVM, no reduced coverage. All three evaluate the locked flake; assigned [gates](verification.md) still apply.
- Debian 13 amd64 agent without process_vm support: `scripts/dev/agent-shm` runs the WM regression under QEMU TCG without root or KVM. Needs pinned Rust toolchain, build dependencies and Debian mirror access. Temporary guest: no network or host shares.
