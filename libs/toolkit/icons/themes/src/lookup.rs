//! Icon file search through the theme chain (freedesktop Icon Theme `FindIcon`).
//!
//! Misses are expensive (one `stat` per directory), so each theme is searched in two
//! passes: every `Applications` directory ranked by size, then directories of other
//! contexts only at the exact size. Roots with an `icon-theme.cache` name the directories
//! that hold the icon, so only those are ranked and probed; the other roots skip
//! directories they do not have. A search runs in steps of bounded cost, so the caller's
//! event loop is never blocked for the whole search.

use super::{
    theme::{Directory, Theme},
    theme_cache::Formats,
};

use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
};

/// Extensions tried in each directory; `xpm` is not supported.
const EXTENSIONS: [&str; 2] = ["png", "svg"];

/// Budget cost of reading one root's cache for an icon (a handful of small reads).
const LISTING_COST: u32 = 4;

/// What one root's cache says about an icon: directory positions in the theme, with formats.
type Listing = Vec<(usize, Formats)>;

/// Outcome of one bounded step of a search.
pub enum Step {
    Found(PathBuf),
    Missing,
    /// The budget ran out; call `step` again.
    Pending,
}

/// Search for one icon name at a logical size and scale: the closest directory of the
/// first theme that has the icon, then loose files in the pixmap directories.
pub struct Search {
    name: String,
    size: u32,
    scale: u32,
    applications: bool,
    /// Position in the theme chain, or the pixmap directory list once the chain is done.
    theme: usize,
    current: Option<ThemeSearch>,
    pixmap: usize,
    /// Next format in the current theme root or pixmap directory.
    extension: usize,
    path: PathBuf,
    file_name: String,
}

/// Progress through one theme: candidate directories in preference order, and where to resume.
struct ThemeSearch {
    listings: Vec<Option<Listing>>,
    order: Vec<usize>,
    directory: usize,
    root: usize,
}

impl Search {
    pub fn new(name: &str, size: u32, scale: u32) -> Self {
        Self {
            name: name.to_owned(),
            size,
            scale,
            applications: true,
            theme: 0,
            current: None,
            pixmap: 0,
            extension: 0,
            path: PathBuf::new(),
            file_name: String::new(),
        }
    }

    pub fn named(name: &str, size: u32) -> Self {
        Self {
            applications: false,
            ..Self::new(name, size, 1)
        }
    }

    /// Continues until the icon is found, every location is exhausted or `budget` (roughly
    /// one unit per `stat`) runs out.
    pub fn step(&mut self, chain: &mut [Theme], pixmaps: &[PathBuf], budget: &mut u32) -> Step {
        if self.name.is_empty() || self.name.contains('/') {
            return Step::Missing;
        }

        while self.theme < chain.len() {
            if *budget == 0 {
                return Step::Pending;
            }

            let theme = &mut chain[self.theme];

            let mut search = match self.current.take() {
                Some(search) => search,
                None => ThemeSearch::new(theme, self, budget),
            };

            match self.advance(theme, &mut search, budget) {
                Step::Missing => self.theme += 1,
                step => {
                    self.current = Some(search);

                    return step;
                }
            }
        }

        while let Some(dir) = pixmaps.get(self.pixmap) {
            if *budget == 0 {
                return Step::Pending;
            }

            *budget = budget.saturating_sub(EXTENSIONS.len() as u32);

            if let Some(path) = self.file_in(dir, Formats::ALL) {
                return Step::Found(path);
            }

            self.pixmap += 1;
        }

        Step::Missing
    }

    /// Probes the candidate directories of `theme` until one has the icon or the budget ends.
    fn advance(&mut self, theme: &mut Theme, search: &mut ThemeSearch, budget: &mut u32) -> Step {
        while let Some(&position) = search.order.get(search.directory) {
            while search.root < theme.roots.len() {
                if *budget == 0 {
                    return Step::Pending;
                }

                let directory = &theme.directories[position];
                let root = &mut theme.roots[search.root];
                let listing = &search.listings[search.root];
                *budget = budget.saturating_sub(1);

                let formats = match listing {
                    Some(listing) => listing
                        .iter()
                        .find(|entry| entry.0 == position)
                        .map(|entry| entry.1),
                    None => root.has_directory(&directory.path).then_some(Formats::ALL),
                };

                if let Some(formats) = formats {
                    *budget = budget.saturating_sub(1);

                    if let Some(path) = self.file_in(&root.path().join(&directory.path), formats) {
                        return Step::Found(path);
                    }
                }

                search.root += 1;
            }

            search.directory += 1;
            search.root = 0;
        }

        Step::Missing
    }

    /// The next existing `<dir>/<name>.<extension>` among the `formats`.
    fn file_in(&mut self, dir: &Path, formats: Formats) -> Option<PathBuf> {
        while let Some(extension) = EXTENSIONS.get(self.extension) {
            let wanted = [formats.png, formats.svg][self.extension];
            self.extension += 1;

            if !wanted {
                continue;
            }

            self.file_name.clear();
            self.file_name.push_str(&self.name);
            self.file_name.push('.');
            self.file_name.push_str(extension);
            self.path.clear();
            self.path.push(dir);
            self.path.push(&self.file_name);

            if self.path.is_file() {
                return Some(self.path.clone());
            }
        }

        self.extension = 0;
        None
    }
}

impl ThemeSearch {
    fn new(theme: &mut Theme, search: &Search, budget: &mut u32) -> Self {
        let listings: Vec<Option<Listing>> = (0..theme.roots.len())
            .map(|root| listing(theme, root, &search.name))
            .collect();
        *budget = budget.saturating_sub(LISTING_COST * theme.roots.len() as u32);

        // Without a complete cache answer every directory is a candidate.
        let mut ranked: Vec<usize> = if listings.iter().all(Option::is_some) {
            let mut listed: Vec<usize> = listings
                .iter()
                .flatten()
                .flatten()
                .map(|entry| entry.0)
                .collect();
            listed.sort_unstable();
            listed.dedup();

            listed
        } else {
            (0..theme.directories.len()).collect()
        };
        let directories = &theme.directories;
        let distance = |directory: &Directory| directory.distance(search.size, search.scale);

        // Best match first: exact directories, then nearest sizes, larger preferred on ties.
        ranked.sort_by_key(|&position| {
            let directory = &directories[position];

            (
                distance(directory),
                directory.scale_penalty(search.scale),
                Reverse(directory.size),
            )
        });

        let applications = ranked
            .iter()
            .filter(|&&position| directories[position].holds_applications());
        let others = ranked.iter().filter(|&&position| {
            !directories[position].holds_applications() && distance(&directories[position]) == 0
        });

        let order = if search.applications {
            applications.chain(others).copied().collect()
        } else {
            ranked
        };

        Self {
            listings,
            order,
            directory: 0,
            root: 0,
        }
    }
}

/// The directories of `theme` that root `root`'s cache lists for `name`; `None` without a
/// readable cache.
fn listing(theme: &mut Theme, root: usize, name: &str) -> Option<Listing> {
    let cache = theme.roots[root].cache(&theme.directories)?;
    let holdings = cache.find(name)?;
    let mut listing = Listing::new();

    for holding in holdings {
        let path = cache.directory_name(holding.directory)?;

        if let Some(&position) = theme.directory_positions.get(path) {
            listing.push((position, holding.formats));
        }
    }

    Some(listing)
}

#[cfg(test)]
mod tests;
