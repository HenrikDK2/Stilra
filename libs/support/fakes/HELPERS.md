# Journey helper inventory (WP 1.9)

Every non-Stilra program or service a case in the retired Python journey suite starts, what the case needs from
it, and where the Rust stand-in lives. Test fakes only: `check-deps.py` fails any normal
dependency on `stilra-fakes`, so none links into a product binary.

| Helper | Cases | Protocol behaviour the case needs | Disposition |
|---|---|---|---|
| raw X11 clients `x11_activate/buttons/cursor/dri3.py` | windows (x11-activation), xwayland-buttons, xwayland-cursor, xwayland-dri3 | map a window with WM_CLASS and PID; `_NET_ACTIVE_WINDOW` client message; core and XI2 raw button and key events; glyph cursors; DRI3 QueryExtension | **ported**: `x11_clients` (`stilra-fakes x11-*`) |
| udisks2 peer | files-removable, files-ops | `OpenDevice`, mounts, object manager | ported by FK: `udisks` |
| PulseAudio server | volume keys, microphone, panel-dashboard, dock | native protocol sinks, sources, events | ported by FK: `pulse` |
| greetd socket | greeter-* | JSON login conversation | ported by FK: `greetd` (Rust test; case drives it in-process) |
| polkit authority and logind | polkit, shot-surfaces | agent registration, `BeginAuthentication`, `GetSessionByPID` | ported by FK: `polkit` (Rust test) |
| gnome-keyring (`keyring_mock.py`) | nm-secret VPN prompts | Secret Service search and store | ported by FK: `keyring` (Rust test) |
| NetworkManager secrets (`network_secrets.py`) | nm-secret VPN prompts | settings and `GetSecrets`, agent `SaveSecrets` | ported by FK: `netsecrets` (Rust test) |
| gcr prompter caller and `sx-aes-1` (`keyring_prompt.py`) | keyring-prompt | `BeginPrompting`, `PerformPrompt`, DH + HKDF + AES-CBC | bus half by FK: `prompter`; exchange **ported**: `exchange` (RustCrypto, known answers from Python `cryptography`) |
| Firefox Ctrl+S/Ctrl+O (`file_chooser.py`) | file-chooser | portal `FileChooser.OpenFile`/`SaveFile` with parent handle, then `Response` | **ported** (caller only): `filechooser` |
| `foot` terminal | about 25 cases: apps, dock-*, files-launch/custom/subtype, panel-calendar, windows tiling, window-*, config-reload, launch-survival | xdg toplevel with an app id and title, solid content, closes on request | **ported** (window only): `wl_window` (`stilra-fakes wl-window APP_ID`). Cases that type into a pty or read terminal mouse reports (microphone, hdr-cursor text cursor) stay full suite: no terminal emulation |
| `zenity` (GTK3, Wayland and X11) | portal, window-focus, x11-dialogs, dark GTK dialog | a mapped dialog; for portal and x11-dialogs only that a window appears | window **ported** (`wl_window`, `x11-cursor bare`). The dark-theme dialog and the editable text-info keyboard focus need real GTK and stay full suite |
| `kdialog` (Qt6) | window-focus | a Qt Wayland window with text input | full suite only: needs a real Qt text-input client |
| Firefox | firefox, dock-drag (browser pin, download list) | Firefox app id, GTK menu, download-list pin of a `.desktop` file | full suite only: drives the browser's own UI and profile |
| Chromium | dmabuf-rgba, dock-previews (profile command) | linux-dmabuf RGBA buffers with feedback, fractional scale, viewport, frame cadence | full suite only: needs a GPU buffer allocator (render node) to produce dmabufs; the cloud has none and lavapipe cannot export them. Stilra-side dmabuf import stays covered by `wm-bench surface` |
| Xwayland | all xwayland-*, windows | X server | system under test: Stilra spawns it |
| `share-consumer`, `flow-client`, `wm-bench surface`, `files`, `journey-minimize` (C, GTK) | webrtc-share, sharing, windows, dock-previews | Stilra's own or built from this repo; no browser: webrtc-share's consumer is `share-consumer` | not a stand-in; no Python, no browser |
| `grim`, `wl-paste`, `notify-send`, `dbus-send`, `gdbus`, `systemctl` | many | one-shot CLI protocol calls (screencopy, data-control, Notify, StartServiceByName) | kept: native programs from the dev shell, no Python, no browser |
| inline `python3 -c` terminal reader | microphone | a pty program that echoes keys | full suite only with `foot` above |

xdg-activation as a client request needs a real seat and an input serial; no case drives it from
a stand-in, so no stand-in exists (listed, not ported).

## Parity

- X11 clients: `python journey x11_*.py` exec the Rust client when `fake_x11.flag` sits beside
  them (local switch, not committed; the exact three lines are in the handoff). Counts in the
  handoff.
- greetd, polkit, keyring, NM secrets, prompter: the Python cases run these fakes in the case
  process through their own bus code, so there is no helper process to swap. The Rust fakes are
  proven by `tests/scripted.rs`; replacing the case drivers is the port itself.
