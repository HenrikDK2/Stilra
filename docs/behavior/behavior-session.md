# Session environment
- `stilra-session` launches the Wayland session (`DesktopNames=wm`), default KMS; `STILRA_SESSION_BACKEND=headless` and `STILRA_HEADLESS_RENDERER` support private sessions. Reject unknown backends before environment import.
- Import login shell, PATH, XDG paths, Wayland and XWayland variables plus `STILRA_SESSION=1` into D-Bus/systemd before starting `stilra-session.target`/`graphical-session.target`. Forward shutdown, reap compositor, stop targets and clear session variables on all exits. Ctrl+Alt+Backspace exits even with custom bindings.
- Children use Wayland environment and Ozone hints; portal activation requires Stilra marker and `wm-portals.conf`. Settings portal publishes shared theme color-scheme/accent. Preserve explicit toolkit preferences; no edits to other desktops' configs.
- Launch apps in independent scopes (`app-wm-<desktop_id>-<random>.scope`) tied to session; without systemd use independent Unix sessions. Preserve apps across launcher restart, stop session scopes on logout. Use [diagnostics](behavior.md#diagnostics) for logs.
- Start optional portal (`WM_PORTAL`), wallpaper, panel and lock watcher if enabled/available. Missing optional features fail gracefully. Request scheduling priority through RTKit/local fallback with inherited safety limits. Log RLIMIT_RTTIME soft/hard with the grant.
- Realtime main thread: RLIMIT_RTTIME soft is below hard (half of RTKit's maximum; tighter inherited limits kept), so the kernel sends SIGXCPU before SIGKILL. SIGXCPU demotes the thread to SCHED_OTHER (async-signal-safe) and the main loop logs the demotion with the phase that was running. After a quiet 10 s cooldown it requests realtime again.
- Profile dumps serialize and write files on a worker thread; the main loop only renders `State`-bound files, yielding between steps.
- wm tries to lower its own `oom_score_adj` (needs CAP_SYS_RESOURCE); spawned children are raised to 200 so clients die before the compositor.
- `stilra-session`: SIGKILL of wm without a shutdown request logs a cause hint (cgroup `memory.events` `oom_kill` growth => OOM, else possible RLIMIT_RTTIME or external kill) and writes a crash log.
- `stilra-session`: an abnormal wm exit (non-zero or non-stop signal, no shutdown requested) spawns `stilra-crash-report --auto` detached (via `systemd-run --user --collect` unit `stilra-crash-report-<stamp>` when a user manager is reachable, so session teardown cannot kill it; else own process group; nice 19, idle I/O, never root, never awaited). It waits 30 s so a crash loop lands in one window, debounces 60 s across sessions (lock + stamp in the log dir), writes `~/stilra-crash-<stamp>.zip` (≤64 MiB; `.tar.gz` only without zip and python3), keeps the newest 5, logs `crash bundle saved: <path>` to `stilra-session.log` and sends a best-effort `notify-send` "Crash report saved: <path>". `scripts/dev/stilra-crash-report` run by hand makes the same zip.
- `wm-portal --ensure`: portal or compositor absent is a warning and exit status 1, with no crash log.

# State across restarts

| Component | Durable settings and persistent records | Session or operation state |
|---|---|---|
| wm | Shared config holds output placement and color, workspace layout definitions, window and startup rules, input profiles, keymaps, bindings, animation, idle and backend policy. | Active workspace, selected layout, keyboard group, window placement and focus, and software brightness and night light overrides. |
| Panel | Shared config holds clock, calendar week format, fonts, dock pins and order, and tray order and visibility. NetworkManager, BlueZ, the audio server and the system backlight own their settings. Remembered network secrets use Secret Service. The last VPN the user switched on is remembered by profile UUID in `$XDG_STATE_HOME/stilra/panel-vpn`; switching it off clears it. | Popups, previews, calendar browsing, launch feedback and current media playback. |
| Notifications | Shared config holds Do Not Disturb, sound and delivery preferences. | The session daemon owns a bounded history, live actions and toast expiry. |
| Files | Shared config holds Details or Grid, sorting, hidden files, both zoom levels, and the last successful compression format. Bookmarks use the configured bookmark store. Default apps use system MIME associations. | Sidebar collapse, directory, navigation history, selection, scroll, clipboard, undo, and open menus and dialogs. |
| Image Viewer | Shared config `image-viewer` ([viewer](behavior-surfaces.md#image-viewer)). | Current image, position and any running transition. |
| Wallpaper and Calibrate | Wallpaper reads image and placement from shared config. Calibrate saves output measurements there. | Image caches and unsaved calibration adjustments. |
| Screen sharing and global shortcuts | Shared config holds capture policy. Portal grants, remembered shortcut assignments and direct capture answers use private stores. | Picker choices, temporary grants, streams, sharing pause and private mode. |
| Greeter, lock, PolicyKit and OSD | Last successful greeter user and session are remembered in a private store. System services own authorization and power policy. | Credentials, auth prompts, lock state, overlays and pending power confirmations. |
| Screenshot | Saved captures are files. | Capture target and options, countdown, editor tool and style, undo and unsaved edits. |
| Bench and profiling tools | Measurement reports are files. | Capture and benchmark run options. |

# Restore data
Persistent capture grants bind source/options to app identity. Restore data `("wm", 2, v)` carries `grant` ID and optional `label`. Valid grant skips picker; revocation removes access.

# Idle and power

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

- Count idle from real input. Stages run once per period in order; suspend requires lock watcher. Input clears dim/power-off and resumes idle notifications. Capture excludes dim veil.
- `ext_idle_notifier_v1` supports inhibitor-aware and input-only notifications. Visible `zwp_idle_inhibitor_v1` surfaces and configured fullscreen inhibition suppress built-in idle stages. Respect D-Bus/portal inhibit ownership and disconnect cleanup.
- `zwlr_output_power_manager_v1` session-wide control is unavailable to security-context clients. Publish output power changes and wake on input. Headless `WM_TEST_TIME_SCALE`, `WM_TEST_IDLE`, `WM_TEST_ON_BATTERY` control tests.

# Session lock
- `ext_session_lock_manager_v1` locks immediately, accepts one live owner and one lock surface per output. Hide all non-lock content and block its input/shortcuts. Output capture shows lock; window/portal shares black out; in-flight pre-lock pixels cannot publish. Newly added outputs stay blank until lock surface maps.
- Fail closed on lock-client crash/protocol failure; allow replacement. Only current owner unlocks. Reject invalid roles/duplicates/destroy while locked.
- `lock` displays wallpaper, clock, account/avatar, masked password and Caps Lock. Use UID account identity and compositor keymap. Enter runs `stilra-lock` PAM; both authentication and account checks must pass. Empty field can request configured fingerprint auth. Missing helper fails closed.
- NixOS installs PAM service; standalone/Home Manager require `/etc/pam.d/stilra-lock`. `lock --watch [--sleep on|off]` handles logind Lock and sleep delay, releasing inhibitor after confirmed drawn frame, then reacquiring on resume.

# Greeter
- `wm --greeter /absolute/path/to/stilra-greeter` runs private Wayland connection with no public socket, XWayland, shortcuts, companions, user config or idle actions. Release KMS/logind before greetd handoff. Wait for late DRM output; prefer actual GPU over firmware fallback.
- Restore last available user/session, readable wallpaper or theme fallback. Offer user/session/power controls; focus password initially and after failures, show Caps Lock and authentication feedback.
- NixOS diagnostics use `stilra-greeter` journal and private `/var/lib/stilra-greeter/cache`.

# Polkit agent
- Start optional `stilra-polkit` with session, register with system authority and unregister at teardown. One agent per session; missing authority exits quietly. Queue challenges and show exclusive dialog with eligible account, action details, progress and masked/echo fields.
- Distribution helper alone verifies credentials; at most three attempts, fresh helper on failure. Cancel, Escape, authority cancellation and teardown discard credentials and stop helper. No idle polling.
- Enable `programs.stilra.components.polkit` and NixOS `security.polkit.enable`; standalone needs polkit/logind and distribution helper. Test overrides require fixture marker.
- `stilra-ssh-askpass` is independent; set `SSH_ASKPASS` to its absolute path. Mask secrets, return submitted answer only, cancel unsuccessfully.

# NetworkManager secret agent
- Register with current NetworkManager owner and re-register on restart. Secret Service owns remembered credentials using `connection-uuid`, `setting-name`, `setting-key`. Password login should unlock keyring through PAM; configure provider for non-NixOS sessions.
- Prompt only when permitted and needed; show missing fields together, mask secrets, support VPN challenge hints and editable identity. Wi-Fi uses centered card; VPN movable floating dialog. Coalesce identical requests; cancel on Escape, NM cancellation or logout.
- Honor remember/not-saved/one-time flags. Save/delete through Secret Service; if locked/unavailable, allow current-use credentials without persistence. Never rely on another desktop's private wallet.
- Keyring prompter: the network agent process starts one `stilra-polkit --keyring` child (stdin pipe, ends with its parent) that claims `org.gnome.keyring.SystemPrompter` on the session bus, queued so a running gcr prompter is replaced when it exits; without it gcr's GTK dialog serves the name. It serves gcr's `Prompter`/`Callback` protocol for `password` and `confirm` prompts: Stilra card with the keyring title, message and description, masked password (new keyring: password plus confirmation, mismatch rejected), Escape/Cancel answers `no`, Enter `yes`. One prompt at a time, FIFO; client `StopPrompting` or leaving the bus drops its prompts.
- Keyring exchange: passwords travel only inside gcr's `sx-aes-1` (1536-bit IKE-group DH, HKDF-SHA256, AES-128-CBC); public keys 0, 1, p-1, out of range or oversized, malformed text and bad padding are refused. Only the user's own `gnome-keyring-daemon` (owning `org.freedesktop.secrets`) or `gcr-ssh-agent` may call, each a root-owned program file. Secrets are zeroed after use and never logged.
- Apply changed identity via authorized NetworkManager profile update before replying; remember controls durable vs runtime changes. Report authorization failure, restart activation when previous identity snapshot requires it, and cancel/deactivate pending VPN on user cancellation.
