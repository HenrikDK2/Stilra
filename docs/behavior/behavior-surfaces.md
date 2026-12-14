# Desktop apps

## Notifications

Notifications appear as cards with available actions or replies. The panel keeps eligible notification history. Do Not Disturb hides new cards and silences sounds while retaining history.

Use the `notifications` block in the [shared config](behavior-config.md) to change placement, sounds and timeouts.

## OSD

Volume, microphone and brightness keys show a brief on-screen indicator. **Super+M** toggles the microphone. **Mod+Escape** opens the power menu, which asks for confirmation before logout, restart or power off.

## Image Viewer

Files includes an image viewer; a standalone viewer is also available. Open a supported image and move between neighboring images. The `image-viewer` block controls transitions.

PNG, JPEG and WebP are supported. See [Files](behavior-files.md) for browsing and app associations.

## Task Manager

Open Task Manager with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse application groups or all processes, search with **Ctrl+F**, and select a resource card for performance graphs.

You can suspend, resume, end or change the priority of your own processes. Restricted priority changes may request [administrator authentication](behavior-session.md#polkit-agent). Closing Task Manager does not undo a process change.
