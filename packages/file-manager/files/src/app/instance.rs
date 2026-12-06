mod bus;
mod request;

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    fs,
    os::fd::AsFd,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use files_ops::fileops::clipboard::Clipboard;
use stilra_app::Runtime;
use stilra_os::{AtomicWrite, xdg};
use stilra_sys::event::{Poll, SignalEvent, SignalWatch};

use super::{App, services};
pub(super) use request::{WindowRequest, WindowRequests};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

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
    zoom: Cell<[Option<usize>; 2]>,
    zoom_changed: Cell<[bool; 2]>,
}

impl Shared {
    fn new() -> Result<Self> {
        Ok(Self(Rc::new(Resources {
            signals: RefCell::new(SignalWatch::new()?),
            clipboard: Clipboard::open()?,
            openings: RefCell::default(),
            zoom: Cell::new(std::array::from_fn(|mode| {
                fs::read_to_string(zoom_path(mode)?)
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })),
            zoom_changed: Cell::default(),
        })))
    }

    pub fn clipboard(&self) -> &Clipboard {
        &self.0.clipboard
    }

    pub(super) fn zoom(&self) -> [Option<usize>; 2] {
        self.0.zoom.get()
    }

    fn save_zoom(&self) -> std::io::Result<()> {
        for (mode, changed) in self.0.zoom_changed.get().into_iter().enumerate() {
            if changed && let (Some(path), Some(step)) = (zoom_path(mode), self.zoom()[mode]) {
                AtomicWrite::private(path).write(step.to_string().as_bytes())?;
            }
        }

        Ok(())
    }
}

struct WindowLoop {
    runtime: Runtime<'static, App>,
    app: App,
}

impl WindowLoop {
    fn open(config: &Path, request: WindowRequest, shared: Shared) -> Result<Self> {
        let (app, runtime) = services::window(config, request, shared)?;
        Ok(Self { runtime, app })
    }

    fn dispatch(&mut self) -> Result<bool> {
        self.runtime.dispatch_ready(&mut self.app, App::update)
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

pub(super) fn run(config: PathBuf, directory: Option<PathBuf>) -> Result<()> {
    let poll = Arc::new(Poll::new()?);
    let first = directory.map(WindowRequest::folder);
    let mut awaiting_first_request = first.is_none();

    let mut bus = match bus::start(&poll, first.as_ref())? {
        bus::Startup::ExistingInstance => return Ok(()),
        bus::Startup::Local(bus) => bus,
    };

    let shared = Shared::new()?;
    poll.watch(shared.0.signals.borrow().as_fd(), SIGNAL)?;
    shared.0.openings.borrow_mut().extend(first);

    if let Some(bus) = &mut bus {
        shared
            .0
            .openings
            .borrow_mut()
            .append(&mut bus.take_requests());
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

            match WindowLoop::open(&config, request, shared.clone())
                .and_then(|mut window| Ok(window.dispatch()?.then_some(window)))
            {
                Ok(Some(window)) => {
                    poll.watch(window.runtime.as_fd(), next)?;
                    windows.insert(next, window);
                    next += 1;
                }
                Ok(None) => {}
                Err(error) if windows.is_empty() => return Err(error),
                Err(error) => stilra_log::warn!("app", "files: Could not open window: {error}"),
            }
        }

        if windows.is_empty() && (!awaiting_first_request || bus.is_none()) {
            shared.save_zoom()?;
            return Ok(());
        }

        match poll.wait()? {
            SIGNAL => {
                let mut stop_requested = false;

                while let Some(signal) = shared.0.signals.borrow_mut().read()? {
                    stop_requested |= signal == SignalEvent::Stop;
                }

                if stop_requested && !stopping {
                    stopping = true;
                    bus = None;
                    windows.retain(|_, window| {
                        window.app.window.closed = true;
                        window.keep_running()
                    });
                }
            }
            BUS => {
                if let Some(service) = &mut bus {
                    match service.dispatch() {
                        Ok(()) => shared
                            .0
                            .openings
                            .borrow_mut()
                            .append(&mut service.take_requests()),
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
                }
            }
        }
    }
}

fn zoom_path(mode: usize) -> Option<PathBuf> {
    let name = ["files-list-zoom", "files-grid-zoom"][mode];
    xdg::state_home().map(|directory| directory.join("stilra").join(name))
}

fn take_opening(shared: &Shared) -> Option<WindowRequest> {
    shared.0.openings.borrow_mut().pop_front()
}
