//! Typed zero-dependency errors for the screenshot editor.

use std::{fmt, io, num::ParseIntError};

/// Error returned by the screenshot editor and CLI topology parser.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Wayland(stilra_wlclient::Error),
    WaylandBackend(stilra_wlclient::wayland_client::backend::WaylandError),
    Encode(stilra_image_api::Error),
    Capture(String),
    MissingArg(&'static str),
    UnknownOption(String),
    ParseInt {
        field: &'static str,
        source: ParseIntError,
    },
    OutputUnavailable(String),
    NoOutput,
    InvalidState(&'static str),
}

impl Error {
    pub(crate) fn into_io(self) -> io::Error {
        match self {
            Self::Io(error) => error,
            other => io::Error::other(other.to_string()),
        }
    }

    pub(crate) fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Io(error) => error.raw_os_error(),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Wayland(error) => error.fmt(formatter),
            Self::WaylandBackend(error) => error.fmt(formatter),
            Self::Encode(error) => error.fmt(formatter),
            Self::Capture(message) => formatter.write_str(message),
            Self::MissingArg(what) => write!(formatter, "missing {what}"),
            Self::UnknownOption(option) => write!(formatter, "unknown screenshot option {option}"),
            Self::ParseInt { field, source } => write!(formatter, "invalid {field}: {source}"),
            Self::OutputUnavailable(name) => write!(formatter, "output {name} is unavailable"),
            Self::NoOutput => formatter.write_str("no output"),
            Self::InvalidState(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Wayland(error) => Some(error),
            Self::WaylandBackend(error) => Some(error),
            Self::ParseInt { source, .. } => Some(source),
            Self::Encode(_)
            | Self::Capture(_)
            | Self::MissingArg(_)
            | Self::UnknownOption(_)
            | Self::OutputUnavailable(_)
            | Self::NoOutput
            | Self::InvalidState(_) => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<stilra_wlclient::Error> for Error {
    fn from(error: stilra_wlclient::Error) -> Self {
        Self::Wayland(error)
    }
}

impl From<stilra_wlclient::wayland_client::backend::WaylandError> for Error {
    fn from(error: stilra_wlclient::wayland_client::backend::WaylandError) -> Self {
        Self::WaylandBackend(error)
    }
}

impl From<stilra_image_api::Error> for Error {
    fn from(error: stilra_image_api::Error) -> Self {
        Self::Encode(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use std::error::Error as StdError;

    use super::*;

    #[test]
    fn display_and_source_preserve_underlying_errors() {
        let io_err = Error::from(io::Error::new(io::ErrorKind::NotFound, "missing file"));
        assert!(io_err.source().is_some());
        assert_eq!(io_err.to_string(), "missing file");

        let parse_err = "abc"
            .parse::<i32>()
            .map_err(|source| Error::ParseInt {
                field: "coordinate",
                source,
            })
            .unwrap_err();
        assert!(parse_err.source().is_some());
        assert!(parse_err.to_string().contains("invalid coordinate"));

        let missing = Error::OutputUnavailable("DP-3".to_owned());
        assert!(missing.source().is_none());
        assert_eq!(missing.to_string(), "output DP-3 is unavailable");
    }
}
