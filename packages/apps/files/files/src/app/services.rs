mod launch;
mod replies;

use std::{fs::File, io, ops::ControlFlow, os::fd::AsFd, path::PathBuf, process::Child, sync::Arc};

use files_ops::{
    lanes::{Lanes, Priority},
    loader::Task,
};

use stilra_app::{
    Runtime,
    ui::Text,
    wl::{self, Seat, Source},
};

use stilra_config::WatchedConfig;
use stilra_os::mountinfo::Mount;
use stilra_sys::{
    event::{SignalEvent, SignalWatch},
    inotify::{DirectoryWatch, WatchId},
    time::monotonic_ns,
};

use stilra_time::TimeZone;

use super::{
    App, Trace,
    layout::Layout,
    navigation::{Direction, Navigation},
    theme::Settings,
    window,
};

const PLACES_TOKEN: u64 = 0;
const DEVICES_TOKEN: u64 = 1;
const TIME_ZONE_TOKEN: u64 = u64::MAX;
const QUIET_NS: u64 = 1_000_000_000;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Watches {
    mounts: File,
    config: Option<WatchedConfig>,
}

#[derive(Default)]
pub(super) struct Services {
    places_pending: bool,
    pending_mounts: Option<Vec<Mount>>,
    space_due: Option<u64>,
    trim_due: Option<u64>,
    children: Vec<Child>,
    signals: Option<SignalWatch>,
}

pub(super) fn run(config: PathBuf, path: PathBuf) -> Result<()> {
    let trace = Trace::new();
    let signals = SignalWatch::new()?;
    let signal_fd = signals.as_fd().try_clone_to_owned()?;
    let settings = Settings::load(&config);
    let (source, globals) = Source::<App>::connect()?;
    let queue = source.handle();
    let mut seat = Seat::<window::Role>::builder()
        .pointer()
        .keyboard()
        .repeat()
        .build();
    seat.attach(globals.bind_range(&queue, 3..=4)?);
    let window = window::Window::new(&globals, queue)?;
    let watch = Arc::new(DirectoryWatch::with_attributes(&[])?);
    let clipboard = files_ops::fileops::clipboard::Clipboard::open()?;
    let watch_clipboard = clipboard.watch(&watch).ok();
    let (lanes, completions) = Lanes::new(watch.clone())?;
    let app_watch = watch.clone();
    let text = Text::from_look(&settings.look);
    let layout = Layout::new(window::DEFAULT_SIZE, 240, settings.grid);
    let mut watches = Watches {
        config: WatchedConfig::open(&config).ok(),
        mounts: File::open("/proc/self/mountinfo")?,
    };

    let mut app = App {
        window,
        settings,
        config,
        seat,
        watch,
        lanes,
        text,
        trace,
        view_size: window::DEFAULT_SIZE,
        layout,
        damage: Default::default(),
        zone: TimeZone::utc(),
        sidebar: Default::default(),
        mounts: Default::default(),
        list: Default::default(),
        thumbnails: Default::default(),
        navigation: Navigation::new(path.clone()),
        pathbar: Default::default(),
        input: Default::default(),
        filter: Default::default(),
        menu: None,
        property_watch: files_ops::properties::PropertyWatch::new().ok(),
        ops: Default::default(),
        clipboard,
        status: String::new(),
        services: Services {
            signals: Some(signals),
            ..Services::default()
        },
        started: false,
        metadata_for_change: false,
        pending_list_trace: None,
        pending_changes: 0,
        scroll_paint: super::paint::ScrollPaint::from_env(),
    };

    app.update_mounts(&mut watches.mounts)?;
    app.navigate(path, Direction::Reload);
    app.queue_places();
    app.lanes
        .load(TIME_ZONE_TOKEN, None, Priority::Visible, Task::TimeZone);
    app.relayout();

    let mut runtime = Runtime::new(source)?;

    app.watch_properties(&mut runtime)?;

    runtime.on_readable(app_watch, move |app, watch| {
        watched(app, watch, watch_clipboard)
    })?;
    runtime.on_readable(completions, |app, completions| {
        completions.drain(|reply| app.reply(reply))?;
        Ok(true)
    })?;
    runtime.on_priority(watches.mounts, |app, file| {
        app.update_mounts(file)?;
        Ok(true)
    })?;

    if let Some(config) = watches.config.take() {
        runtime.on_readable(config, |app, config| {
            if let Some(settings) = config.on_ready(Settings::load)? {
                app.reload(settings);
            }

            Ok(true)
        })?;
    }

    runtime.on_readable(signal_fd, |app, _| {
        if let Some(signals) = app.services.signals.as_mut() {
            while let Some(event) = signals.read()? {
                if event == SignalEvent::Stop {
                    app.window.closed = true;
                    break;
                }
            }
        }

        app.services.reap();
        Ok(true)
    })?;

    runtime.run_until(&mut app, App::update)
}

fn watched(app: &mut App, watch: &DirectoryWatch, clipboard: Option<WatchId>) -> Result<bool> {
    let mut clipboard_changed = false;
    let mut properties_changed = false;
    watch.drain(|event| {
        properties_changed |= event.overflow()
            || (event.watch == app.navigation.watch
                && app
                    .menu
                    .as_ref()
                    .and_then(|popup| popup.target.as_deref())
                    .is_some_and(|path| path.file_name() == event.name));
        if clipboard.is_some() && event.watch == clipboard {
            clipboard_changed = true;
        } else {
            clipboard_changed |= event.overflow();
            app.watch_change(event);
        }
    })?;

    if properties_changed {
        app.refresh_properties();
    }

    if clipboard_changed {
        app.refresh_clipboard();
    }

    Ok(true)
}

impl Services {
    fn reap(&mut self) {
        self.children
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

impl App {
    fn update(&mut self) -> Result<ControlFlow<(), Option<u64>>> {
        let now = monotonic_ns();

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

        let listing_due = self.slow_listing_due(now);
        wl::seat::dispatch_repeats(self, now);

        if self.window.awaiting_frame && self.window.target.ready() {
            self.window.awaiting_frame = false;
            self.trace.emit(format_args!("files-presented"));

            if self.window.first_frame == window::FirstFrame::Submitted {
                self.window.first_frame = window::FirstFrame::Presented;
                self.trace
                    .emit(format_args!("files-ready ns={}", now - self.trace.start));
            }
        }

        if let Some(menu) = self.menu.as_mut() {
            menu.paint(&self.window, &mut self.text, &self.settings)?;
        }

        if (self.window.first_frame >= window::FirstFrame::Submitted
            || !self.services.places_pending)
            && let Some(slots) = self.paint()?
        {
            self.services.trim_due = (slots > 1).then_some(now + QUIET_NS);
        }

        if self.window.first_frame == window::FirstFrame::Presented {
            if let Some(mounts) = self.services.pending_mounts.take() {
                self.lanes.cancel(DEVICES_TOKEN);
                self.lanes.load(
                    DEVICES_TOKEN,
                    None,
                    Priority::Visible,
                    Task::Devices(mounts, self.settings.hidden_mounts.clone()),
                );
            }

            self.queue_metadata();
            self.queue_thumbnails(now);
        }

        if self.services.trim_due.is_some_and(|due| now >= due) {
            self.window.target.trim();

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
            self.operation_deadline(now),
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

    pub fn queue_space(&mut self) {
        for path in self.sidebar.drives.iter().flat_map(|drive| &drive.points) {
            self.lanes.load(
                DEVICES_TOKEN,
                self.mounts.device(path),
                Priority::Metadata,
                Task::Space(path.clone()),
            );
        }
    }

    pub fn space_after_change(&mut self) {
        self.services
            .space_due
            .get_or_insert_with(|| monotonic_ns() + QUIET_NS);
    }

    fn reload(&mut self, settings: Settings) {
        if self.settings.hidden_mounts != settings.hidden_mounts
            && let Ok(mut file) = File::open("/proc/self/mountinfo")
        {
            let _ = self.update_mounts(&mut file);
        }

        self.text = Text::from_look(&settings.look);
        self.settings = settings;
        self.reset_thumbnails();
        self.apply_filter();
        self.queue_places();
        self.relayout();
        self.trace.emit(format_args!("files-config-reloaded"));
    }

    pub(super) fn report(&mut self, message: String) {
        self.status = message;
        self.damage.add(self.layout.footer);
    }
}
