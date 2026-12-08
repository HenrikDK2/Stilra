# Desktop journey

Agents read only the quick reference; the rest is per-case reference.

## Agent quick reference

- `just journey [case...]` runs cases on both renderers; `just journey-list [hint]` lists cases and coverage without building.
- `just journey --captures <dir> <case...>` builds once and runs the cases on both renderers at their default scale. Cases in `SCALE_READY` (`scripts/journey/output_variants.py`) also run at scale 1 and 2; other cases print why not. Each `capture(desktop_or_frame, name, crop=None)` from `scripts/journey/captures.py` writes `<dir>/<case>/<renderer>-<scale>-<name>.png`; crops are logical pixels. A frame last checked against a region also gets a `-checked` PNG of that region. Without `--captures`, `capture` returns at once.
- A failed run saves the region its last frame check examined, or the full frame halved to at most 1000 px wide, and names the PNG on the `FAILED` line.
- `just frame <ppm|png> [x y w h] [--scale N] [--find RRGGBB] [--out PATH]` writes a crop as PNG and prints the bounds and count of pixels with exactly that color; `--scale` treats the rectangle as logical pixels.
- `just break-check <case...> -- <patch>...` applies each patch to product code in turn, runs the cases on both renderers and reverts the patch, also on interruption. A patch passes only when a run fails with a journey assertion; a clean pass, panic, setup failure or edit under `scripts/` or `docs/` is reported instead. The final table lists patch, verdict, wall time and assertion messages.
- Slots: one sandboxed desktop per two CPUs (at least two; 6 on a 12-CPU host); `JOURNEY_WORKERS=N` overrides. Every journey and break-check run on the machine holds one of that many locks in `$XDG_RUNTIME_DIR/stilra-journey-slots`; without a free slot it prints one waiting line and blocks in `flock`. Runs start longest first by earlier wall times in `<target>/journey-durations.json`; unmeasured runs start first. `JOURNEY_TIMING=N` prints each run's wall time and its N slowest steps.
- A step that waits exactly a product timeout divided by `WM_TEST_TIME_SCALE` usually matched an unrelated timed repaint, such as idle dimming, rather than the interaction under test.
- Coverage: every surface row in the [coverage map](#coverage-map) names an existing step; `scripts/checks/check-journey.py` parses those rows and fails on pending or unmapped surfaces.

## Case notes

Reference for individual cases; read the case you touch with `just section docs/journey.md "Case notes"` plus `rg`.

`greeter-login` checks that the session imports its activation environment before
starting the graphical session target, then stops the target on logout. The KMS
guest checks that the target is active and queries the ScreenCast portal version
through the frontend after login. The headless run opens GTK dialogs through
Xwayland from a compositor shortcut, real private D-Bus activation and autostart.
It runs the packaged compositor with Xwayland absent from the incoming session
`PATH`, checks startup diagnostics and verifies that logout clears both X11
environment keys.

`greeter-choices` exercises authentication, restart, and session selection
with the public desktop portal and PipeWire absent. Its private reduced-motion
greeter checks rendered pointer feedback on the account picker, session menu,
power buttons and submit, and cursor requests over text fields and disabled
Continue.

`terminal` checks the Vulkan blur share, GPU completion markers, per-surface commit rates,
and memory attribution for the compositor canvas, profiler rings and terminal processes.
The Vulkan recording checks that startup skips the software canvas and excess upload staging is released.

`profile-gpu` maps foot terminals at scale 1.15 while injecting one GPU workload
change at a time. It checks the submitting call site and the exact submit delay,
dependency wait, pass, cold pipeline creation and allocation pressure in the
capture. Software rendering reports GPU evidence as unavailable.

`windows` wraps the compositor's 1 MiB profile rings with keyboard input. It
checks that recent keys replace older keys, dispatch spans survive that wrap,
and compositor residency stays flat across two dumps.
It also clicks a minimized GTK tile after another dock tile disappears under a stationary pointer.
It carries GTK across workspaces by its title bar and by Super+left, checking
pointer offset during the move and fixed window geometry after release.
At scale 1.15 it opens Shift+Tab over the real wallpaper with an existing config
that omits the shortcut. It verifies overlapped Foot and GTK scenes plus empty
cards, then cycles, cancels, releases Shift and clicks a preview. The panel and
window edges blur and clear together.

`wallpaper` checks pixels across a fractional-scale 60 Hz output and the primary output
after enabling the secondary, then checks the primary again after disabling it.

`terminal` launches two foot shortcuts with distinct app IDs after reloading the configuration. It checks timed recording from a real terminal on the session PATH, opt-in stack capabilities, split-symbol build ID rejection, the rolling dump shortcut, injected-stall auto-dump and cooldown, per-output cadence and frame attribution, guided phase markers, and live bisect scale restoration.
With `WM_PROFILE` enabled, desktop journeys check greeter authentication in its
exit tail and the service stages exercised by Files, the panel timer, lock, OSD,
wallpaper, screenshots, cold portal activation on the private bus and PipeWire publication.
Files loads two more thumbnail batches and checks that retained bytes stop growing at idle.

The profile gate checks a clean pair, injected frame regression, mismatched scale and foreign clock. The rolling report checks exhausted producer lanes. The windows ring-wrap step checks that overwritten history makes the outcome inconclusive.

`terminal` also checks input stage distributions, named response outliers, surface generation joins and unavailable hardware presentation modes on both headless renderers.

`panel-dashboard` checks that a private StatusNotifier peer appears, receives
activation and a submenu item click, and disappears on disconnect at scale 1.15.

`notifications` and `notifications-mako` send messages through the real private
session bus and inspect compositor frames. They check that expiry closes the
popup and retains its history, DND hides a visible popup and coalesces missed
messages, Panel reconnects to history, and notify-send displays again after
DND with no replay. With Panel stopped, they exercise native hover, press,
drag-off cancellation and keyboard activation, and click a real mako toast.
Both cases check action and close signals and record playback and DND silence
through a private PulseAudio sink. They reload an exclusion and check that
replacing a message from that app removes it while another app stays visible
in history.

`notification-actions` repeats native button hover, press, drag-off cancellation
and keyboard activation at 1× and 2× and checks the standard bus signals.

Toolkit font discovery in the private session sees Inter alone. The workspace
pills show their digits in both active and empty states, including after
clicking either digit.
It checks that dock and tray menus conceal a high-contrast background.
It checks the one-column stacked clock at seven items, the two-column one-line
clock at eight, the return to one column after disconnect, and the date tooltip.
It checks priority against registration order, tray drag in one and two columns,
overflow and menu pages, keyboard focus return to the clock, and restoration after
restarting a panel that uses a managed config and local overlay.
It measures equal tray row pitch, horizontal centering, and equal space on both
sides of the lower divider at scale 1.15.
It opens the individual rail popovers beside their sources, switches between
them, and returns to the Dashboard. It toggles Wi-Fi, Ethernet, VPN and
Bluetooth from the keyboard and observes the service changes. UPower fixture
updates exercise known, unknown, charging, externally powered and full battery
readings.
It opens Sound with the keyboard, changes tabs, checks that the tooltip appears
over an ellipsized device name and clears over a name that fits, and observes
level and mute writes for a playback stream. It checks the Sound and Media name
tips with keyboard focus and checks that fitting and empty Media titles leave
the tooltip area clear.
`just shot panel --state sound-motion` exercises native opening and reversal
with animations enabled.
It checks dock pixels for an unintegrated AppImage's embedded icon and for a
window-supplied icon that takes priority over that embedded icon.
It runs an AppImage from Files, holds the first window, and checks for embedded
pixels in the pulsing launch tile before releasing the window to map.
It holds a dock launch of foot and checks the rounded fill, stationary corners,
and upward icon displacement in the same frame at scale 1.15.
It drags a desktop entry and an AppImage from Files, checks three stages of the
gap opening, verifies saved order and AppImage artwork on the rail, and launches
both pins. It rejects a text-file drop, reorders a pin and pins an installed
running app by dropping them after the final tile. It checks the rest of the
config after each pin write, including a temporarily missing pin, and launches
the final pins after panel restarts. The running-app drop seeds the first XDG
override from the installed config and leaves the system file untouched.
It clicks Pin in the rail menu of a running uninstalled AppImage opened from
Files, restarts the panel, relaunches the path with spaces, and clicks Unpin
after removing the desktop launcher. It also pins a running installed app,
relaunches it after panel restart, and unpins it after exit. Each menu edit
preserves unrelated config and pin order.
It also pins a desktop entry dragged from Firefox.
It checks that the rail's edge columns and corner pixels
are panel glass (flush, square), then that the Files window starts right after
the rail with no wallpaper between them.
It checks that frost softens striped wallpaper across every rail column at scale 1.15.
It opens Wi-Fi, Ethernet, VPN, Bluetooth, sound, brightness, notifications,
battery and media from their rail indicators and checks that each drawer fits
only that section. It switches sections, dismisses one with a second click and
opens the full dashboard from a section with both the chevron and Super+S.
It waits for each Escape dismissal before opening the next section and checks
that tray menu padding fully covers both light and dark wallpaper stripes.
It supplies kernel-format CPU and RAM counters to the real panel reader and
checks the visible header through full battery charge, steady-width updates,
CPU crossing 9–10%, RAM crossing 99–100% and three complete 100% readings.
It clears a notification from the rail's notification section. It clicks
play/pause in the media section and checks that the private MPRIS player reports
Paused, then clicks the card body to focus the matching window on another workspace.
It launches foot from the dock and closes it after restarting the panel.
It hovers a dock app with two GTK windows on separate workspaces, checks
existing and updated window pixels, checks that Vulkan reads back previously
sampled buffers when a render node is available, and verifies the absence of a
share indicator. It captures the first window through the direct toplevel
protocol before opening the dock popup and checks that closing a GTK window
unblocks a waiting direct frame.
It moves the pointer through the rail margin into the popup over
multiple input frames. It clicks the second preview and verifies that selection
switches workspaces and focuses the window.
It restores the minimized window from its preview, closes it with the hover
button, and checks that the remaining single preview closes after the pointer
moves away.
It opens six GTK windows in one dock group, checks four real thumbnails and
their aspect-fit bounds, and reaches the last row with arrow keys and the wheel.
It checks visible keyboard focus, activates the selection, clicks the scrollbar
to return to the first row and closes a window with its visible close button.

`webrtc-share` checks that resizing a shared window updates the negotiated
PipeWire dimensions and that frames resume after renegotiation.
At 1.15 scale, it opens a twelve-window picker, checks the initial three whole
rows and fixed actions, scrolls with the wheel and scrollbar, changes selection
with arrows, and filters and shares with Enter. It checks that Options shows
focus rings for keyboard navigation and exercises Screens, the region tool,
and Cancel.
It checks that opening and closing the Files location field updates a monitor stream.
It checks window cursor metadata and monitor frame pixels as the embedded cursor moves.
It also holds the panel's Stop button across a clock tick and waits for the
share to close. It reveals a long sharing app name by hover and keyboard focus,
uses the keyboard to enter Saved permissions and return, then verifies
revocation in the saved grants file.

`portal` uses normal and sandbox Wayland connections to check output power manager visibility. The registry fixture covers the two connection types without switching output power.

`lock` checks that a simulated fingerprint match requires a successful PAM account check. It checks that masked password characters appear at fractional scale before
submitting the password, including after Vulkan falls back to software on device
loss. It keeps Files open through logout and waits for it to exit under the log
guard. The problem summary must omit an older rotated warning.

`dmabuf-rgba` checks the AB24 path used by Paseo against system memory
and, on a render node, the exportable modifier with the most planes. The
Vulkan host runs open Chromium at 5120×1440 and 1920×1080 at scale 1.15.
Keyboard input animates a strip, then the checks verify the converted background
color, AB24 presentation cadence, upload time and in-place GPU sampling.
At 1920×1080, Chromium runs windowed with a viewport on an output at 1.15. The
steady-state trace checks for in-place sampling without readback, CPU
resampling or full texture upload. With a render node, both renderers compare
the tagged AB24 background to Chromium rendering the same swatch through SHM
on SDR and HDR outputs. Software and HDR use the copier for AB24. Lavapipe
checks the SHM path without readback.

`logs` checks that the sandbox rejects a host log directory inside its
writable build mount before starting the desktop.

`launcher` opens Seek with stock Super+Space, including after loading the old
generated Look launcher stanza, and with a custom Alt+Space binding. It also
checks the query field sits a quarter down the output at scales 1, 1.15 and 2.
It checks top placement, side clearance and keyboard dismissal on small and
wide fractional-scale outputs. It opens Documents/Stilra and game folders from
the default and a configured Steam library through the XDG folder handler,
and checks that an unrelated hidden folder stays out of the results.
Where Look is installed, it opens through an explicit launcher command at the
expected height on each output and dismisses with Escape after pointer focus.
An installed Fuzzel provides the centered control on the standard output.
It searches by a parent path and confirms repeated folder visits in native
Files raise an equally close folder match in a new Seek process.
It corrects a transposed app name and launches the app, verifies desktop icons
and real aspect-fit image thumbnails, and opens an image with its XDG default app.
It also scrolls results, navigates with the arrow keys, edits with a pointer drag,
copies arithmetic results by keyboard and pointer, and restores terminal focus
after Escape. A layer client checks ext and KDE blur compatibility on one surface.

`windows` checks paint damage, compose time and fake KMS flip cadence during
a floating foot drag over Files and Alacritty on hardware Vulkan at 5120×1440
and scale 1.15. The Vulkan wide run starts after the parallel journeys finish
so their CPU and GPU work cannot delay its frame deadlines. It samples scheduler
state for all compositor process threads, including Mesa workers. A missed
vblank counts as host starvation once if a thread's observed run-queue wait
exceeds one refresh and covers that vblank.
Other misses count against the 95% target.
The same run queues a callback-only commit, then redraws an imported DMA-BUF via
independent keyboard input with the protocol fixture. It checks that an early
redraw and the callback can complete on the same refresh.
After logout it checks the Vulkan compose stage records.
Set `WM_TEST_KMS_DRAG_STALL_MS=20` to inject a compose stall and verify that the
95% cadence assertion still fails.

`windows` checks that the focused Foot window has a complete accent outline on
all four sides and that an accent-only config reload recolors it on both
renderers at 1.15. `windows` cycles two tiled terminals through real Super+Tab
presses at 1.15, checking every side of the focused and unfocused tile and of a
focused floating window, and that retiling leaves no stray outline pixels.
`windows` swaps patterned foot windows and raises translucent Alacritty during
layout animations. Vulkan checks blur against the moving tiles. Both renderers
compare the exposed tiles and blurred backdrop with the same layout reached
without animation.
`windows` checks that two distinct terminal tiles keep their bounds and content
when focus moves in either direction. It then hovers the exposed sides of the
overlapping floating terminals and checks that their shared area shows the
raised terminal while the exposed sides retain their own content. Alt+Tab
cycles the same pair, and closing the front terminal reveals the one below.
`windows` checks equal physical gaps between tiles, output edges and the
panel at scale 1.15, then checks Shift-drag previews and two consecutive drops
into empty zones. The second drag follows the pointer from the current tile.
It then checks a plain drag and a keyboard nudge of the dropped window.
It closes foot while its opening animation is still running and checks that
the desktop reappears without a renderer warning.
On both headless renderers at scale 1.15 it checks the full-area and two-window
split at 1920×1080 and the centered master with gapped side columns at
5120×1440. Center drops check opaque pixels along the preview outline, unchanged
pixels outside, and matching final geometry. An explicit one-column layout
overrides the wide default.

`windows` opens real terminals in reverse tile-slot order and checks their
visible placement around a missing app. It checks that silent maps preserve
the current workspace and focused terminal, that a reopened native terminal
reclaims its slot, and that a late Xwayland autostart fills the vacant middle
slot. Lifting the first tile re-tiles the other two, the Shift preview covers
the vacated slot, the drop reclaims it, and closing the middle app hands the
rest to the ordinary layout. A raw X11 client on a silent workspace 2 rule then sends
`_NET_ACTIVE_WINDOW` for itself; the wm must mark it urgent and keep the
workspace 1 terminal focused and visible.

The NetworkManager secrets and panel dashboard cases open a VPN challenge,
calendar and notification over high-contrast stripes at scale 1.15. Both
renderers must suppress the stripe energy inside each surface.
Calendar also checks the clock gap, wheel and click handling at rounded corners,
month and day input, ISO week visibility, Tab and day focus across months,
focus restoration, Dashboard handoff and reversal during dismissal.

`files-trash` captures Properties tabs, sidebar states, marquee, drag and empty
Trash previews at 1.15. Its capture tour finds the Details geometry from the
frame and captures `details-rest`, `details-header-hover`,
`details-sidebar-drag` and `grid` at every scale; scale variants skip the checks
measured at 1.15 and run only the tour.

## Coverage map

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
| Drag all four Details dividers, see live cell and sort marker alignment, verify cursor changes and restore widths after switching views and restarting at 1.15 | files-restart |
| Details shows recursive logical folder sizes, including an empty folder and a symbolic link loop, sorts measured values within folder grouping, and measures again after navigation at 1.15 | files-viewer |
| `files/list-grid-boundaries` | files-viewer |
| `files/menu` | files-ops |
| `files/menu-style-and-adjacent-submenu` | files-ops |
| `files/submenu-hover` including hover-open with no click, aimed diagonal path, row switching, and keyboard open and close at 1.15 | files-ops |
| `files/open-with` | files-ops |
| Image Viewer embedded by double-click and Enter with clean MIME settings, Escape restores the listing, and explicit MIME defaults launch their application | files-viewer |
| Files sidebar edge drag with cursor and saved width, Details divider strokes with hover, drive capacity inset, and stamped double-click boundary at 500 ms | files-restart |
| Clicking the embedded Image Viewer right arrow at 4 / 4 shows the first image and restores the 1 / 4 counter | files-viewer |
| Embedded Image Viewer slides Next in from the right and Previous from the left, stays inside the stage, wraps from the last image rightward and settles after a mid-slide reversal | files-viewer |
| Files restarted with an explicit `--config` opens its first image with the persisted fade, then none, image transition | files-restart |
| Find Image Viewer in Seek and select an image in native Files to open a standalone window | launcher |
| Native Files picker filters unsupported files, navigates folders and returns selections and save destinations. Checks disabled navigation cursors, enabled Back, Forward, Up and every filter row cursor, hover, press and cancellation with motion enabled. Checks disabled Accept and both footer and replacement actions with reduced motion at 1.15. | files-picker |
| `portal/FileChooser` activates Files, returns a Steam-style library folder, returns multiple MIME/glob matches and saves, cancels and replaces a Firefox document | file-chooser |
| `files/open-default-and-change-default` including chooser search, app row hover and the Set as default switch | files-ops |
| A `.jsub` file whose type only inherits `text/plain` opens that default on double-click and its menu names the app | files-viewer |
| `files/operation-error` and copy conflict action cursors, hover, press, canceled release and applying Skip to both conflicts | files-ops |
| `files/properties` including cursors, hover, press and canceled release on tabs, Change, containing folder Open, owner and group selectors, permission scope and bits, enabled Apply and both checksum Calculate buttons. Checks disabled Apply pixels and cursor and the group search text cursor. | files-viewer |
| `files/properties-aggregate` | files-viewer |
| `files/properties-default-app` including Change cursor, hover, press, canceled release and accepted click | files-viewer |
| `files/properties-permissions` | files-viewer |
| `files/properties-rename` | files-viewer |
| `files/properties-text-edit` | files-viewer |
| `files/properties-inter-sublabel` | files-viewer |
| `files/properties-owner-dropdown` including native filtering and account row feedback | files-viewer |
| `files/properties-button-weight-and-dropdown-alignment` | files-viewer |
| `files/properties-details-checksum` including Calculate and Copy feedback and clipboard contents, and `files/properties-storage` Next filesystem feedback across two mounts | files-viewer |
| `files/properties-open-containing-folder` | files-viewer |
| `files/properties-window-close-and-middle-ellipsis` | files-viewer |
| `files/removable` including sidebar section and drive controls, and private mount and unmount | files-ops |
| `files/new-file` including empty folder background menu, cancel, exclusive create and duplicate name | files-viewer |
| `files/rename` | files-ops |
| `files/run` | files-viewer |
| `files/run-survives-close` | files-viewer |
| `files/scroll-retained-rows` | files-restart |
| `files/thumbnails` | files-viewer |
| `files/trash` | files-trash |
| `files/undo` | files-viewer |
| `greeter/input-after-restart` | greeter-choices |
| `greeter/session-selection` | greeter-choices |
| `greeter/wrong-password` | greeter-choices |
| `lock/idle` | lock |
| `lock/shortcut` | lock |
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
| `panel/dock` | panel-dashboard |
| `panel/dock-menu-launch` | panel-dashboard |
| `panel/dock-icons` | panel-dashboard |
| `panel/dock-drag` | panel-dashboard |
| An AppImage pin without a declared window class gains its running mark, activates independently of a same-named sibling and retains artwork through close, panel restart and relaunch | panel-dashboard |
| `panel/dock-previews` | panel-dashboard |
| Dock preview activation, close buttons and compact scrollbar show cursor and visible pointer feedback. A canceled close leaves the window open. | panel-dashboard |
| `panel/dock-survives-restart` | panel-dashboard |
| Do Not Disturb survives a panel restart and preserves unrelated config. | panel-dashboard |
| `panel/launch-feedback` | panel-dashboard |
| `panel/media` | panel-dashboard |
| `panel/network` | panel-dashboard |
| `panel/notifications` | panel-dashboard |
| `bin/stilra-notify` | notifications |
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
| GlobalShortcuts pointer feedback: Search I-beam, Trigger, Remember, Cancel, Allow and Remove hand and tint, drag-off cancellation, disabled Remove, shortcut activation and removal | portal |
| `portal/Access` | portal |
| Access pointer feedback: Deny and Grant hand and tint, drag-off cancellation and request outcome | portal |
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

## NixOS VM

| Guest coverage | Subtest |
| --- | --- |
| The same greeter compositor draws after the late-loaded virtio GPU supplies a DRM output | display arrives at the greeter |
| greetd gives the greeter a writable private cache | display arrives at the greeter |
| `systemctl soft-reboot` starts a new greeter on the same kernel before real keyboard login | soft reboot at the greeter, authenticate at the greeter |
| Real greetd and PAM reject a wrong password and start the Stilra session with the correct password (greetd-command) | authenticate at the greeter |
| Password login unlocks the real Secret Service login collection and a VPN password stored there is readable after a full reboot and password login | store a VPN password in the PAM login keyring, unlock the VPN login keyring after reboot |
| Virtio keyboard and pointer reach the guest compositor and Files receives a click (evdev-classification) | virtio pointer and keyboard |
| Foot survives stopping the Files service and its scope stops at logout | keep a Files terminal after stopping its launcher service |
| Escape cancels the real PolicyKit prompt and PAM authentication permits the root command (polkit-prompt) | cancel and authenticate pkexec |
| The virtio display delivers presentation feedback after a commit with no new damage | present without surface damage |
| The lock takes keyboard focus and the user's password unlocks it | lock and unlock session |
| Logout returns the user manager environment to its pre-login state and the greeter starts the selected Weston session (session-teardown) | start Weston after logout |
| Shared desktop cases run in private headless sessions on software and on Vulkan with lavapipe | shared desktop cases |
