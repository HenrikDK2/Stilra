# Shortcuts and input

Keys and input devices.

## Keybindings

`Mod` is Super by default, usually the Windows key.
Custom maps can assign Caps to AltGr and Ctrl+Caps to Caps Lock.

| Keys | Action |
| --- | --- |
| Mod+Return | Open a terminal |
| Mod+Space / Mod+E | Open Seek / Files |
| Mod+Arrow / Mod+Shift+Arrow | Focus neighbor / move window |
| Mod+1–9, Mod+0 | Switch to workspace 1–10 |
| Mod+Shift+1–9, Mod+Shift+0 | Send a window to workspace 1–10 |
| Mod+W | Open workspace overview |
| Mod+Tab / Mod+Shift+Tab | Next / previous layout |
| Mod+F / Mod+T | Toggle fullscreen / floating |
| Mod+left / right mouse drag | Move / resize a window |
| Alt+Tab | Cycle windows when Mod is Super |
| Mod+D or Alt+F4 | Close a window |
| Mod+N / Mod+S | Open calendar / system controls |
| Print / Shift+Print | Edit a screenshot / save full output |
| Ctrl+Alt+Delete | Open Task Manager |
| Mod+L / Mod+Escape | Lock / open power menu |
| Mod+Shift+E | Exit Stilra |
| Mod+Shift+P / Mod+Shift+X | Toggle private sharing / stop capture |
| Mod+Shift+F11 | Save a diagnostic report |

Volume and brightness keys work. **Super+M** toggles microphone mute.
**Ctrl+Alt+Backspace** exits an unlocked session. A shortcut inhibitor
cannot block Lock, private sharing or stop capture.
[Change bindings](configuration.md#keybinding-rules).

## Input devices

The [shared config](configuration.md#defaults) controls pointer speed, natural
scrolling, tapping and keyboard layouts. `input NAME` customizes individual devices. Changing scroll mode preserves a held middle-button gesture through release. Touchpads use the full reported axis range for palm and button detection. Physical left, right and middle clicks and swipes suppress taps. After input loss, held mouse and tablet pad buttons release and interrupted motion is discarded.
**Mod+Shift+Space** switches configured keyboard layouts, even while locked; horizontal three- or
four-finger touchpad swipes switch workspaces by default.

## Cursor shape

Set `XCURSOR_THEME` and `XCURSOR_SIZE` before starting the session, or use
[Home Manager](nix.md#cursor-and-shortcuts). Apps choose cursors for links, text and resizing.

## Global shortcuts

Approve background access and assign registered actions to keys or mouse buttons. Desktop shortcuts and bare primary buttons stay reserved. [CLI commands](cli.md#desktop-commands) list apps and manage bindings.

**Deny** also forgets earlier approvals. Revocation cancels pending background grants. Late replies cannot undo revocation or replace newer approvals.
