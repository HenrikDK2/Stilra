# Structure moves

Baseline: tracked files at `cd202f2d`. Counts include tests, fixtures and data, exclude new module declarations, and count a file again if a later commit moves its parent crate. Refresh counts after the app ports.

## Package roles

Use `packages/<role>/<component>/<crate>`. Keep component identity separate from directory role and keep Cargo crate names, binaries, features and installation paths stable.

| Destination under `packages/` | Current crates | Tracked files |
| --- | --- | ---: |
| `compositor/wm/` | `wm`, `wm-core`, `wm-display`, `wm-x11` | 468 |
| `shell/wm/` | `wm-wallpaper` | 16 |
| `shell/panel/` | `panel`, `panel-media`, `panel-system` | 93 |
| `shell/osd/`, `shell/lock/` | `osd`, `lock` | 26 |
| `portals/wm/` | `wm-portal` including `data/` | 144 |
| `tools/wm/` | `wm-calibrate`, `wm-bench` | 36 |
| `apps/files/` | Planned `files`, `files-core`, `files-ops` | 0 |

Keep the current flake boundary. `wm` ships compositor, wallpaper, calibration and portal registration. `panel`, `osd`, `lock` and future `files` each build and install on their own. `desktop` bundles them. Each product builds from its own crates and shared libraries, and communicates with peer products over protocols or D-Bus. Preserve current optional-program discovery and missing-program behavior. Bench stays developer tooling within the wm owner because it depends on wm-x11. Portal stays within the wm owner because it reads the compositor's launcher XML. Keep those existing private edges across role folders. Grouping by role must never allow edges between peer components or from libs into packages.

Use `libs/<layer>/<part>`. Layers describe purpose. Keep the existing dependency graph and feature gates.

| Layer | Parts | Tracked files |
| --- | --- | ---: |
| `platform/` | sys, os, input, keymap, scale, time | 195 |
| `protocol/` | dbus, panel-protocol, share-protocol, pipewire, wlclient | 125 |
| `toolkit/` | color, font, icons, image, raster, svg, ui | 154 |
| `services/` | backlight, bluetooth, config, desktop, login, mpris, network, pulse, upower | 53 |
| `facade/` | app | 4 |
| `support/` | test (dev only) | 7 |

## Source moves

Paths below are relative to each crate's `src/`. A module stem means its `.rs` and same-name child tree when present. Directory moves preserve their whole subtree. Use only the listed paths. Leave other modules at their existing paths.

### Compositor

| Destination | Move |
| --- | --- |
| `input/` | commands, cursor_theme, input_devices, pointer |
| `output/` | scale, state/{hotplug,output_scale,output_size,outputs} |
| `render/` | animation, effects/, gpu/ |
| `session/` | autostart, spawn, socket, state/idle |
| `config/` | overlay, notice |

Keep `main.rs` as startup and dispatch, `state` as shared state and surface lifecycle, `backend/` as device and host I/O, and `capture/` as the existing frame and session engine. Keep drag and XWayland policy separate. Move handler families within `handlers/`, with global registration and shared `staged.rs` and `protocol_trace.rs` at the root. Prefixes ending in `*` match file and directory stems.

| Directory under `handlers/` | Move |
| --- | --- |
| `surface/` | alpha_modifier, background_effect, color_management, color_representation, commit_timing, compositor, content_type, linux_dmabuf*, linux_drm_syncobj*, presentation, shm, single_pixel_buffer, subcompositor, subsurface_commit, tearing_control, viewporter |
| `seat/` | seat, cursor_shape, cursor_surface, input_lock, input_method, pointer_gestures, tablet, virtual_keyboard, virtual_pointer |
| `selection/` | data_control, data_device, dnd, dnd_grab, dnd_offer, ext_data_control, primary_selection, toplevel_drag, wlr_data_control |
| `shell/` | activation, decoration, foreign_toplevel*, layer_shell, positioner, shell, toplevel, toplevel_icon, toplevel_tag, xdg_dialog, xdg_foreign, xwayland_shell |
| `output/` | drm_lease, output, output_power |
| `session/` | idle_inhibit, idle_notify, security_context, session_lock, system_bell |
| `capture/` | image_capture_source, image_copy_capture, share, share_launcher, wlr_screencopy |
| `desktop/` | panel, workspace |

Rename the three same-name leaves on move: `seat/seat.rs` to `seat/core.rs`, `shell/shell.rs` to `shell/xdg_shell.rs` and `output/output.rs` to `output/globals.rs`. Preserve registration order, dispatch traits and hot-path ownership. Use module path changes and narrow re-exports where callers need the old path.

### Panel and portal

Treat these lists as the pre-port inventory. After reuse-wave-2b, drop paths removed by the port and put surviving app policy under its listed concern. Keep extracted code in its shared crate.

| Crate and destination | Move |
| --- | --- |
| Panel `rail/` | app_menu, app_tip, dock, icon_idle, pin, rail_actions, widgets |
| Panel `rail/paint/` | paint/{app_menu,dock_icon} |
| Panel `dashboard/` | calendar, details, drawer, live, popup |
| Panel `dashboard/paint/` | paint/{calendar,card,detail,drawer,live} |
| Panel `render/` | blur, buffer, damage, paint.rs, scale, screen, sync, text |
| Panel `session/` | desktop, protocol |
| Panel `status/` | clock, providers, services, paint/status |
| Panel `config/` | config.rs as mod.rs, plus default.conf |
| Portal `session/` | environment, scope, systemd, ensure |
| Portal `dbus/` | bus, frontend, portal |
| Portal `capture/` | capture.rs as messages.rs, plus pipewire/, slot, stream/, streams |
| Portal `compositor/` | protocol, wm |
| Portal `permissions/` | grants, revoke |
| Portal `config/` | default.conf and its include path in the portal loop |

Keep panel `main.rs` and `input` as wiring and input routing. Keep portal `main.rs`, `lib.rs`, and the `screencast`, `screenshot`, `shortcuts` and `picker` family entry points. Preserve the portal library's public paths used by tests.

## Commit order and checks

Start-now means no source ownership overlap with the two app waves. Land shared architecture or lint-file edits serially. Package roles wait for both waves because Cargo and lint discovery are shared. Source slices may land independently before their corresponding package moves. Each row is one commit. Estimates describe extra check work beyond the full check. Warm and cold indicate expected build-cache reuse, with no timings measured.

| Slice | Gate | Files moved | Risk | Extra check cost |
| --- | --- | ---: | --- | --- |
| 1. Compositor concerns | Start now | ~67 | Medium, Rust visibility and dispatch | Warm, named input/output/render flows |
| 2. Compositor handler families | Start now | 97 | High, protocol registration, macro imports and XML | Warm, named protocol and capture flows |
| 3. Panel concerns | After reuse-wave-2b | ~59 | Medium, default config and UI dispatch | Warm, panel flows |
| 4. Portal concerns | After reuse-wave-2b | ~45 | Medium, picker seam and request routing | Warm, portal flows |
| 5. Package roles and owner lookup | After both waves | 783 | High, crate ownership, XML and install paths | Cold, flake component builds and desktop bundle |
| 6. Library layers | After both waves and slice 5 | 538 | High, workspace-wide path changes and shader/fixture discovery | Cold, workspace and flake rebuilds |

Use `git mv` and only path, module declaration, visibility and import changes needed to keep existing callers working. Update architecture paths last in each commit. Keep behavior, tests, protocol XML content, lockfiles, traces, event order and render/input work intact. Review rename detection and changed hunks before commit.

For slice 5, switch Cargo member globs, workspace dependency paths and portal data exclusion together. Update scanner paths relative to crate manifests and Rust include paths relative to their source files. Change `scripts/checks/check-crates.py` to validate the role and component prefix, then derive the package owner from the component. Treat early layouts and unknown roles as invalid after the atomic move. Keep `TEST_ONLY` keyed by crate names with its current entries and keep cross-component include checks. For slice 6, update the libs glob and dependency paths while retaining a single shared library owner.

Search tracked paths and literal references in each slice. Check `.justfile` recipe inputs, flake post-install portal paths and planned files stub, shell/CI entry points, benchmark imports and fixture roots, `scripts/checks/shaders`, `python-format-files`, `quality-baseline` and `line-limit-exempt`. Move baseline paths with their files. Check documentation and AGENTS.md path examples and fix stale links. Keep existing recipe names and flake attributes.

Run `nix develop -c just check` at each commit, with headless flows only. For path splits, exercise the affected existing flows and verify the graph and include lint. For package moves, also run `nix build --no-link .#wm .#panel .#osd .#lock .#desktop` and inspect standalone binaries, portal registration and the panel wrapper. Use the existing `missing-components` flow to verify wm starts with peers absent. Finish with the full check after any final rebase that changes the tested tree.
