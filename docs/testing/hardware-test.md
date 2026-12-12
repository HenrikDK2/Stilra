# Single-output KMS acceptance

## First login (owner only)
Keep Plasma + separate VT/SSH. Enable [Stilra on NixOS](../nix/nix.md#nixos); record `loginctl session-status`. Start from display manager/local logind seat; verify display/input/app launch/logout/return to existing desktop.

## Run on the text VT
`nix develop -c scripts/dev/tty-check`: wm options, reports trace dir. Inspect `--dry-run` before live KMS.

## Polkit authentication (owner only)
Prompt with `pkexec true`: check details, correct/wrong-then-correct credentials, cancel, exhausted attempts. Failed/cancelled never authorize.

## Recovery
Other VT/SSH: `loginctl terminate-session ID`, choose Plasma. `stilra report` (zip in HOME); record seat/DM/connector/mode.

## VRR, timing, input and session
- VRR off/on/auto: compare plans/live fullscreen game, cadence/refresh, no idle frames, safe fallback.
- Check `flow-client 75 presentation kms`, frame/present IDs and kernel timestamps against mode interval. Verify callback-only presentation and repaint deadlines.
- Hotplug input with modifiers/buttons held: state clears, replug works. VT switch under load: pause/resume, no frames away, input/color/cursor restored.
- Inject Vulkan loss (test-switches build: `cargo flow-build`) with `WM_TEST_DEVICE_LOST=submit:<private trigger path>` and `--gpu-retry 1:5`; verify one loss, repaint on lavapipe and successful recovery where possible.

## HDR scanout (unverified on hardware)
`--dry-run --hdr on`: inspect properties, XR30/PQ, restore values. Live calibration, HDR/VRR, SDR fallback on refusal, restore connector state on VT/exit.

## Direct scanout (unverified on hardware)
- `--scanout auto`: inspect planes/modifiers, then fullscreen game or `mpv --vo=gpu-next --fs`; confirm actual client framebuffer in DRM debugfs.
- Cursor, popup, VT, modifier refusal, return to composition: no tearing/stale/black frames/fence stalls.
- `WM_BENCH_BUFFER=udmabuf WM_BENCH_CONTENT=video wm-bench surface commits fullscreen`: expect `kms primary=client`, latch per commit, no unnecessary import. Verify tiled primary/overlay acquire fences and lazy import only on composition; closing skips import.

## SHM GPU copy (unverified on hardware)
- `getfacl /dev/udmabuf` lists the session user (udev `uaccess`, from systemd or the owner's configuration; Stilra installs no rule); the log has no `shm import off:` line and diagnostics report `shm import = udmabuf-buffer`. With `STILRA_SHM_IMPORT=0`: `copy (STILRA_SHM_IMPORT=0)`, behavior as before.
- Scroll a large SHM window (terminal, editor) under `stilra-profile`: `commit-copy` path 3 with 0 bytes, `surface-upload-path` pinned bytes equal to the damage, lower `commit-copy` and upload staging time; no tearing, stale rows or black frames, also while resizing, minimizing, capturing and after output off/on.
- A hidden or occluded window that keeps committing gets its buffers back within 100 ms (no client stall); closing clients returns `Unevictable`/`Shmem` in `/proc/meminfo` to the baseline. Many SHM clients together pin at most 512 MiB.

## Owner acceptance checks
These remain unverified in the cloud and need the owner's hardware.
- Real GPU and KMS: every frame composes on Vulkan (no CPU path); lavapipe KMS (`WM_VK_RENDER_NODE=0` or `--renderer software`) shows correct frames in dumb buffers, XR30 SDR and HDR.
- VM session with KVM: `just vm-test` full run (without KVM it prints `vm-test REDUCED`).
- `dmabuf-gpu` and `gpu-dmabuf` (no render node in cloud); churn Vulkan retained-textures row; multi-monitor replug timing.
- mpv hardware decoding (`vaapi`, `gpu-next`) with HDR and SDR video; HDR journeys.
- A session started through `scripts/dev/session`, the Nix profiler build, and `notification_expiry`.
- `bench capture` (fails near 590 s at base too) and `share-real` at 5120 (stalls at base too).
- `bench-ram` rows not measured in cloud: portal-shortcuts, screenshot-clipboard, greeter variants.
- `stilra-profile` sandbox live; the `wm-xwayland` clipboard bridge (no journey); `profile-gpu` pixel-ledger gap (1 of 30).

## GPU scanout targets (unverified on hardware)
Run `--renderer vulkan`; verify exported target modifiers, cycling framebuffer IDs and render `IN_FENCE_FD`, or safe dumb-buffer fallback. Exercise small damage and sustained load without stale frames.
