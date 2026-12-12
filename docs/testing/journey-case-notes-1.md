# Case notes — part 1

- `greeter-login`: import env before graphical target; real portal/XWayland, private D-Bus, shortcuts/autostart; clear X11 env/stop target on logout.
- `greeter-choices`: auth, restart, session choice without portal/PipeWire; reduced-motion controls/cursor feedback.
- `terminal`: Vulkan blur/completion, surface commit rates, memory ownership; no excess staging. Real shortcut IDs, timed/rolling/deep capture, build-ID rejection, auto stall dumps/cooldown, cadence, input response, phase markers, scale restore. Profile gate: clean/regressed/invalid pairs, clock/scale mismatch, loss.
- `profile-gpu`: fractional-scale foot, one perturbation/run; submit site, dependency, pass, cold pipeline, allocation evidence; software marks GPU evidence unavailable.
- `windows`: ring overwrite retains dispatch evidence, no residency growth; minimized tile under still pointer; workspace drag keeps offset; overview previews/cycle/cancel/select, full-desktop blur at fractional scale.
- `wallpaper`: correct primary/secondary pixels on fractional-scale 60 Hz output add/remove.
- `WM_PROFILE` journeys: greeter exit tails, Files/panel/lock/OSD/wallpaper/screenshot/portal/PipeWire service stages and stable thumbnail retention at idle.
- `notifications`, `notification-actions`: real private-bus actions/close signals, expiry/history, DND silence/recovery without replay, Panel reconnect, exclusion reload, pointer cancel/keyboard activation at supported scales. Native/managed sound: private sink.
- `panel-dashboard`: real StatusNotifier register/activate/menu/disconnect; tray layout at seven/eight items, date tooltip, priority/reordering/overflow and persistence. Check spacing/glass/opaque menus/native fonts. All system popovers, keyboard service controls, battery/CPU/RAM readings (full 100%), Sound/Media tooltips/transport; Calendar/Dashboard in part 2.
- Dock: AppImage/toplevel artwork precedence, token-matched launch feedback, drag/drop insertion preview and invalid offers, persist pin/unpin/reorder, preserve other config; restart/independent app lifetime. Live cross-workspace thumbnails, GPU readback if available, minimized restore, activate/close, gap crossing, keyboard/scroll, no share indicator.
