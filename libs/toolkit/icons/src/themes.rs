//! A theme chain read only when the shared disk cache cannot answer.

use super::{
    dirs,
    disk::{self, Cached, Disk},
    load,
    load::Raster,
    lookup::{Search, Step},
    theme::{self, Theme},
};

use std::path::PathBuf;

pub struct Themes {
    requested: Vec<String>,
    icon_dirs: Vec<PathBuf>,
    pub pixmaps: Vec<PathBuf>,
    chain: Option<Vec<Theme>>,
    /// Opened on first use; `None` inside when the cache is unavailable or switched off.
    disk: Option<Option<Disk>>,
}

impl Themes {
    pub fn new(requested: &[&str]) -> Self {
        Self {
            requested: requested.iter().map(|name| (*name).to_owned()).collect(),
            icon_dirs: dirs::icon_dirs(),
            pixmaps: dirs::pixmap_dirs(),
            chain: None,
            disk: None,
        }
    }

    pub fn is_read(&self) -> bool {
        self.chain.is_some()
    }

    /// The chain and pixmap directories, reading every `index.theme` on first use.
    pub fn parts(&mut self) -> (&mut [Theme], &[PathBuf]) {
        if self.chain.is_none() {
            let requested: Vec<&str> = self.requested.iter().map(String::as_str).collect();
            let chain = theme::chain(&requested, &self.icon_dirs);
            warn_unavailable(&requested, &chain);

            if let Some(Some(disk)) = &mut self.disk {
                disk.adopt(&roots(&chain));
            }

            self.chain = Some(chain);
        }

        (self.chain.as_deref_mut().unwrap_or_default(), &self.pixmaps)
    }

    fn disk(&mut self) -> Option<&mut Disk> {
        self.disk
            .get_or_insert_with(|| {
                // opt-switch: owner=icons since=2026-12-16
                if !stilra_sys::opt!("icon-disk-cache") {
                    return None;
                }

                let requested: Vec<&str> = self.requested.iter().map(String::as_str).collect();
                let mut disk = Disk::open(&requested, &self.icon_dirs, &self.pixmaps)?;

                if let Some(chain) = &self.chain {
                    disk.adopt(&roots(chain));
                }

                Some(disk)
            })
            .as_mut()
    }

    pub fn cached(&mut self, key: &str) -> Cached {
        self.disk().map_or(Cached::Unknown, |disk| disk.get(key))
    }

    pub fn store(&mut self, key: &str, found: Option<(&std::path::Path, &Raster)>) {
        if let Some(disk) = self.disk() {
            disk.put(key, found);
        }
    }

    /// Writes queued cache entries: on this thread for workers, else in the background.
    pub fn flush(&mut self, here: bool) {
        if let Some(Some(disk)) = &mut self.disk {
            if here {
                disk.flush()
            } else {
                disk.write_later()
            }
        }
    }

    /// The first theme file for `name` at a physical `side` that decodes, searching
    /// every context at once (no application preference).
    pub fn named(&mut self, name: &str, side: u32) -> Option<Raster> {
        let key = disk::key(name, side, 1, false);

        match self.cached(&key) {
            Cached::Hit(raster) => return Some(raster),
            Cached::Missing => return None,
            Cached::Unknown => {}
        }

        let mut search = Search::named(name, side);
        let mut budget = u32::MAX;

        loop {
            let (chain, pixmaps) = self.parts();
            let Step::Found(path) = search.step(chain, pixmaps, &mut budget) else {
                break;
            };

            if let Some(raster) = load::load(&path, side) {
                self.store(&key, Some((&path, &raster)));
                return Some(raster);
            }
        }

        self.store(&key, None);
        None
    }

    /// A chain read up front, without the disk cache.
    #[cfg(test)]
    pub fn with_chain(chain: Vec<Theme>, pixmaps: Vec<PathBuf>) -> Self {
        Self {
            requested: Vec::new(),
            icon_dirs: Vec::new(),
            pixmaps,
            chain: Some(chain),
            disk: Some(None),
        }
    }
}

fn roots(chain: &[Theme]) -> Vec<&std::path::Path> {
    chain
        .iter()
        .flat_map(|theme| theme.roots.iter().map(|root| root.path()))
        .collect()
}

fn warn_unavailable(requested: &[&str], chain: &[Theme]) {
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
}
