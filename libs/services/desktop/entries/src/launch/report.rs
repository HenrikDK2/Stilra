use std::{fmt::Display, io};

use stilra_dbus::{Connection, Kind, Message, notification::error_notice, wait_reply};

/// Tells the user, and the log, that `app` did not start.
///
/// ```no_run
/// stilra_desktop_entries::report_launch_failure("Editor", "file is missing");
/// ```
pub fn report_launch_failure(app: &str, reason: impl Display) {
    stilra_log::warn!("launch", app = app, "Cannot start app: {reason}");
    notify(app, format!("Cannot open {app}"), reason.to_string());
}

/// Tells the user, and the log, that a program dropped on the dock was not pinned.
///
/// ```no_run
/// stilra_desktop_entries::report_pin_failure("the disk is read-only");
/// ```
pub fn report_pin_failure(reason: impl Display) {
    stilra_log::warn!("launch", "Cannot pin app: {reason}");
    notify("pin", "Cannot pin the app".to_owned(), reason.to_string());
}

const DELIVERY_NS: u64 = 2_000_000_000;

// Sent before returning, because the launcher exits right after a failed launch.
// Blocks for up to the delivery limit, so a UI loop calls this from a thread.
fn notify(app: &str, summary: String, body: String) {
    let notice = error_notice("Stilra", "", &summary, &body);
    let sent = Connection::session().and_then(|bus| deliver(bus, notice));

    if let Err(error) = sent {
        stilra_log::warn!("launch", app = app, "Cannot show the failure: {error}");
    }
}

// Waits for the answer: closing earlier drops the notice with the handshake unfinished.
fn deliver(mut bus: Connection, mut notice: Message) -> io::Result<()> {
    notice.flags = 0;
    let reply = wait_reply(&mut bus, notice, DELIVERY_NS, |serial, messages| {
        messages
            .into_iter()
            .find(|message| message.reply_serial == Some(serial))
    })?;

    if reply.kind == Kind::Error {
        return Err(io::Error::other("the notification server refused it"));
    }

    Ok(())
}

#[cfg(test)]
mod tests;
