# Desktop apps

## Notifications

Notification cards offer available actions or replies. The panel retains eligible
history. Do Not Disturb hides new cards and silences sounds while retaining history.
The `notifications` block in [configuration](configuration.md#defaults) controls
placement, sounds and timeouts.

## On-screen controls

Volume, microphone and brightness keys show brief indicators. **Super+M** toggles
microphone mute. **Mod+Escape** opens the power menu, which confirms logout,
restart and power off.

## Image Viewer

Open supported images in Files' viewer or the standalone viewer and move between
neighboring images. PNG, JPEG and WebP are supported; `image-viewer` settings
control transitions. See [Files](files.md#opening-files) for app associations.

## Task Manager

Open Task Manager with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse
app groups or all processes, search with **Ctrl+F**, and select a resource card
for performance graphs.

Suspend, resume, end or change priorities of your own processes. Restricted
priority changes may request [administrator authentication](session.md#polkit-agent).
Closing Task Manager does not undo process changes.
