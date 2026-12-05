# Single-output KMS acceptance

## First login (owner only)

1. Keep Plasma installed and confirm you can log in on a second text VT. Enable the Stilra NixOS module. Record the active seat and VT with `loginctl session-status`.
2. Log out and choose Stilra in SDDM, GDM, LightDM or a greetd chooser. For a greetd command prompt or local TTY login, run `stilra-session`. The login must have a local logind seat.
3. Check that the selected output lights at its preferred mode, the pointer moves, and typing works in a terminal. Switch to another VT and back. Confirm the same terminal repaints and accepts input.
4. Press Ctrl+Alt+Backspace. Confirm the greeter or calling shell returns. Repeat with Mod+Shift+E. A startup without a first presentation should exit with a watchdog line within ten seconds of wm startup.

## Run on the text VT

For the login smoke test, run `stilra-session` from a local TTY login. For the optional per-feature traces below, `nix develop -c scripts/dev/tty-check` accepts wm options and prints its trace directory.

## Polkit authentication (owner only)

Enable host polkit and install the Stilra agent. In the graphical session run `pkexec true` using an account and policy that require authentication. Check the message and action ID, enter the password and check exit status zero. Use fresh challenges after any cached authorization expires. Try a wrong password followed by the correct one, cancel a challenge, then submit three wrong answers. Check that the last two commands fail and keyboard focus returns to the terminal. Check scaling and both theme palettes. Record the distribution, helper path and result without recording credentials or cookies.

## Recovery

If input fails, use the other VT or SSH and terminate the Stilra session with `loginctl terminate-session ID`. Select Plasma at the greeter. Save `journalctl -b -t stilra-session` and `${XDG_STATE_HOME:-$HOME/.local/state}/stilra/session.log`, plus the display manager, seat, connector and mode.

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
