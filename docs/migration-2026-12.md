# Migration 2026-12 (`main..refactor`)

For the owner. Base compared: merge-base `ef53c18` (`git merge-base origin/main HEAD`); tip `refactor`. Numbers are worker-measured.

## a. Config and Nix option changes

Commands used:

- `git diff ef53c18 HEAD -- nix flake.nix`
- `git diff ef53c18 HEAD -- libs/services/config packages/wm/wm-core/src/config`
- Env vars: `git grep -ho 'STILRA_[A-Z_0-9]*\|WM_[A-Z_0-9]*'` at each commit, compared as sets.

| Class | Change | Owner action |
| --- | --- | --- |
| Home Manager / NixOS options | `notifications.backend` removed with the mako backend (owner request 2026-12-10); no other option line changed | remove `backend` from your Nix config if set |
| Config key | `notifications { backend = ... }` is ignored; notifications are native only, the managed mako mode is gone | delete the line; uninstall mako if it was only there for Stilra |
| NixOS module | `hardware.graphics.enable = lib.mkDefault true` added (Mesa lavapipe) | none unless you set it false; then the GPU-less fallback is lost |
| Flake apps | `nix run .#nested` and the `stilra-nested` script removed with the nested backend | use the VM test or a real session |
| Packages | `stilra-logs` and `stilra-crash-report` binaries removed; `STILRA_CRASH_REPORT` default env removed | use `stilra report [--crash\|--profile DIR]`; hotkey `Mod+Shift+F11` |
| `wm` wrapper | adds the lavapipe ICD through `VK_ADD_DRIVER_FILES` when the system has none; `libnotify` on PATH | none |
| Config key | `nested-host-key` removed (nested backend gone) | delete the line from your config if present |
| Default config | `Mod+Shift+F11 = report` added | rebind if the chord conflicts |
| Theme tokens | none (checked: key list identical before and after the move to `libs/services/config/src/default-theme.conf`) | none |
| CLI flags | none removed or added in product code (checked: `git grep -ho '"--[a-z-]*"'` set compare) except `stilra report` | none |
| `--renderer` | `software` now means lavapipe; there is no CPU renderer | none |
| Env vars removed | `STILRA_CRASH_KEEP`, `STILRA_CRASH_REPORT`, `STILRA_TEST_POLKIT_EVENTS`, and the `WM_TEST_*` switches `CLOCK`, `FREEZE_PANEL_CLOCK`, `NO_FRACTIONAL_SCALE`, `NO_SHORTCUTS_INHIBIT`, `PIXEL_PANIC`, `PORTAL_BIND`, `PORTAL_INTEGER_SCALE`, `PORTAL_STREAMS`, `WITHHOLD_CONFIGURE` (the remaining `WM_TEST_*` exist only behind the `test-switches` feature) | none |
| Env vars added | `STILRA_CLI`, `STILRA_DEBUG_DIRS`, `STILRA_DEV_ARGV0`, `STILRA_DEV_BIN`, `STILRA_PASTE`, `STILRA_PROFILE_BIN`, `STILRA_PROFILE_NO_ZIP` | none |
| Reports | `~/stilra-report-<date>-<time>.zip` (mode 0600), logs kept 7 days, `just logs` removed | none |

## b. Deleted

- CPU compose path and CPU renderer; Vulkan (GPU, else lavapipe) is the only renderer. No renderer: the compositor fails loudly.
- Nested backend (`packages/wm/wm/src/backend/nested/`), `nested-host-key`, `nix run .#nested`.
- Dead low-level kernels (about 600 lines) in the sys crates.
- `shots/` (186 files); nothing visual is stored in git.
- `stilra-crash-report`, `stilra-logs`, `scripts/dev/desktop`, `just logs`.
- Python hooks under `scripts/hooks/*.py`, replaced by `stilra-dev hook NAME`.
- The `wlserver` crate (merged into wm).
- Test-only env switches listed in (a).

Packages, Xwayland, HDR, capture, `stilra hdr` and the profiler are kept.

## c. Dropped benches and analysis

The authoritative list is the commit body of the bench-suite port (`tools/bench`). Candidates that nothing else referenced at the plan base:
`bench-app-frames`, `bench-compose-stages`, `bench-hdr-surfaces`, `bench-input`, `bench-layer-callback`, `bench-pixel-ledger`, `bench-protocols`, `bench-shell-frost`, `bench-subsurface-callbacks`, `bench-underlay`, `bench-watchdog-syscalls`, `idle-desktop`, `scripts/fixtures/files_extract_flow.py`.
Verify: `git diff --name-status f2150fb HEAD -- scripts/bench scripts/fixtures`. <!-- verify at S17 -->

Kept and ported: `just bench` and its areas, `bench-stage2`, `bench-gate`, `bench-ram`, `share-real`, `bench-idle`, `dmabuf-gpu`.

## d. Owner hardware checks

The cloud cannot prove these. Procedures: [hardware test](testing/hardware-test.md#owner-checks-after-the-2026-12-refactor).

- Real GPU and KMS scanout.
- VM session with KVM (no-KVM hosts print `vm-test REDUCED`).
- `dmabuf-gpu` and `gpu-dmabuf` (no render node in the cloud).
- Churn row for Vulkan retained textures.
- Multimonitor replug timing.
- mpv with hardware decode (vaapi, gpu-next) plays HDR and SDR video.
- A session started inside the sandbox launcher (`scripts/dev/session`), and the Nix build of the profiler package.
- `bench capture` (fails after about 590 s, also at the base).
- `share-real` at 5120 (stalls, also at the base).
- `bench-ram` rows not measured: portal-shortcuts, screenshot-clipboard, greeter variants.
- `stilra-profile` sandbox, live.
- wm-xwayland clipboard bridge (no journey).
- profile-gpu pixel-ledger gap, 1 of 30.

## e. Deviations

- **Jpeg library** (zune-jpeg): a recorded deviation from "never where own code is or can be faster". Progressive reduced decode is 1.1–1.3x slower (1080p half 41→53 ms, eighth 33→36 ms) and reduced decodes hold full RGB (12 MP: 41 MB against 7 MB). The common baseline decode is about 2x faster. Detail: [dependencies](architecture/dependencies.md#jpeg-deviation).
- **wm crate split** (S6): structure only. Cold check +2–7 %, warm unchanged; no build-time gain.
- **Renderer**: `--renderer software` means lavapipe.
- **Crate caps**: `stilra-profile` 27000, `tools/dev` 30000 (see `scripts/checks/crate-size-caps`).
