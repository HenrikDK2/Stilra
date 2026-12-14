use std::{fmt, io};

use stilra_dbus::{Kind, Message};

const GIO: &str = "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code";
const ALREADY_MOUNTED: &str =
    "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code17";
const UNKNOWN: &str = concat!(
    "Could not connect to this network location. ",
    "Check the server, share address and account permissions",
);

#[derive(Debug)]
struct Failure {
    reason: &'static str,
    detail: &'static str,
    gio_code: Option<u32>,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.detail)
    }
}

impl std::error::Error for Failure {}

fn failure(
    kind: io::ErrorKind,
    reason: &'static str,
    detail: &'static str,
    gio_code: Option<u32>,
) -> io::Error {
    io::Error::new(
        kind,
        Failure {
            reason,
            detail,
            gio_code,
        },
    )
}

pub(super) fn gio_code(error: &io::Error) -> Option<u32> {
    error
        .get_ref()
        .and_then(|error| error.downcast_ref::<Failure>())
        .and_then(|failure| failure.gio_code)
}

fn code(name: &str) -> Option<u32> {
    let value = name.strip_prefix(GIO)?;
    if value.is_empty()
        || value.len() > 3
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || value.len() > 1 && value.starts_with('0')
    {
        return None;
    }
    value.parse().ok()
}

pub(super) fn reason(error: &io::Error) -> &'static str {
    error
        .get_ref()
        .and_then(|error| error.downcast_ref::<Failure>())
        .map_or("local", |failure| failure.reason)
}

pub(super) fn already_mounted(message: &Message) -> bool {
    message.kind == Kind::Error && message.error_name.as_deref() == Some(ALREADY_MOUNTED)
}

/// Remote text can contain server-controlled content. Only known error identities
/// select local messages and diagnostic labels; neither bodies nor names escape.
pub(super) fn remote(message: &Message) -> io::Error {
    use io::ErrorKind;

    let name = message.error_name.as_deref().unwrap_or("");
    if let Some(code) = code(name) {
        return gio(code);
    }
    let (kind, reason, detail) = match name {
        "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.DBus.Error.AuthFailed" => (
            ErrorKind::PermissionDenied,
            "bus_access_denied",
            "The session bus denied access to GVfs. Check your session permissions",
        ),
        "org.freedesktop.DBus.Error.NoReply"
        | "org.freedesktop.DBus.Error.Timeout"
        | "org.freedesktop.DBus.Error.TimedOut" => (
            ErrorKind::TimedOut,
            "bus_timeout",
            "GVfs did not respond in time. Check the service and network connection",
        ),
        "org.freedesktop.DBus.Error.ServiceUnknown"
        | "org.freedesktop.DBus.Error.NameHasNoOwner"
        | "org.freedesktop.DBus.Error.Spawn.ServiceNotFound"
        | "org.freedesktop.DBus.Error.Spawn.ExecFailed"
        | "org.freedesktop.DBus.Error.Spawn.Failed"
        | "org.freedesktop.DBus.Error.Disconnected"
        | "org.freedesktop.DBus.Error.NoServer" => (
            ErrorKind::NotConnected,
            "service_unavailable",
            "GVfs is unavailable. Check that GVfs and its SMB backend are running",
        ),
        "org.freedesktop.DBus.Error.UnknownMethod"
        | "org.freedesktop.DBus.Error.UnknownInterface"
        | "org.freedesktop.DBus.Error.UnknownObject" => (
            ErrorKind::Unsupported,
            "protocol_unsupported",
            "GVfs does not support this request. Check the installed GVfs service",
        ),
        "org.freedesktop.DBus.Error.InvalidArgs" => (
            ErrorKind::InvalidInput,
            "protocol_invalid",
            "GVfs rejected the network request. Check the server and share address",
        ),
        _ => return unknown(),
    };
    failure(kind, reason, detail, None)
}

fn gio(code: u32) -> io::Error {
    use io::ErrorKind;

    let (kind, reason, detail) = match code {
        1 => (
            ErrorKind::NotFound,
            "not_found",
            "The network location was not found. Check the server and share address",
        ),
        13 => (
            ErrorKind::InvalidInput,
            "invalid_location",
            "GVfs rejected the network location. Check the server and share address",
        ),
        14 => (
            ErrorKind::PermissionDenied,
            "access_denied",
            "Sign-in or share access was denied. Check the account details and share permissions",
        ),
        15 => (
            ErrorKind::Unsupported,
            "location_unsupported",
            "This network location is not supported. Check that the GVfs SMB backend is installed",
        ),
        16 => (
            ErrorKind::NotConnected,
            "not_mounted",
            "The network location is not mounted. Connect to the share again",
        ),
        18 => (
            ErrorKind::NotConnected,
            "connection_closed",
            "The GVfs connection was closed. Connect to the share again",
        ),
        19 | 30 => (
            ErrorKind::Interrupted,
            "cancelled",
            "Network sign-in or connection was cancelled",
        ),
        24 => (
            ErrorKind::TimedOut,
            "network_timeout",
            "The connection timed out. Check the server and network connection",
        ),
        28 => (
            ErrorKind::NotFound,
            "server_not_found",
            "The network server could not be found. Check its address and your network connection",
        ),
        35 => (
            ErrorKind::InvalidData,
            "invalid_response",
            "GVfs returned an invalid response. Reconnect and try again",
        ),
        37 | 38 => (
            ErrorKind::NotConnected,
            "server_unreachable",
            "The network server is unreachable. Check the server and network connection",
        ),
        39 => (
            ErrorKind::ConnectionRefused,
            "connection_refused",
            "The network server refused the connection. Check that file sharing is enabled",
        ),
        _ => (ErrorKind::Other, "remote_failure", UNKNOWN),
    };
    failure(kind, reason, detail, Some(code))
}

fn unknown() -> io::Error {
    failure(io::ErrorKind::Other, "remote_failure", UNKNOWN, None)
}

pub(super) fn fuse_unavailable() -> io::Error {
    failure(
        io::ErrorKind::NotConnected,
        "fuse_unavailable",
        concat!(
            "The share connected, but local file access is unavailable. ",
            "Check that the GVfs FUSE service is running",
        ),
        None,
    )
}
