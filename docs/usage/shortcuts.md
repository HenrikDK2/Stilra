# Shortcuts and input

## Keybindings

`Mod` is Super by default, usually the Windows key.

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

Volume and brightness keys work as usual. **Super+M** toggles microphone mute.
**Ctrl+Alt+Backspace** exits an unlocked session. A shortcut inhibitor
cannot block Lock, private sharing or stop capture.
Change bindings in [configuration](configuration.md#keybinding-rules).

## Input devices

The [shared config](configuration.md#defaults) controls pointer speed, natural
scrolling, tapping and keyboard layouts. `input NAME` customizes individual devices. Changing scroll mode preserves a held middle-button gesture through release. Touchpads use the full reported axis range for palm and button detection. Physical left, right and middle clicks and swipes suppress taps. After input loss, held mouse and tablet pad buttons release and interrupted motion is discarded.
**Mod+Shift+Space** switches configured keyboard layouts; horizontal three- or
four-finger touchpad swipes switch workspaces by default.

## Cursor shape

Set `XCURSOR_THEME` and `XCURSOR_SIZE` before starting the session, or use
[Home Manager](nix.md#cursor-and-shortcuts). Apps choose cursors for links, text and resizing.

## Global shortcuts

Apps register actions before you bind them. The permission dialog
approves background access and assigns keys or mouse buttons; desktop shortcuts
and bare primary mouse buttons are reserved. Use [CLI commands](cli.md#desktop-commands)
to list apps and edit or remove bindings.

Revoking a shortcut cancels background grants awaiting the compositor.
Delayed replies cannot restore it or overwrite a later approval.
