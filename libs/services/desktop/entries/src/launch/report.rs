use std::fmt::Display;

use stilra_dbus::{Connection, notification::error_notice};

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

// Sent before returning: the launcher exits right after a failed launch.
fn notify(app: &str, summary: String, body: String) {
    let notice = error_notice("Stilra", "", &summary, &body);
    let sent = Connection::session().and_then(|mut bus| bus.send(notice));

    if let Err(error) = sent {
        stilra_log::warn!("launch", app = app, "Cannot show the failure: {error}");
    }
}
