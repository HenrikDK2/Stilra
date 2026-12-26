# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: [quick tests](quick-tests.md).
- `just journey [CASE]`: session tests; `--full`: extended.
- `just tool journey-skips LOG`: skips.
- `just vm-test`: session integration.
- `python3 tools/devtools/tests/branch.py`: branch ledger.

## Journeys

Group journeys in `tests/<group>/main.rs`. Bound focus, map and reply waits. Integration suites in `tests/all.rs` use `module::case`. Keep allocation probes separate.

- Merge matching journeys only. Preserve assertions, risks, docs and paths. Separate apps, boots, fixtures or failures.
- Journeys and `just session` use default [config](../../tools/fixtures/standard-config) and wallpaper. Only override functional settings.
- Reuse [helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs).
- For a child’s virtual clock, call `stilra_journey::clock_page` before spawning.
- Sandbox only, via `tools/scripts/dev/dev`: `tools/scripts/dev/sandbox env cargo nextest run --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. [nextest.toml](../../.config/nextest.toml) kills hangs; `cargo test` collides on `XDG_RUNTIME_DIR`.
- Sandbox clears the environment and mounts Bash and sh read-only. Pass `env` arguments or read `/etc/stilra/headless-fixtures`.
- Scratch: `$TMPDIR`, never `/tmp`. Launch fixtures are Rust ([helpers](../../tools/launch/tests/launch_case/mod.rs)).

## Harness

Journeys need user namespaces and Bubblewrap (isolated homes, sockets, services, networks). Leases prevent reuse; the tier-2 gate parallelises cases (`JOURNEY_BOOT_JOBS`, default from CPUs/RAM); [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify teardown.

App journeys rebuild [`journey-wm`](../../packages/stilra-wm/journey/src/host.rs) and wallpaper per profile. WM tests run in-process. Skips include first timers. `frame()` samples idle trees. `frame_unsettled(reason)` needs a `check-unsettled` entry. Disconnect fixtures assert EOF and protocol invalidation.

Fakes: `Timeline::fake()`, `WM_TEST_SHM_IMPORT_FAULT`, `FakeDisplay`, `Scene`; `just bench wm --head-only`. `stilra-fakes` gates gcr and keyring fakes behind `polkit` (default on).

KVM [CI](ci.md) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching (`vmtest`, `stilra-vmtest`). Log: `.target/logs/vm-test.log`. [Stress VM](../../nix/tests/stress.nix) checks main, HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes: scene identity, client destruction, memory, ZIP, timings.

## Result cache

`just test-crates` reuses passes with complete nextest inventories and matching readable inputs (binaries, package files, fixtures, tools, sandbox environment, filters). Per-package opt-in uses `[package.metadata.stilra-test-cache]` with `unit`, `integration`, `inputs` (`dir/*` selects direct files). Failures and `flaky` tests never cache. `--no-cache` runs all. Profiling reruns tests. `--doc` selects Cargo doctests. Store `.target/test-cache/`.

## HDR

[HDR evidence](quality-gates.md#display-and-hardware-evidence)

## Hardware

[Hardware setup](quality-gates.md#display-and-hardware-evidence)
