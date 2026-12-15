# Desktop apps

## Notifications

Notification cards offer available actions or replies. The panel retains eligible
history. Do Not Disturb hides new cards and silences sounds while retaining history.
The `notifications` block in [configuration](configuration.md#defaults) controls
placement, sounds and timeouts.

In an inline reply, drag to select text. **Tab** moves between the editor
and actions while keeping your draft visible. **Enter** activates the focused
button or sends the reply when the editor has focus.

## On-screen controls

Volume, microphone and brightness keys show brief indicators. **Super+M** toggles
microphone mute. **Mod+Escape** opens the power menu, which confirms logout,
restart and power off.

Pending audio work has a short timeout when the server does not respond.
A newer indicator keeps priority over an older deferred audio result.

## Image Viewer

Browse PNG, JPEG and WebP images with arrow keys.
[Files](files.md#opening-files) fits images without enlarging them. It keeps
the image and filename visible until the next image loads, then switches
instantly. Press **Esc** or click outside the preview to close.

Standalone windows resize; `image-viewer` settings control transitions. Selecting an image or
cancelling the picker resumes an idle viewer.

## Task Manager

Open with **Ctrl+Alt+Delete**, Seek or `stilra-task-manager`. Browse
app groups or all processes, search with **Ctrl+F**, and select a resource card
for performance graphs. [Window tint](display.md#appearance) defaults on. Partially visible rows remain selectable.
As graphs move under the pointer, the reading follows the graph beneath it.
Scrolling preserves the sample you selected with the keyboard.

In **Details**, hover or focus a property to reveal **Copy**. Press **Enter**
to copy the focused value. Command lines are excluded because they can
contain secrets.

Right-click an application group to expand it and select all its processes.
Use **Main process** to target just the parent after clearing the group selection.

Suspending, resuming, ending or changing the priority of another user's process
requires [administrator authentication](session.md#polkit-agent). Restricted priority
changes can also prompt. Kernel threads and essential session processes stay locked.
Task Manager rechecks the selected process before reporting a priority change and
asks you to refresh if it cannot confirm the result.
Closing Task Manager does not undo process changes.
