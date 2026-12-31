//! The desktop lookups the icon crate takes as plain function pointers.

use crate::{Applications, read_app_image_icon};
use std::fs::File;
use std::path::Path;
use stilra_icons_api::{AppIcons, Desktop};

struct Installed(Applications);

impl AppIcons for Installed {
    fn icon_name(&self, app_id: &str) -> Option<String> {
        self.0
            .icon_name(app_id)
            .or_else(|| self.0.user_entry(app_id).and_then(|entry| entry.icon))
    }
}

/// Installed applications and AppImage artwork for `stilra_icons_themes::Icons::with_desktop`.
///
/// ```
/// let icons = stilra_icons_themes::Icons::with_desktop("hicolor", stilra_desktop_entries::icon_lookup());
/// assert!(!icons.has_pending());
/// ```
pub fn icon_lookup() -> Desktop {
    Desktop {
        applications: || Box::new(Installed(Applications::installed())),
        // Reads the header of an image without the suffix; artwork runs on a worker.
        is_app_image: |path: &Path| crate::is_app_image(path) || crate::has_app_image_header(path),
        app_image_icon: |file: &File, max: u64| read_app_image_icon(file, max),
    }
}
