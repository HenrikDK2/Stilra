use std::fmt::Display;

use super::Launch;

/// Tells the user, and the log, that `app` did not start.
///
/// ```no_run
/// stilra_desktop_entries::report_launch_failure("Editor", "file is missing");
/// ```
pub fn report_launch_failure(app: &str, reason: impl Display) {
    stilra_log::warn!("launch", app = app, "Cannot start app: {reason}");
    let notice = Launch::new("notify-send")
        .args(["-a", "Stilra", "--"])
        .arg(format!("Cannot open {app}"))
        .arg(reason.to_string())
        .app_id("notify-send");

    if let Err(error) = notice.spawn_independent() {
        stilra_log::warn!("launch", app = app, "Cannot show the failure: {error}");
    }
}
