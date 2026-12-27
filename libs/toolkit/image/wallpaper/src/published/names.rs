//! The name a monitor's frame is stored under. It follows the monitor to another connector:
//! docks hand out new connector names on each plug.

use super::MAX_NAME;

/// Name for the frame of the monitor `description` (make, model and serial) on `connector`.
/// `twin`: another monitor with the same description already uses the plain name.
///
/// ```
/// use stilra_image_wallpaper::published::name;
/// assert_eq!(name("DP-3", "ACM Wide 27 42", false), "ACM_Wide_27_42");
/// assert_eq!(name("DP-3", "ACM Wide 27", true), "ACM_Wide_27-DP-3");
/// assert_eq!(name("Virtual-1", "", false), "Virtual-1");
/// ```
pub fn name(connector: &str, description: &str, twin: bool) -> String {
    if description.is_empty() {
        return connector.to_owned();
    }

    let suffix = if twin {
        format!("-{connector}")
    } else {
        String::new()
    };
    let plain = |c: char| {
        if c.is_ascii_alphanumeric() || c == '-' {
            c
        } else {
            '_'
        }
    };
    let room = MAX_NAME.saturating_sub(suffix.len());

    description
        .chars()
        .map(plain)
        .take(room)
        .chain(suffix.chars())
        .collect()
}

/// The names to look for when showing the frame of a monitor, the closest first.
pub fn lookup_names(connector: &str, description: &str) -> [String; 3] {
    [
        name(connector, description, true),
        name(connector, description, false),
        connector.to_owned(),
    ]
}
