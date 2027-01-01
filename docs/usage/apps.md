# Desktop apps

Notifications, volume and power controls, the image viewer and Task Manager.

If an updater renames the old AppImage without keeping its original name, the dock pin stays old: unpin, pin again.

## Notifications

- Cards offer actions or a reply. **Tab** moves between the reply and the actions without losing the draft; **Enter** sends or presses the focused button. Drag to select reply text. Tab to **More** to expand the current stack. Hovering over a card pauses expiry. Gaps between cards don’t.
- Do Not Disturb hides new cards and mutes sounds but keeps history.
- [Configure](configuration.md#defaults) placement, sounds and timeouts under `notifications`. Cards stay clickable while they animate (within 0.3 s); reduced motion shows them instantly.

## On-screen controls

Volume, microphone and brightness keys show indicators. Brightness steps follow external changes once pending writes finish. **Super+M** mutes the microphone. **Mod+Escape** opens the power menu, which confirms logout, restart and power off.

## Image Viewer

Browse PNG, JPEG and WebP images with the arrow keys. [Files](files.md#opening-files) and the window share one viewer, and fit never enlarges.

- Zoom with **+**, **-**, Ctrl+wheel or pinch. **0** fits, **1** shows one image pixel per screen pixel, double-click toggles, drag pans.
- **Esc**, or a click outside in Files, closes.
- The window resizes and adds **Open**; `image-viewer` settings set transitions. Without Files, the Nix package uses Zenity to open. If the chooser fails, **Open** lets you retry.

## Task Manager

Open with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse groups or processes, search with **Ctrl+F**, and select a resource card for graphs. [Window tint](display.md#appearance) is on by default.

- **Applications** groups desktop launchers, AppImages and wrapped or systemd-scoped apps without exposing command lines.
- In **Details**, hover or focus a property to reveal **Copy**; **Enter** copies it. Command lines are excluded as possible secrets.
- Right-click an application group to expand it and select all its processes. After clearing the selection, **Main process** targets only the parent.
- Suspending, resuming, ending or reprioritizing another user's process needs [administrator authentication](session.md#polkit-agent); restricted priority changes can also prompt. Kernel threads and essential session processes stay locked.
- It rechecks the process before reporting a priority change, and asks you to refresh if it cannot confirm.
- **Retry** samples again with your filters and pause setting intact. Name sorting and search recognize accented case pairs.
- Closing Task Manager keeps your process changes.
