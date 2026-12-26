mod cache;
mod live;
mod names;
mod roots;

use crate::{
    Font, FontInner,
    read::{TABLE_RECORDS_START, directory_size, table_range},
};

use names::{
    NAME_FAMILY, NAME_SUBFAMILY, NAME_TYPOGRAPHIC_FAMILY, NAME_TYPOGRAPHIC_SUBFAMILY, name,
};

use cache::{DirStamp, Record, Snapshot};
pub(crate) use live::shared_font;
use roots::font_roots;
use stilra_os_api::xdg;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::UNIX_EPOCH;

/// Cache file below the cache home; bump the version when the format changes.
const CACHE_FILE: &str = "stilra/font-index-v4";

/// Family of the color emoji font.
pub const EMOJI: &str = "Noto Color Emoji";

/// Families tried after the configured body font, in order.
const BODY_FALLBACKS: [&str; 5] = [
    "Inter",
    "Cantarell",
    "Noto Sans",
    "system-ui",
    "Noto Sans Symbols",
];

/// Families tried after the configured monospace font, in order.
const MONO_FALLBACKS: [&str; 3] = ["Noto Sans Mono", "Noto Sans", "Noto Sans Symbols"];

/// Whether a font with this family and legacy family name answers to `family`.
fn is_named(family: &str, name: &str, alias: &str) -> bool {
    name.eq_ignore_ascii_case(family) || alias.eq_ignore_ascii_case(family)
}

/// Some font packages expose only a variable family, such as Inter Variable.
fn variable(family: &str) -> String {
    format!("{family} Variable")
}

/// Font files by path, with their family and style names.
pub struct FontIndex {
    roots: Vec<PathBuf>,
    records: BTreeMap<PathBuf, Record>,
    /// Fonts currently live, so families sharing a file share one copy without pinning unused fallbacks.
    // PERF: Weak<FontInner> lets unused fallback font mappings drop once callers drop their Font.
    loaded: Mutex<HashMap<PathBuf, Weak<FontInner>>>,
}

impl FontIndex {
    /// Count cached font storage together with fonts held by the caller.
    pub fn retained_bytes(&self, additional: &[&Font]) -> usize {
        match self.loaded.lock() {
            Ok(loaded) => {
                let live: Vec<Font> = loaded
                    .values()
                    .filter_map(Weak::upgrade)
                    .map(|inner| Font { inner })
                    .collect();
                Font::retained_bytes(live.iter().chain(additional.iter().copied()))
            }
            Err(_) => Font::retained_bytes(additional.iter().copied()),
        }
    }

    pub fn discover() -> Self {
        let (roots, cache) = Self::sources();

        Self::scan(&roots, cache.as_deref())
    }

    /// The index for text in the `configured` families: it knows them, the fallbacks of
    /// [`Self::panel_fonts`] and the emoji font, and forgets the other fonts.
    pub fn discover_for(configured: &[&str]) -> Self {
        let (roots, cache) = Self::sources();

        Self::scan_for(&roots, cache.as_deref(), configured)
    }

    fn scan_for(roots: &[PathBuf], cache: Option<&Path>, configured: &[&str]) -> Self {
        let families = configured
            .iter()
            .chain(&BODY_FALLBACKS)
            .chain(&MONO_FALLBACKS)
            .chain([&EMOJI]);
        let families: Vec<_> = families
            .flat_map(|family| [(*family).to_owned(), variable(family)])
            .collect();
        let wanted =
            |name: &str, alias: &str| families.iter().any(|family| is_named(family, name, alias));

        if let Some(snapshot) = cache.and_then(|cache| Snapshot::read_current(cache, roots, wanted))
        {
            return Self::from_snapshot(snapshot);
        }

        let mut index = Self::scan(roots, cache);
        index
            .records
            .retain(|_, record| wanted(&record.family, &record.aliases));

        index
    }

    /// Directories with fonts, and where their index is stored.
    fn sources() -> (Vec<PathBuf>, Option<PathBuf>) {
        let roots = font_roots(xdg::home().as_deref());
        let cache = xdg::cache_home().map(|cache_home| cache_home.join(CACHE_FILE));

        (roots, cache)
    }

    /// Reuse indexed names after validating directories and mutable files.
    pub fn scan(roots: &[PathBuf], cache: Option<&Path>) -> Self {
        let mut previous = cache.and_then(Snapshot::read);

        if let Some(snapshot) = previous.take_if(|snapshot| snapshot.is_current(roots)) {
            return Self::from_snapshot(snapshot);
        }

        let snapshot = walk(roots, previous.map(|snapshot| snapshot.records));

        if let Some(path) = cache {
            let _ = snapshot.save(path);
        }

        Self::from_snapshot(snapshot)
    }

    fn from_snapshot(snapshot: Snapshot) -> Self {
        Self {
            records: snapshot.records,
            roots: snapshot.roots,
            loaded: Mutex::default(),
        }
    }

    /// Read and parse the font at `path` once while live; later calls share its data.
    fn read_font(&self, path: &Path) -> Option<Font> {
        let mut loaded = self.loaded.lock().ok()?;

        if let Some(inner) = loaded.get(path).and_then(Weak::upgrade) {
            return Some(Font { inner });
        }

        let font = if self
            .records
            .get(path)
            .is_some_and(|record| record.family == EMOJI)
        {
            Font::load_color(path)?
        } else {
            shared_font(path)?
        };
        loaded.retain(|_, face| face.strong_count() > 0);
        loaded.insert(path.to_path_buf(), Arc::downgrade(&font.inner));

        Some(font)
    }

    pub fn resolve<'a>(&'a self, family_or_path: &'a str, style: &str) -> Option<&'a Path> {
        let path = Path::new(family_or_path);

        if path.is_file() {
            return Some(path);
        }

        let family_path = |family: &str| {
            self.records
                .iter()
                .filter(|(_, record)| is_named(family, &record.family, &record.aliases))
                .min_by_key(|(path, record)| {
                    let root = self
                        .roots
                        .iter()
                        .position(|root| path.starts_with(root))
                        .unwrap_or(usize::MAX);
                    (style_rank(&record.style, style), root)
                })
                .map(|(path, _)| path.as_path())
        };

        family_path(family_or_path).or_else(|| family_path(&variable(family_or_path)))
    }

    /// Load the configured face and available panel fallback families, in order.
    pub fn panel_fonts(&self, configured: &str, mono: bool) -> Vec<Font> {
        let defaults: &[&str] = if mono {
            &MONO_FALLBACKS
        } else {
            &BODY_FALLBACKS
        };
        let mut seen = HashSet::new();

        std::iter::once(configured)
            .chain(defaults.iter().copied())
            .filter_map(|family| self.resolve(family, "Regular"))
            .filter(|path| seen.insert(*path))
            .filter_map(|path| self.read_font(path))
            .collect()
    }

    pub fn load(&self, family_or_path: &str, style: &str) -> Option<Font> {
        let path = Path::new(family_or_path);

        let path = if path.is_file() {
            path
        } else {
            self.resolve(family_or_path, style)?
        };

        self.read_font(path)
    }
}

/// Walk `roots` and read the names of every font file once per inode.
///
/// One stat per directory entry that can matter replaces canonicalizing every
/// path; `(device, inode)` drops roots, links and loops that repeat a file.
/// Names of files whose stamp matches `previous` are reused.
fn walk(roots: &[PathBuf], mut previous: Option<BTreeMap<PathBuf, Record>>) -> Snapshot {
    let mut snapshot = Snapshot {
        roots: roots.to_vec(),
        ..Snapshot::default()
    };

    let mut pending: Vec<_> = roots.iter().rev().cloned().collect();
    let mut seen = HashSet::new();

    while let Some(path) = pending.pop() {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };

        if meta.is_dir() {
            snapshot.dirs.push(DirStamp::new(path.clone(), &meta));

            if !seen.insert((meta.dev(), meta.ino())) {
                continue;
            }

            if let Ok(entries) = fs::read_dir(&path) {
                // A regular file without a font extension needs no stat.
                pending.extend(entries.flatten().filter_map(|entry| {
                    let is_plain_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                    let path = entry.path();

                    (!is_plain_file || has_font_extension(&path)).then_some(path)
                }));
            }

            continue;
        }

        if !meta.is_file() || !has_font_extension(&path) || !seen.insert((meta.dev(), meta.ino())) {
            continue;
        }

        // Reuse the cached names while the file is unchanged.
        let stamp = file_stamp(&meta);
        let record = previous
            .as_mut()
            .and_then(|records| records.remove(&path))
            .filter(|record| record.stamp == stamp)
            .or_else(|| read_record(&path, stamp, meta.len()));

        if let Some(record) = record {
            snapshot.records.insert(path, record);
        }
    }

    snapshot
}

fn has_font_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("ttf") || extension.eq_ignore_ascii_case("otf")
        })
}

fn file_stamp(meta: &fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since_epoch| since_epoch.as_nanos());
    format!(
        "{}-{modified}-{}-{}-{}-{}",
        meta.len(),
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec()
    )
}

/// Names of a TrueType outline or color bitmap font, or `None` for other files.
fn read_record(path: &Path, stamp: String, length: u64) -> Option<Record> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0; TABLE_RECORDS_START];
    file.read_exact(&mut header).ok()?;
    let directory_size = directory_size(&header)?;

    if directory_size as u64 > length {
        return None;
    }

    let mut directory = Vec::from(header);
    directory.resize(directory_size, 0);
    file.read_exact(&mut directory[TABLE_RECORDS_START..])
        .ok()?;

    let glyphs = table_range(&directory, b"glyf").or_else(|| table_range(&directory, b"CBDT"))?;
    let names = table_range(&directory, b"name")?;

    if glyphs.end as u64 > length || names.end as u64 > length {
        return None;
    }

    // Index only names. The outlines and other tables are loaded if a face is used.
    let mut data = vec![0; names.len()];
    file.read_exact_at(&mut data, names.start as u64).ok()?;
    let legacy = name(&data, NAME_FAMILY)?;

    Some(Record {
        family: name(&data, NAME_TYPOGRAPHIC_FAMILY).unwrap_or_else(|| legacy.clone()),
        style: name(&data, NAME_TYPOGRAPHIC_SUBFAMILY)
            .or_else(|| name(&data, NAME_SUBFAMILY))
            .unwrap_or_default(),
        aliases: legacy,
        stamp,
    })
}

/// Preference for a candidate style: exact match, then Regular, then any.
fn style_rank(candidate: &str, wanted: &str) -> u8 {
    if candidate.eq_ignore_ascii_case(wanted) {
        0
    } else if candidate.eq_ignore_ascii_case("Regular") {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests;
