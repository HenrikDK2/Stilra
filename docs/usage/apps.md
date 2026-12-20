# Desktop apps

## Notifications

Notification cards offer available actions or replies. The panel retains eligible
history. Do Not Disturb hides new cards and silences sounds while retaining history.
Transient popups refresh panel history only when they replace or evict a retained item.
The `notifications` block in [configuration](configuration.md#defaults) controls
placement, sounds and timeouts.

Cards glide in, neighbours slide to close gaps and leaving cards fade, all
under 0.3 s and clickable throughout. Reduced motion is instant. Countdown bars adjust to newly arriving cards as soon as the stack settles.

In an inline reply, drag to select text. **Tab** moves between the editor
and actions while keeping your draft visible. **Enter** activates the focused
button or sends the reply when the editor has focus.

## On-screen controls

Volume, microphone and brightness keys show indicators. **Super+M** toggles
microphone mute. **Mod+Escape** opens the power menu, which confirms logout,
restart and power off.

Rapid brightness adjustments keep the newest pending level. After a failed write the next key reads the device again.

Each microphone request expires independently if the server is silent. Late replies leave newer volume and brightness indicators intact.

## Image Viewer

Browse PNG, JPEG and WebP images with arrow keys. [Files](files.md#opening-files)
and the window share a viewer; fit never enlarges. **Esc** or a click outside Files closes. Zoom with **+**, **-**, Ctrl+wheel or pinch; **0** fits, **1** shows 100%, one
image pixel per screen pixel; double-click toggles, drag pans.

The window resizes and adds **Open**; `image-viewer` settings set transitions. Choosing resumes an idle viewer.

## Task Manager

Open with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse groups or processes, search with **Ctrl+F**, and select a resource card
for performance graphs. [Window tint](display.md#appearance) defaults on. Partly visible rows stay selectable.
Readings follow the pointer as samples arrive. Sleeping GPUs refresh their names on wake.
Scrolling preserves the sample you selected with the keyboard.

In **Details**, hover or focus a property to reveal **Copy**; **Enter** copies it. Command lines are excluded as possible secrets.

Right-click an application group to expand it and select all its processes.
After clearing the selection, **Main process** targets only the parent.

Suspending, resuming, ending or reprioritizing another user's process
requires [administrator authentication](session.md#polkit-agent). Restricted priority
changes can also prompt. Kernel threads and essential session processes stay locked.
Task Manager rechecks the selected process before reporting a priority change and
asks you to refresh if it cannot confirm.
Closing it keeps process changes.
