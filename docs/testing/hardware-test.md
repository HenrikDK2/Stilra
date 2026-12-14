# Single-output KMS reference

Live KMS supports one connected output. [Isolated tests](journey.md#harness) do not establish physical display/GPU behavior; sections marked unverified retain that recorded hardware status.

## First login

[NixOS integration](../nix/nix.md#nixos) installs the session. Launch uses a display manager/local logind seat; `loginctl session-status` identifies it. Plasma and a separate VT/SSH provide recovery access. Login coverage includes display/input, app launch, logout and return to the existing desktop.

## Run on the text VT

`nix develop -c scripts/dev/tty-check --dry-run` prints the plan; `nix develop -c scripts/dev/tty-check [WM OPTIONS]` starts live KMS. The [launcher](../../scripts/dev/tty-check) requires an active foreground text VT, no graphical-session environment, SysRq (`kernel.sysrq=1`), active SSH and a second-device login. It reports trace/log paths and performs a dry run before launch.

## Polkit authentication

`pkexec true` exercises details, correct/wrong-then-correct credentials, cancel and exhausted attempts. Failed/cancelled authentication cannot authorize.

## Recovery

`loginctl terminate-session ID` from another VT/SSH ends the session; Plasma remains selectable. `stilra report` writes a diagnostic zip in HOME.

## VRR, timing, input and session

| Control | Observable contract |
| --- | --- |
| VRR off/on/auto | Plans/fullscreen cadence and refresh; no idle frames; safe fallback. |
| `flow-client 75 presentation kms` | Frame/present IDs and kernel timestamps match mode intervals; callback-only presentation/repaint deadlines. Helper: `cargo flow-build -p wm --example flow-client` → `.target/flow/examples/flow-client`. |
| Input hotplug with held modifiers/buttons | State clears; replug works. |
| VT switch under load | Pause/resume; no frames while away; input/color/cursor restored. |
| Vulkan loss | Flow/test-switch build, `WM_TEST_DEVICE_LOST=submit:<private trigger path>`, `--gpu-retry 1:5`: one loss, lavapipe repaint and recovery where possible. |

## HDR scanout (unverified on hardware)

`--dry-run --hdr on` exposes properties, XR30/PQ and restoration values. Live coverage includes calibration, HDR/VRR, SDR fallback on refusal and connector restoration on VT switch/exit.

## Direct scanout (unverified on hardware)

`--scanout auto` exposes planes/modifiers; fullscreen games or `mpv --vo=gpu-next --fs` exercise client scanout. DRM debugfs identifies the actual framebuffer. Cursor, popup, VT, modifier refusal and return to composition exercise tearing, stale/black frames and fence stalls.

`WM_BENCH_BUFFER=udmabuf WM_BENCH_CONTENT=video wm-bench surface commits fullscreen` expects `kms primary=client`, latch per commit, correct tiled primary/overlay acquire fences and lazy import only on composition; closing skips import.

## SHM GPU copy (unverified on hardware)

| Surface | Observable contract |
| --- | --- |
| `getfacl /dev/udmabuf` | Session-user access via system `uaccess`; Stilra installs no rule. No `shm import off:` log; diagnostics show `shm import = udmabuf-buffer`. `STILRA_SHM_IMPORT=0` reports `copy (STILRA_SHM_IMPORT=0)`. |
| Large terminal/editor under `stilra-profile` | `commit-copy` path 3, 0 bytes; `surface-upload-path` pinned bytes match damage; lower copy/staging time. Resize/minimize/capture/output cycling cover tearing, stale rows and black frames. |
| Hidden/occluded committing clients | Buffers return within 100 ms without client stall. Closing returns `/proc/meminfo` `Unevictable`/`Shmem` to baseline; total pinned SHM ≤512 MiB. |

## Hardware coverage

| Area | Coverage outside headless journeys |
| --- | --- |
| Renderer/KMS | Real-GPU Vulkan; lavapipe KMS (`WM_VK_RENDER_NODE=0` or `--renderer software`) through dumb buffers, XR30 SDR/HDR. |
| Session | [Full KVM VM](journey-nixos-vm.md), private `scripts/dev/session`, Nix profiler build, `notification_expiry`. |
| DMA-BUF/video | `just dmabuf-gpu`, `just bench-stage2 --gpu-dmabuf`, Vulkan retained-texture churn, multi-monitor replug timing; mpv `vaapi`/`gpu-next`, HDR/SDR and HDR journeys. |
| Profiling/integration | Live `stilra-profile` in sandbox; XWayland clipboard bridge (no recorded journey). |

Recorded findings: base `bench capture` failed near 590 s; base `share-real` stalled at width 5120; cloud `bench-ram` did not measure portal-shortcuts, screenshot-clipboard or greeter variants; `profile-gpu` had a pixel-ledger gap in 1 of 30. These are historical observations, not current pass/fail guarantees. [Other recorded limitations](../architecture/limitations.md).

## GPU scanout targets (unverified on hardware)

`--renderer vulkan`: exported target modifiers, cycling framebuffer IDs and render `IN_FENCE_FD`, or safe dumb-buffer fallback. Small damage/sustained load exercise stale-frame handling.
