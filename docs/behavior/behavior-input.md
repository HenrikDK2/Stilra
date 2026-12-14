# Input and shortcuts

## Keybindings

`Mod` is Super by default, usually the Windows key.

| Keys | Action |
| --- | --- |
| Mod+Return | Open a terminal |
| Mod+Space | Open Seek |
| Mod+E | Open Files |
| Mod+Arrow | Focus a neighboring window |
| Mod+Shift+Arrow | Move a window |
| Mod+1–9, Mod+0 | Switch to workspace 1–10 |
| Mod+Shift+1–9, Mod+Shift+0 | Send a window to workspace 1–10 |
| Mod+W | Open the workspace overview |
| Mod+Tab / Mod+Shift+Tab | Next / previous layout |
| Mod+F / Mod+T | Toggle fullscreen / floating |
| Mod+left / right mouse drag | Move / resize a window |
| Alt+Tab | Cycle windows when Mod is Super |
| Mod+D or Alt+F4 | Close a window |
| Mod+N / Mod+S | Open calendar / system controls |
| Print / Shift+Print | Edit a screenshot / save the full output |
| Ctrl+Alt+Delete | Open Task Manager |
| Mod+L / Mod+Escape | Lock / open the power menu |
| Mod+Shift+E | Exit Stilra |
| Mod+Shift+P / Mod+Shift+X | Toggle private sharing / stop capture |
| Mod+Shift+F11 | Save a diagnostic report |

Volume and brightness keys control their usual settings. **Super+M** toggles microphone mute. **Ctrl+Alt+Backspace** exits an unlocked session.

Change bindings in the `keybinds` block; use `none` to remove one. See [configuration](behavior-config.md#keybinding-rules).

## Input devices

The shared config controls pointer speed, natural scrolling, touchpad tapping and keyboard layouts. `input NAME` blocks customize individual devices. **Mod+Shift+Space** switches configured keyboard layouts; horizontal three- or four-finger touchpad swipes switch workspaces by default.

Use `wm --default-config` to see the available settings.

## Cursor shape

Set `XCURSOR_THEME` and `XCURSOR_SIZE` before starting the session to choose a cursor theme and size. Apps can change the cursor for links, text and resizing.
