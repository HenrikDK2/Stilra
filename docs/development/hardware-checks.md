# Hardware checks

Run before a release PR merges. Record GPU, display, driver, commit and `stilra report` ZIP. Setup: [hardware](testing.md#hardware).

- [ ] **HDR fullscreen video**: `stilra hdr on`; play HDR content fullscreen in mpv with `--scanout auto`. Direct scanout is off by default. Expect: `frame-direct` trace events ([frame_trace.rs](../../packages/stilra-wm/main/src/backend/kms/frame_trace.rs)) and `direct_scanout` true in report frames; `AB30` or `XB30` in the `scanout` lines ([caps.rs](../../packages/stilra-wm/kms/src/scanout/caps.rs)); no stutter or input lag; SDR fallback and VT colors restored after.
- [ ] **Screen share during HDR**: share the screen while HDR content plays. Expect: shared view matches the display, no black frames, display stays HDR.
- [ ] **Fullscreen hides panel**: Mod+F on a window. Expect: panel hidden on that output only; Mod+F again restores it.
- [ ] **DPMS**: Mod+L, wait for `screen-off` ([session](../usage/session.md)), then press a key. Expect: `kms-power` trace `0` then `1`; lock screen first, no desktop before unlock.
- [ ] **Lock while off**: Mod+L just before `screen-off` fires, then wake. Expect: lock screen first, as above.
- [ ] **Cable unplug and replug**: unplug the monitor, then replug. Expect while unplugged: `display wake waits for its connector` in `journalctl -b -g 'display wake waits'`, output dark, session alive. Expect after replug: output returns in its place, no crash.
- [ ] **Another monitor behind a console**: press Ctrl+Alt+F3, unplug or swap the monitor, return. Expect while unplugged: `no display to resume` in the journal and a working console switch. Expect after: windows fit the new size.
- [ ] **Multi-monitor**: connect a second display. Expect: one display driven, as documented in [install](../usage/install.md); no crash. Record the result.
- [ ] **Samba trust**: on the dedicated wired network, right-click a folder in Files, choose **Share on network**, accept **Trust this network**. Expect: prompt shows router key or fingerprint; status **Verified** (keyed) or **Recognized** (keyless) ([trusted networks](../usage/samba.md#trusted-networks)).
- [ ] **Samba fingerprint prompt**: change the router key or fingerprint. Expect: shares stay closed and Stilra asks to trust the network again.
- [ ] **Samba spoofed network**: join a network imitating the trusted router. Expect: not trusted, shares closed; sign-ins in `journalctl -t stilra-share-check`.
- [ ] **Animations**: send a toast with `stilra-notify`, then Mod+L. Expect: toast and lock/greeter motion fade and rise without stutter; wrong password shakes ([motion](../usage/greeter.md#motion)); `animations = off` makes all immediate.
- [ ] **Frame deadline at 60 Hz**: set a 60 Hz mode without variable refresh, type in a terminal, [profile](profiling.md) it. Expect: each `page-flip` at the vblank its `frame-repaint-wake` names (third value), rarely one refresh later. Repeat at the native rate.
