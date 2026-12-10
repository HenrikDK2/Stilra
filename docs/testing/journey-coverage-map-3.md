# Coverage map — part 3

| Lock password retains the I-beam during text selection outside the field and restores the arrow on release at 1.2 | lock |
| `osd/brightness` | osd-power |
| `osd/caps-lock-quiet-typing` | osd-power |
| `osd/microphone-readback-pointer-focus-dismissal` | osd-power |
| `osd/power`, including confirmed logout of the private compositor | osd-power |
| All power rows and both confirmation buttons show the pointing hand, hover and press tint, and cancel a drag-off under reduced motion at 1.15 | osd-power |
| `osd/volume` | osd-power |
| `panel/audio`, including microphone selection below four outputs and keyboard and wheel access to further inputs | panel-dashboard |
| `panel/battery` | panel-dashboard |
| `panel/bluetooth` | panel-dashboard |
| `panel/brightness` | panel-dashboard |
| `panel/calendar` | panel-dashboard |
| `panel/dashboard` | panel-dashboard |
| `panel/dock` | panel-dock |
| `panel/dock-menu-launch` | panel-dashboard |
| `panel/dock-icons` | panel-dock |
| `panel/dock-drag` | panel-dock |
| An AppImage pin without a declared window class gains its running mark, activates independently of a same-named sibling and retains artwork through close, panel restart and relaunch | panel-dashboard |
| `panel/dock-previews` | panel-dashboard |
| Dock preview peek: hovering a card fades the windows covering its window and shows it in place, cross-fades between cards, restores the exact frame on leave and hands over to the raise on click without a stacking or opacity jump | dock-peek |
| Dock preview activation, close buttons and compact scrollbar show cursor and visible pointer feedback. A canceled close leaves the window open. | panel-dashboard |
| `panel/dock-survives-restart` | panel-dashboard |
| Do Not Disturb survives a panel restart and preserves unrelated config. | panel-dashboard |
| `panel/launch-feedback` | panel-dashboard |
| `panel/media` | panel-dashboard |
| `panel/network` | panel-dashboard |
| `panel/notifications` | panel-dashboard |
| `bin/stilra-notify` | notifications |
| `bin/stilra-notify` | notification-timer |
| Toast timer bar steps once per presented frame; stilra-notify's deadline timer wakes only for expiry, never armed in the past (first toast and after hide) | notification-timer |
| History entry cards show the image, full body and styled action buttons; the DND switch ends at the cards' right edge (scale 1.15) | notifications |
| Toast action buttons show the pointer cursor | notification-actions |
| Managed mako shares DND, notification expiry and history with Panel | notifications-mako |
| `panel/running-indicator` | panel-dashboard |
| `panel/share-indicator` | panel-dashboard |
| `panel/tray` | panel-dashboard |
| `panel/tray-adjacent-submenu` | panel-dashboard |
| `panel/workspaces` | panel-dashboard |
| Workspace, clock, status, app-menu, tray-menu, calendar, media and dashboard buttons show hover and held tint and cancel on drag-off at 115% with animations off. Disabled Today, tray rows and the brightness glyph use the default cursor. | panel-dashboard |
| Dashboard volume and brightness keep the horizontal cursor off the track until release and write through to the audio and backlight services. | panel-dashboard |
| LIVE chip, per-session Stop and Stop All show hover and held tint, cancel on drag-off and activate on matching release at 115% with animations off. | webrtc-share |
| `portal/GlobalShortcuts` | portal |
| GlobalShortcuts pointer feedback: Search I-beam (after Ctrl+F), Trigger, Remember, Deny, Allow and Remove hand and tint, drag-off cancellation, disabled Remove, shortcut activation and removal | portal |
| `portal/Access` | portal |
| Access pointer feedback: Deny and Allow hand and tint, drag-off cancellation and request outcome | portal |
| `portal/direct-capture-consent` Deny, armed Allow and three remember choices hand and tint, drag-off cancellation and denied frame | portal |
| `portal/Inhibit` | portal |
| `portal/PickColor` | portal |
| PickColor pointer feedback: crosshair and visible loupe, pointer sample matches wallpaper RGB | portal |
| `portal/ScreenCast` | webrtc-share |
| ScreenCast pointer feedback: cards, tabs, footer, empty results and options hover, press and cancellation, text and scrollbar drag cursor priority, disabled Share | webrtc-share |
| `portal/region` Draw Region, Back and enabled Share hand and tint, drag-off cancellation, disabled Last and Share, crosshair during draw and resize cursor on release | webrtc-share |
| `portal/Screenshot` | portal |
| `portal/Settings` | portal |
| `screenshot/annotation-tools` | screenshot-region |
| `screenshot/arrow` | screenshot-region |
| `screenshot/cancel` | screenshot-region |
| `screenshot/copy` | screenshot-region |
| `screenshot/clipboard-after-close` | screenshot-region |
| `screenshot/first-press-after-map` | screenshot-region |
| `screenshot/first-drag-over-popup-grab` | screenshot-region |
| `screenshot/options` including the Delay dropdown, Cursor switch, Save location picker and delayed region at 1.15 | screenshot-region |
| `screenshot/ctrl-c-closes` | screenshot-region |
| `screenshot/output` | screenshot-region |
| `screenshot/region` | screenshot-region |
| `screenshot/save` including one-click PNG export, blocked destination and retry | screenshot-region |
| `screenshot/save-as` including Files handoff and process exit, cancel, parent navigation, and direct save with browsing disabled when Files is absent | screenshot-region |
| Screenshot mode, annotation, palette, history, export and settings controls show hover, press and drag-off cancellation at 1.15 under reduced motion | screenshot-region |
| Screenshot Save As hover and press pixels, pointing hand, drag-off cancellation and restored arrow at 1.15 | screenshot-region |
| `screenshot/save-context-menu` | screenshot-region |
| `screenshot/undo-redo` | screenshot-region |
| `screenshot/window` | screenshot-region |
| `tool/stilra-logs` | logs |
| `wallpaper/advance` | wallpaper |
| `wm/gestures` | windows |
| Compositor move and resize show the drag or resize cursor during the grab and restore the arrow over the desktop after release | windows |
| `wm/reload` | reload |
| Managed wallpaper takes precedence over stale embedded defaults, reloads local overrides and picks up a later generation. | reload |
| Greeter shows wallpaper from legacy and fresh Home Manager account configs before the login flow. | greeter-login |
