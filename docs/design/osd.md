# osd: indicators and power menu

Package `osd` (crate `osd`, bin `osd`, flake package `osd`). wm starts it from key bindings; without the binary the keys show wm's missing-program notice. Depends on `libs/*` only. Volume and microphone use `stilra-pulse`; brightness and power use logind through `stilra-dbus`.

## Commands

`osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down`, `osd caps [on|off]`, `osd layout <name>`, `osd power`. Default wm bindings: `XF86AudioRaiseVolume`, `XF86AudioLowerVolume`, `XF86AudioMute`, `XF86AudioMicMute`, `XF86MonBrightnessUp`, `XF86MonBrightnessDown`, `Mod+Escape` (power menu). wm starts `osd caps on|off` on Caps Lock presses with the seat's new locked modifier state. The key still reaches the client. A configured layout switch starts `osd layout <name>`. Both indicators are silent without `osd`.

## Indicator popup

- Layer-shell overlay, bottom center, 64 px above the edge, 300x64, no keyboard, pointer input falls through. Not clickable.
- Card: icon, level bar and percent (volume, brightness); icon and text (Caps Lock, microphone icon, struck out when muted); centered text (layout).
- The first command starts the process and serves `$XDG_RUNTIME_DIR/osd.sock`; later commands go to it and update the popup in place. It hides 1.5 s after the last change (`WM_TEST_TIME_SCALE` divides) and the process exits.
- Volume: steps of 5 % of the default sink, clamped 0..100; volume-up unmutes. Brightness: steps of 5 %, never below 1 raw; written with logind `Session.SetBrightness` on `/org/freedesktop/login1/session/auto`; device from `/sys/class/backlight` (`OSD_BACKLIGHT_ROOT` overrides). Caps without argument reads `/sys/class/leds/*::capslock` (`OSD_LED_ROOT`).
- No Pulse server or backlight: message on stderr, no popup.

## Power menu

- Fullscreen overlay with dimming scrim, exclusive keyboard, centered 320 px card.
- Rows (top to bottom): Lock, Log out, Suspend, Restart, Power off. Hover moves focus. Click runs the row; click outside the card closes. Log out, Restart, Power off show a confirm card (Cancel focused, Cancel and the action as buttons); click outside still closes.
- Keys: Up/Down or Tab/Shift+Tab move focus (wrap), Left/Right switch confirm buttons, Enter/Space activate, Esc closes (in the confirm card: back to the list).
- Actions run after the menu closes. Lock: starts `lock` (`OSD_LOCK` overrides), else logind `Session.Lock`. Log out: SIGTERM to the compositor (peer of the Wayland socket); wm exits cleanly. Suspend, Restart, Power off: logind `Manager.Suspend|Reboot|PowerOff(true)`.
