# Journey helper inventory (WP 1.9)

Helpers from retired Python journeys: required behavior and Rust stand-ins.
Test-only: `check-deps.py` rejects normal `stilra-fakes` dependencies; no product linking.

| Helper | Cases | Protocol behaviour the case needs | Disposition |
|---|---|---|---|
| raw X11 clients `x11_activate/buttons/cursor/dri3.py` | windows (x11-activation), xwayland-buttons, xwayland-cursor, xwayland-dri3 | map window with WM_CLASS/PID; `_NET_ACTIVE_WINDOW` client message; core/XI2 raw button/key events; glyph cursors; DRI3 QueryExtension | **ported**: `x11_clients` (`stilra-fakes x11-*`) |
| udisks2 peer | files-removable, files-ops | `OpenDevice`, mounts, object manager | ported by FK: `udisks` |
| PulseAudio server | volume keys, microphone, panel-dashboard, dock | native protocol sinks, sources, events | ported by FK: `pulse` |
| greetd socket | greeter-* | JSON login conversation | ported by FK: `greetd` (in-process Rust test) |
| polkit authority and logind | polkit, shot-surfaces | agent registration, `BeginAuthentication`, `GetSessionByPID` | ported by FK: `polkit` (Rust test) |
| gnome-keyring (`keyring_mock.py`) | nm-secret VPN prompts | Secret Service search and store | ported by FK: `keyring` (Rust test) |
| NetworkManager secrets (`network_secrets.py`) | nm-secret VPN prompts | settings and `GetSecrets`, agent `SaveSecrets` | ported by FK: `netsecrets` (Rust test) |
| gcr prompter caller and `sx-aes-1` (`keyring_prompt.py`) | keyring-prompt | `BeginPrompting`, `PerformPrompt`, DH + HKDF + AES-CBC | FK bus: `prompter`; exchange **ported**: `exchange` (RustCrypto, Python `cryptography` known answers) |
| Firefox Ctrl+S/Ctrl+O (`file_chooser.py`) | file-chooser | portal `FileChooser.OpenFile`/`SaveFile` with parent handle, then `Response` | **ported** (caller only): `filechooser` |
| `foot` terminal | about 25 cases: apps, dock-*, files-launch/custom/subtype, panel-calendar, windows tiling, window-*, config-reload, launch-survival | xdg toplevel: app id/title, solid content, close on request | **ported** (window only): `wl_window` (`stilra-fakes wl-window APP_ID`). pty typing/terminal mouse reports (microphone, hdr-cursor text cursor) need full suite; no terminal emulation |
| `zenity` (GTK3, Wayland and X11) | portal, window-focus, x11-dialogs, dark GTK dialog | mapped dialog; portal/x11-dialogs need only window appearance | window **ported** (`wl_window`, `x11-cursor bare`). Dark-theme dialog/editable text-info focus need real GTK (full suite) |
| `kdialog` (Qt6) | window-focus | a Qt Wayland window with text input | full suite: real Qt text-input client |
| Firefox | firefox, dock-drag (browser pin, download list) | Firefox app id, GTK menu, download-list pin of a `.desktop` file | full suite: real browser UI/profile |
| Chromium | dmabuf-rgba, dock-previews (profile command) | linux-dmabuf RGBA buffers with feedback, fractional scale, viewport, frame cadence | full suite: GPU allocator/render node for dmabufs (cloud lacks one; lavapipe cannot export). Stilra import covered by `wm-bench surface` |
| Xwayland | all xwayland-*, windows | X server | system under test: Stilra spawns it |
| `share-consumer`, `flow-client`, `wm-bench surface`, `files`, `journey-minimize` (C, GTK) | webrtc-share, sharing, windows, dock-previews | Stilra/repo-built; no browser (webrtc-share uses `share-consumer`) | not a stand-in; no Python, no browser |
| `grim`, `wl-paste`, `notify-send`, `dbus-send`, `gdbus`, `systemctl` | many | one-shot CLI calls (screencopy, data-control, Notify, StartServiceByName) | kept: native dev-shell programs, no Python/browser |
| inline `python3 -c` terminal reader | microphone | a pty program that echoes keys | full suite only with `foot` above |

Client xdg-activation needs real seat/input serial. No case uses a stand-in; listed, not ported.

## Parity

- X11: `python journey x11_*.py` execs Rust client with adjacent `fake_x11.flag`
  (local, untracked). Exact three lines and counts in handoff.
- greetd/polkit/keyring/NM secrets/prompter: Python cases run fakes in-process via
  own bus code, no helper to swap. Rust fakes verified by `tests/scripted.rs`;
  port = replace case drivers.
