# Screen sharing: final design

Mockup: `mockup.html?state=<s>&theme=dark|light`. Renders:

| State | File | Shows |
| --- | --- | --- |
| `windows` | `windows.png`, `light-windows.png` | picker, Windows tab: card 1 selected, card 2 hovered, card 3 keyboard focus, hidden card, "App asking" card |
| `many` | `many.png` | 12 windows, scrolled: top scroll shadow, cards 10+ unbadged |
| `empty` | `empty.png` | filter with no match |
| `screens` | `screens.png` | Screens tab, Ultrawide center chosen (single selection), HDR tooltip on Color |
| `multi` | `multi.png` | three displays, Identify running (numeral on DP-1) |
| `region` | `region.png` | region drag: scrim outside, snap moment, loupe beside pointer, pin tooltip |
| `region-small` | `region-small.png` | region under minimum, Share disabled |
| `region-cross` | `region-cross.png` | drag clamped at the output edge (multi-output layout) |
| `sharing` | `sharing.png` | LIVE chip open, Sharing popover, focus + capture rings, hidden notification |
| `closed` | `closed.png` | shared window closed, placeholder, Switch source |
| `privacy` | `privacy.png` | Saved permissions, Revoke on hover, undo snackbar |
| `restored` | `restored.png` | remembered grant: toast with live thumbnail, no banner |
| `consent` | `consent.png` | direct capture client asks; Deny focused |

Visual tokens, radii, type, focus ring, glass: `../panel/README.md`. Mockup desktop is the left 1920x1080 of DP-1 (5120x1440).

## Features

Table stakes:
- T1 One picker: tabs Screens, Windows, Region. Fully keyboard-driven.
- T2 Window capture renders the window's own surface tree off screen: covered, minimized and other-workspace windows stay live; no other window leaks in.
- T3 Window resize: Fit (fixed negotiated size, letterbox) default; Resize stream opt-in (VideoCrop, no realloc below max size).
- T4 Remember: This time / While app runs / Until I revoke (persist_mode 0/1/2). Revocable list.
- T5 Cursor: the app's requested `cursor_mode` is honored; picker offers only a "Hide cursor" override.
- T6 LIVE chip in panel rail whenever any capture runs (portal and direct). Popover: Pause, Switch source, Stop.
- T7 Per-output sources; region coordinates converted by wm (logical px x scale, output-local).
- T8 Native protocols for OBS, grim, wf-recorder, wayvnc: ext-image-copy-capture (+ cursor session), ext-image-capture-source, ext-foreign-toplevel-list, wlr-screencopy v3.
- T9 MemFd for every consumer. DmaBuf only per-app opt-in (udmabuf), later real VRAM dmabufs from the Vulkan target. Damage meta.

Extras:
- Live thumbnails 2-4 fps, only while picker open, downscaled in wm.
- Filter windows by title/app_id (`/` or type).
- Region tool: 8 handles, move, W/H/X/Y fields (aspect lock links W and H), aspect Free/16:9/4:3/1:1/9:16, snap to window and output edges, W = window under pointer, loupe, R = last region, Pin to window (region follows toplevel). Minimum 64x64.
- Ultrawide center: 16:9 middle, left half, right half of a 32:9 output. Selectable alternative to the display tile.
- Switchable sources always use Fit. Pool maximum equals stream size. Retargeting any portal session keeps its size, switches to Fit and never renegotiates.
- Stream size: Native / ½ / 1080p, box-filtered in wm. Default ½ for outputs wider than 3840.
- Capture border: rose inset double ring plus REC tab "<App> sees this [Super][Shift][S]". Never in any capture (underlay save). Toggle.
- Exclusions: rules by app_id, title, layer namespace; presets password managers, notifications. Mode mask (default; only mode for presets and title rules) or blur (app-id rules, labelled cosmetic). Hidden cards in picker. On-screen "Hidden from streams" header in hidden toasts.
- Hide notifications while sharing: one global setting (panel); held until share ends.
- Private mode: still card to every stream, sessions kept (Super+Shift+P). Pause per session.
- Closed window or removed output: show the closed card until Switch source or Stop. A returning output resumes. State precedence: private, closed, paused, live.
- Restored grant: no picker, toast "<App> is sharing <source>" with live thumbnail, Stop sharing / Change… / Forget.
- Per-app default: last choice preselected in the picker; never skips it.
- Consent prompt for direct-protocol clients.
- HDR output: streams tone-mapped to SDR sRGB. Opt-in 10-bit PQ for consumers negotiating it (later).
- Max frame rate: Auto / 60 / 30 / 15; effective = min(choice, negotiated maxFramerate, output Hz). Damage-only frames.
- Screenshot portal and Print key reuse the picker.
- Until multi-output: Virtual screen shows "Not available yet"; second display and cross-output region not offered.
- Deferred: click/key overlay, per-app audio share, RemoteDesktop/EIS.

## User flows

1. App calls portal (CreateSession, SelectSources, Start). Valid restore_data with a live grant id: no picker, stream starts, restored toast. Else picker opens on focused output; Start blocks until choice.
2. Pick tab, card, options; Share (Enter). Esc/Cancel: response 1.
3. Region tab: picker hides, region overlay on output; Enter shares, Esc (Back) returns to picker. Region launched directly (Screenshot, keybind): button reads Cancel, Esc ends.
4. Sharing: LIVE chip; capture ring on shared window/region/output. Output share: tab collapses into the LIVE chip after 3 s.
5. Switch: picker reopens in switch mode, header "Switch what Discord sees"; stream size kept.
6. Stop: popover Stop, Stop all (Super+Shift+X), app stops, or app exits. Session Closed signal sent.
7. Direct client (OBS wlrobs) with `direct = ask`: consent dialog; Deny focused; Allow arms after 500 ms; Deny ends the session (`stopped`).

## Picker

Layer-shell overlay surface on the focused output, keyboard exclusive, 40% scrim + 4 px blur. Other outputs: scrim only. Dialog 1120x900, glass-pop, 20 px radius.

- Header: app icon, "<App> wants to share your screen", app_id, one plain sentence from SelectSources facts ("It asked for a screen or a window, and it may remember your choice."). Never fps, format or transport.
- Tabs: Screens, Windows, Region; no badges. Opens on Windows if WINDOW requested, else Screens. Unrequested tabs grayed (Region needs MONITOR). Header right slot: filter (Windows), empty otherwise.
- Windows tab: 3-column live grid, every workspace, scrolls; scroll shadow at the clipped edge. Card: pick key 1-9 (cards 10+ unbadged), state tag (Visible / Other workspace / Minimized), icon, title (13 px, 2 lines), app_id · WS n (muted text). Requesting app's windows last, tag "App asking", dashed border, never preselected. Excluded: hatched thumbnail with a solid glass pill "Hidden from capture / Rule: <name>", not selectable. Label row note: shared windows keep streaming when hidden.
- Empty states: filter miss "No windows match "foo"" + Clear filter / Share a screen / Draw a region; zero windows "No windows open: share a screen or region instead" + the two tab buttons; only excluded windows: same plus "n windows are hidden by rules".
- Screens tab: displays to scale with live thumbnails and number badges, captions name · mode · HDR chip. "Or share part of a display": Ultrawide center (U, chips 16:9 center / Left half / Right half), Virtual screen ("Not available yet"). One selection across display tiles and cards; primary button names it ("Share DP-1", "Share 16:9 center").
- Identify: big numeral + connector on every output for 2 s.
- Right column: "What <App> sees" preview (exclusions, cursor, crop applied); Source (full title) / Size / Color (info icon tooltip on HDR outputs); Stream size (screens); Hide cursor; Max frame rate; On resize (windows); Switch source later; Show capture border; read-only "Notifications hidden · change in panel"; "Always hidden: n rules" row.
- Footer: Remember segmented This time / While app runs / Until I revoke (hidden when persist not allowed or no frontend app_id), key hints, Cancel [Esc], primary "Share …" [Enter].
- Keyboard: Ctrl+1/2/3 tabs; bare 1-9 picks an item in the current tab; arrows move; `/` filter; Tab grid → options → footer; Space toggles; Enter shares; Esc clears filter, else cancels (region: back).
- States: selected = accent-soft tint + 1.5 px inset accent ring; focus = 2 px accent-text outline, 2 px offset; hover = 9% neutral overlay. Pick-key pill: accent fill only when selected.

Region overlay:
- Scrim 55% (dark) / 48% (light) outside the rectangle, inside undimmed. Thirds grid only while dragging. Snap guide and "Snapped to <window> <edge>" chip against the snapped edge, only at the snap moment, fade after 400 ms.
- Size pill above the rectangle, right-aligned, opaque glass; flips below when no room. Loupe 24 px diagonal from the pointer, flips quadrant near edges, hides after 1 s idle or while typing in W/H/X/Y; crosshair hotspot = readout = loupe center. Readout second line: "[W] picks <toplevel under pointer> WxH".
- Toolbar row 1: aspect, W ⛓ H (derived field gray when locked), X Y, Pin to <window> and Snap as toggles (tint + inset ring = on), Last, Back [Esc], Share region [Enter]. Row 2: key hints, shown on first use only.
- Under 64x64: rectangle, pill and W/H in danger hue, "Too small · min 64 × 64", Share disabled.
- Cross-output drag (after multi-output): clamped at the output edge, danger dashed edge and notice "Stopped at the DP-1 edge. A region stays on one display".

## Sharing indicator (panel)

- LIVE chip: 54 px rose (`--rec`) tile above status group, broadcast icon, "LIVE", panel badge for count (15 px accent circle). Open: 1.5 px inset ring. Visible while any capture session exists, including direct ones.
- Popover (xdg_popup, 332 px like the drawer, notch at chip): header "Sharing", "n apps", Stop all. Every session row: live preview (portal large, direct mini), app, source, Details ▾ (transport, format, ms/frame, viewers); summary line "live 12m 41s · 60 fps · 964 × 556 · cursor shown" (mono elapsed, secondary); actions Pause / Switch source / Stop, disabled when the protocol cannot do it (direct: Pause and Switch source disabled, tooltip).
- Extra PipeWire consumers on a node: listed under the row as "Other viewer" with Stop.
- Section "Hidden from streams": Notifications toggle (the one global setting), Sensitive apps (rules ›), Private mode toggle ([Super][Shift][P]). Footer: Saved permissions · n ›.
- Saved permissions (drill-in, same width): grants with the three Remember wordings; Revoke (neutral, row hover/focus only) → 5 s undo snackbar; rules with mode dropdown (Mask ▾) and trash on hover; + Add rule; Direct capture Ask/Allow/Deny.
- Data and controls over `wm_panel_v1` capture events/requests (wm owns the session list).

Capture ring: 2 px rose ring, 1 px dark gap, 1 px rose ring, all inset. Focused + shared: amber focus outline outside, capture ring inset. Tab: 22 px rose pill "● <App> sees this [Super][Shift][S]", right-aligned, hanging above the top border; tucks inside the top-right corner when the window touches the output top. Never over the title.

Tab keycaps show the current `share switch` binding; omit them when unbound.

## Keybinds and actions

New `wm_core::action::Action` variants, keybind names, defaults:

| Action | Default | Effect |
| --- | --- | --- |
| `share switch` | Super+Shift+S | picker in switch mode for the newest switchable session |
| `share private` | Super+Shift+P | toggle private mode (still card on all streams) |
| `share stop` | Super+Shift+X | stop all sessions |
| `screenshot` | Print | picker in screenshot mode |

## Config proposal (`## Config` grammar)

```
screenshare {
    direct        = ask        # ask | allow | deny: ext-image-copy-capture and wlr-screencopy clients
    max-fps       = auto       # auto | 15..240
    resize        = fit        # fit | resize
    stream-size   = auto       # auto | native | half | 1080p   (auto: half above 3840 px wide)
    border        = yes
    hide-notifications = yes   # global; picker shows it read-only
    remember      = ask        # ask | never: never hides the Remember control
    keepalive     = off        # off | <duration>: resend last buffer while idle
    exclude password-managers { mode = mask }       # preset: mask only
    exclude notifications     { mode = mask }       # preset: layer namespace notifications
    exclude { app-id = org.keepassxc.*  mode = mask }
    exclude { title = *Private Browsing* }          # title rules: mask only
}

app obs {                      # share-direct matches the executable basename
    share-direct  = allow
}

app com.obsproject.Studio {    # portal options match the frontend app id
    share-dmabuf  = yes        # offer udmabuf DmaBuf pod to this app (GPU-texture consumer)
    keepalive     = 1s
}
```

- `exclude` match keys: `app-id`, `title`, `layer` (namespace); `*` at either end. Modes: `mask` (fill); `blur` (frost, app-id rules only, cosmetic). Topmost excluded surfaces are hidden for real (underlay save).
- Picker and region overlay colors come from the panel `theme { }` block (same tokens).
- Grants are state, not config: `$XDG_STATE_HOME/stilra/share-grants` (mode 2 only).

## Architecture

Processes:
1. `wm`: all pixel work. `packages/wm/wm/src/capture/` (session, source, target, ring, copy, window, cursor, exclude, underlay, policy; each < 300 lines). One handler per file: `handlers/capture/image_capture_source.rs`, `handlers/capture/image_copy_capture.rs`, `handlers/shell/foreign_toplevel_list.rs`, `handlers/capture/wlr_screencopy.rs`, `handlers/capture/share.rs` (wm_share_v1).
2. `packages/wm/wm-portal` (`wm-portal`): D-Bus backend, PipeWire producer I/O, picker UI, grants, app scopes. Single epoll thread. Reads slot pixels only for thumbnails, screenshots and PickColor.
3. `libs/pipewire`: pure codec and state machine (POD encode/decode, native protocol v3 messages, core/client-node state, activation layout view over caller-supplied atomic accessors). No fds, no syscalls, `#![forbid(unsafe_code)]`, depends on nothing. Panel volume reuses it.
4. `panel`: LIVE chip and popover.
5. Stock `xdg-desktop-portal` 1.22 frontend, PipeWire + WirePlumber daemons (unmodified).

Unsafe: only `libs/sys`. New safe wrappers: `ancillary` (sendmsg/recvmsg SCM_RIGHTS), `eventfd`, `peercred` (SO_PEERCRED + `/proc/<pid>/exe`), `SharedMapping` (mmap of foreign memfd; safe atomic u32/u64 load/store at bounds- and alignment-checked offsets). Existing: `memory` (memfd, seal, Mapping), `dmabuf` (Udmabuf, sync), `vk`. No libpipewire, no dlopen of it. `wm-portal` (binary) -> `stilra-sys`, `stilra-pipewire`, `stilra-dbus`, `stilra-raster`, `stilra-font`.

### Launch and registration

- wm spawns `wm-portal` at startup, before accepting clients (`session/spawn.rs` sibling-exe pattern), passing a private `WAYLAND_SOCKET`. Only that connection sees `wm_share_v1`. The portal claims `org.freedesktop.impl.portal.desktop.wm` first, then sends `wm_share_v1.ready` to reset respawn backoff. SIGCHLD: respawn with backoff (1 s, 2 s, 4 s, max 30 s).
- D-Bus `.service` is a fallback: `Exec=wm-portal --ensure`. `--ensure` binds `wm_share_launcher_v1` on public `$WAYLAND_DISPLAY`, sends `ensure_portal`, then blocks on `NameOwnerChanged` until the name has an owner (timeout 5 s, exit 1 on timeout) and exits 0. Activation never sees a child exit before the name exists.
- Portal startup: claim name; `UpdateActivationEnvironment` and systemd `SetEnvironment` with `XDG_CURRENT_DESKTOP=wm`, `XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY`, `NIXOS_OZONE_WL=1`, `ELECTRON_OZONE_PLATFORM_HINT=auto`; then `TryRestartUnit xdg-desktop-portal.service` once if its environment lacked `XDG_CURRENT_DESKTOP=wm`.
- wm sets the same variables for all children. Without `XDG_SESSION_TYPE=wayland` Electron/Chromium use XWayland and libwebrtc's X11 capturer (Wayland windows black).
- Only `start` commands get app scopes. wm sends `scope_request(pid, desktop_id)` for the escaped `app` label; the portal calls `StartTransientUnit` with `PIDs` for `app-wm-<desktop_id>-<n>.scope`. Requests drop while the portal is unavailable. `terminal` and `launcher` stay unscoped.
- Shipped files (`packages/wm/wm-portal/data/`):
  - `wm.portal`: `[portal]`, `DBusName=org.freedesktop.impl.portal.desktop.wm`, `Interfaces=org.freedesktop.impl.portal.ScreenCast;org.freedesktop.impl.portal.Screenshot;org.freedesktop.impl.portal.GlobalShortcuts`.
  - `wm-portals.conf`: `[preferred]`, `default=kde;gtk`, `org.freedesktop.impl.portal.ScreenCast=wm`, `org.freedesktop.impl.portal.Screenshot=wm`, `org.freedesktop.impl.portal.GlobalShortcuts=wm`. Default list = installed backends (here: kde).
  - `org.freedesktop.impl.portal.desktop.wm.service`: `[D-BUS Service]`, `Name=org.freedesktop.impl.portal.desktop.wm`, `Exec=<bindir>/wm-portal --ensure`.
  - `nixos.nix` snippet: `xdg.portal.extraPortals = [ wm ]`, `xdg.portal.config.wm = { default = [ "kde" "gtk" ]; "org.freedesktop.impl.portal.ScreenCast" = [ "wm" ]; "org.freedesktop.impl.portal.Screenshot" = [ "wm" ]; }`.

### Protocols

Public Wayland globals wm adds:
- `ext_image_capture_source_v1`: `ext_output_image_capture_source_manager_v1`, `ext_foreign_toplevel_image_capture_source_manager_v1`.
- `ext_foreign_toplevel_list_v1`: not advertised under `direct = deny`; under `ask` the list stays empty until the client is allowed; excluded toplevels never listed.
- `ext_image_copy_capture_manager_v1` incl. cursor sessions; shm and linux-dmabuf buffers; damage, presentation_time.
- `zwlr_screencopy_manager_v1` v3: adapter over the same core.
- Both adapters track wm damage per client `wl_buffer`. ext also includes the client's `damage_buffer`.
- `wm_share_launcher_v1.ensure_portal` ensures the portal runs; it grants no access.

Private `packages/wm/wm/protocols/wm-share-v1.xml` (portal connection only):
- Sources: `output_source`, `toplevel_source`, output-local logical `region_source` (optional window pin), `ultrawide_source`, `switchable_source`. `thumbnail_source` ends with the picker. `still_source` supplies one native frame for Screenshot, Print or PickColor. Both omit the capture ring, LIVE entry and trace.
- `create_session`: wm sends `constraints`, `format` and `modifier` offers, `policy`, then `done(serial)`. Masks are plain `uint` values.
- `buffer_pool` echoes the latest `done` serial and selects slot count, format, modifiers, memory and maximum size. The pool emits `slot_memfd` or `slot_dmabuf` per offered memory type, then `done`; stale serials get `alloc_failed`.
- Pool `capture(slot)` arms a slot. wm sends up to 16 `damage` rects (overflow: one bounding box), then `ready` with crop, timestamp and sequence, or `capture_failed`.
- Metadata mode: `cursor` reports position and image serial; `cursor_image` supplies the sprite.
- Session requests: `refresh` marks all slots fully damaged, `retarget` changes source, `pause` toggles pause, `stop` ends the session. Manager `set_private` applies to every stream.
- `get_picker`: `output` and `toplevel` events include geometry. Toplevel restore picks the match with highest `focus_serial`. Removal events and `last_region` update the picker; `done` ends each batch.
- wm sends `consent_request` (consent object, executable and source details), `picker_request` and `scope_request`. The portal replies to consent with `answer`.
- Portal → wm: `viewer_added`, `viewer_removed`, `transport`, `grant`, `grant_removed`. wm relays panel actions via `stop_viewer`, `picker_request` and `revoke_grant`.

`wm_share_v1` v2 (GlobalShortcuts): `bind_shortcut(session, id, trigger)` registers wm combo text (`ctrl+alt+a`), `unbind_shortcuts(session)` drops a session's. wm answers `shortcut_status(session, id, bound)`: 0 for an unparsable trigger, a wm key bind on the combo (wm wins) or a combo another portal shortcut holds. `shortcut_activated(session, id, time, pressed)` follows each press and its release. An old wm advertises v1: the portal binds nothing.

`wm_panel_v1` carries sessions, stats, viewers, grants and panel controls (panel spec).

D-Bus (portal side, impl interfaces):
- Caller check: every impl.portal method call must come from the current unique-name owner of `org.freedesktop.portal.Desktop` (GetNameOwner at start, refreshed on NameOwnerChanged). Any other sender: `org.freedesktop.DBus.Error.AccessDenied`.
- `org.freedesktop.impl.portal.ScreenCast` version 6: CreateSession, SelectSources, Start; AvailableSourceTypes = MONITOR|WINDOW (VIRTUAL after multi-output); AvailableCursorModes = 3 (Hidden|Embedded) until Metadata ships in S15, then 7.
- `org.freedesktop.impl.portal.Screenshot` version 3: Screenshot (PNG `file://` uri, `target` option), PickColor (region loupe), AvailableTargets matching the picker tabs.
- `org.freedesktop.impl.portal.GlobalShortcuts` version 1: CreateSession, BindShortcuts, ListShortcuts; signals Activated, Deactivated (ShortcutsChanged not sent yet).
- `org.freedesktop.impl.portal.Request` (Close) at each handle; `org.freedesktop.impl.portal.Session` (Close, Closed) at each session handle.
- Start replies only after core BoundProps supplies the node's global id and `object.serial`. Results: `streams a(ua{sv})`: node_id = bound global id, `pipewire-serial` t = `object.serial`, `position` (ii), `size` (ii), `source_type` (WINDOW for toplevel; MONITOR for output, region, ultrawide, switchable unless app requested VIRTUAL), `mapping_id`; plus `persist_mode` = min(requested, user choice), 0 when Remember is hidden. Include `restore_data` only for nonzero modes.

### Grants and restore_data

- Frontend owns tokens: mode 1 = transient token bound to the app's bus lifetime; mode 2 = PermissionStore table `screencast`. Backend never tracks app lifetime.
- restore_data `("wm", 2, v)`; v = `a{sv}`: `grant` s (32 lowercase hex digits), optional `label` s. The source is read from the grant entry, never from the blob. Unknown vendor/version, missing id, or id not in grants for this app key: picker.
- Grant key: frontend-supplied app_id only (from scope or Flatpak). Empty: Remember hidden, persist_mode 0. No toplevel app_id fallback.
- Grant store: mode 2 entries in `$XDG_STATE_HOME/stilra/share-grants` (id, app key, source, options, last used); mode 1 entries in portal memory only (portal restart → picker, fail closed).
- Revoke and Forget delete the grant, then use PermissionStore `List` and `Lookup` to find matching `screencast` tokens and `DeletePermission` for the app key. Old tokens reopen the picker.
- Per-app default (last choice) only preselects in the picker.

### PipeWire production (portal)

Spec in decision 0004; each step has a fake-daemon test.
- Connect `$XDG_RUNTIME_DIR/pipewire-0`. Native protocol v3, core 4, client 3. Core.Hello, Client.UpdateProperties, CreateObject `client-node` v6. Props: `media.class=Video/Source`, `node.name=wm-share-<id>`, `node.description=wm: <source>`, `node.driver=true`, `node.dont-reconnect=true`, no `node.autoconnect`.
- Version gate: Core Info version must equal `1.6.11`; activation `server_version` must match the pinned ABI. Write the matching `client_version`. Mismatch stops the stream with reason `version` and shows “PipeWire version not supported”.
- Core `AddMem` registers memory blocks. Client-node `Transport` supplies read/write fds and an activation range in a block. `SetActivation` supplies a peer id, signal eventfd and range in an `AddMem` block; fd -1 removes the peer.
- `PortUpdate` sets `SPA_PORT_FLAG_CAN_ALLOC_BUFFERS` and `LIVE`. On `PortUseBuffers` with `SPA_NODE_BUFFERS_FLAG_ALLOC`, reply with `PortBuffers` carrying wm slot fds. Missing ALLOC is a stream error.
- EnumFormat (formats BGRx first; BGRA only when the copy forces alpha 0xFF; no RGBx/RGBA; xRGB_210LE later for PQ):
  - MemFd pod (always): video/raw, fixed stream size (a range lets OBS-style consumers fixate their own default), framerate 0/1, maxFramerate 1..output Hz.
  - DmaBuf pod (only `share-dmabuf = yes` apps, `/dev/udmabuf` usable): same plus modifier Long `MANDATORY|DONT_FIXATE` {LINEAR}.
- Modifier fixation: Format arrives with unfixed modifier → choose, check allocation → re-announce EnumFormat (fixed-modifier pod first, then fallback pods) → final Format → Buffers. Modifier failure from consumer → drop that pod, re-announce.
- Buffers, one param per format: DmaBuf format → dataType `1<<DmaBuf`, blocks = planes; MemFd format → `1<<MemFd`, blocks 1. 4 buffers (min 2, max 8), size/stride of max size.
- Meta: Header (pts, seq, CORRUPTED on drop), VideoCrop (content rect each frame), VideoDamage (<= 16 rects; more → bbox), Cursor (Metadata mode, S15; size = `spa_meta_cursor` + `spa_meta_bitmap` + 256x256x4). Cursor-only motion in Metadata mode: header + cursor meta, chunk size 0, no pixel copy.
- Driver cycle (activation `driver_id` equals own node id): set each target to NOT_TRIGGERED and `pending = required`. Fill the position clock, set own status TRIGGERED and `signal_time`, publish the slot with HAVE_DATA. Atomically decrement each target’s `pending`; at zero, CAS NOT_TRIGGERED to TRIGGERED, then stamp and signal on success.
- Transport readfd ends the driver cycle; writefd is never needed (libpipewire writes it only for the profiler). Pong after PortUseBuffers waits for PortBuffers. Keep the newest queued slot, release the older one; a fill repeating the delivered pts is dropped. A follower publishes on readfd wakeup and triggers targets without self-triggering.
- Mixes: one allowed mix (first link, the portal-restricted consumer). Extra mixes get no buffers and show in the popover as "Other viewer" with Stop.
- Pause/Suspend: buffers cleared in the graph; portal keeps wm slots and re-sends them on the next negotiation, no wm realloc.
- Send `refresh` on PipeWire Start. New pools, retargets and state changes also fully damage every slot.
- ABI: `pw_node_activation` lives in private `src/pipewire/private.h`, not installed headers. Transcribed from the 1.6.11 source tarball (commit recorded in decision 0004); offsets asserted in tests; hardware-test step after each nixpkgs PipeWire bump.

### Buffer path

Ring slot = sealed memfd sized for the source's max (output size for Resize windows and pinned regions, stream size otherwise; memfd pages commit on first write). Udmabuf wrap only for `share-dmabuf` apps. Allocated at `buffer_pool`, never per frame. Each slot accumulates damage since its last write; `ready` copies the union and sends VideoCrop. Renegotiate only when content outgrows max.

Slot reuse never blocks: a slot (or client linux-dmabuf buffer) is reused only when its dmabuf fd polls POLLOUT (or its `DMA_BUF_IOCTL_EXPORT_SYNC_FILE` WRITE fence, registered in `dma_poll`, signalled). Busy = "no free slot: skip". `dmabuf::sync_start/end` only after that, so they never wait.

Target trait (`capture/target.rs`): `damage_accumulate(rects)`, `begin(slot) -> rows`, `end(slot)`; software copy and later Vulkan blit share session and ring.

Software renderer (now):
- Hook: after the frame is handed to the backend (KMS commit submitted; headless after compose) and before `dirty.clear()`.
- Copy runs on the existing `Pool`, async. The next compose waits only before writing a `frame` row band the copy has not finished (per-band progress counter). Input handling is never delayed by the copy.
- Output source: damaged rects of `State.frame` into the slot.
- HDR outputs: `hdr_surface` paths `direct`/`copy`/`over` write `output_color`, not `frame`. While an output or region capture covers an HDR output, HDR surfaces intersecting the source are forced onto `fallback` (tone-mapped into `frame`). Cost measured in bench.
- Region/ultrawide: same, clipped and translated. Pinned region follows toplevel rect each frame.
- Stream size half/1080p: box-filter pass replaces the copy.
- Window source: composite toplevel tree (root, subsurfaces, popups by `stack_root`, cropped to window geometry) from `Surface.pixels` with compose blend routines, letterboxed when Fit. HDR/10-bit surfaces through `hdr_surface` tone-map. Damage = union of tree commit damage.
- Window source correctness: shm import (`handlers/surface/shm.rs` `scatter_rows`) writes the visible span straight into `frame` and skips it in the shadow. While any surface in a captured tree has `captured = true`, import goes to the shadow first, then compose copies to `frame`.
- Captured hidden toplevels: frame callbacks and presentation feedback at stream rate; never `suspended`.
- Exclusions: underlay save for topmost excluded content (capture ring and tab, wm overlays, portal layer surfaces, notification layer when hidden): before drawing it, stash `frame` rows under its rects into a preallocated per-output scratch; the copy patches those rects from scratch (true hide). Mid-stack excluded windows: mask (fill) or blur after copy. Old and new rects into every slot's damage on move, resize, unmap.
- Cursor embedded: re-copy area under old cursor, blend sprite at new position; old + new rects into every slot's damage. Pointer-only motion = cursor-only frame, rate-capped.
- Direct-present: while an output or region capture is active on an output, that output uses the composed path. Window capture unaffected.

GPU renderer (decision 0003): ring slots are wm-allocated VkImages exported as dmabuf with the consumer's modifier, or Vulkan-imported memfds for MemFd consumers. One blit/compute pass (crop, scale, tone-map, cursor, mask). Render fence attached with `DMA_BUF_IOCTL_IMPORT_SYNC_FILE`, or SPA_META_SyncTimeline + SPA_DATA_SyncObj with consumers offering it; consumer read fences checked before reuse (radv does not implicitly sync non-WSI memory). CPU never reads GPU memory.

HDR → SDR: default stream BGRx sRGB. Opt-in later: consumer negotiating xRGB_210LE + PQ gets `output_color.pixels`.

### Pacing

- wm fills an armed slot immediately from the current composed frame if damage is pending. Otherwise it waits for the next compose with source damage or embedded cursor motion. wm adds no timers.
- Only the portal paces capture. It delays `capture` to min(user max fps, negotiated maxFramerate, output Hz), using a one-shot timer only while throttling. Damage accumulates per slot.
- No free slot: skip, never block or allocate.
- Static content: 0 frames, 0 wakeups in wm and portal. Keepalive only when configured.
- Thumbnails: 2-4 fps, only while picker open, max 320x200 each.
- New epoll tokens: wm Pool completion only while a copy is in flight; GPU path one per pending fence; dmabuf slots one `dma_poll` fd while busy. Portal: D-Bus, Wayland, PipeWire socket, eventfds, one timerfd.

## Performance targets

| Metric | Target |
| --- | --- |
| Not sharing | 0 added work per frame beyond one empty-list check; portal blocked in epoll, 0 wakeups |
| On-screen input→frame p99, capture on vs off | <= +0.05 ms, typing and full damage (async copy) |
| Copies per frame | 1 write by wm into shared pages; 0 in portal. Consumer: libwebrtc MemFd 1 memcpy (DmaBuf would be import + readback, so not offered); OBS DmaBuf opt-in 1 GPU import |
| wm CPU per frame, typing damage | <= 50 µs at 5120x1440 |
| wm CPU per frame, full damage | <= 1.5 ms 5120x1440 native, <= 0.5 ms half size, <= 0.4 ms 1920x1080 (Pool threads, off the main thread) |
| HDR fallback while capturing | measured: compose cost of forced `fallback` vs `direct` |
| Portal CPU per frame | <= 50 µs |
| Compose→consumer wake | <= copy time + 0.1 ms |
| Idle wakeups, static share | 0/s wm, 0/s portal |
| Ring memory | 4 slots x committed content bytes (5120x1440: 118 MB native, 29.5 MB half) |
| Portal RSS idle | <= 8 MB |

Bench (`just bench` scenarios): capture off vs on at 5120x1440@120 and 1920x1080: input→frame p50/p99 with typing and with full damage (video) plus input during copy; copy ns per damaged MB; CPU; wakeups/s; RSS; static-share idle; exclusion mask vs underlay save; HDR fallback forced vs not; slot reuse with a busy consumer (no main-thread block).

## Security and privacy

- Portal path: picker or a live grant id is the consent. Only the frontend's bus name may call impl.portal methods. Frontend's OpenPipeWireRemote limits the app to its node ids.
- `wm_share_v1`: only the wm-spawned portal's private socket. `wm_share_launcher_v1.ensure_portal` grants nothing.
- Direct globals (ext-image-copy-capture, wlr-screencopy, foreign-toplevel-list): `screenshare.direct` = ask (default) | allow | deny; precedence: exe-basename `share-direct`, saved `always` for the exe path, then `screenshare.direct`. Client identity: exe via `peercred` (toplevel app_id only shown, never trusted). Usability gate, not a sandbox (same-user processes can spoof).
- Ask: session created inactive; `consent_request`; dialog (Deny focused, Allow arms after 500 ms, never autofocused under typing); until answered, no frames. Deny: `stopped`. Portal unavailable or lost while asking: deny.
- Every session (portal or direct) and every extra PipeWire viewer appears in the LIVE popover; chip cannot be hidden while any session exists. Other local PipeWire clients can still link to the node; they get no buffers.
- Exclusions apply to every capture path including thumbnails and screenshots. Blur is cosmetic (frosted text can be read); presets and title rules use mask.
- Grants file holds random ids, app ids, output names, title globs; Revoke and Forget delete entries.
- Capture ring, tab, LIVE popover, picker, consent dialog are never captured (underlay save).

## Spec changes (contract slice)

- `docs/phase1.md`: new `## Screen sharing` (behavior above, linking here); `## Config` gains `screenshare { }`, `exclude`, `app` keys `share-direct`, `share-dmabuf`, `keepalive`; `## Keybindings` gains the four actions; `## Trace contract` rows:
  - `capture-session` `id=<n> src=output:<name>|toplevel:<id>|region:<x,y,w,h> via=portal|direct` — session created.
  - `capture-format` `id=<n> fmt=<fourcc> max=<w>x<h> mod=<hex>|shm` — buffers pooled or renegotiated.
  - `capture-frame` `id=<n> seq=<seq> rects=<k> crop=<w>x<h> copy-ns=<ns>` — `ready` sent.
  - `capture-idle` `id=<n>` — pending capture, no damage, nothing scheduled.
  - `capture-skip` `id=<n> reason=busy` — no free slot.
  - `capture-stop` `id=<n> reason=client|user|denied|source-gone|version|error` — session ended.
  - `capture-consent` `id=<n> exe=<path> answer=once|session|always|deny`.
  - Frame-callback behaviour for hidden captured toplevels in `## Presentation feedback`.
  - `## Session environment`: `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP`, `NIXOS_OZONE_WL`, `ELECTRON_OZONE_PLATFORM_HINT`; app scopes.
- `docs/decisions/0004-screen-sharing.md`: in-house PipeWire in a separate portal process; wm-allocated buffers; client-node v6 message set, driver cycle, fixation, version gate, pinned `private.h` commit.
- `docs/architecture.md`: `capture/`, `packages/wm/wm-portal`, `libs/pipewire`; dependency line `wm-portal` -> `stilra-sys`, shared crates; `stilra-pipewire` depends on nothing.

## Test strategy

Headless flows, no real daemons, no network:
- wm capture core: `tests/support` capture client over ext-image-copy-capture (shm). Output capture full then damage-only frames; pixels equal frame dump; region crop and pin (VideoCrop, no realloc); stream-size half; cursor embedded rects; exclusion mask; underlay save: capture ring and overlay pixels absent from stream; direct-present forced off while capturing; idle share emits `capture-idle`, no `capture-frame`, no timers; busy slot emits `capture-skip reason=busy` and never blocks.
- HDR: `--hdr on`, 10-bit fullscreen surface, output capture pixels equal the SDR tone-map.
- Window capture: visible, partly covered window streams pixels equal to its buffer; occluded, other workspace, minimized window still delivers frames; frame callbacks reach hidden captured surface; popups included; resize Fit keeps size.
- wlr-screencopy adapter: same assertions via screencopy client; per-buffer damage via `copy_with_damage`.
- Policy: `direct = deny` → `stopped`, foreign-toplevel-list absent; `ask` → `consent_request` to fake portal client, list empty until allowed; answer once/session/always/deny.
- wm_share_v1: fake portal client; `buffer_pool` returns memfds; damage events + `ready`; retarget keeps size; pause/private placeholder; window close placeholder; launcher spawn idempotent.
- stilra-pipewire (pure, no sockets): POD round trips; garbage fails closed; client-node state machine fed scripted daemon messages: handshake, Update/PortUpdate, core AddMem, client-node Transport/SetIO, SetActivation, SetActive(true), PortUseBuffers with ALLOC → PortBuffers, PortSetMixInfo (second mix refused), two-step modifier fixation, per-format Buffers dataType, Start/Pause/Suspend (slots kept), driver cycle writes (position, pending, status, signal_time), version mismatch → error. Activation and `spa_io_buffers` offsets asserted against constants from the 1.6.11 tarball.
- wm-portal I/O: in-process fake daemon on a socketpair through stilra-sys `ancillary`/`eventfd`/`SharedMapping`.
- Portal D-Bus: in-house bus from stilra-dbus test support; fake frontend owns `org.freedesktop.portal.Desktop` and calls CreateSession/SelectSources/Start; foreign sender gets AccessDenied; picker auto-answer via test hook; streams (node_id, pipewire-serial from core BoundProps, source_type); Request/Session Close; restore with live grant id → no picker; forged or revoked id → picker; empty app_id → no Remember; `--ensure` against fake bus activation exits only after the name appears.
- Picker UI: headless wm + portal; drive keys; assert trace and frame-dump pixel probes (selected vs focus ring, Ctrl+n tab switch, region scrim and minimum).
- Product timeouts (respawn backoff, Allow arming, toast, keepalive) via `WM_TEST_TIME_SCALE`.

Live only (`docs/hardware-test.md`): real PipeWire 1.6.11 daemon; Discord/Vesktop, Chromium and Firefox getDisplayMedia, OBS portal + wlrobs, Zoom (`zoomus.conf` `enableWaylandShare=true`, XDG_CURRENT_DESKTOP sensitivity), Teams, Slack; Electron apps on native Wayland (env vars); udmabuf DmaBuf with OBS on RX 7900 XTX; HDR output stream look; portal selection after login on NixOS; PipeWire version gate after each nixpkgs bump; bench at 5120x1440@120.

## Implementation slices

Contract first; each slice own worktree and branch. Done (merged): S0, S1, S5, S9 (D-Bus side only).

| Slice | Paths | Depends on |
| --- | --- | --- |
| S0 contract: `wm-share-v1.xml`, launcher XML, phase1 sections, trace rows, decision 0004, restore_data format, architecture deps | `docs/`, `packages/wm/wm/protocols/` | none |
| S1 capture core + output source + ext-image-copy-capture (shm, linux-dmabuf), async Pool copy, HDR fallback forcing, slot POLLOUT reuse, trace, flows | `packages/wm/wm/src/capture/`, `handlers/capture/image_capture_source.rs`, `handlers/capture/image_copy_capture.rs`, one-line hook in `render/hdr_surface.rs` | S0 |
| S2 ext-foreign-toplevel-list, toplevel source, off-screen window composite, `captured` shm import flag, hidden frame callbacks | `handlers/shell/foreign_toplevel_list.rs`, `capture/window.rs`, hook in `handlers/surface/shm.rs` | S1, wm-toplevel-mgmt |
| S3 cursor embed + cursor session, exclusions (mask/blur), underlay save, direct-present override | `capture/cursor.rs`, `capture/exclude.rs`, `capture/underlay.rs` | S1 |
| S4 wlr-screencopy adapter, per-buffer damage | `handlers/capture/wlr_screencopy.rs` | S1 |
| S5 stilra-sys wrappers: ancillary, eventfd, peercred, SharedMapping | `libs/sys/` | none |
| S6 wm_share_v1 + launcher: buffer pool (max size, VideoCrop), region/ultrawide/switchable/thumbnail sources, armed slots, portal spawn before clients, session env vars, scope requests, keybind actions | `handlers/capture/share.rs`, `capture/ring.rs`, `session/spawn.rs` hook, `core/action.rs` | S1, S0 |
| S7 direct-capture policy + consent, toplevel-list gating | `capture/policy.rs` | S1, S5, S6 |
| S8 stilra-pipewire codec + state machine + ABI pin tests | `libs/pipewire/` | S0 |
| S9 portal D-Bus: ScreenCast v6, Screenshot stub, Request/Session, caller check, grants (random ids), PermissionStore delete, env push, scopes, `--ensure` wait, registration files, nixos snippet | `packages/wm/wm-portal/` | S0, stilra-dbus |
| S10 portal streams: wm_share_v1 client ↔ PipeWire node I/O, capture pacing, MemFd, version gate, mixes | `packages/wm/wm-portal/` | S5, S6, S8, S9 |
| S11 picker UI + region tool + consent dialog | `packages/wm/wm-portal/` (picker module) | S6 data, stilra-raster, stilra-font |
| S12 panel LIVE chip + popover + saved permissions; `wm_panel_v1` capture events | `packages/panel/`, panel protocol | S6, panel |
| S13 DmaBuf opt-in: udmabuf pod, fixation, live OBS check | `packages/wm/wm-portal/`, `capture/ring.rs` | S10 |
| S14 Screenshot portal v3 + PNG encoder + Print | `packages/wm/wm-portal/`, `libs/image/` | S9, S6 |
| S15 later: virtual output, 10-bit PQ, Metadata cursor (AvailableCursorModes 7), Vulkan target | various | multi-output, GPU renderer |

Order: S0, S5 → S1, S8, S9 → S2, S3, S4, S6 → S7, S10, S11 → S12, S13, S14. First shippable: S1 (OBS direct). Discord/Chromium/Firefox: S10 + S11. Then optimization agent.

## Open points

- No external portal, not even as a stopgap (owner decision); discord and browsers wait for S10.
- Without a frontend app id (scope or Flatpak), Remember stays hidden.
