mod gvfs;
mod icons;
mod launch;
mod mounts;
mod replies;
mod startup;
mod watch;

use std::{fs::File, ops::ControlFlow, path::Path, sync::Arc};

use files_ops::{
    lanes::{Lanes, Priority},
    loader::{IconTask, Task},
};

use stilra_app::{DesktopShell, Runtime, ui::Text, wl};

use stilra_config::WatchedConfig;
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
pub(super) const QUIET_NS: u64 = 1_000_000_000;

type Result<T> = std::io::Result<T>;

#[derive(Default)]
pub(super) struct Services {
    pub(super) places_pending: bool,
    pub(super) text_pending: bool,
    mount_refresh: mounts::MountRefresh,
    gvfs: Option<stilra_app::system_bus::SystemHandle<'static, App, gvfs::MountTracker>>,
    gvfs_due: Option<u64>,
    space_due: Option<u64>,
    pub(super) trim_due: Option<u64>,
    tile_symbols_requested: bool,
    first_icons: stilra_app::ui::icon::Hold,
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
    let mut seat = DesktopShell::bind_seat(&globals, &queue)?;
    seat.bind_pinch(&globals, &queue);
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
        super::viewer::Embedded::attach(
            &mut runtime,
            settings.animations == super::theme::Animations::On,
        )?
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
        network: Default::default(),
        pathbar: Default::default(),
        input: Default::default(),
        filter: Default::default(),
        menu: None,
        pending_menu: None,
        menu_serial: None,
        menu_icons: Default::default(),
        properties: None,
        flash: Default::default(),
        property_watch: runtime.attach(super::properties::Watch::default(), |app, ()| {
            app.refresh_properties();
            Ok(())
        })?,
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

    app.sync_sharing_menu();
    app.start_browser(&mut runtime, path, &mut mounts)?;
    runtime.on_readable(app_watch, move |app, watch| {
        watch::watched(app, watch, watch_clipboard)
    })?;
    runtime.on_completions(completions, App::reply)?;
    runtime.on_priority(mounts, |app, file| {
        app.update_mounts(file)?;
        Ok(true)
    })?;

    runtime.watch_config(config_watch, Settings::reload, |app, candidate| {
        if let Some(snapshot) = candidate {
            app.reload(snapshot);
        }
    })?;

    Ok((app, runtime))
}

impl App {
    pub(super) fn update(&mut self) -> Result<ControlFlow<(), Option<u64>>> {
        let now = monotonic_ns();

        if self.window.closed {
            self.navigation.folder_sizes.cancel();
            self.close_network();
        }

        let waiting_for_flash = self.window.closed && self.finish_flash_on_close();
        if self.window.closed {
            let operations = self.finish_operations_on_close(now);
            let thumbnails = self.finish_thumbnails_on_close(now);

            let bookmarks = self.finish_bookmarks_on_close(now);
            if let Some(due) = operations
                .into_iter()
                .chain(thumbnails)
                .chain(bookmarks)
                .min()
            {
                let loader = self.lanes.advance(now)?;
                return Ok(ControlFlow::Continue(Some(
                    loader.map_or(due, |loader| due.min(loader)),
                )));
            }

            if waiting_for_flash || self.sidebar.edits.writing() {
                return Ok(ControlFlow::Continue(self.lanes.advance(now)?));
            }
            return Ok(ControlFlow::Break(()));
        }

        let network_due = self.network_deadline(now);
        self.apply_window_request();
        let listing_due = self.slow_listing_due(now);
        wl::seat::dispatch_repeats(self, now);
        let caret_due = self.text_caret_deadline(now);

        if self.window.awaiting_frame && self.window.target.ready() {
            self.window.awaiting_frame = false;
            self.trace.emit(format_args!("files-presented"));

            if self.window.first_frame == window::FirstFrame::Submitted {
                self.window.first_frame = window::FirstFrame::Presented;
                self.trace
                    .emit(format_args!("files-ready ns={}", now - self.trace.start));
            }
        }

        self.paint_menus()?;
        self.paint_drag()?;
        self.paint_properties()?;

        if (self.window.first_frame >= window::FirstFrame::Submitted
            || (!self.services.places_pending
                && !self.services.text_pending
                && self.icons_ready(now)))
            && let Some(slots) = self.paint()?
        {
            self.services.trim_due = (slots > 1).then_some(now + QUIET_NS);
        }

        if self.window.first_frame == window::FirstFrame::Presented {
            self.update_devices();

            self.queue_mounts(now);
            self.queue_metadata();
            self.queue_folder_size();

            if self.settings.grid.active && !self.services.tile_symbols_requested {
                self.services.tile_symbols_requested = self.lanes.icons(IconTask::Tiles);
            }

            self.queue_thumbnails(now);
        }

        if self.services.trim_due.is_some_and(|due| now >= due) {
            self.trim_idle_memory(now);
        }

        if self.services.space_due.is_some_and(|due| now >= due) {
            self.services.space_due = None;
            self.queue_space();
        }

        let loader_due = self.lanes.advance(now)?;
        let timers = [
            self.seat.next_repeat(),
            self.thumbnails.retry_deadline(),
            loader_due,
            self.services.first_icons.due(now),
            listing_due,
            self.services.trim_due,
            self.services.space_due,
            self.services.gvfs_due,
            self.operation_deadline(now),
            caret_due,
            self.drag_deadline(now),
            self.list.scroll_deadline(
                now,
                self.started
                    && self.window.first_frame != window::FirstFrame::Unconfigured
                    && !self.window.awaiting_frame
                    && self.window.target.can_repaint(self.view_size),
            ),
            self.sidebar.scroll_deadline(now),
            self.menu_deadline(now),
            network_due,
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

        if self.settings.look.theme != settings.look.theme
            && let Some(menu) = &mut self.menu
        {
            menu.damage_menu();
        }
        self.update_text(&settings);
        let device_rows_changed = self.settings.device_rows != settings.device_rows;

        self.settings = settings;
        self.lookup_archiver();
        self.reset_thumbnails();

        if device_rows_changed {
            self.refresh_devices();
        }

        self.apply_filter();
        self.queue_places();
        self.relayout();

        if let Some(dialog) = &self.properties {
            self.damage_properties(dialog.id);
        }

        self.trace.emit(format_args!("files-config-reloaded"));
    }

    pub(super) fn report(&mut self, message: String) {
        stilra_log::warn!("app", "{message}");
        self.status = message;
        self.damage.add(self.layout.footer);
    }
}
