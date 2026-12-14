# Case notes — part 1

[Commands and case-name mapping](journey.md#case-notes).

| Area/group | Coverage |
| --- | --- |
| `greeter-login` | Environment imported before graphical target; real portal/XWayland, private D-Bus, shortcuts/autostart; clear X11 environment and stop target on logout. |
| `greeter-choices` | Authentication, restart and session choice without portal/PipeWire; reduced-motion controls and cursor feedback. |
| `terminal` | Vulkan blur/completion, surface commit rates, memory ownership, no excess staging; real shortcut IDs, timed/rolling/deep capture, build-ID rejection, automatic stall dumps/cooldown, cadence, input response, phase markers, scale restore. Profile gate: clean/regressed/invalid pairs, clock/scale mismatch and loss. |
| `profile-gpu` | Fractional-scale Foot, one perturbation/run; submit-site, dependency, pass, cold-pipeline and allocation evidence. Software rendering marks GPU evidence unavailable. |
| `wallpaper` | Primary/secondary pixels; add/remove a fractional-scale 60 Hz output. |
| `WM_PROFILE` journeys | Greeter exit tails; Files/panel/lock/OSD/wallpaper/screenshot/portal/PipeWire service stages; stable thumbnail retention at idle. |
| `notifications`, `notification-actions` | Private-bus actions/close signals, expiry/history, DND silence/recovery without replay, Panel reconnect, exclusion reload, pointer cancel and keyboard activation at supported scales. Native/managed sound uses a private sink. |

## Panel dashboard

| Surface | Coverage |
| --- | --- |
| Tray | Real StatusNotifier register/activate/menu/disconnect; seven/eight-item layout; date tooltip; priority/reordering/overflow and persistence; spacing, glass/opaque menus and native fonts. |
| System/media | All system popovers; keyboard service controls; battery/CPU/RAM readings including 100%; Sound/Media tooltips and transport. |
| Window grid | Six windows, real aspect-fit previews, keyboard focus, wheel/scrollbar, activate/close. [Calendar/Dashboard transitions](journey-case-notes-2.md#calendar-and-dashboard). |

## Dock

AppImage/toplevel artwork precedence; token-matched launch feedback; drag/drop insertion preview and invalid offers; persist pin/unpin/reorder without changing other config; restart and independent app lifetimes. Live cross-workspace thumbnails, GPU readback when available, minimized restore, activate/close, gap crossing, keyboard/scroll and no share indicator.
