# Desktop applications

## Notifications

`stilra-notify [--config FILE]` owns `org.freedesktop.Notifications`; panel subscribes to its history.

- Request D-Bus name, replacing foreign activated daemon if allowed; otherwise queue, serve on exit. Never allow own replacement. Log foreign owner at Info.
- Second `stilra-notify`: owner answers history `Snapshot` → Info `stilra-notify already running` with owner, exit 0 without crash report. Later name loss: Info, exit 0. wm never restarts companions exiting 0.

```conf
notifications {
    do-not-disturb = no
    sound = yes
    position = top-right
    margin = 12
    width = 320
    visible-count = 3
    timeout-low = 3000
    timeout-normal = 6000    # timeout-ms is an alias
    timeout-critical = 0     # 0 = until dismissed
    client-timeout = clamp   # or honor-exact
    sticky = critical        # or always, never
    progress-bar = yes
    mute = "org.example.Chat"
    exclude = "org.example.Telemetry"
}
```

- Reload valid config in place; fit stack to output. Match case-sensitive desktop-entry ID/app name. Exclude delivery/history; mute sound only. Notifications DND beats legacy Panel setting.
- Card: app/title/body/art/actions/progress. Body click invokes `default`, never a button. Empty, key-echo, "default"/"activate" labels aren't buttons in toast/history. Labeled actions in quiet button row only when present; corner × dismisses. Keyboard navigation, inline reply, Mark read.
- Toast and history omit actions with keys longer than 128 bytes and send accepted keys unchanged.
- History retains eligible expired entries, disables expired actions; exclude transient, keep resident after actions. Timeout by urgency (`timeout-low|normal|critical`, client `-1` uses defaults). Positive client timeout clamps 1.5–60 s unless `client-timeout = honor-exact`. Timeout 0 sticks only for critical/resident/progress (`sticky = critical`; `always` all, `never` none).
- Pause expiry on card hover, Tab focus or typing reply (not click focus); resume remaining time. Newest nearest anchor. Beyond `visible-count`, "+N more" reveals next three on click; promote as others expire.
- Inline replies accept input only in a visible editor. Hiding its card cancels the draft. Reopen Reply on the intended card to start again.
- Slide/fade in from anchor (220 ms), slide out (180 ms), reflow (200 ms); reduced motion instant. Frame callbacks pace updates. Settled: wake only for thin remaining-time bar (`progress-bar = yes`), one step per presented frame, damage/repaint bar only; none paused/hovered.
- Bell badge counts unhandled, not history. Action/reply/dismissal handles, not expiry. Clear all removes history.
- DND hides cards/silences all arrivals incl. critical; retain eligible history. Lock/sharing suppress popups/sound. DND off shows future arrivals.
- Local images/sounds and theme names; safe text markup only. Respect volume/mute; no sound replay on redraw/replacement/history action.
- Native renderer only (ignore `backend` key). `notifications = off`: unmanaged daemon, no Stilra history/DND.

## OSD

- `osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down`: default devices, 5% steps, volume-up unmutes. `osd layout <name>` shows layout; `osd caps [on|off]` reads/shows state. Update indicators in place, dismiss after 1.5 s.
- Super+M/XF86AudioMicMute toggles default source. Confirmed state: noninteractive centered popover-glass card, 64 px glyph above label, fade out. Crossed danger glyph/"Microphone muted" or plain accent/"Microphone on". Rebind Super+M with `none` and `spawn osd mic-mute`.
- Mic cue after confirmed user toggle (`osd mic-mute`, panel indicator, dashboard mute), unless `panel { mic-mute-sound = no }`. Search `freedesktop` sound theme (`$XDG_DATA_HOME` then `$XDG_DATA_DIRS`, `sounds/freedesktop/stereo/NAME.{oga,ogg,wav}`): mute `microphone-sensitivity-muted` then `device-removed`; unmute `microphone-sensitivity-high` then `device-added`. Else generate 0.16 s WAV in `$XDG_RUNTIME_DIR` (mute 880→440 Hz, unmute 440→880 Hz), delete after playback. First installed `pw-play`/`paplay`, detached argv-only; else silence. No startup/hotplug cue.
- `osd power`: Lock, Log out, Suspend, Restart, Power off. Confirm logout/restart/power off; Escape backs out. Delegate power/authentication to system services.

## Image Viewer

- Supported associated images without explicit MIME default open in Files viewer (see [launch order](behavior-files.md#application-launching-and-menus)). Standalone path or single-file picker; Escape/outside click dismisses embedded viewer and restores Files selection/scroll. Drags never dismiss.
- Supported neighbors in directory/view order: Next wraps, Previous stops at first; single image disables navigation.
- Use shared [image decoding](behavior-rendering.md#image-decoding); recoverably damaged PNG/JPEG/WebP open with what decodes. Both viewers accept regular files up to 256 MiB encoded, including symlinks. Oversize and special files fail without blocking the next decode.
- Swap only after decode, no blank/resized stage. `image-viewer { transition = none|fade|slide }` (slide default, 220 ms) applies to both, reload for next image. Reverse on back, discard stale decodes, coalesce rapid navigation; reduced motion instant.

## Task Manager

Open with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. In Applications, Enter expands/collapses a process group. Group totals sum resident memory, so shared pages may count more than once.

- Task Manager opens on Applications. In `task-manager`, `initial-view = applications|all|background|system` (`all`: All processes). Changes apply next launch; switching filters leaves preference intact. Nix: `programs.stilra.settings.task-manager.initial-view = "all";`.
- Five resource cards stay above Processes and Performance. Select card to open graphs; Processes restores filters/selection/scroll. Ctrl+Tab switches table/last graph. Choose 1, 5 or 15 minutes; Pause freezes both views. Hover or Left/Right inspects same sample across graphs; Escape clears inspection, then returns to Processes.
- Both views show temporary scrollbar while scrolling. Scroll or Page Up/Down reveals each logical CPU, disk, interface or available GPU engine. Multi-GPU: activate GPU model to cycle devices. Missing readings leave gaps.
- CPU % of total machine capacity; memory resident bytes; disk rates combine reads/writes; network traffic system-wide (per-process unavailable).
- Ctrl-click toggles individual processes. Shift-click selects a range. Suspend, resume, end and priority changes apply only to your own processes. If Linux denies a priority change, the packaged Task Manager requests [administrator authorization](behavior-session.md#polkit-agent) once for the denied processes. A dedicated helper rechecks ownership, protections and process identity. Cancelling leaves local successes intact. Home Manager needs host Polkit and may show the generic pkexec prompt.
- Drag header dividers to resize columns. Focused header: Left/Right moves, Enter sorts, Ctrl+Left/Right resizes. Double-click divider or Ctrl+0 resets widths.
- Click search field or Ctrl+F from either view. Escape clears query, then returns to table. Navigate with arrows, Home/End or Page Up/Down; Shift extends range, Ctrl moves without changing selection, Ctrl+Space toggles focused row. Enter opens details, including the process command line; Shift+F10 opens process menu.
