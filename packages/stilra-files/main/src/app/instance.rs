mod bus;
mod preferences;
mod request;

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    os::fd::AsFd,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use files_ops::fileops::clipboard::Clipboard;
use stilra_app::Runtime;
use stilra_sys::event::{Poll, SignalEvent, SignalWatch};

use super::{App, services};
use preferences::Preferences;
pub(super) use request::{WindowRequest, WindowRequests};

type Result<T> = std::io::Result<T>;

const BUS: u64 = 0;
const SIGNAL: u64 = 1;
const STARTUP_DEADLINE: u64 = 2;
const FIRST_WINDOW: u64 = 3;

/// Process-wide resources shared by the independent window runtimes.
#[derive(Clone)]
pub(super) struct Shared(Rc<Resources>);

struct Resources {
    signals: RefCell<SignalWatch>,
    clipboard: Clipboard,
    openings: RefCell<VecDeque<WindowRequest>>,
    preferences: Preferences,
}

impl Shared {
    fn new() -> Result<Self> {
        Ok(Self(Rc::new(Resources {
            signals: RefCell::new(SignalWatch::new()?),
            clipboard: Clipboard::open()?,
            openings: RefCell::default(),
            preferences: Preferences::load(),
        })))
    }

    fn stop_requested(&self) -> Result<bool> {
        let mut stop = false;
        while let Some(signal) = self.0.signals.borrow_mut().read()? {
            stop |= signal == SignalEvent::Stop;
        }
        Ok(stop)
    }

    pub fn clipboard(&self) -> &Clipboard {
        &self.0.clipboard
    }

    pub(super) fn preferences(&self) -> &Preferences {
        &self.0.preferences
    }
}

static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct WindowLoop {
    runtime: Runtime<'static, App>,
    app: App,
}

impl WindowLoop {
    fn open(config: &Path, request: WindowRequest, shared: Shared) -> Result<Self> {
        let (app, runtime) = services::window(config, request, shared)?;
        stilra_app::profiling::phase("startup:window");
        Ok(Self { runtime, app })
    }

    fn dispatch(&mut self) -> Result<bool> {
        let running = self.runtime.dispatch_ready(&mut self.app, App::update);
        stilra_app::profiling::phase_once("startup:first-dispatch", &FIRST);
        running
    }

    fn keep_running(&mut self) -> bool {
        match self.dispatch() {
            Ok(running) => running,
            Err(error) => {
                stilra_log::warn!("app", "files: Window closed: {error}");
                false
            }
        }
    }
}

pub(super) fn run_picker(
    config: PathBuf,
    picker: stilra_desktop::file_picker::PickerRequest,
) -> Result<()> {
    let directory = std::env::current_dir()?.join(&picker.initial);
    let directory = directory
        .ancestors()
        .find(|path| path.is_dir())
        .unwrap_or(Path::new("/"));
    let mut request = WindowRequest::folder(directory.to_owned());
    request.picker = Some(picker);
    let shared = Shared::new()?;
    let mut window = WindowLoop::open(&config, request, shared.clone())?;
    let poll = Poll::new()?;
    poll.watch(window.runtime.as_fd(), FIRST_WINDOW)?;

    poll.watch(shared.0.signals.borrow().as_fd(), SIGNAL)?;
    while window.dispatch()? {
        if poll.wait()? == SIGNAL && shared.stop_requested()? {
            window.app.window.closed = true;
        }
    }

    let (paths, filter) = window
        .app
        .picker
        .take()
        .map_or_else(<_>::default, |picker| (picker.result, picker.filter));
    stilra_desktop::file_picker::portal::reply_paths(&paths, filter, std::io::stdout().lock())?;
    if let Err(error) = shared.preferences().save_picker_widths(&config) {
        stilra_log::warn!("config", "files: could not save picker widths: {error}");
    }
    Ok(())
}

pub(super) fn run(config: PathBuf, directory: Option<PathBuf>) -> Result<()> {
    let poll = Arc::new(Poll::new()?);
    let first = directory.map(WindowRequest::folder);
    let mut awaiting_first_request = first.is_none();
    let open_windows = Rc::new(std::cell::Cell::new(usize::from(first.is_some())));

    let mut bus = match bus::start(&poll, first.as_ref(), open_windows.clone())? {
        bus::Startup::ExistingInstance => return Ok(()),
        bus::Startup::Local(bus) => bus,
    };

    stilra_app::profiling::phase("startup:bus");
    let shared = Shared::new()?;
    poll.watch(shared.0.signals.borrow().as_fd(), SIGNAL)?;
    shared.0.openings.borrow_mut().extend(first);

    if let Some(bus) = &mut bus {
        enqueue_openings(&shared, bus.take_requests());
    }

    let mut windows = BTreeMap::new();
    let mut next = FIRST_WINDOW;
    let mut stopping = false;

    loop {
        while let Some(request) = take_opening(&shared) {
            if stopping {
                continue;
            }

            awaiting_first_request = false;

            if windows.len() >= bus::MAX_OPEN_WINDOWS {
                stilra_log::warn!(
                    "app",
                    "files: Window limit ({}) reached; ignoring request",
                    bus::MAX_OPEN_WINDOWS
                );
                continue;
            }

            match WindowLoop::open(&config, request, shared.clone())
                .and_then(|mut window| Ok(window.dispatch()?.then_some(window)))
            {
                Ok(Some(window)) => {
                    poll.watch(window.runtime.as_fd(), next)?;
                    windows.insert(next, window);
                    open_windows.set(windows.len());
                    next += 1;
                }
                Ok(None) => {}
                Err(error) if windows.is_empty() => return Err(error),
                Err(error) => stilra_log::warn!("app", "files: Could not open window: {error}"),
            }
        }
        open_windows.set(windows.len());

        if windows.is_empty() && (!awaiting_first_request || bus.is_none()) {
            shared.preferences().save(&config)?;
            return Ok(());
        }

        match poll.wait()? {
            SIGNAL => {
                if shared.stop_requested()? && !stopping {
                    stopping = true;
                    bus = None;
                    windows.retain(|_, window| {
                        window.app.window.closed = true;
                        window.keep_running()
                    });
                    open_windows.set(windows.len());
                }
            }
            BUS => {
                if let Some(service) = &mut bus {
                    match service.dispatch() {
                        Ok(()) => enqueue_openings(&shared, service.take_requests()),
                        Err(error) => {
                            stilra_log::warn!("app", "files: FileManager1: {error}");
                            bus = None;
                        }
                    }
                }
            }
            token => {
                if let Some(window) = windows.get_mut(&token)
                    && !window.keep_running()
                {
                    windows.remove(&token);
                    open_windows.set(windows.len());
                }
            }
        }
    }
}

fn enqueue_openings(shared: &Shared, requests: VecDeque<WindowRequest>) {
    let mut openings = shared.0.openings.borrow_mut();
    let room = bus::MAX_PENDING_REQUESTS.saturating_sub(openings.len());
    openings.extend(requests.into_iter().take(room));
}

fn take_opening(shared: &Shared) -> Option<WindowRequest> {
    shared.0.openings.borrow_mut().pop_front()
}
