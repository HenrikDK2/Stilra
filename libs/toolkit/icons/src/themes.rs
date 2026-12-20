//! A theme chain read only when the shared disk cache cannot answer.

use super::{
    dirs,
    disk::{self, Cached, Disk},
    load,
    load::Raster,
    lookup::{Search, Step},
    spread,
    theme::{self, Theme},
};

use std::{collections::HashMap, path::PathBuf};

pub struct Themes {
    requested: Vec<String>,
    icon_dirs: Vec<PathBuf>,
    pub pixmaps: Vec<PathBuf>,
    chain: Option<Vec<Theme>>,
    /// Opened on first use; `None` inside when the cache is unavailable or switched off.
    disk: Option<Option<Disk>>,
    /// Names no theme or pixmap directory has at any size.
    absent: HashMap<String, std::time::Instant>,
}

impl Themes {
    pub fn new(requested: &[&str]) -> Self {
        Self {
            requested: requested.iter().map(|name| (*name).to_owned()).collect(),
            icon_dirs: dirs::icon_dirs(),
            pixmaps: dirs::pixmap_dirs(),
            chain: None,
            disk: None,
            absent: HashMap::new(),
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
                stilra_sys::opt_active!("icon-disk-cache");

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
        if self
            .absent
            .get(name)
            .is_some_and(|time| stilra_sys::time::instant().duration_since(*time) < crate::MISS_TTL)
        {
            return None;
        }

        let key = disk::key(name, side, 1, false);

        match self.cached(&key) {
            Cached::Hit(raster) => return Some(raster),
            Cached::Missing => return None,
            Cached::Unknown => {}
        }

        let mut search = Search::named(name, side);
        let mut budget = u32::MAX;
        let mut files = false;

        loop {
            let (chain, pixmaps) = self.parts();
            let Step::Found(path) = search.step(chain, pixmaps, &mut budget) else {
                break;
            };
            files = true;

            if let Some(raster) = load::load(&path, side) {
                self.store(&key, Some((&path, &raster)));
                return Some(raster);
            }
        }

        // A search falls back to the closest size, so a name without any file is
        // missing at every other side too.
        if !files {
            self.note_absent(name);
        }

        self.store(&key, None);
        None
    }

    fn note_absent(&mut self, name: &str) {
        const MAX_ABSENT: usize = 4096;
        const MAX_ABSENT_NAME_BYTES: usize = 256;

        if name.len() > MAX_ABSENT_NAME_BYTES {
            return;
        }
        if self.absent.len() >= MAX_ABSENT {
            self.absent.clear();
        }
        self.absent
            .insert(name.to_owned(), stilra_sys::time::instant());
    }

    /// [`Self::named`] for many icons, decoding the files the cache lacks on several threads.
    pub fn named_all(&mut self, wanted: &[(&str, u32)]) -> Vec<Option<Raster>> {
        // opt-switch: owner=icons since=2026-12-16
        if !stilra_sys::opt!("icon-parallel-decode") {
            return wanted
                .iter()
                .map(|&(name, side)| self.named(name, side))
                .collect();
        }
        stilra_sys::opt_active!("icon-parallel-decode");

        let mut found = Vec::with_capacity(wanted.len());
        let mut misses = Vec::new();
        let keys: Vec<String> = wanted
            .iter()
            .map(|&(name, side)| disk::key(name, side, 1, false))
            .collect();
        for (index, &(name, side)) in wanted.iter().enumerate() {
            let cached = if self.absent.get(name).is_some_and(|time| {
                stilra_sys::time::instant().duration_since(*time) < crate::MISS_TTL
            }) {
                Cached::Missing
            } else {
                self.cached(&keys[index])
            };

            found.push(match cached {
                Cached::Hit(raster) => Some(raster),
                Cached::Missing => None,
                Cached::Unknown => {
                    match self.first_file(name, side) {
                        Some(path) => misses.push((index, path)),
                        None => {
                            self.note_absent(name);
                            self.store(&keys[index], None);
                        }
                    }

                    None
                }
            });
        }

        let decoded = spread::map(&misses, |(index, path)| load::load(path, wanted[*index].1));

        for ((index, path), raster) in misses.iter().zip(decoded) {
            let (name, side) = wanted[*index];
            found[*index] = match raster {
                Some(raster) => {
                    self.store(&keys[*index], Some((path, &raster)));
                    Some(raster)
                }
                // The search continues past a file that fails to decode.
                None => self.named(name, side),
            };
        }

        found
    }

    fn first_file(&mut self, name: &str, side: u32) -> Option<PathBuf> {
        let (chain, pixmaps) = self.parts();
        let mut budget = u32::MAX;

        match Search::named(name, side).step(chain, pixmaps, &mut budget) {
            Step::Found(path) => Some(path),
            Step::Missing | Step::Pending => None,
        }
    }

    #[cfg(test)]
    pub fn set_test_disk(&mut self, disk: Disk) {
        self.disk = Some(Some(disk));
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
            absent: HashMap::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_cache_bounds_entry_count_and_oversized_names() {
        let mut themes = Themes::with_chain(Vec::new(), Vec::new());
        let oversized = "x".repeat(300);
        themes.note_absent(&oversized);
        assert!(themes.absent.is_empty());

        for i in 0..5000 {
            themes.note_absent(&format!("missing-icon-{i}"));
        }
        assert!(themes.absent.len() <= 4096);
    }
}
