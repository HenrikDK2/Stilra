# Desktop API reuse audit, 2026-12-05

Snapshot `3750724b`. Start with a surface that owns buffer submission and a logind client shared by four packages. Most lower-level primitives already exist in this snapshot.

## Scope and accounting

Paths below use package Cargo directory names. Rust production paths are relative to each crate's `src/` unless marked otherwise. Estimates count the physical lines of the affected responsibility at the call site, including moved app-owned modules. They measure app code displaced, not net repository shrinkage. Estimated after counts include setup, error handling and callbacks. Scores multiply total estimated savings by distinct current consumer packages. Future components count zero. Fixture scores use test and example code and are marked separately. Small score differences should not determine merge order. Examples sketch proposed APIs; implementations should include compiling examples for each public type.

The workspace has wm, wm-core, wm-display, wm-x11, wm-bench, wm-portal, wm-wallpaper, wm-calibrate, panel, panel-system, panel-media, OSD (including the power menu) and lock. Files has design assets and a spawn flow; the flake explicitly defers its package.

## Ranked ownership slices

### 1. BufferedSurface · libs/protocol/wlclient

portal `picker/surface.rs` 150→35, wallpaper `screen.rs` 65→25, lock `screen.rs` 55→20, calibrate `main.rs` 50→20. OSD `app.rs::draw` 42→12. 250 × 5 = 1250.

Compose `SurfaceScale`, `SlotRing<T>` and `FrameClock` around a borrowed surface. Role owner acknowledges configure first. A lease exposes writable memory and can commit once. Release permits reuse, frame callback permits pacing. Either may arrive first. Portal currently copies a full premultiplied pixel array in `present`; paint into acquired memory where the painter supports it. Keep one slot for the picker by default there. Busy, resize, close and output removal must invalidate the right generation. Panel adoption waits for its repaint owner; no panel lines counted. OSD's temporary Vec is cleared, resized and copied into a slot on each draw. Preserve integer scale fallback and legacy surface damage coordinates when replacing that path.

```rust
let mut target = BufferedSurface::builder(&surface, scaling)
    .format(Format::Argb8888).slots(1).build();
if let Some(mut frame) = target.acquire(configured_size, &shm, queue)? {
    frame.write_rows(changed_rows)?;
    frame.present(damage)?;
}
```

### 2. SessionControl · libs/services/login

lock `watch.rs` 115→55, panel-system `events.rs`/`brightness.rs` 55→20, wm `state/idle/logind.rs` 45→20. OSD `logind.rs` 70→20. 170 × 4 = 680.

Share manager calls, session lookup, owner checks and owned delay fd. Keep suspend decision in wm, sysfs in brightness, child supervision in lock. Hold inhibitor through confirmed lock acquisition; dropping a UI object must never unlock. Preserve nonblocking wm suspend completion and lock's own bus thread. OSD power actions run only after the menu closes and confirms the selection; keep that sequencing local.

```rust
let mut session = SessionControl::attach(&mut system_bus)?;
session.dispatch(message)?;
if session.prepare_for_sleep() {
    lock.start_with_inhibitor(session.take_delay());
}
session.set_brightness(device, value)?;
```

### 3. ClientWait · libs/protocol/wlclient

panel `main.rs` 55→22, wallpaper `main.rs` 42→15, lock `app.rs` 50→20. OSD `indicator.rs`/`power.rs` 65→25. 130 × 4 = 520.

Wrap `Source::prepare/ready`, `Poll` and `Deadline`. Caller dispatches pending events, commits app updates, then waits. Offer explicit idle work only when fd queue is empty (panel icon loading). Cancel prepared read before external fd work, retry flush on writable interest, disarm empty deadlines. Preserve distinct disconnect outcomes, timer scale and fairness. Calibrate only needs blocking dispatch.

```rust
let mut wait = ClientWait::new(source, poll)?;
loop {
    wait.dispatch_pending(&mut app)?;
    let next = app.update()?;
    app.handle(wait.next(next.deadline, next.idle_work)?)?;
}
```

### 4. Network · libs/services/network

panel-system `network.rs`, `network/ethernet.rs` ~406→40. 366 × 1 = 366. Settings or network picker could reuse it.

Name the facade `Network` to cover Ethernet, VPN and Wi-Fi. Accept caller's system bus; own NM object decoding, profile IDs and pending operations. Expose borrowed models keyed by object path. Keep passwords transient and panel grouping local. Hotplug, owner loss and late secret replies must clear pending state. Run panel fixture flows for discovery, activation and cancellation.

```rust
let mut network = Network::attach(&mut bus)?;
if network.dispatch(&message, &mut bus)? {
    drawer.update(network.connections());
}
let request = network.activate(profile, &mut bus)?;
drawer.track(request);
```

### 5. Players · libs/services/mpris

panel-media `mpris.rs`, `player.rs` ~393→40. 353 × 1 = 353. Later media OSD.

Preserve active-player selection in the shell if it encodes UI preference. Track service owner and borrowed player snapshots in the crate; derive playback position on demand from timestamp. No background tick for hidden metadata or dependency on album art decoding.

```rust
let mut players = Players::attach(&mut session_bus)?;
players.dispatch(&message)?;
if let Some(player) = players.active() {
    label.set(player.title());
}
players.transport(id, Transport::Next)?;
```

### 6. Bluetooth · libs/services/bluetooth

panel-system `bluetooth.rs`, `bluetooth/agent.rs` ~383→35. 348 × 1 = 348. Later settings UI.

Keep adapter/device tracking and pairing-agent transaction lifetime together. UI receives a typed prompt with identity and cancellation; closing or losing the owner ends the transaction. Preserve discovery refcount/lifetime and explicit consent. No synchronous wait for user input in dispatch.

```rust
let mut bluetooth = Bluetooth::attach(&mut bus)?;
bluetooth.dispatch(&message, &mut bus)?;
if let Some(prompt) = bluetooth.pending_prompt() {
    pairing.show(prompt);
}
bluetooth.answer(prompt_id, decision, &mut bus)?;
```

### 7. ViewportGrid · libs/toolkit/ui

portal `picker/ui/grid.rs` 90→15, panel `calendar.rs` 65→25. 115 × 2 = 230. Files icon view later.

Share integer cell bounds, clipping, reveal and point-to-index with theme-supplied gaps. Keep week-number gutter, day offsets, selection and source identities local. One geometry drives hit and paint. Iterate visible indices only. Preserve partly visible last row, padding clicks and fractional-scale edge rounding.

```rust
let grid = ViewportGrid::in_rect(viewport)
    .columns(columns).row_height(height).gap(gap);
scroll = grid.reveal(selected, count, scroll);
for index in grid.visible(count, scroll) {
    draw(index, grid.cell(index, scroll));
}
```

### 8. FixtureObjects · libs/protocol/dbus

panel examples `panel-fixtures/{main,bluez,network,power}.rs` 85→35, panel-system `tests/services/{fake,wire}.rs` 95→30. 115 × 2 = 230 test/example lines; zero shipping lines.

Extend `testing::{TestBus,ScriptedPeer}` under `test-support`. Derive snapshot replies and added/removed/changed signals from one fixture tree. Keep pairing scripts and malformed wire cases explicit. Portal `tests/support/values.rs` can reuse dictionary construction; no savings counted. Keep fixtures independent of client decoders so wrong signatures still fail.

```rust
let mut objects = FixtureObjects::new(root);
objects.insert(path, adapter, properties);
peer.reply_to_snapshot(objects.snapshot())?;
let changed = objects.set(path, adapter, "Powered", false)?;
peer.send(changed)?;
```

### 9. ThemedBrush · libs/toolkit/ui

portal `picker/ui/{painter,widgets}.rs` 105→30, panel `text.rs`/paint adapters 40→20. 95 × 2 = 190.

Extend existing `Brush` with styled alignment, focus and paragraph drawing. Reuse `Text`, theme and clip from caller; cache shaped runs per existing scale/font key. No new retained widget tree. Preserve local contrast choices, wrap width and ellipsis. Keep `icons` optional; default selection colors from theme.

```rust
let mut brush = painter.brush(text, theme);
brush.label(title).style(heading).center_in(header);
brush.paragraph(help).wrap_in(body);
if focused {
    brush.focus_ring(bounds);
}
```

### 10. Backlight · libs/services/backlight

panel-system `brightness.rs` 77→22, OSD `brightness.rs` 52→16. 91 × 2 = 182.

Share sysfs enumeration, validated range, level conversion and optional change fd. Keep power-menu action, OSD minimum raw step and panel external-device fallback at their call sites. Split reading hardware from issuing privileged logind writes. Preserve per-app device selection and environment overrides; tolerate unplug between discovery and refresh.

```rust
let Some(light) = Backlight::discover(root, selection)? else {
    return Ok(None);
};
let target = light.step(delta).at_least_raw(1);
session.set_brightness(light.name(), target.raw())?;
```

### 11. ConfirmDialog · libs/toolkit/ui

OSD `power/{layout,menu,paint}.rs` 105→45, portal `picker/{consent,ui/dialog}.rs` 35→18. 77 × 2 = 154.

Own two-button geometry, focus and explicit cancel/accept outcome. App supplies labels and initial focus; destructive actions default to cancel. Escape, outside click, close and lost session never dispatch accept. Keep portal grant identity and power execution outside the widget. Reuse shared rects for hit testing and paint.

```rust
let dialog = ConfirmDialog::new(title, message)
    .accept_label(action.label());
dialog.paint(brush, bounds);
if dialog.handle(input) == Some(Decision::Accept) {
    app.confirm(action);
}
```

### 12. ObjectMirror · libs/protocol/dbus

panel-system `objects.rs`, generic parts of `events.rs` 185→35. 150 × 1 = 150 at baseline. Both device slices consume it after extraction.

Optional object-manager module over `NameWatch`. Seed from GetManagedObjects then apply ordered signals; track owner generation, validate sender/serial, remove invalidated values and obsolete interfaces. Do not copy entire tree per signal. Expose changed paths by callback; services retain policy and can request missing properties. UPower uses property reads on selected device; avoid requiring object manager support.

```rust
let mut objects = ObjectMirror::watch(&mut bus, service, root)?;
objects.dispatch(&message, |changed| dirty.record(changed))?;
if let Some(adapter) = objects.properties(path, interface) {
    power.set(adapter.bool("Powered"));
}
dirty.flush();
```

### 13. WatchedConfig · libs/services/config

wm `config/{source,startup}.rs`, `config.rs` 40→17, panel `config.rs`, `main.rs` 45→17. 51 × 2 = 102.

Feature-gate safe sys watch dependency. Compose existing default path, block lexer, diagnostics and parent-directory rename watch. App supplies parser and explicit missing/invalid-file policy. Parse once per observed change and apply whole snapshot at app boundary. Keep file creation and calibrate's layout-preserving edits explicit; avoid starting watchers for one-shot readers.

```rust
let mut config = WatchedConfig::open(path, parse)?;
config.register(poll, CONFIG)?;
if let Some(result) = config.on_ready()? {
    app.apply_config_result(result);
}
```

### 14. BatteryMonitor · libs/services/upower

panel-system `battery.rs` and battery-specific event handling ~85→12. 73 × 1 = 73. Potential power menu.

Subscribe to DisplayDevice properties and keep one optional typed snapshot. Preserve absent battery, unknown times and owner replacement. Caller chooses low-power presentation. Read bus only when signaled.

```rust
let mut battery = BatteryMonitor::attach(&mut bus)?;
if battery.dispatch(&message)? {
    if let Some(reading) = battery.current() {
        indicator.show(reading.percent);
    }
}
```

### 15. private_bus · scripts/flows

panel `panel_fixture.py` 15→4, portal `picker_flow.py` 24→4. 31 × 2 = 62 test lines; zero shipping lines.

Reuse existing Python session and frame readers. Provide a context manager taking a sandbox directory and optional address; signal readiness from dbus-daemon's printed address. Ensure exception paths reap that PID. Keep bus policy, system/session distinction and captured frame assertions configurable. No Python-to-Rust subprocess helper.

```python
with private_bus(directory, policy=policy) as address:
    env = {"DBUS_SESSION_BUS_ADDRESS": address}
    with session(env=env) as current:
        launch_picker(current)
        assert_visible(current)
```

### 16. BackdropBlur · libs/toolkit/image

lock `background.rs` ~70→12. 58 × 1 = 58. Possible thumbnail placeholders in files.

Extract only pixel transform. Own source selection, fallback and time of loading in lock. Downsample by 8, run two radius-2 passes on opaque RGB, preserve edge handling, then stretch once. Keep scratch per worker; raster's alpha-mask shadow blur and compositor GPU blur use different data. Never load wallpaper on paint or retain decoded full image after building backdrop.

```rust
let mut blur = BackdropBlur::default();
let image = decode(&bytes)?;
let pixels = blur.render(&image, size)?;
screen.set_background(pixels);
screen.invalidate();
```

### 17. Seat keyboard adapter · libs/protocol/wlclient

calibrate `protocol.rs` ~43→10. 33 × 1 = 33.

`seat/event.rs::KeyEvent.key` already carries the physical evdev code. Use the existing keyboard-only builder without repeat. Check keymap-less behavior and setup cost before switching; if translation introduces a dependency on a valid keymap, expose raw delivery as an opt-in seat mode. Capability removal must release keyboard and clear focus.

```rust
let seat = Seat::builder().keyboard().build();
app.seat = seat;
fn key_event(&mut self, _: WindowId, event: KeyEvent) {
    self.key(event.key);
}
```

## Boundaries and work already shared

- **Repaint.** The panel-geometry-repaint owner has panel damage, old/new widget bounds and slot history. After that lands, connect its damage output to BufferedSurface and try it on a second real client. Check alternating slots, scale changes, popup dismissal and stale buffer releases. Wallpaper push transitions already derive narrower damage from image movement; keep that calculation. No damage-library rewrite or savings counted here.
- **Pulse and OSD.** The OSD merge moved panel-media’s native Unix socket client, cookie handling, wire codec, snapshot and commands to `libs/services/pulse`. Panel-media and `osd/audio.rs` already consume it. Keep OSD's volume-key step, mute captions, single-instance command forwarding and dismiss timer local. OSD indicators pass input through; power menu requests keyboard focus and confirms destructive actions. Preserve those different layer configurations.
- **Registry and roles.** `wlclient::{Globals,Outputs,LayerSurface,Popup,Window,SessionLock,SurfaceScale}` already cover binding, output tracking, role setup and fractional fallback. Panel still binds through `protocol.rs` and creates its own queue. Migrate ordinary globals with ClientWait; keep panel-specific registry events for its protocol. Portal can use the layer builder for its keyboard-exclusive overlay. Keep popup grab serial and parent role in the app, and preserve role-before-surface destruction. A lock screen must acquire its ext-session-lock role before rendering; a generic overlay cannot fulfill that contract.
- **Seat and callbacks.** Panel `input.rs` and lock `app/seat.rs` use Seat already. Route focus to app IDs locally. Portal picker keys include dialog consent and region selection; those actions stay in the picker. Keep benchmark `wm-bench/src/{slot_buffers,surface,syncobj}.rs` instrumented directly so callback timing, explicit sync and release remain observable.
- **Theme, text and animation.** `ui::{Look,Theme,Text,Shapes}`, widgets and font shaping already supply shared styling. Portal grid is separable from picker data. Panel calendar month changes already use `stilra-time`. Portal region selection and pixel loupe need capture coordinates; defer moving them until a second editor agrees on those semantics. Lock shake is a scalar offset on an existing deadline. Wallpaper uses transition-specific damage; wm animation also owns scene snapshots and scheduling. A universal animation loop would obscure those ownership differences. Keep the compositor overlay's bitmap font and calibrate's pixel-exact patches lightweight.
- **Config, icons, desktop.** `config::{block_settings,load_block,edit_file,set_block_settings}` and `os::{xdg,atomic}` cover parsing/edit mechanics; wm-core owns bindings and validation. Panel watches application directories separately from config. `icons/{resolver,lookup,cache}.rs` already implement budgeted theme traversal, fallback and reuse; `ui::icon` supplies app icon painting behind a feature. Panel `main.rs::load_icon` controls idle budget. `desktop::{applications,launch}` handles installed entries and launch. Dock pinning and window cycling depend on panel policy. Files can use these libraries directly.
- **Bus glue.** `dbus::{Connection,NameWatch,OwnedName,ObjectServer}` provide wire, ownership and method dispatch. Portal `bus.rs::take_awaiting` associates replies with portal operations. Panel `events.rs::reply_is_trusted` checks service identity as well as serial; sharing a serial-only dispatcher would weaken it. Extract ownership checks with ObjectMirror first. Leave notification-server ownership and panel DND/history policy in panel-media. A second notification UI should consume the shell's model rather than compete for its bus name. Keep the logind inhibitor independent of UPower and brightness.
- **Color and images.** `color` covers ICC, matrices, transfer functions, YUV and tone mapping. Calibrate `pattern.rs::signal` already calls `pq_encode`; its short sRGB branch also quantizes to an eight-bit gray relative to paper white. Preserve patch rounding. Wallpaper and lock already use `image::{decode,render,Mode}`; wallpaper playlist selection and prefetch are separate from lock's deterministic fallback. Picker thumbnail identities and lifetimes belong to its request. Raster handles premultiplied shapes, masks and blits; SVG parses vector assets. Avoid coupling PNG/JPEG, SVG, theme lookup and raster into a mandatory UI dependency.
- **Other crates.** `input` handles device normalization, `keymap` owns XKB parsing/state, `scale` owns coordinate conversion, `sys` owns unsafe fd/memory/kernel interfaces. `panel-protocol` and `share-protocol` share wire definitions only. `pipewire` owns graph/buffers; portal owns consent, session teardown and stream grants. wm-display EDID, wm-x11 window management and wm-core layout/focus already have domain boundaries. Server-side protocol handlers and KMS rendering have distinct threading and buffer-release contracts from Wayland clients.
- **Tests.** Existing `test::{Sandbox,KillOnDrop,Watchdog}`, D-Bus TestBus, `scripts/flows/{flow_session,session_io,frame_pixels}.py` and wm's protocol-specific test clients cover most setup. Keep malformed packets in wire tests and protocol-specific assertions at the flow site. Private-bus lifecycle and fixture object replies are the repeated portions worth moving.

The safe `sys::memory::OutputMemory` interface currently exposes copy operations. Implement the row writer on those operations first. Direct painting is a separate optimization: the sys owner must establish safe mapping, alignment, aliasing and release invariants before exposing any writable view. Measure the extra copy independently from app lines removed.

## Merge order and exclusive write sets

One owner per ranked slice. Keep crate names independent workspace dependencies; never route a second app through panel-system or panel-media. Each carry-forward crate should build and test in isolation. Introduce no external crates. Stage optional bus/image/UI features separately from leaf client defaults.

1. Land ObjectMirror and FixtureObjects in separate dbus modules, serializing the one-line library exports. Players, ViewportGrid, BackdropBlur and private_bus have independent implementations. ConfirmDialog and ThemedBrush may develop separately; land the brush primitives before the dialog adapter. Give each new crate its own manifest; queue workspace dependency registrations through the lead.
2. Network and Bluetooth may implement their leaf modules in parallel after ObjectMirror. Merge their panel-system `lib.rs` and `events.rs` adapters one at a time; each slice removes only its own service branches. Then land BatteryMonitor and SessionControl adapters in that order. Backlight follows SessionControl in panel brightness and OSD. SessionControl can develop its lock/wm paths in parallel. Use the same bus per app and dispatch in original order.
3. Land ClientWait before WatchedConfig (panel main) and before BufferedSurface integrations (wallpaper main and lock app). Seat adapter follows BufferedSurface in calibrate. Grid and ThemedBrush use different UI modules; serialize public exports. Keep panel screen/buffer work with the repaint owner until merge. Verify headless release/configure/close behavior before migrating a second role.
4. For every migration, record actual app before/after, net workspace delta, feature build graph and flows. If adapter code approaches the displaced code, retain the lower-level API and defer that migration.

## Optimization handoff

For presentation inspect portal `picker/surface.rs::present`, wallpaper `screen.rs::paint`, and wlclient `shm.rs::SlotRing`. Source pixels → borrowed slot → compositor. A full ARGB copy costs 8,294,400 bytes at 1920×1080 or 29,491,200 at 5120×1440 per frame. Each additional retained full-size slot costs that much memory. Budget zero additional full-surface copies, zero idle wakes and zero allocations on unchanged input; proposed wrapper overhead target below 10 µs at either size (0.12% of 8.33 ms). These are acceptance targets, not measurements. Count retained slots through resize and destruction, measure unchanged, partial and full redraw separately, and keep physical storage out of widget APIs.

Use `nix develop -c just bench quick` for the headless baseline, `nix develop -c just bench-panel` for panel painting and `nix develop -c just check` after each migration. Exercise existing client-scale, wallpaper-slideshow, lock, picker, panel device, Pulse reconnect and calibration flows. Drive deadlines from timerfd, repaint from configure/frame/release, services from readable/writable fds and reload from inotify. Record p95 and retained bytes at both sizes before/after, plus hidden/idle activity. Watch slot starvation, clip invalidation, icon work under continuous input and late service replies across reconnects.
