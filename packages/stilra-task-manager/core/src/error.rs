//! Zero-dependency typed errors for task-manager process control and authorization.
use std::{error, fmt, io};

/// Typed error for task-manager control, validation, and I/O boundaries.
#[derive(Debug)]
pub enum Error {
    TooManyTargets { max: usize, got: usize },
    InvalidRequest(&'static str),
    ProtectedTarget { pid: u32 },
    ProcessExited { pid: u32 },
    PriorityDenied(io::Error),
    Unconfirmed,
    AuthCancelled,
    AuthFailed(&'static str),
    HelperUnavailable(&'static str),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyTargets { max, .. } => write!(formatter, "Select at most {max} processes"),
            Self::InvalidRequest(reason) => formatter.write_str(reason),
            Self::ProtectedTarget { pid } => write!(formatter, "Process {pid} is protected"),
            Self::ProcessExited { .. } => formatter.write_str("Process has exited"),
            Self::PriorityDenied(err) => write!(formatter, "Priority change refused: {err}"),
            Self::Unconfirmed => formatter.write_str("Priority unconfirmed · Refresh to check"),
            Self::AuthCancelled => formatter.write_str("Authorization cancelled"),
            Self::AuthFailed(msg) | Self::HelperUnavailable(msg) => formatter.write_str(msg),
            Self::Io(err) => err.fmt(formatter),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::PriorityDenied(err) | Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<Error> for io::Error {
    fn from(err: Error) -> Self {
        match err {
            Error::TooManyTargets { .. } => Self::other(err.to_string()),
            Error::InvalidRequest(msg) => Self::new(io::ErrorKind::InvalidInput, msg),
            Error::ProtectedTarget { .. } => {
                Self::new(io::ErrorKind::PermissionDenied, err.to_string())
            }
            Error::ProcessExited { .. } => Self::new(io::ErrorKind::NotFound, "Process has exited"),
            Error::PriorityDenied(e) | Error::Io(e) => e,
            Error::Unconfirmed => Self::other("Priority unconfirmed · Refresh to check"),
            Error::AuthCancelled => {
                Self::new(io::ErrorKind::Interrupted, "Authorization cancelled")
            }
            Error::AuthFailed(msg) | Error::HelperUnavailable(msg) => Self::other(msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as StdError;

    #[test]
    fn error_display_and_source_chain() {
        let io_err = io::Error::new(io::ErrorKind::PermissionDenied, "denied");
        let err = Error::PriorityDenied(io_err);
        assert!(err.source().is_some());
        assert!(err.to_string().contains("denied"));

        let too_many = Error::TooManyTargets {
            max: 1024,
            got: 1025,
        };
        assert_eq!(too_many.to_string(), "Select at most 1024 processes");
        assert!(too_many.source().is_none());

        let converted: io::Error = Error::AuthCancelled.into();
        assert_eq!(converted.kind(), io::ErrorKind::Interrupted);
    }
}
