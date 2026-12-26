//! Application ID to raster: desktop entry, theme chain, file search, decode.

use super::{
    disk::{self, Cached},
    load,
    load::Raster,
    lookup::{Search, Step},
    theme,
    themes::Themes,
};

use crate::{AppIcons, Desktop};

use std::path::{Path, PathBuf};

/// Resolves installed application or theme icons on a background worker.
///
/// ```no_run
/// let mut icons = stilra_icons_themes::IconLookup::new(stilra_icons_themes::Desktop::NONE);
/// let icon = icons.app("firefox", Some("firefox"), 24, 2);
/// ```
pub struct IconLookup(Resolver);

impl IconLookup {
    pub fn new(desktop: Desktop) -> Self {
        Self(Resolver::build(
            &[crate::DEFAULT_THEME, "Papirus"],
            (desktop.applications)(),
        ))
    }

    pub fn app(&mut self, id: &str, icon: Option<&str>, size: u32, scale: u32) -> Option<Raster> {
        let load = self.0.start(id, icon, size, scale);
        self.finish(load)
    }

    /// Read the theme chain on first use and return the number of loaded themes.
    pub fn load_themes(&mut self) -> usize {
        self.0.themes.parts().0.len()
    }

    /// Find a theme file for a caller with its own bounded decoder.
    /// Untrusted names may only identify a single component.
    pub fn theme_path(&mut self, name: &str, side: u32) -> Option<PathBuf> {
        self.theme_map(name, side, |path| Some(path.to_owned()))
    }

    /// Try each theme candidate in order, preserving the caller's decoder
    /// and resource limits. A rejected file advances to the next candidate.
    pub fn theme_map<T>(
        &mut self,
        name: &str,
        side: u32,
        mut decode: impl FnMut(&Path) -> Option<T>,
    ) -> Option<T> {
        if !theme::is_plain_name(name) {
            return None;
        }
        let mut search = Search::new(strip_extension(name), side, 1);
        loop {
            let (chain, pixmaps) = self.0.themes.parts();
            match search.step(chain, pixmaps, &mut 128) {
                Step::Found(path) => {
                    if let Some(value) = decode(&path) {
                        return Some(value);
                    }
                }
                Step::Missing => return None,
                Step::Pending => (),
            }
        }
    }

    pub fn named(&mut self, name: &str, size: u32, scale: u32) -> Option<Raster> {
        if !theme::is_plain_name(name) {
            return None;
        }
        self.finish(Load {
            names: vec![name.to_owned()],
            appimage: usize::MAX,
            name: 0,
            size,
            scale,
            search: None,
        })
    }

    fn finish(&mut self, mut load: Load) -> Option<Raster> {
        loop {
            match self.0.advance(&mut load, None, &mut 128) {
                LoadStep::Pending => (),
                LoadStep::Missing => return None,
                LoadStep::Decoded(raster) => return Some(raster),
            }
        }
    }
}

/// Everything read from disk once, when the first icon is wanted; the theme chain only
/// when the shared cache misses.
pub struct Resolver {
    themes: Themes,
    applications: Box<dyn AppIcons>,
}

pub(super) enum LoadStep {
    Pending,
    Missing,
    Decoded(Raster),
}

impl Resolver {
    /// `requested` lists the configured theme and its fallbacks in priority order.
    pub fn build(requested: &[&str], applications: Box<dyn AppIcons>) -> Self {
        Self {
            themes: Themes::new(requested),
            applications,
        }
    }

    /// Starts loading the icon for `app_id` at logical `size` and `scale`.
    /// Writes queued disk cache entries; `here` on a worker, else in the background.
    pub fn flush(&mut self, here: bool) {
        self.themes.flush(here);
    }

    pub fn start(&self, app_id: &str, window_name: Option<&str>, size: u32, scale: u32) -> Load {
        // Path split: `Icon=` of installed or user `.desktop` files is trusted and may be an
        // absolute file. Window names and app IDs come from clients and resolve through theme
        // lookup only, so a name holding a path separator is dropped.
        let mut names = Vec::new();
        names.extend(
            window_name
                .filter(|name| theme::is_plain_name(name))
                .map(str::to_owned),
        );
        names.extend(self.applications.icon_name(app_id));
        let appimage = names.len();

        for name in [app_id.to_owned(), app_id.to_lowercase()] {
            if theme::is_plain_name(&name) {
                names.push(name);
            }
        }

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
                let key = disk::key(strip_extension(name), load.size, load.scale, true);

                if load.search.is_none() {
                    match self.themes.cached(&key) {
                        Cached::Hit(raster) => return LoadStep::Decoded(raster),
                        Cached::Missing => {
                            load.name += 1;
                            continue;
                        }
                        Cached::Unknown if !self.themes.is_read() => {
                            // Reading the theme indexes is a step of its own.
                            self.themes.parts();
                            *budget = 0;
                        }
                        Cached::Unknown => {}
                    }
                }

                let search = load.search.get_or_insert_with(|| {
                    Search::new(strip_extension(name), load.size, load.scale)
                });
                let (chain, pixmaps) = self.themes.parts();

                match search.step(chain, pixmaps, budget) {
                    Step::Found(path) => Some(path),
                    Step::Pending => return LoadStep::Pending,
                    Step::Missing => {
                        self.themes.store(&key, None);
                        None
                    }
                }
            };

            if let Some(path) = path {
                if let Some((raster, source)) = load::load_stamped(&path, pixel_size) {
                    if !candidate.is_absolute() {
                        let key = disk::key(strip_extension(name), load.size, load.scale, true);
                        self.themes.store(&key, Some((&path, &raster, &source)));
                    }

                    return LoadStep::Decoded(raster);
                }

                if !candidate.is_absolute() {
                    continue;
                }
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

#[cfg(test)]
mod tests;
