//! Errors returned by this crate.

use std::{fmt, io};

use wayland_client::{ConnectError, DispatchError, backend::WaylandError, globals::GlobalError};

/// Why connecting, binding, allocating or dispatching failed.
///
/// ```text
/// use stilra_wlclient::Error;
///
/// let error = Error::MissingGlobal("wl_shm");
///
/// assert_eq!(error.to_string(), "compositor lacks wl_shm");
/// ```
pub enum Error {
    /// `WAYLAND_DISPLAY` is unset or the socket refused the connection.
    Connect(ConnectError),
    /// The initial registry roundtrip failed.
    Globals(GlobalError),
    /// The compositor does not advertise this interface.
    MissingGlobal(&'static str),
    /// The compositor advertises the interface below the version needed.
    OldGlobal {
        interface: &'static str,
        minimum: u32,
    },
    /// A buffer would exceed the 2 GiB a `wl_shm_pool` can address, or is empty.
    BufferSize { width: u32, height: u32 },
    /// The connection broke while reading or flushing.
    Wayland(WaylandError),
    /// An event handler or the connection failed during dispatch.
    Dispatch(DispatchError),
    /// A descriptor operation (memory, timer, poll) failed.
    Io(io::Error),
}

impl Error {
    /// Whether the established compositor socket closed during I/O.
    pub fn compositor_disconnected(&self) -> bool {
        match self {
            Self::Wayland(WaylandError::Io(error))
            | Self::Dispatch(DispatchError::Backend(WaylandError::Io(error))) => matches!(
                error.kind(),
                io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::UnexpectedEof
            ),
            _ => false,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Connect(error) => write!(formatter, "cannot connect to the compositor: {error}"),
            Self::Globals(error) => write!(formatter, "cannot list globals: {error}"),
            Self::MissingGlobal(interface) => write!(formatter, "compositor lacks {interface}"),
            Self::OldGlobal { interface, minimum } => {
                write!(
                    formatter,
                    "compositor has {interface} older than version {minimum}"
                )
            }
            Self::BufferSize { width, height } => {
                write!(formatter, "buffer size {width}x{height} out of range")
            }
            Self::Wayland(error) => write!(formatter, "wayland connection: {error}"),
            Self::Dispatch(error) => write!(formatter, "wayland dispatch: {error}"),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

/// Same text as `Display`: a derived `Debug` would add code to every app for
/// output nobody reads differently.
impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl std::error::Error for Error {}

impl From<ConnectError> for Error {
    fn from(error: ConnectError) -> Self {
        Self::Connect(error)
    }
}

impl From<GlobalError> for Error {
    fn from(error: GlobalError) -> Self {
        Self::Globals(error)
    }
}

impl From<WaylandError> for Error {
    fn from(error: WaylandError) -> Self {
        Self::Wayland(error)
    }
}

impl From<DispatchError> for Error {
    fn from(error: DispatchError) -> Self {
        Self::Dispatch(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Lets I/O-edge code (`io::Result`) use `?` on Wayland errors; a transport error keeps its kind.
impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        match error {
            Error::Io(error) => error,
            error => Self::other(error),
        }
    }
}
