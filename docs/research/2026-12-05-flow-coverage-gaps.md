# Phase 1 flow coverage gaps

Baseline `e1dabf7a`. References are line numbers in `docs/phase1.md` at that revision. Nearby flows or test families are given as cross-references. The gaps concern specific outcomes within a line, even when other outcomes on that line have coverage. Hardware-only and resource measurements are called out separately.

| Section | Line → missing assertion | Nearby coverage | Status |
|---|---|---|---|
| Behavior | 12 → Popup grab keeps keyboard focus fixed while the real pointer moves over a different toplevel. | `focus_flows`, `touch-popup` | Closed by `touch-popup` |
| Config | 20 → Standalone component startup creates its own default block and preserves other blocks. | `default-config-file`, `companion_flow` | Closed by `default-config-file` |
| Config | 100 → Unmapping a client releases its held pass keys. | `config_flow`, XWayland key rules tests | Closed by `global-keys` |
| Config | 145 → Banner switches glyph scale above 2560 px and wraps within 70% of the output. | `config_flow.banner` | Closed by `invalid` |
| Keybindings | 170–171 → Super+0 selects workspace 10 and Super+Shift+0 sends a window there while retaining the current workspace. | `layout_flow`, `outputs-workspaces` | Closed by `layout` |
| XWayland | 187 → Killing the primary selection owner clears the selection. | `primary-select`, `primary-independent`, `primary-control-ext` (explicit clear) | Closed by `primary-select` |
| Session environment | 195 → Scope requests are held until ready, capped at 64; starts during portal downtime leave no deferred scopes. | `wm-portal/tests/flows/wm.rs` tests portal-side scope translation | Closed by `share-launch` |
| Floating | 214 → Withheld resize ack prevents a second resize configure while pointer motion continues. | `layout_flow`, `pointer_flows` | Closed by `floating` |
| Translucency | 243 → Duplicate background effect object is rejected without disturbing other clients. | `background_effect_flow` covers region updates and destruction | Closed by `background-blur` |
| Wallpaper | 264 → Random selection avoids consecutive repeats and an exhausted directory falls back to solid color. | `wallpaper_flow.slideshow` | Closed — fixed the final prepared frame losing its paint deadline |
| Animations | 290 → Close during drag or direct presentation removes the frame without a closing snapshot. | `animation_flow`, `kms_scanout_flow` | Closed by `animations` |
| Panel | 346 → Panel stays usable when a peer owns the notification name and takes over when that peer exits. | `panel_flow`, `panel_devices_flow`, `companion_flow` | Closed by `panel-notification-pixels` |
| Panel | 357 → Track change resets playback title pagination to page one. | `panel_rail_flow`, `panel_dashboard_flow` | Closed by `panel-media-title-pages` |
| OSD | 366 → Initial locked Caps Lock state sync opens no popup. | `osd-caps-key` | Skipped — initial state comes from a real evdev LED query on KMS |
| Files | 412 → Per-folder view and sort survive a process restart and old entries are evicted at 512. | `files_flow`, files component tests | Pending implementation — no files executable in the workspace |
| Backends | 440 → A real KMS session restores the previous HDR property values on exit. Hardware acceptance. | `kms_hdr_flow` exercises the property plan | Skipped — requires real KMS hardware |
| HDR | 451 → An unreadable timezone falls back to UTC for the schedule. | `color_night_flow` | Closed by `color-night-schedule` |
| Calibration | 457 → SDR patterns present the preview-only message. | `calibrate_flow` samples frame pixels and checks config preservation | Closed by `calibrate` |
| Performance rules | 467–468 → Steady-state key/commit allocation and disabled trace overhead. Measurement or instrumentation. | `bench_flow` | Skipped — resource measurement |
| Linux DMA-BUF / Explicit sync | 481 → Release point stays unsignaled while a copy still reads a retired buffer. | `syncobj_flow`, `kms_scanout_flow` | Skipped — requires a DRM timeline and control of an in-flight copy fence |
| Color management | 485 → Unsetting a surface description on commit restores SDR sRGB. | `color_sdr_flow`, `output_color_flow` | Closed by `color-management` |
| Screen sharing | 499 → Portal crash retries with increasing backoff and resets it after ready. | `policy-portal-lost` verifies pending consent denial | Closed by `policy-portal-lost` |
| Screen sharing | 513 → Removed output produces closed card and its return resumes the same portal stream. | `share-sources` | Closed — fixed canvas resize stopping portal streams |
| Screen sharing | 519 → Seventeenth direct session gets stopped and a new one works after a slot frees. | `policy_flow` | Closed by `policy-rule` |
| Screen sharing config | 128, 134 → Notification toasts are held until the last capture ends. The reload bullet explicitly describes the hold as pending. | `screenshare-config` checks the flag in the portal config event | Pending implementation — see screenshare reload spec |
| Restore data | 537 → An app's prior source is preselected but still requires confirmation. | `wm-portal/tests/flows/restore.rs`, `grants.rs` | Pending implementation — picker has no per-app last choice; live grants already restore without it |
| Scale | 554 → A client already bound to wl_output gets updated geometry, mode, scale and done after position-only reload. | `multi_output_scale_flow` | Closed by `outputs-wallpaper` |
| Outputs | 577 → A live direct output session stops when its output is removed. | `outputs-hotplug`, `capture-window-gone` | Closed by `outputs-hotplug` |
| Outputs | 577 → A live direct output session stops when its surviving output moves to another canvas rectangle. | `outputs-hotplug`, `multi_output_scale_flow` | Closed by `outputs-hotplug` |
| Tearing control | 582 → Turning allow-tearing off on reload reinstates vsync for an already-fullscreen async client. | `planes_flow`, `content-type` | Closed by `content-type` |
| Cursor shape | 586 → An unknown shape raises `invalid_shape` and the client's teardown resets to the default arrow. | `cursor-shape`, `cursor_leftovers_flow` | Closed by `cursor-shape` |
| Input devices | 602 → Touchscreen disconnect cancels that device's live contacts. | `input-touchscreen` checks cancellation on a dropped report | Skipped — touchscreen removal uses real KMS input hotplug; fake hotplug only handles mice |
| Input lock | 612 → A second live pointer constraint on the same surface raises `already_constrained`. | `pointer_flows` | Closed by `pointer-constraint` |
| Session lock | 616 → Reject duplicate output or role misuse and leave the session locked after the resulting disconnect. | `session-lock-crash`, `session-lock-outputs` | Closed by `session-lock-crash` |
| Session lock | 623 → Missing password helper displays the error and keeps the session locked. | `session-lock-password` uses a fake helper | Closed by `session-lock-password` |
| Input methods | 633 → A real IM client disconnect frees the seat so a different process can bind and receive activation. | `input-method`, `text-input-focus` | Closed by `input-method-disconnect` |
| Activation | 641 → A token older than the scaled ten-second deadline marks the toplevel urgent without moving focus. | `activation` checks valid, invalid and reused tokens | Closed by `activation` |
| Toplevel icons | 645 → Toplevel teardown drops the stored icon with the window. | `toplevel-icon` checks setting and replacing icons | Closed — fixed stale icons surviving toplevel teardown |
| Presentation feedback | 651 → A synchronized child's FIFO wait is ignored. | `timed-tree`, `fifo` | Closed by `timed-tree` |
| Small protocols | 659 → Disconnecting a DRM lease client restores the connector to a separate live client. | `drm-lease` | Closed by `drm-lease` |
| Idle and power | 694 → ScreenSaver owner disconnect releases its inhibitor and respecting notifications resume counting. | `screensaver-inhibit` (explicit UnInhibit), `portal-idle-inhibit` (Request.Close) | Closed by `screensaver-disconnect` |
| Trace contract | 699 → Graceful exit writes buffered events with monotonic nanosecond timestamps. | Flow harness consumes event names and payloads, timing flows check selected timestamps | Closed by `default-config-file` |


Cross-checks for existing coverage: Alt+F4 is driven by `layout_flow` and `gpu_flow`. XWayland listener retention is covered by `lazy_map_and_restart`. The two GPU device-loss injection points are `lost-submit` and `lost-fence`. `background_effect_flow` commits after effect destruction. `calibrate_flow` verifies that save preserves unrelated settings. Portal `unknown_grants_file_is_never_overwritten` exercises the unsupported grant header. `activation` reuses a consumed token.
