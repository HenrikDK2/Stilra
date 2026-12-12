mod gvfs;
mod launch;
mod replies;
mod watch;

use std::{fs::File, io, ops::ControlFlow, path::Path, sync::Arc};

use files_ops::{
    lanes::{Lanes, Priority},
    loader::Task,
};

use stilra_app::{
    Runtime,
    ui::Text,
    wl::{self, Seat},
};

use stilra_config::WatchedConfig;
use stilra_os::mountinfo::Mount;
use stilra_sys::{inotify::DirectoryWatch, time::monotonic_ns};

use stilra_time::TimeZone;

use super::{
    App, Trace,
    instance::{Shared, WindowRequest, WindowRequests},
    layout::Layout,
    navigation::{Direction, Navigation},
    theme::Settings,
    window,
};

const PLACES_TOKEN: u64 = 0;
const DEVICES_TOKEN: u64 = 1;
const TIME_ZONE_TOKEN: u64 = u64::MAX;
const FILE_SYMBOLS_TOKEN: u64 = u64::MAX - 14;
const TILE_SYMBOLS_TOKEN: u64 = u64::MAX - 15;
const QUIET_NS: u64 = 1_000_000_000;

type Result<T> = std::io::Result<T>;

#[derive(Default)]
pub(super) struct Services {
    places_pending: bool,
    pub(super) text_pending: bool,
    pending_mounts: Option<Vec<Mount>>,
    gvfs: Option<stilra_app::system_bus::SystemHandle<'static, App, gvfs::MountTracker>>,
    gvfs_due: Option<u64>,
    space_due: Option<u64>,
    trim_due: Option<u64>,
    tile_symbols_requested: bool,
}

pub(super) fn window(
    config: &Path,
    mut request: WindowRequest,
    shared: Shared,
) -> Result<(App, Runtime<'static, App>)> {
    stilra_udisks::flash::discover_decoder();
    let trace = Trace::new();
    let path = request.directory.clone();
    let mut settings = Settings::load(config);
    shared.preferences().apply(&mut settings);
    let (mut runtime, globals) = Runtime::<App>::connect_profiled(App::sample_memory)?;
    runtime.on_fonts_ready(App::invalidate)?;
    let queue = runtime.queue();
    let seat = Seat::<window::Role>::builder()
        .pointer()
        .repeat()
        .bind_with_versions(&globals, &queue, 3..=8)?;
    let wayland_clipboard = super::ops_ui::WaylandClipboard::bind(&globals, &queue, &seat)?;
    let window = window::Window::new(&globals, queue)?;
    let watch = Arc::new(DirectoryWatch::with_attributes(&[])?);
    let clipboard = shared.clipboard().clone();
    let watch_clipboard = clipboard.watch(&watch).ok();
    let (lanes, completions) = Lanes::new(watch.clone())?;
    let app_watch = watch.clone();
    let text = Text::new(&settings.look.font, &settings.look.mono);
    let layout = Layout::initial(
        window::DEFAULT_SIZE,
        settings.sidebar_edge(),
        settings.grid,
        settings.details_widths,
        request.picker.as_ref().map(|picker| picker.mode),
    );
    let picker = request.picker.take().map(super::picker::Picker::new);

    let viewer = if picker.is_none() {
        super::viewer::Embedded::attach(&mut runtime, settings.image_motion)?
    } else {
        None
    };
    let config_watch = WatchedConfig::open(config).ok();
    let mut mounts = File::open("/proc/self/mountinfo")?;
    let mut app = App {
        picker,
        viewer,
        window,
        view_toggle: settings.grid.view_toggle(),
        settings,
        config: config.to_owned(),
        instance: WindowRequests::new(shared, request),
        seat,
        watch,
        lanes,
        text,
        trace,
        view_size: window::DEFAULT_SIZE,
        layout,
        damage: Default::default(),
        zone: TimeZone::utc(),
        details: Default::default(),
        sidebar: super::sidebar::Sidebar::with_width(layout.sidebar.width),
        mounts: Default::default(),
        list: Default::default(),
        thumbnails: Default::default(),
        navigation: Navigation::new(path.clone()),
        pathbar: Default::default(),
        input: Default::default(),
        filter: Default::default(),
        menu: None,
        pending_menu: None,
        menu_serial: None,
        menu_icons: Default::default(),
        properties: None,
        flash: Default::default(),
        property_watch: files_ops::properties::PropertyWatch::new().ok(),
        ops: Default::default(),
        clipboard,
        wayland_clipboard,
        status: String::new(),
        services: Services::default(),
        started: false,
        metadata_for_change: false,
        pending_list_trace: None,
        pending_changes: 0,
        scroll_paint: super::paint::ScrollPaint::from_env(),
    };

    app.update_mounts(&mut mounts)?;
    app.navigate(path, Direction::Visit);
    app.queue_places();
    app.prepare_text();
    app.lookup_archiver();
    app.lanes
        .load(TIME_ZONE_TOKEN, None, Priority::Visible, Task::TimeZone);

    app.watch_properties(&mut runtime)?;
    app.register_flash(&mut runtime)?;

    app.register_devices(&runtime);
    app.register_gvfs(&runtime);
    app.watch_transfers(&mut runtime)?;
    runtime.on_readable(app_watch, move |app, watch| {
        watch::watched(app, watch, watch_clipboard)
    })?;
    runtime.on_completions(completions, App::reply)?;
    runtime.on_priority(mounts, |app, file| {
        app.update_mounts(file)?;
        Ok(true)
    })?;

    runtime.watch_config(config_watch, Settings::load, App::reload)?;

    Ok((app, runtime))
}

impl App {
    pub(super) fn update(&mut self) -> Result<ControlFlow<(), Option<u64>>> {
        let now = monotonic_ns();

        if self.window.closed {
            self.navigation.folder_sizes.cancel();
        }

        if self.window.closed && !self.sidebar.edits.writing() {
            let operations = self.finish_operations_on_close(now);
            let thumbnails = self.finish_thumbnails_on_close(now);

            if let Some(due) = operations.into_iter().chain(thumbnails).min() {
                let loader = self.lanes.advance(now)?;
                return Ok(ControlFlow::Continue(Some(
                    loader.map_or(due, |loader| due.min(loader)),
                )));
            }

            return Ok(ControlFlow::Break(()));
        }

        self.apply_window_request();
        let listing_due = self.slow_listing_due(now);
        wl::seat::dispatch_repeats(self, now);
        let caret_due = self.text_caret_deadline(now);

        if self.window.awaiting_frame && self.window.target.ready() {
            self.window.awaiting_frame = false;
            self.trace.emit(format_args!("files-presented"));

            if self.window.first_frame == window::FirstFrame::Submitted {
                self.window.first_frame = window::FirstFrame::Presented;
                self.lanes.load(
                    FILE_SYMBOLS_TOKEN,
                    None,
                    Priority::Prefetch,
                    Task::FileSymbols,
                );
                self.trace
                    .emit(format_args!("files-ready ns={}", now - self.trace.start));
            }
        }

        self.paint_menus()?;
        self.paint_drag()?;
        self.paint_properties()?;
        self.advance_viewer(now);

        if (self.window.first_frame >= window::FirstFrame::Submitted
            || (!self.services.places_pending && !self.services.text_pending))
            && let Some(slots) = self.paint()?
        {
            self.services.trim_due = (slots > 1).then_some(now + QUIET_NS);
        }

        if self.window.first_frame == window::FirstFrame::Presented {
            self.update_devices();

            if self.services.gvfs_due.is_some_and(|due| now >= due) {
                self.services.gvfs_due = None;
                self.services.pending_mounts = Some(self.mounts.snapshot());
            }

            if let Some(mounts) = self.services.pending_mounts.take() {
                if mounts
                    .iter()
                    .any(|mount| mount.filesystem == "fuse.gvfsd-fuse")
                    && let Some(link) = &self.services.gvfs
                {
                    let _ = link.start();
                }

                self.queue_places();
                self.lanes.cancel(DEVICES_TOKEN);
                self.lanes.load(
                    DEVICES_TOKEN,
                    None,
                    Priority::Visible,
                    Task::Devices(mounts, self.settings.hidden_mounts.clone()),
                );
            }

            self.queue_metadata();
            self.queue_folder_size();

            if self.settings.grid.active && !self.services.tile_symbols_requested {
                self.services.tile_symbols_requested = self.lanes.load(
                    TILE_SYMBOLS_TOKEN,
                    None,
                    Priority::Visible,
                    Task::TileSymbols,
                );
            }

            self.queue_thumbnails(now);
        }

        if self.services.trim_due.is_some_and(|due| now >= due) {
            self.window.target.trim();

            if let Some(surface) = &mut self.window.dialog_surface {
                surface.trim();
            }

            if let Some(viewport) = &mut self.window.viewport {
                viewport.trim();
            }

            self.services.trim_due = None;
        }

        if self.services.space_due.is_some_and(|due| now >= due) {
            self.services.space_due = None;
            self.queue_space();
        }

        let loader_due = self.lanes.advance(now)?;
        let timers = [
            self.seat.next_repeat(),
            loader_due,
            listing_due,
            self.services.trim_due,
            self.services.space_due,
            self.services.gvfs_due,
            self.operation_deadline(now),
            caret_due,
            self.drag_deadline(now),
            self.menu_deadline(now),
        ];
        let next = timers.into_iter().flatten().min();
        self.trace.emit(format_args!(
            "files-idle timers={}",
            timers.into_iter().flatten().count()
        ));

        Ok(ControlFlow::Continue(next))
    }

    pub fn queue_places(&mut self) {
        self.sidebar.edits.reload = self.services.places_pending;

        if !self.services.places_pending {
            self.services.places_pending = self.lanes.load(
                PLACES_TOKEN,
                None,
                Priority::Visible,
                Task::Places(self.settings.bookmarks.clone()),
            );
        }
    }

    fn update_mounts(&mut self, file: &mut File) -> io::Result<()> {
        self.services.pending_mounts = Some(self.mounts.read(file)?);
        self.reset_thumbnails();

        Ok(())
    }

    pub fn space_after_change(&mut self) {
        self.services
            .space_due
            .get_or_insert_with(|| monotonic_ns() + QUIET_NS);
    }

    fn reload(&mut self, mut settings: Settings) {
        self.instance.apply_preferences(&mut settings);
        self.view_toggle = settings.grid.view_toggle();
        self.list.click = None;

        if self.settings.hidden_mounts != settings.hidden_mounts
            && let Ok(mut file) = File::open("/proc/self/mountinfo")
        {
            let _ = self.update_mounts(&mut file);
        }

        self.update_text(&settings);
        let device_rows_changed = self.settings.device_rows != settings.device_rows;

        self.set_viewer_motion(settings.image_motion);

        self.settings = settings;
        self.lookup_archiver();
        self.reset_thumbnails();

        if device_rows_changed {
            self.refresh_devices();
        }

        self.apply_filter();
        self.queue_places();
        self.relayout();
        self.trace.emit(format_args!("files-config-reloaded"));
    }

    pub(super) fn report(&mut self, message: String) {
        stilra_log::warn!("app", "{message}");
        self.status = message;
        self.damage.add(self.layout.footer);
    }
}
