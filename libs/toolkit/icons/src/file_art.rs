use std::collections::VecDeque;
use std::sync::Arc;

use super::{
    dirs,
    file_symbols::THEMES,
    load::{self, Raster},
    lookup::{Search, Step},
    theme,
};

/// Theme artwork for one icon name at the requested sides.
///
/// ```no_run
/// let chains = [vec!["text-x-python".to_owned(), "text-x-generic".to_owned()]];
/// let art = stilra_icons::FileArt::load(&chains, &[48, 64]);
/// assert!(art.len() <= chains.len());
/// ```
pub struct FileArt {
    name: Arc<str>,
    rasters: Vec<Raster>,
}

impl FileArt {
    /// For each chain, the first name the theme has artwork for. Reads icon
    /// files, so call it on a worker.
    pub fn load(chains: &[Vec<String>], sides: &[u32]) -> Vec<(usize, Self)> {
        let mut themes = theme::chain(THEMES, &dirs::icon_dirs());
        let pixmaps = dirs::pixmap_dirs();
        let mut found: Vec<(usize, Self)> = Vec::new();

        for (index, chain) in chains.iter().enumerate() {
            for name in chain {
                if let Some((_, existing)) = found.iter().find(|(_, art)| &*art.name == name) {
                    let art = Self {
                        name: existing.name.clone(),
                        rasters: Vec::new(),
                    };

                    found.push((index, art));
                    break;
                }

                let rasters: Vec<Raster> = sides
                    .iter()
                    .filter_map(|&side| side_raster(name, side, &mut themes, &pixmaps))
                    .collect();

                if !rasters.is_empty() {
                    found.push((
                        index,
                        Self {
                            name: name.as_str().into(),
                            rasters,
                        },
                    ));
                    break;
                }
            }
        }

        found
    }

    pub fn name(&self) -> &Arc<str> {
        &self.name
    }
}

/// The first theme file for `name` at `side` that decodes.
fn side_raster(
    name: &str,
    side: u32,
    themes: &mut [theme::Theme],
    pixmaps: &[std::path::PathBuf],
) -> Option<Raster> {
    let mut search = Search::named(name, side);
    let mut budget = u32::MAX;

    while let Step::Found(path) = search.step(themes, pixmaps, &mut budget) {
        if let Some(raster) = load::load(&path, side) {
            return Some(raster);
        }
    }

    None
}

/// Bounded cache of theme artwork by icon name and side, filled from workers
/// and read while painting.
///
/// ```
/// let art = stilra_icons::FileArtCache::default();
/// assert!(art.image("text-x-python", 48).is_none());
/// ```
#[derive(Default)]
pub struct FileArtCache {
    entries: VecDeque<(Arc<str>, Raster)>,
}

const CAPACITY: usize = 256;

impl FileArtCache {
    pub fn insert(&mut self, art: FileArt) {
        for raster in art.rasters {
            self.entries
                .retain(|(name, kept)| !(*name == art.name && kept.side == raster.side));

            if self.entries.len() >= CAPACITY {
                self.entries.pop_front();
            }

            self.entries.push_back((art.name.clone(), raster));
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|(entry, _)| &**entry == name)
    }

    /// Premultiplied square artwork closest to `side`, preferring larger.
    pub fn image(&self, name: &str, side: u32) -> Option<(usize, &[u32])> {
        let (_, raster) = self
            .entries
            .iter()
            .filter(|(entry, _)| &**entry == name)
            .min_by_key(|(_, raster)| (raster.side.abs_diff(side), raster.side < side))?;

        Some((raster.side as usize, &raster.pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(name: &str, sides: &[u32]) -> FileArt {
        FileArt {
            name: name.into(),
            rasters: sides
                .iter()
                .map(|&side| Raster {
                    side,
                    pixels: vec![0; (side * side) as usize],
                })
                .collect(),
        }
    }

    #[test]
    fn picks_closest_side_and_replaces() {
        let mut cache = FileArtCache::default();
        cache.insert(art("a", &[48, 64, 92]));
        assert_eq!(cache.image("a", 70).unwrap().0, 64);
        assert_eq!(cache.image("a", 20).unwrap().0, 48);
        cache.insert(art("a", &[48]));
        assert_eq!(cache.len(), 3);
        assert!(cache.image("b", 48).is_none());
    }

    #[test]
    fn stays_bounded() {
        let mut cache = FileArtCache::default();

        for index in 0..CAPACITY + 40 {
            cache.insert(art(&format!("n{index}"), &[48]));
        }

        assert_eq!(cache.len(), CAPACITY);
        assert!(!cache.contains("n0"));
        assert!(cache.contains(&format!("n{}", CAPACITY + 39)));
    }
}
