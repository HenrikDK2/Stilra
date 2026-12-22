//! Names under which this desktop's programs log and record.

/// Whether `name` starts a log or recording file name of one of the desktop's programs: the
/// name of a component, or of its binary.
pub fn is_known(name: &str) -> bool {
    matches!(
        name,
        "wm"
            | "stilra-session"
            | "panel"
            | "wallpaper"
            | "lock"
            | "files"
            | "osd"
            | "screenshot"
            | "wm-portal"
            | "stilra-notify"
            | "stilra-greeter"
            | "stilra-polkit"
            | "image-viewer"
            | "task-manager"
            | "seek"
            | "stilra-seek"
            | "stilra-task-manager"
            | "stilra-notifications-daemon"
            | "stilra-screenshot-editor"
            | "wm-portal-picker"
            // Component names above, binary names below.
            | "stilra-wm"
            | "stilra-panel"
            | "stilra-wallpaper"
            | "stilra-lock"
            | "stilra-files"
            | "stilra-osd"
            | "stilra-screenshot"
            | "stilra-portal"
            | "stilra-image-viewer"
    )
}

#[cfg(test)]
mod tests;
