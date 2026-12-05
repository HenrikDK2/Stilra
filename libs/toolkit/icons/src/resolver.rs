//! Application ID to raster: desktop entry, theme chain, file search, decode.

use super::{
    dirs, load,
    load::Raster,
    lookup::{Search, Step},
    theme::{self, Theme},
};

use std::path::{Path, PathBuf};
use stilra_desktop::Applications;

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
        let chain = theme::chain(requested, &icon_dirs);

        if let Some(name) = requested.first()
            && !chain.iter().any(|theme| theme.name == *name)
        {
            stilra_log::warn!(
                "icon",
                requested = name,
                fallback = chain.first().map(|theme| theme.name.as_str()),
                "icon theme unavailable"
            );
        }

        Self {
            chain,
            applications: Applications::installed(),
            pixmaps: dirs::pixmap_dirs(),
        }
    }

    /// Starts loading the icon for `app_id` at logical `size` and `scale`.
    pub fn start(&self, app_id: &str, size: u32, scale: u32) -> Load {
        Load {
            names: self.names(app_id),
            name: 0,
            size,
            scale,
            search: None,
        }
    }

    /// Continues `load` within `budget`; `Some` once the icon is decoded or known missing.
    pub fn advance(&mut self, load: &mut Load, budget: &mut u32) -> Option<Option<Raster>> {
        while let Some(name) = load.names.get(load.name) {
            let search = load
                .search
                .get_or_insert_with(|| Search::new(strip_extension(name), load.size, load.scale));

            let path = match self.absolute(name) {
                Some(found) => found,
                None => match search.step(&mut self.chain, &self.pixmaps, budget) {
                    Step::Found(path) => Some(path),
                    Step::Pending => return None,
                    Step::Missing => None,
                },
            };

            if let Some(raster) = path.and_then(|path| load::load(&path, load.size * load.scale)) {
                return Some(Some(raster));
            }

            load.name += 1;
            load.search = None;
        }

        Some(None)
    }

    /// For an absolute icon name: `Some` with whether the file exists; otherwise `None`.
    fn absolute(&self, name: &str) -> Option<Option<PathBuf>> {
        let path = Path::new(name);

        path.is_absolute()
            .then(|| path.is_file().then(|| path.to_path_buf()))
    }

    /// Icon names to try: the desktop entry's, then the app ID itself.
    fn names(&self, app_id: &str) -> Vec<String> {
        let mut names: Vec<String> = self.applications.icon_name(app_id).into_iter().collect();
        names.push(app_id.to_owned());
        names.push(app_id.to_lowercase());
        names.dedup();

        names
    }
}

/// An icon being loaded: the names still to try and the search for the current one.
pub struct Load {
    names: Vec<String>,
    name: usize,
    size: u32,
    scale: u32,
    search: Option<Search>,
}

/// Some entries name a file with its extension.
fn strip_extension(name: &str) -> &str {
    name.strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name)
}
