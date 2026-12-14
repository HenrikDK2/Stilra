# Development environment

The [flake](../../flake.nix) supplies pinned Rust, Mold, Just, test tools and runtime dependencies. Commands use the repository root.

| Command | Behavior |
| --- | --- |
| `scripts/dev/dev COMMAND` | Execute in the cached Nix environment. |
| `scripts/dev/dev just doctor` | Check offline readiness. |
| `scripts/dev/dev just build-dev` | Build the development compositor. |
| `nix develop` | Interactive shell. |
| `nix build .#look` | Build Look (gpui), outside the shell closure; store-cached. |

The wrapper caches GC-rooted `nix print-dev-env` output at `.target/dev-env/<key>.sh`, keyed by flake.nix/lock, `nix/` and mold-linker. No arguments prints the path; `STILRA_DEV_REFRESH=1` regenerates. Recorded warm setup: ~2.5–3 s; cached call: ~0.05 s. `nix develop -c COMMAND` evaluates the same shell each call. [Checks and build profiles](checks.md).

## Cloud warmup

`scripts/dev/cloud-setup` prepares downloads/clean-clone mtimes, realizes the shell, fetches locked dependencies, builds workspace flow/test binaries, warms WM tests and prepares Look/Files runtimes. Nix mode **always exits 0**; per-step timings/failures appear in `.target/logs/cloud-setup.log`. `scripts/dev/dev` handles supported Nix download failures.

## Native cloud builds

Native mode requires Debian 13 amd64, pinned Rust under `/workspace/.stilra-tools` (`STILRA_CLOUD_TOOLS` override), signed Debian snapshot/trixie-backports and Cargo access. Setup provisions private Mold/Lavapipe/Just/guest packages and reports failures through exit status. Native results omit Nix/sandbox coverage.

| Setting | Effect |
| --- | --- |
| `STILRA_CLOUD_WARM` | `flow` (default), `bench-fast`, `release` or `none`. |
| `STILRA_CLOUD_CACHE` | Absolute private cache at setup/runtime; otherwise `.target`. Cargo home is separate. |

Caches key on checkout/build inputs and package provisioning/source configuration; a new cache path refreshes package snapshots. Guests use fresh binaries/filesystems.

Without `process_vm_*`, `scripts/dev/agent-shm` runs WM regression under QEMU TCG on Debian 13 amd64: no root/KVM, guest network or host shares. Cold caches need Debian mirror access and pinned Rust/build dependencies.

## CI verification

The [workflow](../../.github/workflows/agent-vm.yml) runs manually or on `WIP`, `agent-vm`, `agent-vm-*` pushes; each suite evaluates the locked flake.

| Suite | Coverage |
| --- | --- |
| Desktop | WM library/shared-memory tests; one Files viewer journey; pinned Rust and Mesa lavapipe. |
| Packages | Tooling, source rules, RustSec, configuration, archiver and greeter-module checks. |
| Session | [NixOS session](../testing/journey-nixos-vm.md); KVM required, reduced coverage rejected. |
