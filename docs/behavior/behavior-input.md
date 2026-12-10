# Keybindings

`Mod` defaults to Super (`--mod alt` changes it). `keybinds` overrides defaults; `none` removes one. Match evdev codes and modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`--terminal`, `WM_TERMINAL`; see [config](behavior-config.md#top-level-settings)) |
| Mod+Space (Super+Space by default) | launcher (`--launcher`, `WM_LAUNCHER`) |
| Mod+E | spawn files (see Files) |
| Mod+L | spawn lock (see Session lock) |
| Mod+Escape | spawn `osd power` (see OSD) |
| Print, Shift+Print | open the screenshot editor, save the full output (see Screenshots) |
| XF86 volume, mute, mic mute, brightness keys | start `osd` to adjust the setting and show its indicator (see OSD) |
| Super+M | toggle mute on the default microphone, like XF86AudioMicMute (see OSD) |
| Caps Lock | toggles the seat's locked modifier silently |
| Mod+Arrow | focus in direction |
| Mod+Shift+Arrow | move window in direction |
| Mod+F | toggle fullscreen |
| Mod+N, Mod+S | open panel from clock, status |
| Mod+T | toggle floating |
| Mod+Left button drag | float and move window |
| Mod+Right button drag | float and resize window |
| Mod+Tab, Mod+Shift+Tab | next, previous layout on the current workspace |
| Mod+W | open the workspace overview and select the next workspace |
| Alt+Tab | focus the next window on the current workspace, including minimized windows, when Mod is Super |
| Mod+1..9, Mod+0 | switch to workspace 1..9, 10 |
| Mod+Shift+1..9, Mod+Shift+0 | send window to workspace 1..9, 10 |
| Mod+D, Alt+F4 | close focused window; only toplevels (xdg, X11) close: with a layer surface focused it closes the current workspace window, or nothing |
| Mod+Shift+E | exit wm |
| Mod+Shift+P | share private: toggle private mode |
| Mod+Shift+F11 | `report`: writes the issue-report zip into HOME and notifies its path |
| Mod+Shift+F12 | `profile toggle` (`profile-dump` is an alias): with `STILRA_PROFILE=1` saves the whole session; otherwise records 30 s (second press saves early). Banner plus desktop notifications at start and save |
| Mod+Shift+X | share stop: stop every capture session |

- Keep press/release routing consistent across focus and modifier changes. Respect binding precedence; emergency exit remains available outside lock. `STILRA_PROFILE=1` enables startup recording. Dump shortcut explains disabled or missing profiler.

# Cursor shape
- Use `XCURSOR_THEME` (default `Sunity-cursors`), `XCURSOR_SIZE` (24) and optional `XCURSOR_PATH` at output scale. Honor client cursor shape/surface requests only for eligible pointer focus and serials; restore default when appropriate. Keep drag/resize and no-drop feedback consistent; respect hidden cursor.

# Input devices
- Classify evdev roles by capabilities; handle combined devices, high-resolution scrolling, hotplug and state cleanup. Input options apply live; later matching `input <pattern> { }` blocks win.
- Options: `accel = flat|adaptive`, `speed = -1..1`, `natural-scroll`, `tap`, `left-handed`, `disable-while-typing`, `scroll-method = two-finger|edge|on-button-down|none`, `repeat-rate = 1..200`, `repeat-delay = 50..5000`. Mice default flat/wheel; touchpads adaptive/tap/two-finger/typing protection.
- Touchpads support one/two/three-finger clicks, `click-method = clickfinger|button-areas`, `thumb-detection`, `tap-drag`, `drag-lock`, palm rejection, scroll and pinch. Preserve accelerated/raw logical deltas and end gestures reliably.
- `zwp_pointer_gestures_v1` v3 delivers pinch/hold/swipe. Horizontal three/four-finger swipes preview neighboring workspace; commit or snap back on release. `gestures { swipe-3-left/right, swipe-4-left/right }` accepts `workspace`, `client`, `none` or binding action; `workspace-swipe = no` forwards unset horizontal gestures.
- Touchscreen/tablet `output = <connector-name>` maps to named or primary output. Preserve contact/tool grab, report pressure/buttons/ring/strip where supported, cancel on device loss. Touch focuses without warping pointer.
- `keyboard-layouts = dk,us` selects XKB groups, otherwise `XKB_DEFAULT_LAYOUT`; optional compiled `keyboard-keymap` path. `Mod+Shift+Space` and panel switch group, preserve by name on reload and announce to keyboard/input-method clients.
- Headless `WM_TEST_EVDEV=kind:name:fifo,...` injects fake devices without real input access.

# Input lock
- Keyboard shortcut inhibition routes all keys to the focused inhibited surface. Deactivate on focus loss; reject duplicate inhibitors.
- Pointer constraints activate over their surface; lock keeps position, confinement clamps it, oneshot ends on deactivation. Reject duplicate constraints. Relative-pointer events continue while locked with accelerated/raw logical deltas.

# Input methods
- Support `zwp_text_input_manager_v3`, `zwp_input_method_manager_v2` and virtual keyboard. Text-input focus follows keyboard focus; enable/state apply on commit and deactivate on leave, destruction or disconnect.
- One input method per seat; enabling another text input replaces active input. Relay preedit, commit and deletion with text-input serial. Drop requests without active input.
- Input-method popup follows cursor rectangle, fits output and hides when inactive. Keyboard grab receives keys/modifiers after compositor shortcuts; preserve release recipients and bypass grab for input method's own virtual keyboard.
- Avoid polling and per-key allocation churn.

# Desktop text fields
- Use shared focus border, placeholder, caret, selection and scrolling. Blink only while focused; stop at idle. Support Shift selection, Ctrl+A/C/X/V, Home/End, word navigation/deletion and drag/double/triple-click selection. Mask credentials and prevent clipboard export.
