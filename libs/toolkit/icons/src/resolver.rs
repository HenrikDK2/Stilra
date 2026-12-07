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

pub(super) enum LoadStep {
    Pending,
    Missing,
    Decoded(Raster),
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
    pub fn start(&self, app_id: &str, window_name: Option<&str>, size: u32, scale: u32) -> Load {
        let mut names = Vec::new();
        names.extend(
            window_name
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
        );
        names.extend(self.applications.icon_name(app_id).or_else(|| {
            self.applications
                .user_entry(app_id)
                .and_then(|entry| entry.icon)
        }));
        let appimage = names.len();
        names.push(app_id.to_owned());
        names.push(app_id.to_lowercase());

        Load {
            names,
            appimage,
            name: 0,
            size,
            scale,
            search: None,
        }
    }

    /// Continues the search within the current turn's probe budget.
    pub fn advance(&mut self, load: &mut Load, image: Option<&[u8]>, budget: &mut u32) -> LoadStep {
        let Some(pixel_size @ 1..) = load.size.checked_mul(load.scale) else {
            return LoadStep::Missing;
        };

        while let Some(name) = load.names.get(load.name) {
            if load.name == load.appimage
                && load.search.is_none()
                && let Some(raster) = image.and_then(|bytes| load::decode(bytes, pixel_size))
            {
                return LoadStep::Decoded(raster);
            }

            let candidate = Path::new(name);

            let path = if candidate.is_absolute() {
                candidate.is_file().then(|| candidate.to_path_buf())
            } else {
                let search = load.search.get_or_insert_with(|| {
                    Search::new(strip_extension(name), load.size, load.scale)
                });

                match search.step(&mut self.chain, &self.pixmaps, budget) {
                    Step::Found(path) => Some(path),
                    Step::Pending => return LoadStep::Pending,
                    Step::Missing => None,
                }
            };

            if let Some(raster) = path.and_then(|path| load::load(&path, pixel_size)) {
                return LoadStep::Decoded(raster);
            }

            load.name += 1;
            load.search = None;
        }

        LoadStep::Missing
    }
}

/// An icon being loaded: the names still to try and the search for the current one.
pub struct Load {
    names: Vec<String>,
    appimage: usize,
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
