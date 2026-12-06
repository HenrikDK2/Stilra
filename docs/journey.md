# Desktop journey

Each row names the interaction that exercises a desktop surface. Pending rows fail coverage lint.

`webrtc-share` marks resize renegotiation as expected to fail. The portal refreshes
the format and modifier list but leaves the negotiated PipeWire dimensions stale.

| Surface | Journey case |
| --- | --- |
| `action/Close` | Pending |
| `action/CycleLayout` | windows |
| `action/Exit` | greeter-login |
| `action/Float` | windows |
| `action/Focus` | windows |
| `action/Fullscreen` | windows |
| `action/Launcher` | launcher |
| `action/NextKeyboardLayout` | windows |
| `action/PanelClock` | panel-dashboard |
| `action/PanelStatus` | panel-dashboard |
| `action/Screenshot` | screenshot-region |
| `action/Send` | windows |
| `action/SharePrivate` | Pending |
| `action/ShareStop` | webrtc-share |
| `action/Spawn` | Pending |
| `action/Swap` | windows |
| `action/Terminal` | terminal |
| `action/Workspace` | windows |
| `action/WorkspaceMode` | Pending |
| `bin/files` | files-trash |
| `bin/lock` | lock and unlock session |
| `bin/osd` | osd-power |
| `bin/panel` | wallpaper |
| `bin/screenshot` | screenshot-region |
| `bin/stilra-greeter` | authenticate at the greeter |
| `bin/stilra-polkit` | cancel and authenticate pkexec |
| `bin/stilra-session` | greeter-login |
| `bin/wallpaper` | wallpaper |
| `bin/wm` | windows |
| `bin/wm-bench` | windows |
| `bin/wm-calibrate` | calibrate |
| `bin/wm-portal` | webrtc-share |
| `bug/Print` | screenshot-region |
| `bug/app-stderr` | Pending |
| `bug/dark-cursor-pointer-size` | Pending |
| `bug/evdev-classification` | virtio pointer and keyboard |
| `bug/firefox-content` | firefox |
| `bug/greetd-command` | authenticate at the greeter |
| `bug/last-session` | Pending |
| `bug/launcher-blur` | Pending |
| `bug/menu-hover-icons` | Pending |
| `bug/passwd-shell` | terminal |
| `bug/polkit-prompt` | cancel and authenticate pkexec |
| `bug/screenshare-picker` | webrtc-share |
| `bug/screenshot-permissions` | files-trash |
| `bug/session-teardown` | start Weston after logout |
| `bug/terminal-blur` | Pending |
| `bug/terminal-content` | terminal |
| `bug/vulkan-drag` | Pending |
| `bug/wallpaper-fill` | wallpaper |
| `config/animations` | Pending |
| `config/app` | Pending |
| `config/files` | Pending |
| `config/gaps` | Pending |
| `config/gestures` | Pending |
| `config/idle` | Pending |
| `config/input` | Pending |
| `config/keybinds` | Pending |
| `config/layout` | Pending |
| `config/output` | wallpaper |
| `config/panel` | wallpaper |
| `config/screenshare` | Pending |
| `config/theme` | Pending |
| `config/wallpaper` | wallpaper |
| `config/window` | Pending |
| `files/bookmarks` | Pending |
| `files/clipboard` | Pending |
| `files/compress-extract` | Pending |
| `files/flash` | Pending |
| `files/list-grid` | Pending |
| `files/menu` | files-trash |
| `files/open-with` | Pending |
| `files/properties` | Pending |
| `files/removable` | Pending |
| `files/rename` | Pending |
| `files/thumbnails` | Pending |
| `files/trash` | files-trash |
| `files/undo` | files-trash |
| `greeter/wrong-password` | authenticate at the greeter |
| `lock/idle` | Pending |
| `lock/shortcut` | lock and unlock session |
| `osd/brightness` | Pending |
| `osd/power` | osd-power |
| `osd/volume` | Pending |
| `panel/audio` | Pending |
| `panel/battery` | Pending |
| `panel/bluetooth` | Pending |
| `panel/brightness` | Pending |
| `panel/calendar` | panel-dashboard |
| `panel/dashboard` | panel-dashboard |
| `panel/dock` | files-trash |
| `panel/media` | Pending |
| `panel/network` | Pending |
| `panel/notifications` | Pending |
| `panel/running-indicator` | Pending |
| `panel/share-indicator` | webrtc-share |
| `panel/workspaces` | Pending |
| `portal/Access` | portal |
| `portal/GlobalShortcuts` | portal |
| `portal/Inhibit` | Pending |
| `portal/PickColor` | portal |
| `portal/ScreenCast` | webrtc-share |
| `portal/Screenshot` | portal |
| `screenshot/annotation-tools` | screenshot-region |
| `screenshot/arrow` | screenshot-region |
| `screenshot/cancel` | screenshot-region |
| `screenshot/copy` | screenshot-region |
| `screenshot/output` | screenshot-region |
| `screenshot/region` | screenshot-region |
| `screenshot/save` | screenshot-region |
| `screenshot/save-as` | screenshot-region |
| `screenshot/undo-redo` | screenshot-region |
| `screenshot/window` | screenshot-region |
| `tool/stilra-logs` | greeter-login |
| `wallpaper/advance` | Pending |
| `wm/gestures` | Pending |
| `wm/reload` | Pending |
