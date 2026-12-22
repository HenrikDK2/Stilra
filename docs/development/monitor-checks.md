# Monitor checks

What only real monitors can show. Do these with a laptop or desktop and one or two extra monitors, best of different sizes and refresh rates. `journalctl -b -t stilra-wm` has the reasons for anything unexpected.

Plugging and console switches also run on a [virtual card](../../nix/tests/desktop-monitors.nix), without a graphics card or KVM.

- [ ] **Plug**: connect a monitor while a video plays. Expect: the new one lights in a few seconds with wallpaper and panel; the video neither flickers nor stops.
- [ ] **Unplug**: pull the cable while dragging a window there. Expect: the other monitor goes on, pointer and focus are on it, the window is on its workspace.
- [ ] **Unplug all, plug one**: Expect: programs still run.
- [ ] **Different rates**: 60 Hz beside 144 Hz or more. Expect: `stilra output` lists both rates; motion on the fast one stays smooth while the slow one plays video.
- [ ] **Different scales**: move a window and the pointer across. Expect: sharp text and one pointer size on both.
- [ ] **Too much for the card**: connect more monitors than it can drive. Expect: a lower mode or a banner with the reason, never a dark running monitor.
- [ ] **Dock**: connect and disconnect a dock with two monitors at once.
- [ ] **Screens off**: let them switch off, wait a minute, press a key. Expect: windows on the monitors they were on, also with DisplayPort monitors that disconnect in standby.
- [ ] **Suspend**: suspend, unplug one, wake.
- [ ] **Lock**: lock, then plug in a monitor. Expect: the lock screen, never the desktop, not even for a moment.
- [ ] **Lid**: close the lid beside a monitor. Expect: windows move over and the machine stays awake; opening the lid brings its screen back.
- [ ] **HDR beside SDR**: `stilra hdr on DP-1`. Expect: only that monitor changes, colors on the other stay.
- [ ] **Game**: fullscreen on one monitor, video on the other. Expect: variable refresh and `frame-direct` on the first.
- [ ] **Login**: sign in with two monitors. Expect: no text console and no dark gap on either.
- [ ] **Mode**: `stilra output mode 1920x1080@60 DP-1`, then a mode it lacks. Expect: the first works, the second is refused with a reason.
