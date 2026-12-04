//! Application ID to raster: desktop entry, theme chain, file search, decode.

use super::{
    desktop::Applications,
    dirs, load,
    load::Raster,
    lookup,
    theme::{self, Theme},
};

use std::path::{Path, PathBuf};

/// Everything read from disk once, when the first icon is wanted.
pub struct Resolver {
    chain: Vec<Theme>,
    applications: Applications,
    pixmaps: Vec<PathBuf>,
}

impl Resolver {
    /// `requested` lists the configured theme and its fallbacks in priority order.
    pub fn build(requested: &[&str]) -> Self {
        let icon_dirs = dirs::icon_dirs();

        Self {
            chain: theme::chain(requested, &icon_dirs),
            applications: Applications::scan(&dirs::application_dirs()),
            pixmaps: dirs::pixmap_dirs(),
        }
    }

    /// Loads the icon for `app_id` at logical `size` and `scale`.
    pub fn raster(&self, app_id: &str, size: u32, scale: u32) -> Option<Raster> {
        let edge = size * scale;

        self.names(app_id).iter().find_map(|name| {
            let path = self.find(name, size, scale)?;

            load::load(&path, edge)
        })
    }

    /// Icon names to try: the desktop entry's, then the app ID itself.
    fn names(&self, app_id: &str) -> Vec<String> {
        let mut names: Vec<String> = self.applications.icon_name(app_id).into_iter().collect();
        names.push(app_id.to_owned());
        names.push(app_id.to_lowercase());
        names.dedup();

        names
    }

    fn find(&self, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        let absolute = Path::new(name);

        if absolute.is_absolute() {
            return absolute.is_file().then(|| absolute.to_path_buf());
        }

        // Some entries name a file with its extension.
        let name = name
            .strip_suffix(".png")
            .or_else(|| name.strip_suffix(".svg"))
            .unwrap_or(name);

        lookup::find(&self.chain, &self.pixmaps, name, size, scale)
    }
}
