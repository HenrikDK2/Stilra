# Dev shell

- `scripts/dev/dev <cmd>`: cached flake shell (nix print-dev-env, `.target/dev-env/<key>.sh`, GC-rooted). Key: flake.nix/lock, nix/, mold-linker. STILRA_DEV_REFRESH=1 regenerates; no args prints env path.
- `nix develop -c <cmd>` same but reevaluates each call; inside shell run directly. Look (gpui, source build) outside shell: `nix build .#look` on demand, store-cached.
- Bench/session/live checks: bench-fast for iteration; STILRA_BENCH_PROFILE=release for final numbers. [Build profile](verification.md#build-profile).
- Cloud boot `scripts/dev/cloud-setup`: prep, mtimes, env, cargo fetch, workspace flow build/tests, test-crates -p wm; per-step times/log `.target/logs/cloud-setup.log`, always exit 0. Normally skip cloud-setup/cloud-nix-prep: dev handles failed Nix downloads, just start syncs main. Rerun setup to warm after rebase.

## Agent verification

- WIP, agent-vm, agent-vm-* pushes run Agent VM on pushed SHA. Assigned verification branch: `git push origin HEAD:refs/heads/agent-vm-NAME`. Check exact revision: `gh run list --commit "$(git rev-parse HEAD)"`; `gh run watch RUN_ID --exit-status`; failure: `gh run view RUN_ID --log-failed`.
- Desktop: WM library suite (shared memory), 20 Files viewer runs, locked Rust + lavapipe. Packages: tooling/policies, archiver/greeter/configuration builds. Session: NixOS test driver with KVM, rejects reduced coverage. All evaluate locked flake. Other assigned [gates](verification.md) remain.
- Debian 13 amd64 without process_vm: `scripts/dev/agent-shm` runs WM regression in QEMU TCG, no root/KVM. Needs pinned Rust, build deps, Debian mirror; guest has no network/host shares.
