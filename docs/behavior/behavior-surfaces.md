# Notifications

`stilra-notify [--config FILE]` owns `org.freedesktop.Notifications`; panel subscribes to its history.

- Name claim: request the name replacing an owner that allows replacement (a D-Bus-activated foreign daemon); behind one that does not, wait in the bus queue and serve when it exits. Never allow replacement itself. A foreign owner is logged at Info.
- A second `stilra-notify` finds the owner answers the history `Snapshot` call, logs Info `stilra-notify already running` naming the owner and exits 0, with no crash report. Losing the name later logs Info and exits 0. wm does not restart a companion that exited 0.

```conf
notifications {
    backend = native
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

- Reload valid config in place; fit stack to output. Match case-sensitive desktop-entry identity or app name. Exclusion removes delivery/history; mute removes sound only. Notifications DND setting wins over legacy Panel setting.
- Show app, title, body, artwork, actions and progress. Card body click invokes `default` (never a button; empty, key-echo, "default"/"activate" labels are not buttons in toasts or history); labeled actions are quiet buttons in a row shown only when any exist; a corner × dismisses. Support keyboard navigation, inline reply and Mark read. History retains eligible expired entries but disables expired actions; transient entries stay out, resident entries survive actions, popups expire by urgency (`timeout-low|normal|critical`; `-1` from the client uses these). Positive client timeouts are clamped to 1.5–60 s unless `client-timeout = honor-exact`. Client timeout 0 is sticky only for critical, resident or progress notifications (`sticky = critical`; `always` honors all, `never` none). Pause expiry while the pointer is over a card, a control is Tab-focused or a reply is being typed (keyboard focus left by a click does not count); resume with the remaining time. Newest card sits nearest the anchor edge; beyond `visible-count` a "+N more" card stands for the rest (click reveals the next three) and cards promote as others expire. Cards slide in from the anchored edge with a fade (220 ms), slide out (180 ms) and reflow (200 ms); reduced motion is instant. Frames follow frame callbacks; settled, the daemon wakes only to redraw the thin remaining-time bar (`progress-bar = yes`; one step per presented frame, only the bar repainted and damaged; none while paused or hovered).
- Bell badge counts unhandled entries, not all history. Actions, reply and dismissal handle entries; expiry does not. Clear all removes history.
- DND hides cards and silences all arrivals, including critical, while keeping eligible history. Lock/sharing suppress popups and sound. Disabling DND shows future arrivals.
- Use local images/sounds and theme names; allow safe text markup only. Respect audio volume/mute; redraws, replacements and history actions do not replay sound.
- `backend = native` or managed `mako` (path/PATH). Managed mode runs on private bus; Stilra owns public delivery, DND, sound and history. Disable mako public activation. `notifications = off` uses unmanaged daemon, without Stilra history/DND integration.

# OSD
- `osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down` controls default devices; levels step 5%, volume-up unmutes. `osd layout <name>` shows layout. `osd caps [on|off]` reads or shows state. Indicators update in place and dismiss after 1.5 s.
- Super+M/XF86AudioMicMute toggles default source; show confirmed state in a noninteractive centered card: 64 px crossed (danger color, "Microphone muted") or plain (accent color, "Microphone on") glyph over its label on popover glass, fading out. Rebind Super+M with `none` and `spawn osd mic-mute`.
- Microphone cue: after a confirmed user toggle (`osd mic-mute`, or the panel indicator or dashboard microphone mute) play a short sound unless `panel { mic-mute-sound = no }`. Sound theme `freedesktop` (`$XDG_DATA_HOME`, then `$XDG_DATA_DIRS`, `sounds/freedesktop/stereo/NAME.{oga,ogg,wav}`): mute `microphone-sensitivity-muted`, else `device-removed`; unmute `microphone-sensitivity-high`, else `device-added`. Without a theme file, generate a 0.16 s tone WAV (880 to 440 Hz mute, 440 to 880 Hz unmute) in `$XDG_RUNTIME_DIR` and delete it after playing. Player is the first installed of `pw-play`, `paplay`, run argv-only and detached; none installed means silence. No startup or hotplug cue.
- `osd power`: Lock, Log out, Suspend, Restart, Power off. Confirm logout/restart/power off; Escape backs out. Delegate power/authentication to system services.

# Image Viewer
- Open supported images in Files-embedded viewer when associated and no explicit MIME default; standalone accepts path or single-file picker. Escape restores Files selection and scroll.
- Browse supported neighbors in directory/view order: Next wraps, Previous stops at first, single image disables navigation.
- Decoding follows [image decoding](behavior-rendering.md#image-decoding): damaged but recoverable PNG, JPEG and WebP files open with what decodes.
- Replace only after decode; no blank/resized stage. `image-viewer { transition = none|fade|slide }` (default slide, 220 ms) applies to both viewers and reloads for next image. Reverse when navigating back; discard obsolete decodes and coalesce rapid navigation. Reduced motion swaps immediately.
