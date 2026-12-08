# Single-output KMS acceptance

## First login (owner only)

1. Keep Plasma available and verify a second text VT or SSH login. Enable [Stilra on NixOS](nix.md#nixos) and record `loginctl session-status`.
2. Select Stilra at the display manager or run `stilra-session` from a local TTY with a logind seat.
3. Check preferred mode, pointer and typing. Switch VTs and back. Check that the same terminal repaints and accepts input.
4. Test Ctrl+Alt+Backspace and Mod+Shift+E. Both return to the greeter or shell. Startup without a first presentation must log a watchdog exit within 10 s.

## Run on the text VT

`nix develop -c scripts/dev/tty-check` accepts wm options and prints its trace directory. Use `--dry-run` to inspect connector, mode, plane formats, properties and modifiers before live runs.

## Polkit authentication (owner only)

With [the agent installed](behavior.md#polkit-agent), run `pkexec true` under a policy that prompts. Check message and action ID, then successful authentication. Use fresh challenges to try wrong then correct, cancel, and three wrong answers. Cancel and exhausted retries must fail and return focus. Check scaling and theme. Record distro, helper path and outcome.

## Recovery

From the other VT or SSH, run `loginctl terminate-session ID` and choose Plasma. Collect logs with `stilra-logs --bundle stilra-report.tar.gz`. Record the display manager, seat, connector and mode.

## VRR, timing, input and session

- VRR: dry-run off/on/auto should plan 0/1/0 with Adaptive Sync enabled, or all 0 when incapable. Live auto enables VRR for a fullscreen `content-type=game` client only. Check `kms-vrr`, OSD refresh against variable frame caps, and no new frames when rendering stops. Repeat off and on, including a tiled game.
- Timing: at 5120×1440@119.97 with VRR off, run `flow-client 75 presentation kms`. Check clock 1 and ~8.336 ms periods against `present_kernel_ns` or `kms-vblank-ns`. With a fullscreen animated benchmark client, match `frame` and `present` IDs and check the 4 ms `kms-repaint-deadline` lead. An empty settled workspace emits neither.
- Hotplug: plug a second keyboard and mouse. Check typing, movement, scroll and clicks. Unplug with Shift or a mouse button held. Check that state clears, replug works, and `kms-input-add`/`kms-input-remove` appear.
- VT: switch away during game redraw. Check `kms-pause` after the final flip and no frames while away. Plug in a mouse. Return and check `kms-resume`, new frame, colors, cursor and input. Try a second switch with Ctrl+Alt held.
- Vulkan loss: start with `--renderer vulkan --gpu-retry 1:5` and `WM_TEST_DEVICE_LOST=submit:<private trigger path>`. Touch the trigger from SSH while animating. Check one `gpu-device-lost`, matching dumb-buffer frames and `gpu-restored` if reopen succeeds. Verify Plasma after exit.

## HDR scanout (unverified on hardware)

- KMS enables HDR automatically for PQ-capable displays; `hdr = no` or `--hdr off` disables it. The log line `HDR on:` (or the `HDR requested but SDR fallback` / `HDR not used (auto)` reason) names the committed values.
- Dry-run `--hdr on` and inspect XR30, connector IDs, PQ bytes and restore values. Missing PQ/type-1 support, properties or XR30 selects SDR. MaxCLL and MaxFALL are zero.
- Live: check HDR in panel, paper white, clipping and near-black steps in `wm-calibrate`, and VRR during fullscreen redraw. Switch VTs and exit. Confirm restoration of the previous mode. A rejected HDR modeset logs its reason and retries SDR.

## Direct scanout (unverified on hardware)

- Dry-run `--scanout auto`. Check primary, overlays ordered by zpos, cursor max, primary DCC modifiers and refusal rows.
- Live: run a fullscreen Vulkan game or `mpv --vo=gpu-next --fs`. Check `planes primary=scanout:<id>` and the client framebuffer dimensions and modifier in DRM debugfs.
- At 5120×1440@120 with VRR, move the cursor, open a popup and switch VTs. Check for tearing, black frames, stutter or delayed fences. A `kms-reject` modifier must fall back to composition.
- Run `WM_BENCH_BUFFER=udmabuf WM_BENCH_CONTENT=video wm-bench surface commits fullscreen`. Check `kms primary=client`, one `dmabuf-scanout-latch` per commit and no `dmabuf-import`. Check the latest frame on fullscreen toggles.
- Repeat with a tiled DMA-BUF game on the primary and overlay. Pending fences set `IN_FENCE_FD`. Force composition via a launcher. Check one `dmabuf-lease-import`, steady flips and at most one previous frame. Closing a scanned-out game must skip import.

## GPU scanout targets (unverified on hardware)

- Start with `--renderer vulkan`. Check `kms-gpu-targets XR24:<MOD> 3` for a supported DCC modifier, `kms primary=gpu`, three cycling framebuffer IDs and `IN_FENCE_FD=fence`. Verify modifier in DRM debugfs.
- Under load, check steady flips and small-damage updates without tearing, black or stale frames. `kms-gpu-targets off:` must retain dumb-buffer output.
