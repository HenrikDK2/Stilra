# Sessions and security

## Session environment

- `stilra-session`: Wayland (`DesktopNames=wm`), KMS default; `STILRA_SESSION_BACKEND=headless`/`STILRA_HEADLESS_RENDERER` for private sessions. Reject unknown backend before env import.
- Import login shell/PATH/XDG/Wayland/XWayland/`STILRA_SESSION=1` into D-Bus/systemd before `stilra-session.target`/`graphical-session.target`. Any exit: forward shutdown, reap wm, stop targets, clear session vars. Ctrl+Alt+Backspace exits only while the session is unlocked.
- Children: Wayland env/Ozone hints; portal needs Stilra marker/`wm-portals.conf`. Settings portal publishes scheme/accent. Honor explicit `GTK_THEME` only. Nix sessions append Papirus, Adwaita and hicolor after existing XDG data directories for unwrapped clients. Preserve toolkit preferences and other desktop configs.
- Independent `app-wm-<desktop_id>-<random>.scope` tied to session; Unix sessions without systemd. Survive launcher restart, stop session scopes on logout. [Logs](behavior-diagnostics.md#diagnostics).
- Start portal (`WM_PORTAL`), wallpaper, panel, lock watcher if enabled/available; degrade if missing. RTKit/local priority fallback honors inherited safety limits; log RLIMIT_RTTIME soft/hard.
- Realtime: RLIMIT_RTTIME soft = half RTKit max, below hard; keep tighter inherited limits. SIGXCPU before SIGKILL: demote to SCHED_OTHER async-signal-safely, log running phase in main loop; request realtime after quiet 10 s.
- Worker serializes/writes profiles; main loop renders only `State`-bound files, yields between steps.
- wm lowers own `oom_score_adj` if permitted (CAP_SYS_RESOURCE); children raised to 200 so clients die first.
- wm SIGKILL without shutdown: log cause hint (cgroup `memory.events` `oom_kill` growth = OOM; else possible RLIMIT_RTTIME/external kill), write crash log.
- Abnormal wm exit (nonzero/non-stop signal, no shutdown): detached `stilra report --crash`, `systemd-run --user --collect` unit `stilra-report-<stamp>` if manager available (survives teardown), else own process group; nice 19, idle I/O, never root/awaited. Wait 30 s for crash loop; 60 s debounce across sessions (log-dir stamp). Write [issue report](behavior-diagnostics.md#issue-report) `~/stilra-report-<stamp>.zip`, best-effort `notify-send` "Crash report saved: <path>". [Log pruning](behavior-diagnostics.md#diagnostics) at startup.
- `wm-portal --ensure`: absent portal/compositor → warning, exit 1, no crash log.

## State across restarts

| Component | Durable settings and persistent records | Session or operation state |
|---|---|---|
| wm | Config: output placement/color, layout definitions, window/startup rules, input/keymaps/bindings, motion, idle/backend policy. | Active workspace/layout/key group, window placement/focus, software brightness/night overrides. |
| Panel | Config: clock/week/fonts/dock pins/order/tray order/visibility. Services own network/Bluetooth/audio/backlight; Secret Service remembers secrets. Last enabled VPN UUID in `$XDG_STATE_HOME/stilra/panel-vpn`, cleared when disabled. | Popups, previews, calendar browsing, launch feedback, playback. |
| Notifications | Config: DND, sound/delivery preferences. | Daemon: bounded history, live actions, expiry. |
| Files | Config: view, sort, hidden, both zooms, last successful compression; configured bookmarks; system MIME defaults. | Sidebar collapse, directory/history, selection, scroll, clipboard, undo, menus/dialogs. |
| Image Viewer | Shared config `image-viewer` ([viewer](behavior-surfaces.md#image-viewer)). | Current image, position and any running transition. |
| [Task Manager](behavior-surfaces.md#task-manager) | No private settings. | Resource samples and process selection. Process changes survive closing the window. |
| Wallpaper and Calibrate | Config: image/placement and saved output measurements. | Image caches, unsaved calibration. |
| Screen sharing and global shortcuts | Config: capture policy; private stores: grants, remembered shortcuts, direct capture answers. | Picker, temporary grants, streams, pause/private mode. |
| Greeter, lock, PolicyKit and OSD | Private last successful greeter user/session; services own auth/power policy. | Credentials, prompts, lock, overlays, pending power confirmations. |
| Screenshot | Saved captures are files. | Capture target and options, countdown, editor tool and style, undo and unsaved edits. |
| Bench and profiling tools | Measurement reports are files. | Capture and benchmark run options. |

## Restore data

Persistent grants tie capture source/options to app identity. Restore `("wm", 2, v)`: `grant` ID, optional `label`. Valid skips picker; revoke removes access.

## Idle and power

```
idle {
    dim = 4m                   # duration (ms s m h) or off
    lock = 5m                  # runs the `lock` beside the wm binary, else via PATH; a failure shows a notice
    screen-off = 10m           # output power off
    suspend = off              # calls logind Suspend(false)
    on-battery = 100%          # 10% to 100%: multiplies every timeout on battery
    inhibit-fullscreen = no    # a visible fullscreen window inhibits idle
}
```

- Count idle from real input; stages once/period in order; suspend needs lock watcher. Input clears dim/power-off, resumes idle notifications. No veil in capture.
- `ext_idle_notifier_v1` supports inhibitor-aware and input-only notifications. Visible `zwp_idle_inhibitor_v1` surfaces/configured fullscreen inhibition block built-in idle stages. Respect D-Bus/portal inhibit ownership and disconnect cleanup.
- `zwlr_output_power_manager_v1` session-wide control excludes security-context clients. Publish output power changes and wake on input. Headless `WM_TEST_TIME_SCALE`, `WM_TEST_IDLE`, `WM_TEST_ON_BATTERY` control tests.

## Session lock

- `ext_session_lock_manager_v1` locks immediately, accepts one live owner and one lock surface per output. Hide non-lock content, block its input/shortcuts. Output capture shows lock; window/portal shares black. Never publish in-flight pre-lock pixels. New outputs blank until lock surface maps.
- Only the current owner can unlock. Reject invalid roles, duplicates and destroy while locked. After owner failure, keep the desktop hidden. Only the compositor may start a replacement on a private connection. Require both its unlock request and successful exit after PAM. Retry a crashed replacement once.
- Nix pins the packaged lock. Standalone installs need a trusted binary at `/usr/libexec/stilra/lock` or the absolute build-time `STILRA_LOCK_RECOVERY` path. Every parent and link must be trusted. Missing or untrusted binaries leave the session locked.
- At lock/resize, blur each output’s last fully presented Stilra wallpaper, including placement/color. Never capture desktop. No live wallpaper preview: configured still or solid fallback.
- `lock` displays clock, account/avatar, masked password and Caps Lock. UID account identity, compositor keymap. Enter runs `stilra-lock` PAM and requires authentication and account success. Empty field can request configured fingerprint auth. Missing helper fails closed. Lock and greeter disable process dumps before input and abort if protection fails.
- NixOS installs the PAM service. Standalone and Home Manager installs need `/etc/pam.d/stilra-lock` and `pamtester` verification before locking. `lock --watch [--sleep on|off]` handles logind lock requests and sleep delay. Release the inhibitor after a confirmed frame and reacquire it on resume. Only its own child or a supervised recovery can signal readiness. During recovery the compositor handles retries.

## Greeter

- `wm --greeter /absolute/path/to/stilra-greeter` runs private Wayland connection with no public socket, XWayland, shortcuts, companions, user config or idle actions. Release KMS/logind before greetd handoff. Wait for late DRM output; prefer actual GPU over firmware fallback.
- Restore last available user/session, readable wallpaper or theme fallback. User/session/power controls; password focus initially/after failure, Caps Lock/auth feedback.
- NixOS diagnostics use `stilra-greeter` journal and private `/var/lib/stilra-greeter/cache`.

## Polkit agent

- Optional `stilra-polkit` starts with session; register with system authority, unregister at teardown. One per session; no authority → quiet exit. Queue challenges; exclusive dialog with eligible account, action details, progress, masked/echo fields.
- Require a distribution helper that accepts challenge cookies on stdin. Allow up to three attempts with a fresh helper after failure. Cancel/Escape/authority cancellation/teardown discard credentials, stop helper. No idle polling.
- Enable `programs.stilra.components.polkit` and NixOS `security.polkit.enable`. Polkit and `security.polkit.enablePkexecWrapper` default on when both Task Manager and agent are selected; explicit `false` overrides. With the agent and system Polkit enabled, NixOS supplies the distribution authentication helper wrapper. Home Manager/standalone need host Polkit, logind and distribution helper; Task Manager also needs the host `pkexec` wrapper. Test overrides require fixture marker.
- Independent `stilra-ssh-askpass`: absolute `SSH_ASKPASS` path. Mask secrets, return submitted answer only; cancel fails.

## NetworkManager secret agent

- Register with current NetworkManager owner, repeat on restart. Secret Service owns remembered credentials using `connection-uuid`, `setting-name`, `setting-key`. Password login should unlock keyring through PAM; configure provider for non-NixOS sessions.
- Prompt only if permitted/needed; group missing fields, mask secrets, support VPN challenge hints/editable identity. Wi-Fi centered card; VPN movable floating dialog. Coalesce identical requests; cancel on Escape, NM cancellation or logout.
- Honor remember/not-saved/one-time. Use only encrypted Secret Service sessions (`dh-ietf1024-sha256-aes128-cbc-pkcs7`) for reads and saves. If protected storage is unavailable, allow current use only. Deletion requires no secret exchange. Never rely on another desktop's private wallet.
- Keyring prompter: one `stilra-polkit --keyring` child (stdin pipe, parent lifetime), queued claim of `org.gnome.keyring.SystemPrompter`; takes over when gcr exits. Negotiate Unix descriptors for caller credentials. On session bus loss, drop prompts and exchanges, reclaim the name with backoff and check callers anew. gcr Prompter/Callback password/confirm: native title/message/description, masked password (+ confirmation for new keyring, reject mismatch); Escape/Cancel=no, Enter=yes. FIFO one at a time; StopPrompting or bus departure drops client's prompts.
- Keyring passwords only over gcr `sx-aes-1` (1536-bit IKE DH, HKDF-SHA256, AES-128-CBC); reject public keys 0/1/p-1/out-of-range/oversize, malformed text/bad padding. Only user's gnome-keyring-daemon (owns `org.freedesktop.secrets`) or gcr-ssh-agent, root-owned program files. Zero secrets, never log.
- Update changed identity via authorized NetworkManager profile before reply; remember controls saved vs runtime changes. Report authorization failure, restart activation if old identity snapshot requires it; cancel/deactivate pending VPN on user cancel.
