//! Zero-dependency typed error enum for panel operations.
use std::{fmt, io};

/// Typed panel error preserving OS/I/O sources without external error crates.
#[derive(Debug)]
pub enum PanelError {
    /// Invalid CLI flag or configuration argument.
    Config(&'static str),
    /// Surface geometry exceeded Wayland buffer limits.
    SurfaceTooLarge,
    /// Underlying I/O or runtime failure.
    Io(io::Error),
}

pub type Result<T> = std::result::Result<T, PanelError>;

impl fmt::Display for PanelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => formatter.write_str(msg),
            Self::SurfaceTooLarge => formatter.write_str("panel surface too large"),
            Self::Io(err) => err.fmt(formatter),
        }
    }
}

impl std::error::Error for PanelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Config(_) | Self::SurfaceTooLarge => None,
        }
    }
}

impl From<io::Error> for PanelError {
    #[inline]
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<PanelError> for io::Error {
    #[inline]
    fn from(err: PanelError) -> Self {
        match err {
            PanelError::Io(io) => io,
            other => io::Error::other(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PanelError;
    use std::{error::Error, io};

    #[test]
    fn preserves_io_source_and_display() {
        let err = PanelError::from(io::Error::new(io::ErrorKind::BrokenPipe, "pipe"));
        assert!(err.source().is_some());
        assert_eq!(err.to_string(), "pipe");

        let cfg = PanelError::Config("bad flag");
        assert!(cfg.source().is_none());
        assert_eq!(cfg.to_string(), "bad flag");

        let big = PanelError::SurfaceTooLarge;
        assert!(big.source().is_none());
        assert_eq!(big.to_string(), "panel surface too large");
    }
}
