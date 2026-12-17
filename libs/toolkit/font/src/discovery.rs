mod cache;
mod names;

use crate::{
    Font,
    read::{TABLE_RECORDS_START, directory_size, table_range},
};

use names::{
    NAME_FAMILY, NAME_SUBFAMILY, NAME_TYPOGRAPHIC_FAMILY, NAME_TYPOGRAPHIC_SUBFAMILY, name,
};

use cache::{DirStamp, Record, Snapshot};
use std::env;
use stilra_os::xdg;
use stilra_sys::file_map::{FileMap, FileStamp};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::UNIX_EPOCH;

/// NixOS fontconfig cache listing font store paths.
const NIXOS_FONT_CONFIG: &str = "/etc/fonts/conf.d/00-nixos-cache.conf";

/// Cache file below the cache home; bump the version when the format changes.
const CACHE_FILE: &str = "stilra/font-index-v3";

/// Font roots of the NixOS system and default profiles.
const SYSTEM_PROFILE_ROOTS: [&str; 3] = [
    "/run/current-system/sw/share/X11/fonts",
    "/run/current-system/sw/share/fonts",
    "/nix/var/nix/profiles/default/share/fonts",
];

/// Font files by path, with their family and style names.
pub struct FontIndex {
    records: BTreeMap<PathBuf, Record>,
    /// Fonts already read, so families sharing a file share one copy.
    loaded: Mutex<HashMap<PathBuf, Arc<Font>>>,
}

impl FontIndex {
    /// Count cached font storage together with fonts held by the caller.
    pub fn retained_bytes(&self, additional: &[&Font]) -> usize {
        match self.loaded.lock() {
            Ok(loaded) => Font::retained_bytes(
                loaded
                    .values()
                    .map(Arc::as_ref)
                    .chain(additional.iter().copied()),
            ),
            Err(_) => Font::retained_bytes(additional.iter().copied()),
        }
    }

    pub fn discover() -> Self {
        let roots = font_roots(xdg::home().as_deref());
        let cache = xdg::cache_home().map(|cache_home| cache_home.join(CACHE_FILE));

        Self::scan(&roots, cache.as_deref())
    }

    /// Index the fonts below `roots`. A cache whose directories are all
    /// unchanged is loaded without statting any font file.
    pub fn scan(roots: &[PathBuf], cache: Option<&Path>) -> Self {
        let mut previous = cache.and_then(Snapshot::read);

        if let Some(snapshot) = previous.take_if(|snapshot| snapshot.is_current(roots)) {
            return Self::from_records(snapshot.records);
        }

        let snapshot = walk(roots, previous.map(|snapshot| snapshot.records));

        if let Some(path) = cache {
            let _ = snapshot.save(path);
        }

        Self::from_records(snapshot.records)
    }

    fn from_records(records: BTreeMap<PathBuf, Record>) -> Self {
        Self {
            records,
            loaded: Mutex::default(),
        }
    }

    /// Read and parse the font at `path` once; later calls share its data.
    fn read_font(&self, path: &Path) -> Option<Font> {
        let mut loaded = self.loaded.lock().ok()?;

        if let Some(font) = loaded.get(path) {
            return Some(font.as_ref().clone());
        }

        let font = if self
            .records
            .get(path)
            .is_some_and(|record| record.family == "Noto Color Emoji")
        {
            Arc::new(Font::load_color(path)?)
        } else {
            shared_font(path)?
        };
        loaded.insert(path.to_path_buf(), font.clone());

        Some(font.as_ref().clone())
    }

    pub fn resolve<'a>(&'a self, family_or_path: &'a str, style: &str) -> Option<&'a Path> {
        let path = Path::new(family_or_path);

        if path.is_file() {
            return Some(path);
        }

        let family_path = |family: &str| {
            self.records
                .iter()
                .filter(|(_, record)| {
                    record.family.eq_ignore_ascii_case(family)
                        || record.aliases.eq_ignore_ascii_case(family)
                })
                .min_by_key(|(_, record)| style_rank(&record.style, style))
                .map(|(path, _)| path.as_path())
        };

        // Some font packages expose only a variable family, such as Inter Variable.
        family_path(family_or_path).or_else(|| family_path(&format!("{family_or_path} Variable")))
    }

    /// Load the configured face and available panel fallback families, in order.
    pub fn panel_fonts(&self, configured: &str, mono: bool) -> Vec<Font> {
        let defaults: &[&str] = if mono {
            &["Noto Sans Mono", "Noto Sans", "Noto Sans Symbols"]
        } else {
            &[
                "Inter",
                "Cantarell",
                "Noto Sans",
                "system-ui",
                "Noto Sans Symbols",
            ]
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

/// Faces of one thread by path, with the file version a mapped face was made from.
type Live = HashMap<PathBuf, (Option<FileStamp>, Weak<Font>)>;

thread_local! {
    static LIVE: std::cell::RefCell<Live> = Default::default();
}

/// Independent text caches on one UI thread often use the same font. Keep
/// only weak references: reloading a replaced file must never return the
/// previous face, so each discovery checks the file's stamp (mapped) or bytes (read).
fn shared_font(path: &Path) -> Option<Arc<Font>> {
    // opt-switch: owner=lead since=2026-12-17
    if stilra_sys::opt!("font-mmap-files")
        && let Some(font) = mapped_font(path)
    {
        return font;
    }

    let bytes = fs::read(path).ok()?;
    LIVE.with_borrow_mut(|faces| {
        if let Some((_, font)) = faces.get(path)
            && let Some(font) = font.upgrade()
            && font.data[..] == bytes
        {
            return Some(font);
        }

        let font = Arc::new(Font::parse_owned(bytes)?);
        remember(faces, path, None, &font);
        Some(font)
    })
}

/// The face of `path` mapped read-only and shared while its file stamp holds; the outer
/// `None` when the file cannot be mapped and must be read instead.
fn mapped_font(path: &Path) -> Option<Option<Arc<Font>>> {
    let file = fs::File::open(path).ok()?;
    let stamp = FileStamp::of(&file).ok()?;
    let live = LIVE.with_borrow(|faces| {
        let (known, font) = faces.get(path)?;
        (*known == Some(stamp)).then(|| font.upgrade()).flatten()
    });

    if live.is_some() {
        stilra_sys::opt_active!("font-mmap-files");
        return Some(live);
    }

    let map = FileMap::open(&file).ok()?;
    stilra_sys::opt_active!("font-mmap-files");
    let Some(font) = Font::parse_mapped(map).map(Arc::new) else {
        return Some(None);
    };
    LIVE.with_borrow_mut(|faces| remember(faces, path, Some(stamp), &font));

    Some(Some(font))
}

fn remember(faces: &mut Live, path: &Path, stamp: Option<FileStamp>, font: &Arc<Font>) {
    faces.retain(|_, (_, face)| face.strong_count() > 0);
    faces.insert(path.to_owned(), (stamp, Arc::downgrade(font)));
}

/// User, XDG, NixOS and profile font directories, in search order.
fn font_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(home) = home {
        roots.push(home.join(".local/share/fonts"));
        roots.push(home.join(".nix-profile/share/fonts"));
        roots.push(home.join(".local/state/nix/profiles/profile/share/fonts"));
    }

    if let Some(data_home) = xdg::data_home() {
        roots.push(data_home.join("fonts"));
    }

    roots.extend(nixos_store_roots());

    // Wrappers add icon and MIME paths to XDG_DATA_DIRS. Only real font
    // directories should change the shared cache key between applications.
    roots.extend(
        xdg::data_dirs()
            .into_iter()
            .map(|dir| dir.join("fonts"))
            .filter(|root| root.is_dir()),
    );
    roots.extend(SYSTEM_PROFILE_ROOTS.map(PathBuf::from));

    if let Some(profiles) = env::var_os("NIX_PROFILES") {
        roots.extend(
            profiles
                .to_string_lossy()
                .split_whitespace()
                .map(|profile| Path::new(profile).join("share/fonts")),
        );
    }

    roots
}

/// NixOS can expose system fonts only through its generated list of store
/// roots, without linking them into the system profile.
fn nixos_store_roots() -> Vec<PathBuf> {
    let Ok(config) = fs::read_to_string(NIXOS_FONT_CONFIG) else {
        return Vec::new();
    };

    config
        .split("<dir>")
        .skip(1)
        .filter_map(|directory| directory.split_once("</dir>"))
        .map(|(path, _)| path)
        .filter(|path| path.starts_with("/nix/store/"))
        .map(|path| PathBuf::from(path).join("share/fonts"))
        .collect()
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

    let mut pending = roots.to_vec();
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
    format!("{}-{modified}", meta.len())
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

#[test]
fn live_faces_require_matching_bytes_and_expire_with_their_owners() {
    for mapped in [false, true] {
        stilra_sys::opt::with_opt("font-mmap-files", mapped, live_faces_follow_the_file);
    }
}

#[cfg(test)]
fn live_faces_follow_the_file() {
    let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".font-").unwrap();
    let path = dir.path().join("font.ttf");
    let mut bytes = include_bytes!("../tests/fixtures/NotoSans.ttf").to_vec();
    fs::write(&path, &bytes).unwrap();

    let first = shared_font(&path).unwrap();
    let original = Arc::downgrade(&first);
    assert!(Arc::ptr_eq(&first, &shared_font(&path).unwrap()));
    drop(first);
    assert!(original.upgrade().is_none());

    // An installer replaces the file with a new inode; the old face keeps its bytes.
    let old = shared_font(&path).unwrap();
    let old_bytes = old.data[..].to_vec();
    *bytes.last_mut().unwrap() ^= 1;
    let staged = dir.path().join("font.new");
    fs::write(&staged, &bytes).unwrap();
    fs::rename(&staged, &path).unwrap();
    let changed = shared_font(&path).unwrap();
    assert!(!Arc::ptr_eq(&old, &changed));
    assert_eq!(changed.data[..], bytes);
    assert_eq!(old.data[..], old_bytes);
    drop(old);

    // A rewrite in place, seen through its size or modification time.
    let rewritten = shared_font(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.write_all_at(&bytes, 0).unwrap();
    file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    drop(file);
    let again = shared_font(&path).unwrap();
    assert!(!Arc::ptr_eq(&rewritten, &again));
    assert_eq!(again.data[..], bytes);

    fs::remove_file(&path).unwrap();
    assert!(shared_font(&path).is_none());
}
