# Dev shell

- `scripts/dev/dev <cmd>`: cached, GC-rooted flake shell (`nix print-dev-env`, `.target/dev-env/<key>.sh`). Key: flake.nix/lock, `nix/`, mold-linker. First/changed key ~3 s warm, cached ~0.05 s. `STILRA_DEV_REFRESH=1` regenerates; no args prints env path.
- `nix develop -c <cmd>`: same shell (~2.5–3 s eval/call); inside, run directly.
- Look (gpui, source build): outside shell; `nix build .#look` on demand, store-cached.
- Bench/session/live checks: `bench-fast` (~6 s incremental wm vs release 152 s); `STILRA_BENCH_PROFILE=release` for final numbers ([Build profile](verification.md#build-profile)).
- Nix cloud boot: `scripts/dev/cloud-setup` (prep, mtimes, env, cargo fetch, workspace flow build/tests, `test-crates -p wm`); per-step seconds in `.target/logs/cloud-setup.log`, always exit 0. `scripts/dev/dev` handles failed Nix downloads. Rerun cloud-setup after rebase to warm.

## Native cloud builds

On Debian 13 amd64 without Nix, `scripts/dev/dev` uses the pinned Rust installation under `/workspace/.stilra-tools` (override with `STILRA_CLOUD_TOOLS`). Run `scripts/dev/cloud-setup` at boot. It needs the toolchain, Debian snapshot with trixie-backports, and Cargo access. It provisions private Mold, Lavapipe, Just and guest packages, fetches locked dependencies and warms WM library tests. Set `STILRA_CLOUD_WARM=bench-fast`, `release` or `none` instead of `flow` for other workloads. Check failures in `.target/logs/cloud-setup.log`. Run `scripts/dev/doctor` offline or `scripts/dev/dev just doctor` after setup. Native checks leave Nix and sandbox gates outstanding.

For reuse across fresh sessions, set `STILRA_CLOUD_CACHE` to an absolute, private persistent directory at setup and runtime. It holds packages and Cargo intermediates per checkout path and build inputs. Keep Cargo home persistent too. Otherwise caches live under `.target`. Refresh package snapshots by changing the cache path. Each guest still boots with a fresh test binary and filesystem.

## CI verification

- GitHub pushes to WIP, agent-vm and agent-vm-* run the [VM verification workflow](../../.github/workflows/agent-vm.yml) on that commit. Example branch push: `git push origin HEAD:refs/heads/agent-vm-NAME`. Check exact revision: `gh run list --commit "$(git rev-parse HEAD)"`, then `gh run watch RUN_ID --exit-status`; on failure, `gh run view RUN_ID --log-failed`.
- Desktop: WM library suite (including shared memory), Files viewer journey once, locked Rust toolchain, Mesa lavapipe. Packages: verifies tooling/policies and builds the archiver, greeter and configuration checks. Session: NixOS test driver with KVM, no reduced coverage. All three evaluate the locked flake; see [verification](verification.md) for the available checks.
- Debian 13 amd64 without process_vm support: `scripts/dev/agent-shm` runs the WM regression under QEMU TCG without root or KVM. Needs pinned Rust toolchain, build dependencies and Debian mirror access on a cold cache. Temporary guest: no network or host shares.
