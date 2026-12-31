//! Process-wide shared resources, single-instance bus, preferences, and window requests.

pub mod bus;
pub mod picker;
pub mod preferences;
pub mod request;

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use files_ops::fileops::clipboard::Clipboard;
use stilra_sys::event::SignalWatch;

pub use preferences::Preferences;
pub use request::{Action, PropertiesRequest, WindowRequest, WindowRequests};

pub const BUS: u64 = 0;
pub const SIGNAL: u64 = 1;
pub const STARTUP_DEADLINE: u64 = 2;
pub const FIRST_WINDOW: u64 = 3;

type Result<T> = std::io::Result<T>;

/// Process-wide resources shared by the independent window runtimes.
#[derive(Clone)]
pub struct Shared(pub Rc<Resources>);

pub struct Resources {
    pub signals: RefCell<SignalWatch>,
    pub clipboard: Clipboard,
    pub openings: RefCell<VecDeque<WindowRequest>>,
    pub preferences: Preferences,
}

impl Shared {
    pub fn new() -> Result<Self> {
        Ok(Self(Rc::new(Resources {
            signals: RefCell::new(SignalWatch::new()?),
            clipboard: Clipboard::open()?,
            openings: RefCell::default(),
            preferences: Preferences::load(),
        })))
    }

    pub fn stop_requested(&self) -> Result<bool> {
        picker::stop_requested(|| self.0.signals.borrow_mut().read())
    }

    #[inline]
    pub fn clipboard(&self) -> &Clipboard {
        &self.0.clipboard
    }

    #[inline]
    pub fn preferences(&self) -> &Preferences {
        &self.0.preferences
    }
}
