# Notifications

`stilra-notify [--config FILE]` owns `org.freedesktop.Notifications`; panel subscribes to its history.

- Request D-Bus name, replacing owner if allowed (foreign activated daemon); otherwise queue and serve on exit. Never allow own replacement. Log foreign owner at Info.
- Second `stilra-notify`: if owner answers history `Snapshot`, log Info `stilra-notify already running` with owner, exit 0 without crash report. Later name loss: Info, exit 0. wm never restarts companions exiting 0.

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

- Reload valid config in place; fit stack to output. Case-sensitive desktop-entry ID/app name match. Exclude delivery/history; mute sound only. Notifications DND beats legacy Panel setting.
- Card: app/title/body/art/actions/progress. Body click invokes `default`, never a button. Empty, key-echo, "default"/"activate" labels aren't buttons in toast/history. Labeled actions in quiet button row only when present; corner × dismisses. Keyboard navigation, inline reply, Mark read.
- History keeps eligible expired entries, disables expired actions; exclude transient, keep resident after actions. Popup timeout by urgency (`timeout-low|normal|critical`, client `-1` uses defaults). Positive client timeout clamps 1.5–60 s unless `client-timeout = honor-exact`. Timeout 0 sticks only for critical/resident/progress (`sticky = critical`; `always` all, `never` none).
- Pause expiry on card hover, Tab focus or typing reply (not click focus); resume remaining time. Newest nearest anchor. Beyond `visible-count`, "+N more" reveals next three on click; promote as others expire.
- Slide/fade in from anchor (220 ms), slide out (180 ms), reflow (200 ms); reduced motion instant. Frame callbacks pace updates. Settled: wake only for thin remaining-time bar (`progress-bar = yes`), one step per presented frame, damage/repaint bar only; none paused/hovered.
- Bell badge counts unhandled, not history. Action/reply/dismissal handles, not expiry. Clear all removes history.
- DND hides cards/silences all arrivals incl. critical, keeps eligible history. Lock/sharing suppress popups/sound. DND off shows future arrivals.
- Local images/sounds and theme names; safe text markup only. Respect volume/mute; no sound replay on redraw/replacement/history action.
- Native renderer only (ignore `backend` key). `notifications = off`: unmanaged daemon, no Stilra history/DND.

# OSD
- `osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down`: default devices, 5% steps, volume-up unmutes. `osd layout <name>` shows layout; `osd caps [on|off]` reads/shows state. Update indicators in place, dismiss after 1.5 s.
- Super+M/XF86AudioMicMute toggles default source. Confirmed state: noninteractive centered popover-glass card, 64 px glyph above label, fade out. Crossed danger glyph/"Microphone muted" or plain accent/"Microphone on". Rebind Super+M with `none` and `spawn osd mic-mute`.
- Mic cue after confirmed user toggle (`osd mic-mute`, panel indicator, dashboard mute), unless `panel { mic-mute-sound = no }`. Search `freedesktop` sound theme (`$XDG_DATA_HOME` then `$XDG_DATA_DIRS`, `sounds/freedesktop/stereo/NAME.{oga,ogg,wav}`): mute `microphone-sensitivity-muted` then `device-removed`; unmute `microphone-sensitivity-high` then `device-added`. Else generate 0.16 s WAV in `$XDG_RUNTIME_DIR` (mute 880→440 Hz, unmute 440→880 Hz), delete after playback. First installed `pw-play`/`paplay`, detached argv-only; else silence. No startup/hotplug cue.
- `osd power`: Lock, Log out, Suspend, Restart, Power off. Confirm logout/restart/power off; Escape backs out. Delegate power/authentication to system services.

# Image Viewer
- Supported associated images without explicit MIME default open in Files viewer. Standalone path or single-file picker; Escape or a click outside the card dismisses the embedded viewer and restores Files selection/scroll. Drags never dismiss it.
- Supported neighbors in directory/view order: Next wraps, Previous stops at first; single image disables navigation.
- Decoding follows [image decoding](behavior-rendering.md#image-decoding): damaged but recoverable PNG, JPEG and WebP files open with what decodes.
- Swap only after decode, no blank/resized stage. `image-viewer { transition = none|fade|slide }` (slide default, 220 ms) applies to both, reload for next image. Reverse on back, discard stale decodes, coalesce rapid navigation. Reduced motion instant.

# Task Manager
- Task Manager opens on Applications. Set `initial-view` in the `task-manager` block to `applications`, `all` (All processes), `background` or `system`. Changes apply on the next launch. Switching filters leaves this preference intact.
- The five resource cards stay in place above Processes and Performance. Select a card to open its graphs. Choose Processes to return with filters, selection and scroll position intact. Ctrl+Tab switches between the table and the last graph. Choose 1, 5 or 15 minutes. Pause freezes both views. Hover over a graph or use Left/Right to inspect the same sample across graphs. Escape clears inspection, then returns to Processes.
- Both views show a temporary scrollbar while scrolling. Scroll or use Page Up/Down to see each logical CPU, disk, interface or available GPU engine. On multi-GPU systems, activate the GPU model to cycle through devices. Missing readings leave gaps.
- CPU percentages use total machine capacity. Memory shows resident bytes. Disk rates combine reads and writes. Network traffic is system-wide. Per-process network usage is unavailable.
- Ctrl-click toggles individual processes. Shift-click selects a range. Suspend, resume, end and priority changes apply only to your own processes. If Linux denies a priority change, the packaged Task Manager requests [administrator authorization](behavior-session.md#polkit-agent) once for the denied processes. A dedicated helper rechecks ownership, protections and process identity. Cancelling leaves local successes intact. Home Manager needs host Polkit and may show the generic pkexec prompt.
- Drag header dividers to resize columns. With a header focused, use Left/Right to move, Enter to sort and Ctrl+Left/Right to resize. Double-click a divider or press Ctrl+0 to reset widths.
- Click the search field or press Ctrl+F from either view to search processes. Escape clears the query, then returns to the table. Use arrows, Home/End or Page Up/Down to navigate. Shift extends a range, Ctrl moves without changing selection and Ctrl+Space toggles the focused row. Enter opens details and Shift+F10 opens the process menu.
