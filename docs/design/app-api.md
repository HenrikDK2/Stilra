# Shell client API

Adopt an optional `stilra-app` crate above wlclient. The first slice runs a single window or layer on the existing Wayland queue. The model handles input and paints a borrowed frame. A close returns the model to the caller. A local dispatch type permits clients such as calibrate to add color feedback to that same queue. Role builders retain their existing defaults.

## Small clients

Working layer example (one solid color, compositor-chosen output):

```rust
use stilra_app::{App, Layer, Size, paint};

fn main() -> Result<(), stilra_app::wl::Error> {
    let layer = App::layer("hello", Layer::Top, Size::new(240, 40));
    paint!(layer, |size, memory| {
        for offset in (0..size.area()).step_by(64) {
            memory.copy_pixels(offset, &[0x223344; 64][..64.min(size.area() - offset)]);
        }
    })
}
```

Proposed indicator adapter with optional services and UI:

```rust
fn main() -> Result<()> {
    App::indicator("volume")
        .attach(Audio::default())
        .on_change(|indicator, reading| {
            indicator.show("Volume", reading.percent(), Duration::from_secs(2));
        })
        .run()
}
```

The indicator adapter owns one TimedIndicator, registers its existing expiry fd with the shared poll and uses Indicator to paint. Text, Theme, Icons and retained scene caches belong to the UI adapter for the lifetime of the surface. IconButton belongs in interactive views. Configuration reload swaps a successfully parsed snapshot before invalidating affected views. WatchedConfig was absent at baseline.

The first slice provides `paint!` for stateless views, `run!` for models and `shell_client!` for additional protocol handlers. `App::attach(service)` registers a stable-fd `Service<Model>` with ClientWait. Registration happens once. Services consume readiness and return Keep, Redraw or Close. No service means no poll or timer allocation. Each dispatch batch paints at most once. Window and layer teardown follows the role owners. Named adapters, popups and theme/config subscriptions belong to later slices.

## Wiring inventory

Baseline 647e5add. Counts below are matching non-comment source lines, grouped by API marker. Columns may overlap. Zero means no matching spelling. Files has a design and no package at this revision.

| Package | Registry | Loop | Token | Scale | Buffers | Frame | Seat | Reload | Watch/attach |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| panel |0|1|9|12|0|3|4|6|10|
| osd |4|7|33|0|4|0|4|0|10|
| lock |4|6|17|0|4|1|4|0|4|
| wallpaper |3|2|6|7|6|1|0|0|2|
| calibrate |7|1|0|4|4|0|4|0|1|
| portal picker |21|0|0|7|0|0|3|0|3|

Physical line targets for comparable package modules, including blanks and comments. Only calibrate is in scope for the first port.

Concrete wiring spans include panel's 13-line read guard and 118-line startup/loop, the OSD's 73-line command/audio/expiry loop, wallpaper's 44-line worker/Wayland setup and loop, and the picker's 50-line buffer presentation path. These spans include app policy. Preserve worker and portal cancellation ordering during the later ports.

| Client boundary | Before | Estimated after | Retained policy |
|---|---:|---:|---|
| calibrate main + protocol |225|111 (measured)|steps, save/cancel, pattern painter|
| OSD indicator.rs |273|170|commands, audio fallback, idle exit|
| portal picker surface.rs |199|35|picker sizing and mapping policy|

An external client depending only on stilra-app exercised layer configure, paint and shutdown from an attached UnixStream in a private headless session. Calibrate retained its two shm slots, one scratch Vec and one copy into each presented slot. The configuration, scale, buffer-release and key events all use the existing Wayland fd.

Cold first paint used client protocol timestamps from xdg configure acknowledgement to wl_surface attach. Across eight alternating release runs per version, the 1920×1080 median went from 5941.5 to 5917.5 µs and the 5120×1440 median went from 19560.5 to 19585.5 µs.

These intervals include first allocation and pattern generation. The 5120×1440 path exceeds one 8.33 ms frame in both versions. Measure `Calibration::paint` and the scratch-to-shm copy before changing the driver.

## Migration slices

1. Calibrate proves configure, raw keyboard, fullscreen, scale and color feedback. Keep blocking dispatch for a Wayland-only client. Acquire on dirty configured surfaces, retain damage when slots are busy and present once. Keep existing pixel storage and copy count.
2. Port the OSD after its BufferedSurface migration. Introduce typed service adapters that register sources once with ClientWait, dispatch readiness inline and update the earliest absolute deadline. Keep one poll and zero idle wakes. Give each attached source its own token range and remove registrations before dropping fds. Put Pulse Link and D-Bus name watching behind features. Share a bus between MPRIS, network and power when their connection semantics allow.
3. Port panel and its transient popups after the service crates merge. Route focus by surface key, keep parent serials and role lifetimes together, release per-output resources on removal. Put desktop application discovery, icon lookup and local time formatting in the corresponding views. Keep OS file and clock helpers below the facade.
4. Port wallpaper per output, preserving worker readiness, prefetch deadlines and damage. Add a dedicated session-lock role adapter before porting lock. Keep authentication, lock completion and fallback policy in lock.
5. Port picker after its buffer migration. Keep the portal request lifetime and cancellation in the caller. Files can adopt window, popup and seat support when its package lands.
