use std::fmt::Display;

use super::Launch;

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

fn notify(app: &str, summary: String, body: String) {
    let notice = Launch::new("notify-send")
        .args(["-a", "Stilra", "--"])
        .arg(summary)
        .arg(body)
        .app_id("notify-send");

    if let Err(error) = notice.spawn_independent() {
        stilra_log::warn!("launch", app = app, "Cannot show the failure: {error}");
    }
}
