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

The current facade offers two entry points. Single-role clients use `App`, as in calibrate. Clients with a protocol queue and several outputs use `Runtime::new(source)?`, as in wallpaper. The runtime owns the poll. Use `runtime.after(delay, callback)?` for a resettable or cancellable deadline, `watch_directories` for directory changes and `run_with_idle` for one idle job per readiness check. The worker helper delivers results in order.

With the config feature, `app.config::<Settings, _>(path)?` creates the default file, loads the initial snapshot and watches replacements. Declare a flat typed file with `config_schema!(Settings { muted: bool = "false" } in Model => settings);` or implement `Config` and `ConfigModel` for a custom format. Invalid edits keep the previous state.

With the `dbus` feature, `let network = Network::connect(&runtime)?;` attaches a typed model to its shared bus. The handle exposes `state`, `command` and `on_event`. Models follow their service owners and are rebuilt when a lost bus returns. For other sources, `runtime.attach(adapter, on_event)?` returns a typed handle. The adapter implements `EventService`, supplies one stable key per open file description, and publishes readable, writable and priority interest. The runner refreshes registrations after commands and readiness.

Wallpaper uses `LayerViews` and `layer_views!` for output role lifecycle. `ViewFrame::paint` acquires an available slot and presents the callback's damage. Each slot retains its own history. Wallpaper chooses the transition and prefetch deadline. The optional slideshow feature in stilra-image owns transition rendering and damage calculation. Use `LockViews` and `lock_views!` for session lock surfaces.

Measured physical Rust lines (including blanks and comments), from ab856d92 for the two ported clients:

| Scope | Before | Current | Target |
|---|---:|---:|---:|
| Calibrate main | 111 | 95 | Full port |
| Wallpaper, all src Rust files | 1318 | 626 | ≤659 |
| OSD indicator.rs alone | 251 | 251 | ≤30 total |
| Panel main.rs | 324 | 324 | ≤150 |
| Lock, all src Rust files | 1320 | 1320 | ≤792 |

Private headless calibrate, 100 alternating release samples per version and size, measured xdg configure acknowledgement to first surface commit in client protocol timestamps. At 1920×1080 p50/p99 went from 6633.5/12726 to 6648/13957 µs. At 5120×1440 they went from 20591/24922 to 20236.5/23664 µs. The 1080p tail exceeded baseline. These measurements include pattern generation and first buffer allocation.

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

Profiling 100 fresh shm slots at 1920×1080 gave p50/p99 of 230/1297 µs for scratch allocation and pattern painting, and 4098/4615 µs for copying pixels into shm. At 5120×1440 those pairs were 3269/8147 and 17505/23635 µs. The copy includes first writes to newly mapped pages.

Calibration now draws solid pixel runs into its acquired slot with `OutputMemory::fill_pixels`. No scratch buffer is needed. In 100 alternating cold starts per release binary per size, configure acknowledgement to first buffer commit measured:

| Output | Hand-wired p50/p99 (µs) | Direct-shm facade p50/p99 (µs) |
|---|---:|---:|
| 1920×1080 | 6229.5 / 7300 | 4561 / 4969 |
| 5120×1440 | 21727.5 / 24820 | 16309 / 17457 |

Both versions exceed an 8.33 ms frame for a cold first paint at 5120×1440.

With the audio feature, pass `pulse::Link::new(&path)` to `Runtime::attach` for Pulse changes and commands. Pass `CommandSocket::new(listener)?` to receive ordered UTF-8 messages on EOF. Each sender has 200 ms to finish and may send up to 64 KiB.

Transient overlays can wrap their configured layer or popup in `NamedView::new(key, role, &scaling, &queue)`. Route pointer surfaces with `hit`, apply logical extents with `configure`, invalidate after scale or content changes, and call `paint` after dispatch. The closure receives writable memory only when a slot is available. The picker can use `stilra_ui::RegionSelection` for drag, resize and arrow-key nudges.

With the ui feature, `ui::widgets::Menu` lays out borrowed row, toggle and slider declarations, handles key and pointer actions, and scrolls the focused row into view. `ConfirmDialog::key` handles keyboard confirmation. Single-surface clients use `app.after(delay, callback)?` for one-shot deadlines or `app.animate()` for compositor-paced paints. Return false from `Model::animate` to stop requesting frames.

`cli` passes OS arguments to a fallible entry point. `log` writes named diagnostics. `CommandSocket::claim(path, command)?` forwards to an existing owner or returns the new listener adapter. In Python flows, `with app_session(program, ready=pattern) as (display, client):` starts the compositor and client, waits for stderr readiness and owns teardown.

Shell apps use `Runtime::connect` for the registry and poll, `runtime.queue()` for protocol setup, and `Seat::builder().keyboard().bind(&globals, &queue)?` for input. `Runtime::model_mailbox` takes infallible model updates directly. `command_status` preserves model exit codes and `usage_or_exit` reports usage errors with status 2. `TimedOverlay::standard` supplies the shell indicator timeout.

Lock and greeter share sign-in painting and password dots. `AccountMotion` follows shell animation preferences and runs on the caller's frame clock. Polkit keeps its prompt, account picker and retry policy and uses `DialogCard` and `PasswordField::paint_reply` for card and reply paint. `stilra_polkit_agent::registration::Registration` handles authority and session lifecycle and keeps messages that arrive during registration for dispatch.

The shell survey ranked extraction candidates by app lines saved and likely callers:

1. Runtime, seat, CLI and mailbox setup. These save lines across three Wayland runtimes and also fit panel or portal clients with their own model.
2. Authority registration. This removes the largest app module and gives another PolicyKit frontend the same sender validation and orderly shutdown.
3. Account motion. Greeter owns the selection while the facade owns timing, interpolation and the system animation preference.
4. Prompt paint and card geometry. Polkit shares password-dot paint with sign-in and supplies its own card dimensions. Its text account selector and the sign-in portrait row serve different controls.
5. Config and command transport. Calibrate saves on demand, wallpaper reads settings at startup and OSD already uses the shared command socket. Long-running clients with editable settings can use the existing typed config watcher.

## Migration slices

Files uses `Runtime::connect`, `SeatBuilder::bind_with_versions` and
`DesktopShell` on the runtime queue. Build a scaled toplevel with
`shell.window(builder, key)`, or pass a popup builder to `shell.popup(builder, key)`.
`shell.point_popup` supplies context-menu placement and accepts an optional grab.
Files still chooses input serials, damage surfaces and buffer policies.
`SessionInstance` claims the session bus name and forwards a launch call when
needed. Files exports its FileManager1 methods and turns local URIs into window
requests. `TextEdit::paint_field` draws a focused single-line editor.

Use `ListView::new(geometry, count).position(scroll, hover).paint(brush, item, row)`
for a borrowed list model. `GridView` takes the same positioning with tile
previews and captions. `ScrollViewport` retains opaque rows and their hover
overlay on Wayland child surfaces. The caller decides when the content is stable.

`Breadcrumb` lays out ancestors from the current node. `SectionList` stacks
borrowed rows and remembers collapsed sections. `Menu` can read rows by index
directly from the model. `DamageSurface::paint_widgets` prepares a themed brush
for damaged bands. `DialogCard` combines with `ButtonStrip`, `SuffixField`,
`ConfirmDialog` and `OperationProgress` for modal forms and task progress.

`app_keymap!` declares action names and default chords together. `Binding::resolve`
applies user overrides. `PriorityLanes` schedules bounded queues and isolates slow
affinities on spare workers. `Runtime::on_completions` dispatches their ordered replies.

Panel uses `AppGroups` for desktop entry resolution, running app grouping and
detached launches. It supplies its own bookmark defaults and activation rules.
`MonthSelection` owns month navigation and date selection. `MinuteClock` uses
the client's existing readiness loop, and `Runtime::watch_file` watches the
config path for writes and replacements. Panel still owns config parsing and
which views a change invalidates.

Panel starts with `Runtime::connect`, binds state with `runtime.queue()` and
dispatches initial replies with `runtime.roundtrip(&mut state)` before
attaching service sources.

NetworkManager, BlueZ, UPower and MPRIS use `ReplyTracker` to match their own
requests on shared D-Bus connections, after applying each service's reply
checks. `ReplyBus` bundles the same tracker with an owned connection.

Panel extraction order weighs removable source lines against likely reuse:

1. App grouping and launches (~130 lines). Files can use detached launches.
   The portal picker can use desktop entry labels and grouping when showing
   multiple windows from one app.
2. Calendar selection and minute timing (~85 lines). Lock and greeter can use
   minute timing. A calendar view in files can reuse month navigation.
3. Config watch (~6 lines). Files, lock and greeter can use the callback when
   their existing loaders own parsing and invalidation.
4. Popup lifecycle (~60 lines). Files menus and portal overlays can use the
   existing wlclient popup builder and app view. Panel's direct dispatch keeps
   one set of protocol data and retains its current configure and grab order.
5. Service readiness (~45 lines). OSD and greeter could share source adapters.
   Panel's service keys, bus routing and notification expiry still share one
   dispatch path. Network, Bluetooth, UPower, MPRIS and Pulse already have
   shared models or clients.
6. Slider keys and icon idle wiring (~15 lines each). Files and portal
   controls can use the existing slider widget and icon cache. Panel-specific
   focus routing, invalidation and trace output account for most of the code.

1. Calibrate proves configure, raw keyboard, fullscreen, scale and color feedback. Keep blocking dispatch for a Wayland-only client. Acquire on dirty configured surfaces, retain damage when slots are busy and present once. Keep existing pixel storage and copy count.
2. Port the OSD after its BufferedSurface migration. Introduce typed service adapters that register sources once with ClientWait, dispatch readiness inline and update the earliest absolute deadline. Keep one poll and zero idle wakes. Give each attached source its own token range and remove registrations before dropping fds. Put Pulse Link and D-Bus name watching behind features. Share a bus between MPRIS, network and power when their connection semantics allow.
3. Port panel and its transient popups after the service crates merge. Route focus by surface key, keep parent serials and role lifetimes together, release per-output resources on removal. Put desktop application discovery, icon lookup and local time formatting in the corresponding views. Keep OS file and clock helpers below the facade.
4. Port wallpaper per output, preserving worker readiness, prefetch deadlines and damage. Add a dedicated session-lock role adapter before porting lock. Keep authentication, lock completion and fallback policy in lock.
5. Port picker after its buffer migration. Keep the portal request lifetime and cancellation in the caller. Files can adopt window, popup and seat support when its package lands.

Panel's rail menu uses `Menu::actions` for measured rows, hover and keyboard
navigation. `paint_actions` passes the existing row rectangles and state to
the rail painter. Panel supplies action labels, commands, styling and the
Wayland grab.

The toolkit paint survey ranked extractions by caller wiring across clients:

1. Themed labels and frame setup recur in panel, files, polkit, overlays,
   lock and the picker. Use `Painter::widgets(text, theme)` to draw through
   an existing clip, or `Widgets::new(text, theme, shapes).draw(...)` to
   borrow a pixel region. `DamageSurface::paint_widgets` takes the same
   `Widgets` and still owns band acquisition and presentation.
2. Menu, dialog and indicator frames use `Brush::popover`. Password,
   breadcrumb and custom entry fields share `Brush::frame` where they use
   a rounded fill and stroke. `TextEdit` already shares caret and selection
   painting with `SuffixField`. Power menu focus wraps, while rail menu
   focus stops at the ends. Their menu models retain those policies.
3. App icon lookup, SVG or PNG loading and pixel blending use `Icons::paint`.
   Logical-size clients call `Painter::app_icon`. The client still drives
   `Icons::load_next` on idle and supplies its fallback.

## Service survey

Baseline `e7780e87`. Scores multiply estimated removable lines per site by
current sites identified in the survey. Service definitions and fixture data
remain in their owners.

| Candidate | Lines per site | Sites | Score |
|---|---:|---:|---:|
| Bus registration, writable interest and dispatch | 30 | 4 | 120 |
| Properties calls, signal matches and reply context | 8 | 8 | 64 |
| ObjectManager and GetAll fixture replies | 4 | 6 | 24 |
| Scalar property decoding | 4 | 5 | 20 |

NetworkManager, BlueZ, UPower and UDisks use `ObjectMirror`. MPRIS
uses `NameWatch` plus per-player snapshots. The panel session model and
lock watcher use different logind subscriptions. Logind seat leases also
require an FD-capable connection and keep events received alongside replies.
PolicyKit registration waits for setup replies and retains pending calls.
Panel and Files clear their models when the bus connection fails.

Pulse watches for socket replacement and OSD opens its client on demand.
Greetd exchanges ordered replies on the authentication worker. Backlight
reads sysfs and may expose a priority-ready descriptor. WatchedConfig
reloads on file events. Desktop application discovery returns a disk
snapshot and launches through the existing child owner.

`Service::connect(&runtime)` selects the model's system or session bus and
attaches it to shared readiness. `Service::connect(bus)` accepts a caller's
existing connection. `Runtime::prepare_service` defers opening a shared bus
to a startup boundary.
`ServiceSource::connect` takes a bus, poll and token for a dedicated
connection. `ServiceSource::ready` delivers model events in receive order
and `command` reconciles writable interest. Files keeps its receive trace
and applies disk outcomes after the batch. Panel retains its shared buses
and signal routing order and uses the same socket replacement watch.
`RequestKind::connect` drives a one-shot logind
request on the supplied poll. Fixtures serve object and property reads
from their installed tree through `FixtureObjects::reply`.
