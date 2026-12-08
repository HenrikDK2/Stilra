# Coverage map — part 1

| Surface | Journey case |
| --- | --- |
| `action/Close` | windows |
| `action/CycleLayout` | windows |
| `action/Exit` | greeter-login |
| `action/Float` | windows |
| `action/Focus` | windows |
| `action/Fullscreen` | windows |
| `action/Launcher` | launcher |
| `action/NextKeyboardLayout` | windows |
| `action/NextWindow` | windows |
| `action/PanelClock` | panel-dashboard |
| `action/ProfileToggle` | windows |
| `action/ProfileDump` | terminal |
| `action/PanelStatus` | panel-dashboard |
| `action/Screenshot` | screenshot-region |
| `action/Send` | windows |
| `action/SharePrivate` | panel-dashboard |
| `action/ShareStop` | webrtc-share |
| `action/Spawn` | terminal |
| `action/Swap` | windows |
| `action/Terminal` | terminal |
| `action/Workspace` | windows |
| `action/WorkspaceOverview` | windows |
| `action/WorkspaceMode` | windows |
| `bin/files` | files-viewer |
| `bin/image-viewer` | launcher |
| `bin/lock` | lock |
| `bin/osd` | osd-power |
| `bin/panel` | panel-dashboard |
| `bin/screenshot` | screenshot-region |
| `bin/stilra-greeter` | greeter-choices |
| `bin/stilra-polkit` | polkit |
| `bin/stilra-ssh-askpass` | polkit |
| `bin/stilra-profile` | terminal |
| `bin/stilra-seek` | launcher |
| `bin/stilra-session` | greeter-login |
| `bin/wallpaper` | wallpaper |
| `bin/wm` | windows |
| `bin/wm-bench` | windows |
| `bin/wm-calibrate` | calibrate |
| `bin/wm-portal` | webrtc-share |
| `bug/Print` | screenshot-region |
| `bug/screenshot-live` | screenshot-region |
| `bug/stale-floating-window-pixels` | windows |
| `bug/app-stderr` | logs |
| `bug/dark-cursor-pointer-size` | windows |
| `bug/electron-dmabuf` | dmabuf-rgba |
| `bug/evdev-classification` | virtio pointer and keyboard |
| `bug/firefox-content` | firefox |
| `bug/greetd-command` | authenticate at the greeter |
| `bug/foreign-session-activation` | greeter-login |
| `bug/x11-session-activation` | greeter-login |
| `bug/last-session` | greeter-choices |
| `bug/launcher-blur` | launcher |
| `bug/live-keyboard-layout` | windows |
| `bug/minimize` | windows |
| `bug/pending-frame-callback-destruction` | windows |
| `surface/subsurface-role-teardown` | windows |
| Full four-side outlines on focused and unfocused tiles and focused floating windows, focus transfer, retile and fullscreen | windows |
| `bug/retile-outline` | windows |
| `bug/stale-blurred-backdrop` | windows |
| `bug/menu-hover-icons` | files-viewer |
| `bug/network-secret-agent` | polkit |
| `bug/openvpn-secret-loop` | polkit |
| `bug/prompt-surface-size` | polkit |
| `bug/nm-prompt-fields` | polkit |
| VPN prompt takes focus on map, yields it across Foot redraws, regains it on click and moves by its heading | polkit |
| Rounded VPN outline meets the real dialog edges and clears its corners at 1.15 scale, the dialog stays out of the dock, and Foot remains listed | polkit |
| PolicyKit authentication has a rounded outline at 1.15 scale and stays out of the dock | polkit |
| VPN Cancel replies with `UserCanceled`, deactivates the connection and rejects a repeat request during teardown | polkit |
| VPN username edits use runtime storage without Remember, and approved remembered edits update a saved profile and store its agent-owned password | polkit |
| Locked noninteractive lookup returns no password, a missing service permits a one-time connection, and NetworkManager can cancel a fresh credential prompt | polkit |
| Polkit Details, Cancel and Authenticate pointer shape and reduced-motion tint, drag-off, release and disabled Authenticate at 1.15 | polkit |
| VPN fields, Remember, Cancel, and enabled and disabled Connect pointer feedback at 1.15 | polkit |
| `bug/polkit-fractional-footer` | polkit |
| `bug/passwd-shell` | terminal |
| `bug/polkit-prompt` | cancel and authenticate pkexec |
| `bug/text-input-caret` | files-viewer |
| `bug/password-caret` | polkit |
| `bug/greeter-password-selection` | greeter-login |
| `bug/battery-full-charge-label` | panel-dashboard |
| Prime CPU on tray approach and display real delta, full battery and mixed CPU/RAM updates | panel-dashboard |
| `bug/lock-password-selection` | lock |
| `bug/text-field-selection` | polkit |
| `bug/shortcut-search-selection` | portal |
| `bug/screenshare-picker` | webrtc-share |
| `bug/screenshot-permissions` | files-viewer |
| `bug/session-teardown` | start Weston after logout |
| `bug/shift-drag-origin` | windows |
| `bug/terminal-blur` | terminal |
| `bug/terminal-content` | terminal |
| `bug/vulkan-drag` | windows |
| `bug/vulkan-upload-region` | windows |
| `bug/wallpaper-fill` | wallpaper |
| `bug/workspace-switch-motion` | windows |
| `window/workspace-carry` | windows |
| `window/overview-occupancy` | windows |
| `config/animations` | windows |
| `config/app` | windows |
| `config/app/tile-slot` | windows |
| `config/files` | files-viewer |
| `config/image-viewer` | files-viewer |
| `config/gaps` | windows |
| `config/gestures` | windows |
| `config/idle` | lock |
| `config/input` | windows |
| `config/keybinds` | terminal |
| `config/layout` | windows |
| `config/output` | wallpaper |
| `config/panel` | wallpaper |
| `config/screenshare` | windows |
| `config/theme` | windows |
| `config/wallpaper` | wallpaper |
| `config/window` | windows |
| `files/appimage-icons` | files-viewer |
| Embedded AppImage artwork matches between Grid and Properties without launching the image at 1.15 | files-viewer |
| `files/bookmarks` including Ctrl+D, disclosure in place of the plus, and opening a bookmark | files-ops |
| Sidebar heading and destination contrast in the shipped theme, pointer press, keyboard focus, and expanded and collapsed chevrons at 1.15 | files-trash |
| `files/browse` | files-ops |
| `files/mouse-history` | files-trash |
| `files/clipboard` | files-ops |
| `files/drag-and-drop` including thumbnail, neutral stack, accent count, drop-target pixels and Inter Regular ink in the folder row and Move chip at 1.15 | files-trash |
| Source disconnect during Files drag clears the visible thumbnail and restores the cursor before button release at 1.15 | files-trash |
| `files/delete-permanently` including the confirmation action cursor, hover, press, drag-off, canceled release and accepted click | files-trash |
| `files/empty-trash` including Frost pixels, confirmation button hovers, Cancel, destructive click, and Empty visibility as the count changes at 1.15 | files-trash |
| `files/compress-extract` including format, destination, folder browser, progress, and recovery action pointer states at 1.15 | files-ops |
| `files/flash` including disabled Accept, target hover, erase and Back, progress Cancel, and result actions. Verify the image bytes and Eject through a private UDisks peer. | files-ops |
| `files/list-grid` including cursor, hover tint and clicks on both header segments at 1.15 | files-trash |
| Files Search, Minimize and Close cursor, hover, press and canceled release. Pictures Place cursor, hover and navigation on press. Details row and Grid tile cursors and press tint. | files-viewer |
| Files context, Sort and Open With rows, submenu activation, padding arrow and application search text cursor | files-ops |
| Files restart restores the clicked Grid view and both zoom levels. First write saves sort and hidden files in a sparse local file and preserves the managed source. | files-restart |
| Grid row and column pitch at all four zoom levels, item selection pixels, and cached previews on the first zoom and reset frames at 1.15 | files-viewer |
| Grid artwork clearance above one- and two-line AppImage captions on hover, press and selection at two zoom levels at 1.15 | files-viewer |
| Rounded Details selection pixels across two rows before and during a multi-file drag at 1.15 | files-trash |
| Details and Grid rectangle selection, including Ctrl cancellation, Shift addition and release outside the viewport at 1.15 | files-trash |
| Breadcrumb hover balance and plain current folder pixels, parent segment cursor, press, canceled release and activation, and path field text cursor at 1.15 | files-trash |
| Path field navigation with `$HOME` and Tab completion with a configured XDG alias at 1.15 | files-trash |
| Show hidden files, right-aligned sizes, full Modified date pixels and both Modified sort directions at 1.15 | files-viewer |
