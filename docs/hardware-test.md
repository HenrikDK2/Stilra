# Single-output KMS acceptance

Current CLI supports KMS discovery and planning only. Live launch fails with
`--backend kms requires --dry-run`, including through `scripts/dev/tty-check`.
Run the dry-run commands now. Use the live VT steps after live KMS is enabled.

## Owner prerequisites

Review found SysRq disabled, sshd inactive and the seat owner outside the input group.

1. Run `sudo usermod -aG input "$USER"`, log out and log in again. Declarative NixOS users can lose this membership on rebuild. Add `"input"` to the existing groups in `configuration.nix` (for example, `users.users.<name>.extraGroups = [ "input" ];`), run `sudo nixos-rebuild switch`, and log in again. Confirm with `id -nG`. Alternatively, install a seat-specific udev uaccess rule for the keyboard and relative pointer event nodes.
2. Run `sudo systemctl start sshd`. From a second device, run `ssh <user>@<host>`, confirm `sudo -v` works and keep the login open.
3. Run `sudo sysctl -w kernel.sysrq=1`. Record the KDE VT with `loginctl show-session "$XDG_SESSION_ID" -p VTNr --value`.
4. Enable Adaptive Sync in the monitor OSD. Switch to a free text VT, log in, and record its number with `tty`.
5. Run `nix develop -c scripts/dev/tty-check --dry-run`. Read-only discovery reports one connector per run. Pass `--card` and `--output` to choose it. Confirm the intended keyboard and pointer are readable and check connector, timing, planes and VRR floor.

## Run on the text VT

    nix develop -c scripts/dev/tty-check --card card1 --output DP-1 --mode 5120x1440@119.97 --vrr auto --launcher 'wofi --show drun'

- Check background, cursor and OSD timing. Open two terminals with Super+Return. Check typing, repeat, pointer focus, clicks, scroll and launcher dismissal. Exercise the [Phase 1 bindings](phase1.md#keybindings).
- Run the VRR, timing, input and session checks below.
- Exit with Super+Shift+E. Verify shell echo, keyboard and KDE. Repeat with Ctrl+Alt+Backspace and remote SIGTERM.

## Recovery

For a responsive compositor, try Ctrl+Alt+Backspace or Super+Shift+E. For a stall, use SSH first.

1. From the verified SSH login, run `kill -TERM <test-wm-pid>`.
2. After two seconds, if still running, use `kill -KILL <test-wm-pid>`. Run `sudo chvt <KDE-VT>`. Restore keyboard translation on the test VT with `sudo kbd_mode -u -C /dev/ttyN`, substituting its recorded number.
3. EVIOCGRAB keeps SysRq keystrokes from the kernel. Once the grab is released (for example, after SIGKILL), try Alt+SysRq+R, release the keys, then Ctrl+Alt+Fn. As a last resort use Alt+SysRq+S, U, B for sync, read-only remount and reboot.

## VRR, timing, input and session

Run `just flow kms-vrr-plan kms-vrr-auto kms-vblank kms-session-hotplug` and `just gpu-flow` before the owner run. These exercise device-free planning and the fake clock, fake input nodes and Vulkan loss fallback.

1. VRR property. With the monitor's Adaptive Sync enabled, run the text-VT command with `--dry-run` and each of `--vrr off`, `--vrr on`, and `--vrr auto`. Check the connector, EDID range, `VRR_ENABLED` property ID and initial values 0, 1 and 0 respectively. If the driver reports `capable=0`, all three must plan 0. For the live run, start under auto and compare a fullscreen Wayland game declaring `content-type=game` with that game tiled, and with a fullscreen terminal. Check the OSD and `kms-vrr` transitions to 1, 0 and 0. Vary the game's frame cap within the EDID range and check that OSD refresh follows commits. Stop rendering and check for no new compositor `frame` rows. Repeat with off and on to check fixed refresh and tiled VRR.
2. Timing. Run with `--vrr off` at 5120x1440@119.97. From a terminal inside wm, run `nix develop -c sh -c '${CARGO_TARGET_DIR:-.target}/debug/examples/flow-client 75 presentation kms'` from the repo. Check for `clock 1` and `presented` rows with a period near 8.336 ms. Match their timestamps with `present_kernel_ns` for flips and `kms-vblank-ns` for feedback-only submissions. Then run `WM_BENCH_SIZE=5120x1440 nix develop -c sh -c '${CARGO_TARGET_DIR:-.target}/debug/wm-bench surface animate fullscreen'`. Match each `frame` ID to its `present` ID in the trace and compare `kms-repaint-deadline` with the following flip timestamp. The target lead is 1 ms. A roughly 9.3 ms gap indicates a missed refresh. Stop the client and check for no repaint deadline or frame rows after an empty workspace settles.
3. Input hotplug. Leave the primary keyboard connected. Plug in a second USB keyboard and mouse while wm is active. Type into a terminal and check motion, scroll and clicks. Hold Shift on the second keyboard and unplug it. Type with the primary keyboard and check that Shift cleared. Hold a mouse button while unplugging the mouse and check that the grab ended. Replug both and repeat. Check `kms-input-add` and `kms-input-remove` in the trace and check that the compositor stayed running.
4. Pause and resume. With the game redrawing, switch to KDE and back. Check a `kms-pause` row after the last in-flight `present`, no frames while away, and `kms-resume` followed by a fresh frame, input, cursor and colors. Plug a mouse in while away and check that it works on return. While Ctrl+Alt remain held, try another VT switch.
5. Vulkan loss. On the prepared VT, make a private trigger directory with `trigger=$(mktemp -d "$XDG_RUNTIME_DIR/wm-loss.XXXXXXXX")`. Run the text-VT command with `WM_TEST_DEVICE_LOST=submit:$trigger/lose` in its environment, adding `--renderer vulkan --gpu-retry 1:5`. From SSH, touch the printed trigger path (`echo "$trigger/lose"` before launch) while frames are updating. Check one `gpu-device-lost` row, continued frames with matching pixels on the dumb buffer, and `gpu-restored` followed by GPU frames if reopen succeeds. Exit and check input and scanout in KDE.

## HDR scanout (unverified on hardware)

Use `wm --backend kms --dry-run --hdr on` to inspect the primary plane format, connector property IDs, PQ metadata bytes and restore values. The selected output accepts optional `peak` and `min` settings in nits in the config's `output` block. MaxCLL and MaxFALL are zero (unknown). Missing PQ/type 1 metadata, connector properties or XR30 support selects SDR.

`just flow kms-hdr` uses a synthetic EDID and connector snapshot through the same planner, without opening devices.

On the prepared text VT, run:

    nix develop -c scripts/dev/tty-check --card card1 --output DP-1 --mode 5120x1440@119.97 --hdr on --vrr fullscreen

Check XR30 in the dry run and HDR in the panel OSD. Open `wm-calibrate` and check paper white, highlight clipping and near-black steps. Check fullscreen VRR during continuous redraw. Switch to KDE and back, then exit and verify the prior color mode returns. A rejected HDR modeset logs its reason and retries in SDR. For a blank screen, follow [Recovery](#recovery) from the prepared SSH session.

## Direct scanout (unverified on hardware)

`--scanout auto` puts client dma-bufs on KMS planes. `just flow kms-planes kms-scanout kms-reject` covers the plane model and the requests against a fake device.

1. Run `wm --backend kms --dry-run --scanout auto`. Check one `scanout` row each for the primary, overlays (highest zpos first) and the cursor, the DCC modifiers listed for the primary, the cursor `max=` and the `refused` rows.
2. On the prepared text VT, add `--scanout auto` to the `scripts/dev/tty-check` command from [Run on the text VT](#run-on-the-text-vt). Start a fullscreen Vulkan game or `mpv --vo=gpu-next --fs`. The trace must show `planes primary=scanout:<id>`. In `/sys/kernel/debug/dri/1/state`, the primary plane's framebuffer must have the client's size and modifier.
3. Check for tearing, black frames and stutter at 5120x1440@120 with VRR: while the cursor moves over the scanned-out window, while a popup opens over it, and through a VT switch and back.
4. Under GPU load, `present` events must keep the refresh rate (`IN_FENCE_FD` must not stall flips).
5. Look for `kms-reject` in the trace. A refused modifier must compose from then on without black frames.
6. CPU-mappable dma-bufs skip the CPU copy and fence wait (`just flow kms-scanout kms-fence`). In the session, run `WM_BENCH_BUFFER=udmabuf WM_BENCH_CONTENT=video wm-bench surface commits fullscreen`. While `kms primary=client` rows show, the trace must have one `dmabuf-scanout-latch <id>` per commit and no `dmabuf-import <id>`. Primary `IN_FENCE_FD` is `-1` unless the client's fence is still pending; the picture must not tear or show half-drawn frames.
7. Toggle fullscreen off and on (`Super+f`) on that client: the window must show its latest frame at once, with no stale or black frame.
8. GPU (tiled) dma-bufs latch on planes too (`just flow kms-gpu-plane kms-gpu-compose`). Run a Vulkan game fullscreen, then windowed (`Super+f`) so it takes an overlay (`planes ... overlays=<n>:<id>`). On both planes the trace must have one `dmabuf-scanout-latch <id>` per commit and no `dmabuf-import <id>`; the plane's `IN_FENCE_FD` is set while the game's fence is pending; no tearing or half-drawn frames. In `/sys/kernel/debug/dri/1/state` the plane's framebuffer has the game's tiled modifier.
9. Force composition over the game (open the launcher over it): the trace must show one `dmabuf-lease-import <id>`, `present` events must keep the refresh rate, and the window may show its previous frame for at most one frame. Close the game while it is on a plane: no `dmabuf-import <id>` follows.
10. Exit and check the KDE session. For a blank screen, follow [Recovery](#recovery).

## GPU scanout targets (unverified on hardware)

Vulkan frames render into exported images shown on the primary plane (`just gpu-flow`, flows `kms-gpu-*` on the fake device).

1. On the prepared text VT, start with `--renderer vulkan`. The trace must show one `kms-gpu-targets XR24:<MOD> 3` row with a DCC modifier from the primary plane's `--dry-run` list, then `kms primary=gpu` rows whose `FB_ID` cycles through three ids and whose `IN_FENCE_FD=fence`.
2. In `/sys/kernel/debug/dri/1/state`, the primary plane's framebuffer has that modifier at 5120x1440.
3. Under GPU load (blur over a video), `present` events keep the refresh rate: flips wait on the render fence, never the CPU. No tearing, black or stale frames; small damage (a blinking cursor in a terminal) shows on every frame.
4. A `kms-gpu-targets off:` row means the driver refused the targets: frames must keep showing on the dumb buffer.
