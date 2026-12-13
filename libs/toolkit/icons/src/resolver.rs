//! Application ID to raster: desktop entry, theme chain, file search, decode.

use super::{
    dirs, load,
    load::Raster,
    lookup::{Search, Step},
    theme::{self, Theme},
};

use crate::{AppIcons, Desktop};

use std::path::{Path, PathBuf};

/// Resolves installed application or theme icons on a background worker.
///
/// ```no_run
/// let mut icons = stilra_icons::IconLookup::new(stilra_icons::Desktop::NONE);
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

    /// Find a theme file for a caller with its own bounded decoder.
    /// Untrusted names may only identify a single component.
    pub fn theme_path(&mut self, name: &str, side: u32) -> Option<PathBuf> {
        if !theme::is_plain_name(name) {
            return None;
        }
        let mut search = Search::new(strip_extension(name), side, 1);
        loop {
            match search.step(&mut self.0.chain, &self.0.pixmaps, &mut 128) {
                Step::Found(path) => return Some(path),
                Step::Missing => return None,
                Step::Pending => (),
            }
        }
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

/// Everything read from disk once, when the first icon is wanted.
pub struct Resolver {
    chain: Vec<Theme>,
    applications: Box<dyn AppIcons>,
    pixmaps: Vec<PathBuf>,
}

pub(super) enum LoadStep {
    Pending,
    Missing,
    Decoded(Raster),
}

impl Resolver {
    /// `requested` lists the configured theme and its fallbacks in priority order.
    pub fn build(requested: &[&str], applications: Box<dyn AppIcons>) -> Self {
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
            applications,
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
    use crate::Desktop;

    #[test]
    fn client_names_never_become_paths() {
        let resolver = Resolver::build(&["hicolor"], (Desktop::NONE.applications)());

        for hostile in ["/etc/passwd", "../../etc/x", "a/b", "/home/u/x.svg"] {
            let load = resolver.start(hostile, Some(hostile), 24, 1);
            assert!(load.names.is_empty(), "{hostile}: {:?}", load.names);
        }

        let load = resolver.start("Firefox-Dev", Some("firefox"), 24, 1);
        assert!(load.names.iter().any(|name| name == "Firefox-Dev"));
        assert!(load.names.iter().any(|name| name == "firefox-dev"));
    }

    #[test]
    fn rejects_special_and_oversized_artwork_and_resolves_linked_icon() {
        use std::{fs, os::unix::fs::symlink, process::Command, sync::mpsc, time::Duration};
        use stilra_os::file_tree::Stage;

        let stage = Stage::with_prefix(&std::env::temp_dir(), ".icons-").unwrap();
        let pipe = stage.path().join("pipe.png");
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let candidate = pipe.clone();
        let (send, receive) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            send.send(crate::load::load(&candidate, 16).is_none())
                .unwrap();
        });
        let result = receive.recv_timeout(Duration::from_secs(3));
        if result.is_err() {
            drop(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(pipe)
                    .unwrap(),
            );
        }
        worker.join().unwrap();
        assert!(result.unwrap());

        let theme = stage.path().join("fixture");
        let apps = theme.join("16x16/apps");
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            theme.join("index.theme"),
            "[Icon Theme]\nDirectories=16x16/apps\n[16x16/apps]\nSize=16\n",
        )
        .unwrap();
        let icon = stage.path().join("original");
        let bytes = b"P3\n1 1\n255\n255 0 0\n";
        fs::write(&icon, bytes).unwrap();
        symlink(icon, apps.join("linked.png")).unwrap();
        let mut oversized = bytes.to_vec();
        oversized.resize((4 << 20) + 1, b' ');
        fs::write(apps.join("oversized.png"), oversized).unwrap();
        let mut lookup = super::IconLookup(Resolver {
            chain: crate::theme::chain(&["fixture"], &[stage.path().to_path_buf()]),
            applications: (Desktop::NONE.applications)(),
            pixmaps: vec![],
        });
        assert!(lookup.named("oversized", 16, 1).is_none());
        assert_eq!(lookup.named("linked", 16, 1).unwrap().side, 16);
    }
}
