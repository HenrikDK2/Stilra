# Desktop apps

Notifications, indicators, viewer, Task Manager.

## Notifications

PNG icons and raw images retain transparency. Cards offer actions or replies. Do Not Disturb hides new cards and mutes sounds while preserving history. Transient popups refresh panel history only when replacing or evicting retained items.

[Configure](configuration.md#defaults) placement, sounds and timeouts under `notifications`. Sound players exit afterwards. Cards stay clickable while entering, sliding and fading within 0.3 s. Reduced motion is instant. Timers adapt when the stack settles.

Drag to select reply text. **Tab** moves between editor and actions without hiding drafts. **Enter** sends from the editor or activates the focused button.

## On-screen controls

Volume, microphone and brightness keys show indicators. **Super+M** toggles
microphone mute. **Mod+Escape** opens the power menu, which confirms logout,
restart and power off.

Brightness keeps the newest target and rereads hardware after a failed write.

Microphone requests expire independently. Late replies preserve newer volume and brightness indicators.

## Image Viewer

Browse PNG, JPEG and WebP images with arrow keys. [Files](files.md#opening-files)
and the window share a viewer; fit never enlarges. **Esc** or a click outside Files closes. Zoom with **+**, **-**, Ctrl+wheel or pinch; **0** fits, **1** shows 100%, one
image pixel per screen pixel; double-click toggles, drag pans.

The window resizes and adds **Open**; `image-viewer` settings set transitions. Choosing resumes an idle viewer. Starting without a path and choosing **Open** both use Files. The Nix package supplies Zenity when Files is unavailable.

## Task Manager

Open with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse groups or processes, search with **Ctrl+F**, and select a resource card
for performance graphs. [Window tint](display.md#appearance) defaults on. Partly visible rows stay selectable.
Readings follow the pointer as samples arrive. Sleeping GPUs refresh their names on wake.
Scrolling preserves the sample you selected with the keyboard.
After resizing, Task Manager releases oversized paint buffers once the smaller window size settles.

In **Details**, hover or focus a property to reveal **Copy**; **Enter** copies it. Command lines are excluded as possible secrets.

Right-click an application group to expand it and select all its processes.
After clearing the selection, **Main process** targets only the parent.

Suspending, resuming, ending or reprioritizing another user's process
requires [administrator authentication](session.md#polkit-agent). Restricted priority
changes can also prompt. Kernel threads and essential session processes stay locked.
Task Manager rechecks the selected process before reporting a priority change and
asks you to refresh if it cannot confirm.
Closing it keeps process changes.
