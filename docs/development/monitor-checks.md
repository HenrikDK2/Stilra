# Monitor checks

What only real monitors can show, best with two of different sizes and refresh rates. `journalctl -b -t stilra-wm` has the reasons for anything unexpected.

Plugging and console switches also run on a [virtual card](../../nix/tests/desktop-monitors.nix), without a graphics card or KVM.

- [ ] **Plug**: connect a monitor while a video plays. Expect: the new one lights in seconds with wallpaper and panel; the video goes on without a flicker.
- [ ] **Unplug**: pull the cable while dragging a window there. Expect: the other monitor goes on, pointer and focus are on it, the window is on its workspace.
- [ ] **Only monitor off by its button**, a minute, on again, once locked and once not. Expect: the same windows, brightness and lock screen.
- [ ] **Different rates**: 60 Hz beside 144 Hz or more. Expect: `stilra output` lists both rates; motion on the fast one stays smooth while the slow one plays video.
- [ ] **Different scales**: move a window and the pointer across. Expect: sharp text and one pointer size on both.
- [ ] **Too much for the card**: connect more monitors than it can drive. Expect: a lower mode or a banner with the reason.
- [ ] **Two at once**: start with both, then connect and disconnect a dock with two. Expect: both light, one after the other.
- [ ] **Screens off**: let them switch off, wait a minute, press a key. Expect: windows where they were, also with DisplayPort monitors that disconnect in standby.
- [ ] **Unplug while asleep**: the same, also with suspend and Ctrl+Alt+F3. Expect: its windows on the other one, five seconds after the wake.
- [ ] **Lock**: lock, then plug in a monitor. Expect: the lock screen, never the desktop.
- [ ] **Lid**: close the lid beside a monitor. Expect: the machine stays awake; opening the lid brings its screen back.
- [ ] **HDR beside SDR**: `stilra hdr on DP-1`. Expect: colors on the other stay.
- [ ] **Game**: fullscreen on one monitor, video on the other. Expect: variable refresh and `frame-direct` on the first.
- [ ] **Login**: sign in with two monitors. Expect: no text console and no dark gap on either.
- [ ] **Mode**: `stilra output mode 1920x1080@60 DP-1`, then a mode it lacks. Expect: the second is refused with a reason.
