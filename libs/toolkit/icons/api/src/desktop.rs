//! What the icon lookup needs from the desktop-entry database, supplied by the caller.

use std::{collections::HashMap, fs::File, path::Path, sync::Arc};

/// Icon names of installed applications.
pub trait AppIcons: Send {
    /// The `Icon=` value of the application `app_id`: an installed entry first, then a user entry.
    fn icon_name(&self, app_id: &str) -> Option<String>;
}

impl AppIcons for Arc<HashMap<String, String>> {
    fn icon_name(&self, app_id: &str) -> Option<String> {
        self.get(app_id).cloned()
    }
}

struct NoApps;

impl AppIcons for NoApps {
    fn icon_name(&self, _: &str) -> Option<String> {
        None
    }
}

/// Desktop lookups behind plain function pointers, so the icon crate stays below the
/// desktop services. `stilra_desktop::icon_lookup()` supplies the installed-system one.
#[derive(Clone, Copy)]
pub struct Desktop {
    /// Reads the application database; called once, when the first icon is wanted.
    pub applications: fn() -> Box<dyn AppIcons>,
    /// Whether `path` is an AppImage executable.
    pub is_app_image: fn(&Path) -> bool,
    /// The embedded icon bytes of an AppImage, at most `max_bytes`.
    pub app_image_icon: fn(&File, u64) -> Option<Vec<u8>>,
}

impl Desktop {
    /// No applications and no AppImages: theme lookup only.
    pub const NONE: Self = Self {
        applications: || Box::new(NoApps),
        is_app_image: |_| false,
        app_image_icon: |_, _| None,
    };
}
