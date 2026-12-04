mod names;

use crate::{Font, read::table};
use names::{
    NAME_FAMILY, NAME_SUBFAMILY, NAME_TYPOGRAPHIC_FAMILY, NAME_TYPOGRAPHIC_SUBFAMILY, name,
};

use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// NixOS fontconfig cache listing font store paths.
const NIXOS_FONT_CONFIG: &str = "/etc/fonts/conf.d/00-nixos-cache.conf";

/// Cache file below the cache home; bump the version when the format changes.
const CACHE_FILE: &str = "wm/font-index-v1";

/// Font roots of the NixOS system and default profiles.
const SYSTEM_PROFILE_ROOTS: [&str; 3] = [
    "/run/current-system/sw/share/X11/fonts",
    "/run/current-system/sw/share/fonts",
    "/nix/var/nix/profiles/default/share/fonts",
];

/// Indexed names of one font file.
#[derive(Clone)]
struct Record {
    /// File size and modification time; a changed stamp invalidates the record.
    stamp: String,
    family: String,
    style: String,
    /// Legacy family name, which may include the style for non-RIBBI faces.
    aliases: String,
}

/// Font files by canonical path, with their family and style names.
pub struct FontIndex {
    records: BTreeMap<PathBuf, Record>,
}

impl FontIndex {
    pub fn discover() -> Self {
        let home = env::var_os("HOME").map(PathBuf::from);
        let roots = font_roots(home.as_deref());
        let cache = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".cache")))
            .map(|cache_home| cache_home.join(CACHE_FILE));

        Self::scan(&roots, cache.as_deref())
    }

    pub fn scan(roots: &[PathBuf], cache: Option<&Path>) -> Self {
        let mut previous = cache.map(read_cache).unwrap_or_default();
        let mut records = BTreeMap::new();
        let mut pending = roots.to_vec();
        let mut visited = HashSet::new();

        while let Some(path) = pending.pop() {
            let Ok(path) = fs::canonicalize(path) else {
                continue;
            };

            if !visited.insert(path.clone()) {
                continue;
            }

            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };

            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(path) {
                    pending.extend(entries.flatten().map(|entry| entry.path()));
                }

                continue;
            }

            if !meta.is_file() || !has_font_extension(&path) {
                continue;
            }

            // Reuse the cached names while the file is unchanged.
            let stamp = file_stamp(&meta);
            let record = previous
                .remove(&path)
                .filter(|record| record.stamp == stamp)
                .or_else(|| read_record(&path, stamp));

            if let Some(record) = record {
                records.insert(path, record);
            }
        }

        let index = Self { records };

        if let Some(path) = cache {
            let _ = index.save(path);
        }

        index
    }

    /// Write the cache atomically through a temporary file.
    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;

        let result = self
            .write_records(&mut file)
            .and_then(|()| fs::rename(&temporary, path));

        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }

        result
    }

    /// Write one tab-separated line per record, skipping unrepresentable ones.
    fn write_records(&self, file: &mut fs::File) -> io::Result<()> {
        for (path, record) in &self.records {
            let Some(path) = path.to_str() else { continue };
            let fields = [
                path,
                &record.stamp,
                &record.family,
                &record.style,
                &record.aliases,
            ];

            if fields
                .iter()
                .any(|field| field.contains(['\n', '\t', '\r']))
            {
                continue;
            }

            writeln!(file, "{}", fields.join("\t"))?;
        }

        file.flush()
    }

    pub fn resolve<'a>(&'a self, family_or_path: &'a str, style: &str) -> Option<&'a Path> {
        let path = Path::new(family_or_path);

        if path.is_file() {
            return Some(path);
        }

        self.records
            .iter()
            .filter(|(_, record)| {
                record.family.eq_ignore_ascii_case(family_or_path)
                    || record.aliases.eq_ignore_ascii_case(family_or_path)
            })
            .min_by_key(|(_, record)| style_rank(&record.style, style))
            .map(|(path, _)| path.as_path())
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
            .filter_map(|path| Font::parse(fs::read(path).ok()?))
            .collect()
    }

    pub fn load(&self, family_or_path: &str, style: &str) -> Option<Font> {
        let path = Path::new(family_or_path);

        let path = if path.is_file() {
            path
        } else {
            self.resolve(family_or_path, style)?
        };

        Font::parse(fs::read(path).ok()?)
    }
}

/// User, XDG, NixOS and profile font directories, in search order.
fn font_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(home) = home {
        roots.push(home.join(".local/share/fonts"));
        roots.push(home.join(".nix-profile/share/fonts"));
        roots.push(home.join(".local/state/nix/profiles/profile/share/fonts"));
    }

    if let Some(data_home) = env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(data_home).join("fonts"));
    }

    roots.extend(nixos_store_roots());

    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    roots.extend(env::split_paths(&data_dirs).map(|dir| dir.join("fonts")));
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

/// Records from a previous scan's cache file; malformed lines are skipped.
fn read_cache(path: &Path) -> BTreeMap<PathBuf, Record> {
    let mut records = BTreeMap::new();
    let Ok(content) = fs::read_to_string(path) else {
        return records;
    };

    for line in content.lines() {
        let fields: Vec<_> = line.split('\t').collect();

        if let [path, stamp, family, style, aliases] = fields[..] {
            records.insert(
                PathBuf::from(path),
                Record {
                    stamp: stamp.into(),
                    family: family.into(),
                    style: style.into(),
                    aliases: aliases.into(),
                },
            );
        }
    }

    records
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

/// Names of a TrueType-outline font file, or `None` for other files.
fn read_record(path: &Path, stamp: String) -> Option<Record> {
    let data = fs::read(path).ok()?;
    table(&data, b"glyf")?;
    let names = table(&data, b"name")?;
    let legacy = name(names, NAME_FAMILY)?;

    Some(Record {
        family: name(names, NAME_TYPOGRAPHIC_FAMILY).unwrap_or_else(|| legacy.clone()),
        style: name(names, NAME_TYPOGRAPHIC_SUBFAMILY)
            .or_else(|| name(names, NAME_SUBFAMILY))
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
