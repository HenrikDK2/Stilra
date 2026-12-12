# Session environment
- `stilra-session` launches the Wayland session (`DesktopNames=wm`), default KMS; `STILRA_SESSION_BACKEND=headless` and `STILRA_HEADLESS_RENDERER` support private sessions. Reject unknown backends before environment import.
- Import login shell/PATH/XDG/Wayland/XWayland and `STILRA_SESSION=1` into D-Bus/systemd before `stilra-session.target`/`graphical-session.target`. All exits forward shutdown, reap wm, stop targets, clear session vars. Ctrl+Alt+Backspace exits regardless of bindings.
- Children: Wayland env, Ozone hints; portal requires Stilra marker/`wm-portals.conf`. Settings portal publishes theme scheme/accent. Preserve explicit toolkit preferences, never edit other desktop configs.
- Independent `app-wm-<desktop_id>-<random>.scope` tied to session; Unix sessions without systemd. Survive launcher restart, stop session scopes on logout. [Logs](behavior.md#diagnostics).
- Optional portal (`WM_PORTAL`), wallpaper, panel, lock watcher if enabled/available; missing features degrade. RTKit/local priority fallback honors inherited safety limits; log RLIMIT_RTTIME soft/hard.
- Realtime: RLIMIT_RTTIME soft half RTKit max, below hard; retain tighter inherited limits. SIGXCPU before SIGKILL: demote to SCHED_OTHER async-signal-safely, log running phase in main loop; request realtime after quiet 10 s.
- Profile serialization/writes on worker; main loop renders only `State`-bound files, yielding between steps.
- wm lowers own `oom_score_adj` if permitted (CAP_SYS_RESOURCE); children raised to 200 so clients die first.
- wm SIGKILL without shutdown: log cause hint (cgroup `memory.events` `oom_kill` growth = OOM; else possible RLIMIT_RTTIME/external kill), write crash log.
- Abnormal wm exit (nonzero/non-stop signal, no shutdown): detached `stilra report --crash`, `systemd-run --user --collect` unit `stilra-report-<stamp>` if manager available (survives teardown), else own process group; nice 19, idle I/O, never root/awaited. Wait 30 s to collect crash loop, debounce 60 s across sessions (log-dir stamp). Write [issue report](behavior-diagnostics.md#issue-report) `~/stilra-report-<stamp>.zip`, best-effort `notify-send` "Crash report saved: <path>". Startup prunes logs unwritten 7 days.
- `wm-portal --ensure`: portal or compositor absent is a warning and exit status 1, with no crash log.

# State across restarts

| Component | Durable settings and persistent records | Session or operation state |
|---|---|---|
| wm | Config: output placement/color, layout definitions, window/startup rules, input/keymaps/bindings, motion, idle/backend policy. | Active workspace/layout/key group, window placement/focus, software brightness/night overrides. |
| Panel | Config: clock/week/fonts/dock pins/order/tray order/visibility. Services own network/Bluetooth/audio/backlight; Secret Service remembers secrets. Last enabled VPN UUID in `$XDG_STATE_HOME/stilra/panel-vpn`, cleared when disabled. | Popups, previews, calendar browsing, launch feedback, playback. |
| Notifications | Config: DND, sound/delivery preferences. | Daemon: bounded history, live actions, expiry. |
| Files | Config: view, sort, hidden, both zooms, last successful compression; configured bookmarks; system MIME defaults. | Sidebar collapse, directory/history, selection, scroll, clipboard, undo, menus/dialogs. |
| Image Viewer | Shared config `image-viewer` ([viewer](behavior-surfaces.md#image-viewer)). | Current image, position and any running transition. |
| Wallpaper and Calibrate | Config: image/placement and saved output measurements. | Image caches, unsaved calibration. |
| Screen sharing and global shortcuts | Config: capture policy; private stores: grants, remembered shortcuts, direct capture answers. | Picker, temporary grants, streams, pause/private mode. |
| Greeter, lock, PolicyKit and OSD | Private last successful greeter user/session; services own auth/power policy. | Credentials, prompts, lock, overlays, pending power confirmations. |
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
- Keyring prompter: one `stilra-polkit --keyring` child (stdin pipe, parent lifetime), queued claim of `org.gnome.keyring.SystemPrompter`; replaces gcr on exit, else GTK fallback. gcr Prompter/Callback password/confirm: native title/message/description, masked password (+ confirmation for new keyring, reject mismatch); Escape/Cancel=no, Enter=yes. FIFO one at a time; StopPrompting or bus departure drops client's prompts.
- Keyring passwords only over gcr `sx-aes-1` (1536-bit IKE DH, HKDF-SHA256, AES-128-CBC); reject public keys 0/1/p-1/out-of-range/oversize, malformed text/bad padding. Only user's gnome-keyring-daemon (owns `org.freedesktop.secrets`) or gcr-ssh-agent, root-owned program files. Zero secrets, never log.
- Apply changed identity via authorized NetworkManager profile update before replying; remember controls durable vs runtime changes. Report authorization failure, restart activation when previous identity snapshot requires it, and cancel/deactivate pending VPN on user cancellation.
