# Single-output KMS acceptance

## Owner prerequisites

Review found SysRq disabled, sshd inactive and the seat owner outside the input group.

1. Run `sudo usermod -aG input "$USER"`, log out and log in again. Declarative NixOS users can lose this membership on rebuild. Add `"input"` to the existing groups in `configuration.nix` (for example, `users.users.<name>.extraGroups = [ "input" ];`), run `sudo nixos-rebuild switch`, and log in again. Confirm with `id -nG`. Alternatively, install a seat-specific udev uaccess rule for the keyboard and relative pointer event nodes.
2. Run `sudo systemctl start sshd`. From a second device, run `ssh <user>@<host>`, confirm `sudo -v` works and keep the login open.
3. Run `sudo sysctl -w kernel.sysrq=1`. Record the KDE VT with `loginctl show-session "$XDG_SESSION_ID" -p VTNr --value`.
4. Enable Adaptive Sync in the monitor OSD. Switch to a free text VT, log in, and record its number with `tty`.
5. Run `nix develop -c scripts/dev/tty-check --dry-run`. Confirm the intended keyboard and pointer are readable and check connector, timing, planes and VRR floor.

## Run on the text VT

    nix develop -c scripts/dev/tty-check --card card1 --output DP-1 --mode 5120x1440@119.97 --vrr fullscreen --launcher 'wofi --show drun'

- Check background, cursor and OSD timing. Open two terminals with Super+Return. Check typing, repeat, pointer focus, clicks, scroll and launcher dismissal. Exercise the [Phase 1 bindings](phase1.md#keybindings).
- Run a continuous redraw in foot. Compare tiled and fullscreen OSD refresh. Stop drawing and check the floor near 48 Hz or a panel-reported multiple. Repeat with fixed cadence under `--vrr off` and tiled adaptive cadence under `--vrr always`.
- Switch to KDE and back. Check exclusive input, fresh scanout, cursor and colors. While Ctrl+Alt remain held, try another VT switch.
- Exit with Super+Shift+E. Verify shell echo, keyboard and KDE. Repeat with Ctrl+Alt+Backspace and remote SIGTERM.
- Inspect the printed directory's log and trace. Match frame and present sequence numbers. Check monotonic kernel timestamps and frame inactivity on an empty workspace.

## Recovery

For a responsive compositor, try Ctrl+Alt+Backspace or Super+Shift+E. For a stall, use SSH first.

1. From the verified SSH login, run `pkill -TERM -x wm` (target the test PID if multiple sessions exist).
2. After two seconds, if still running, use `pkill -KILL -x wm`. Run `sudo chvt <KDE-VT>`. Restore keyboard translation on the test VT with `sudo kbd_mode -u -C /dev/ttyN`, substituting its recorded number.
3. EVIOCGRAB keeps SysRq keystrokes from the kernel. Once the grab is released (for example, after SIGKILL), try Alt+SysRq+R, release the keys, then Ctrl+Alt+Fn. As a last resort use Alt+SysRq+S, U, B for sync, read-only remount and reboot.

Relative pointers only. New devices are enumerated on VT return. HDR-on requires a PQ/BT.2020 scanout pipeline.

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

Vulkan frames render into exported images shown on the primary plane (`just gpu-flow`, flows `kms-gpu-*` on the fake device). Runs once `--backend kms --renderer vulkan` is wired (roadmap).

1. On the prepared text VT, start with `--renderer vulkan`. The trace must show one `kms-gpu-targets XR24:<MOD> 3` row with a DCC modifier from the primary plane's `--dry-run` list, then `kms primary=gpu` rows whose `FB_ID` cycles through three ids and whose `IN_FENCE_FD=fence`.
2. In `/sys/kernel/debug/dri/1/state`, the primary plane's framebuffer has that modifier at 5120x1440.
3. Under GPU load (blur over a video), `present` events keep the refresh rate: flips wait on the render fence, never the CPU. No tearing, black or stale frames; small damage (a blinking cursor in a terminal) shows on every frame.
4. A `kms-gpu-targets off:` row means the driver refused the targets: frames must keep showing on the dumb buffer.
