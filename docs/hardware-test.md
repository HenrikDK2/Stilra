# Single-output KMS acceptance

Owner on the physical machine. First run from the worktree:

    nix develop -c scripts/tty-check --dry-run

Check card, connector, preferred timing, VRR floor, primary and cursor properties, keyboard and mouse. Dry-run queries cached KMS state, sysfs and accessible evdev capabilities. It needs no VT.

1. Enable Adaptive Sync in the monitor OSD. From KDE, use Ctrl+Alt+F3 (or another free VT). Log in as the seat owner. Keep an SSH login available. Record the KDE VT number.
2. Run the command below. Note the printed private log directory. The console should show a dark background and a cursor. Confirm the timing in the monitor OSD.

       nix develop -c scripts/tty-check --card card1 --output DP-1 --mode 5120x1440@119.97 --vrr fullscreen --launcher 'wofi --show drun'

3. Open two terminals with Super+Return. Type and hold a letter to check US layout and repeat. Move the pointer across terminals, click, and scroll. Open and dismiss the launcher with Super+Space and Escape.
4. Exercise every binding in [the Phase 1 table](phase1.md#keybindings). Verify focus border and swaps with arrows, fullscreen coverage and border removal with F, layouts in both directions with Tab, and workspace switch/send with digits including 0. Check both close shortcuts. Open additional terminals as needed.
5. In foot run a persistent redraw at about 60 Hz, e.g. `i=0; while printf '\r%d' "$((++i))"; do sleep 0.016; done` in Bash. Under fullscreen policy compare tiled and fullscreen refresh in the monitor OSD. Stop the redraw. Check the floor near 48 Hz or a panel-reported multiple; move the mouse and watch for a cadence change. Repeat with `--vrr off` (fixed refresh) and `--vrr always` (also variable when tiled).
6. Switch away with Ctrl+Alt+Fn and return. Verify the other VT receives input exclusively, then confirm redraw, keyboard and cursor after return. Exit with Super+Shift+E. Verify console echo, foreground shell input and KDE on its original VT. Repeat with Ctrl+Alt+Backspace and with SIGTERM from SSH.
7. Read `log` and `trace` in the printed directory under `$XDG_RUNTIME_DIR/wm-tty.*`. Match frame and present sequence numbers. The following present_kernel_ns value is the kernel monotonic timestamp. Empty workspace at rest should stop producing frames.
8. Black screen recovery: use SSH as the same user and run `pkill -TERM -x wm` for the test session (use its PID if other wm processes exist). Locally try Alt+SysRq+R then Ctrl+Alt+Fn. SysRq availability depends on kernel configuration.

Static input enumeration on VT entry and reacquire. Relative mice only. Output and input hotplug during an active session are deferred. HDR-on requires a PQ/BT.2020 scanout pipeline.
