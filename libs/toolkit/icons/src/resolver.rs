//! Application ID to raster: desktop entry, theme chain, file search, decode.

use super::{
    dirs, load,
    load::Raster,
    lookup::{Search, Step},
    theme::{self, Theme},
};

use std::path::{Path, PathBuf};

/// Resolves installed application or theme icons on a background worker.
///
/// ```no_run
/// let mut icons = stilra_icons::IconLookup::new();
/// let icon = icons.app("firefox", Some("firefox"), 24, 2);
/// ```
pub struct IconLookup(Resolver);

impl IconLookup {
    pub fn new() -> Self {
        Self(Resolver::build(&[crate::DEFAULT_THEME, "Papirus"]))
    }

    pub fn app(&mut self, id: &str, icon: Option<&str>, size: u32, scale: u32) -> Option<Raster> {
        let load = self.0.start(id, icon, size, scale);
        self.finish(load)
    }

    pub fn named(&mut self, name: &str, size: u32, scale: u32) -> Option<Raster> {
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

impl Default for IconLookup {
    fn default() -> Self {
        Self::new()
    }
}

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
        // Path split: `Icon=` of installed or user `.desktop` files is trusted and may be an
        // absolute file. Window names and app IDs come from clients and resolve through theme
        // lookup only, so a name holding a path separator is dropped.
        let mut names = Vec::new();
        names.extend(
            window_name
                .filter(|name| theme::is_plain_name(name))
                .map(str::to_owned),
        );
        names.extend(self.applications.icon_name(app_id).or_else(|| {
            self.applications
                .user_entry(app_id)
                .and_then(|entry| entry.icon)
        }));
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

#[cfg(test)]
mod tests {
    use super::Resolver;

    #[test]
    fn client_names_never_become_paths() {
        let resolver = Resolver::build(&["hicolor"]);

        for hostile in ["/etc/passwd", "../../etc/x", "a/b", "/home/u/x.svg"] {
            let load = resolver.start(hostile, Some(hostile), 24, 1);
            assert!(load.names.is_empty(), "{hostile}: {:?}", load.names);
        }

        let load = resolver.start("Firefox-Dev", Some("firefox"), 24, 1);
        assert!(load.names.iter().any(|name| name == "Firefox-Dev"));
        assert!(load.names.iter().any(|name| name == "firefox-dev"));
    }
}
