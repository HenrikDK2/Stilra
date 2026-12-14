# Input and shortcuts

## Keybindings

`Mod` defaults to Super (`--mod alt`). `keybinds` overrides; `none` removes. Match evdev codes/modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`--terminal`, `WM_TERMINAL`; see [config](behavior-config.md#top-level-settings)) |
| Mod+Space (default Super+Space) | launcher (`--launcher`, `WM_LAUNCHER`) |
| Mod+E | spawn files |
| Ctrl+Alt+Delete | spawn `stilra-task-manager` |
| Mod+L | spawn lock |
| Mod+Escape | spawn `osd power` |
| Print, Shift+Print | screenshot editor, save full output |
| XF86 volume, mute, mic mute, brightness keys | `osd` adjusts setting and shows indicator |
| Super+M | toggle default mic mute, like XF86AudioMicMute |
| Caps Lock | toggles the seat's locked modifier silently |
| Mod+Arrow | focus in direction |
| Mod+Shift+Arrow | move window in direction |
| Mod+F | toggle fullscreen |
| Mod+N, Mod+S | open panel from clock, status |
| Mod+T | toggle floating |
| Mod+Left button drag | float and move window |
| Mod+Right button drag | float and resize window |
| Mod+Tab, Mod+Shift+Tab | next/previous layout on current workspace |
| Mod+W | open overview, select next workspace |
| Alt+Tab | focus next window on current workspace (incl. minimized) when Mod is Super |
| Mod+1..9, Mod+0 | switch to workspace 1..9, 10 |
| Mod+Shift+1..9, Mod+Shift+0 | send window to workspace 1..9, 10 |
| Mod+D, Alt+F4 | close focused toplevel (xdg, X11) only; if layer focused, close current workspace window or nothing |
| Mod+Shift+Space | next keyboard layout |
| Mod+Shift+E | exit wm |
| Mod+Shift+P | share private: toggle private mode |
| Mod+Shift+F11 | `report`: issue-report zip in HOME, notify path |
| Mod+Shift+F12 | `profile toggle` (alias `profile-dump`): `STILRA_PROFILE=1` saves whole session, else record 30 s (second press saves early). Desktop notifications and log messages at start/save |
| Mod+Shift+X | share stop: stop all capture sessions |

- Keep press/release recipients across focus/modifier changes. Respect binding precedence; emergency exit outside lock. Dump shortcut explains disabled/missing profiler.

## Cursor shape

- Use `XCURSOR_THEME` (default `Sunity-cursors`), `XCURSOR_SIZE` (24) and optional `XCURSOR_PATH` at output scale. Honor client cursor shape/surface requests only for eligible pointer focus/serials. Restore default when appropriate; consistent drag/resize/no-drop feedback, respect hidden cursor.

## Input devices

- Evdev roles by capability; combined devices, high-res scroll, hotplug/cleanup. Live options; later matching `input NAME` pattern wins.
- `accel = flat|adaptive`, `speed = -1..1`, `natural-scroll`, `tap`, `left-handed`, `disable-while-typing` yes|no; `scroll-method = two-finger|edge|on-button-down|none`, `repeat-rate = 1..200`, `repeat-delay = 50..5000` ms. Mice default flat/wheel; touchpads adaptive/tap/two-finger/typing protection.
- Touchpads: one/two/three-finger clicks, `click-method = clickfinger|button-areas`, `thumb-detection`, `tap-drag`, `drag-lock`, palm rejection, scroll and pinch. Keep accelerated/raw logical deltas; end gestures reliably.
- `zwp_pointer_gestures_v1` v3: pinch/hold/swipe. Horizontal 3/4-finger swipe previews neighbor workspace, commit/snap back on release. `gestures { swipe-3-left/right, swipe-4-left/right }`: `workspace`, `client`, `none` or binding action; `workspace-swipe = no` forwards unset horizontal gestures.
- Touchscreen/tablet `output = <connector-name>` maps to named or primary output. Keep contact/tool grab, report supported pressure/buttons/ring/strip, cancel on device loss. Touch focuses without warping pointer.
- `keyboard-layouts = dk,us` selects XKB groups (defaults: [config](behavior-config.md#default-general-and-input-settings)); optional compiled `keyboard-keymap` path. `Mod+Shift+Space` and panel switch group, preserve by name on reload and announce to keyboard/input-method clients.
- Headless `WM_TEST_EVDEV=kind:name:fifo,...` injects fake devices without real input access.

## Input lock

- Shortcut inhibition sends all keys to focused inhibited surface. Deactivate on focus loss; reject duplicates.
- Pointer constraints activate over own surface: lock keeps position, confinement clamps, oneshot ends on deactivation. Reject duplicate constraints. Relative-pointer events continue while locked with accelerated/raw logical deltas.

## Input methods

- Support `zwp_text_input_manager_v3`, `zwp_input_method_manager_v2` and [approved virtual keyboards](behavior-config.md). Text-input focus follows keyboard focus; enable/state apply on commit and deactivate on leave, destruction or disconnect.
- One [approved input method](behavior-config.md) per seat. Refused clients get `unavailable`. Greeter and lock screens withhold text-input focus. Removing approval releases the slot. When a text field is active, enabling another text input replaces active. Relay preedit/commit/delete with text-input serial; drop without active input.
- Input-method popup follows cursor rect, fits output, hides when inactive. Keyboard grab gets keys/modifiers after compositor shortcuts; keep release recipients, bypass grab for input method's own virtual keyboard.
- Avoid polling and per-key allocation churn.

## Desktop text fields

- Use shared focus border, placeholder, caret, selection and scrolling. Blink only while focused; stop at idle. Support Shift selection, Ctrl+A/C/X/V, Home/End, word navigation/deletion and drag/double/triple-click selection. Mask credentials and prevent clipboard export.
