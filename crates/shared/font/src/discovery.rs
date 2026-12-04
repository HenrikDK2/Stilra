use crate::{Font, Read, read::table};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone)]
struct Record {
    stamp: String,
    family: String,
    style: String,
    aliases: String,
}

pub struct FontIndex {
    records: BTreeMap<PathBuf, Record>,
}

impl FontIndex {
    pub fn discover() -> Self {
        let home = env::var_os("HOME").map(PathBuf::from);
        let mut roots = Vec::new();
        if let Some(home) = &home {
            roots.push(home.join(".local/share/fonts"));
            roots.push(home.join(".nix-profile/share/fonts"));
            roots.push(home.join(".local/state/nix/profiles/profile/share/fonts"));
        }
        if let Some(data_home) = env::var_os("XDG_DATA_HOME") {
            roots.push(PathBuf::from(data_home).join("fonts"));
        }

        // NixOS can expose system fonts only through its generated list of
        // store roots, without linking them into the system profile.
        if let Ok(config) = fs::read_to_string("/etc/fonts/conf.d/00-nixos-cache.conf") {
            for directory in config.split("<dir>").skip(1) {
                if let Some((path, _)) = directory.split_once("</dir>")
                    && path.starts_with("/nix/store/")
                {
                    roots.push(PathBuf::from(path).join("share/fonts"));
                }
            }
        }

        let dirs = env::var_os("XDG_DATA_DIRS")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        roots.extend(env::split_paths(&dirs).map(|p| p.join("fonts")));
        roots.extend(
            [
                "/run/current-system/sw/share/X11/fonts",
                "/run/current-system/sw/share/fonts",
                "/nix/var/nix/profiles/default/share/fonts",
            ]
            .map(PathBuf::from),
        );
        if let Some(profiles) = env::var_os("NIX_PROFILES") {
            roots.extend(
                profiles
                    .to_string_lossy()
                    .split_whitespace()
                    .map(|p| Path::new(p).join("share/fonts")),
            );
        }
        let cache = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|p| p.join(".cache")))
            .map(|p| p.join("wm/font-index-v1"));
        Self::scan(&roots, cache.as_deref())
    }

    pub fn scan(roots: &[PathBuf], cache: Option<&Path>) -> Self {
        let mut previous = BTreeMap::new();
        if let Some(content) = cache.and_then(|path| fs::read_to_string(path).ok()) {
            for line in content.lines() {
                let fields: Vec<_> = line.split('\t').collect();
                if let [path, stamp, family, style, aliases] = fields[..] {
                    previous.insert(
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
        }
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
                    pending.extend(entries.flatten().map(|e| e.path()));
                }
                continue;
            }
            if !meta.is_file()
                || !path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("ttf") || s.eq_ignore_ascii_case("otf"))
            {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_nanos());
            let stamp = format!("{}-{modified}", meta.len());
            let record = previous
                .remove(&path)
                .filter(|r| r.stamp == stamp)
                .or_else(|| {
                    let data = fs::read(&path).ok()?;
                    table(&data, b"glyf")?;
                    let names = table(&data, b"name")?;
                    let legacy = name(names, 1)?;
                    Some(Record {
                        family: name(names, 16).unwrap_or_else(|| legacy.clone()),
                        style: name(names, 17)
                            .or_else(|| name(names, 2))
                            .unwrap_or_default(),
                        aliases: legacy,
                        stamp,
                    })
                });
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

    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let result = (|| {
            for (p, r) in &self.records {
                let Some(p) = p.to_str() else { continue };
                let fields = [p, &r.stamp, &r.family, &r.style, &r.aliases];
                if fields.iter().any(|s| s.contains(['\n', '\t', '\r'])) {
                    continue;
                }
                writeln!(file, "{}", fields.join("\t"))?;
            }
            file.flush()?;
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    pub fn resolve<'a>(&'a self, family_or_path: &'a str, style: &str) -> Option<&'a Path> {
        let path = Path::new(family_or_path);
        if path.is_file() {
            return Some(path);
        }
        self.records
            .iter()
            .filter(|(_, r)| {
                r.family.eq_ignore_ascii_case(family_or_path)
                    || r.aliases.eq_ignore_ascii_case(family_or_path)
            })
            .min_by_key(|(_, r)| {
                if r.style.eq_ignore_ascii_case(style) {
                    0
                } else if r.style.eq_ignore_ascii_case("Regular") {
                    1
                } else {
                    2
                }
            })
            .map(|(p, _)| p.as_path())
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

fn name(names: &[u8], id: u16) -> Option<String> {
    let strings = names.offset(4)?;
    let mut best = None;
    for i in 0..names.u16(2)? as usize {
        let r = names.get(6 + 12 * i..)?;
        if r.u16(6)? != id {
            continue;
        }
        let platform = r.u16(0)?;
        let bytes = strings
            .get(r.u16(10)? as usize..)?
            .get(..r.u16(8)? as usize)?;
        let value = match platform {
            0 | 3 => String::from_utf16(
                &bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u16::from_be_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>(),
            )
            .ok(),
            1 => std::str::from_utf8(bytes).ok().map(str::to_owned),
            _ => None,
        };
        if let Some(value) = value {
            let rank = if platform == 3 && r.u16(4)? == 0x409 {
                3
            } else if platform == 0 {
                2
            } else {
                1
            };
            if best.as_ref().is_none_or(|(prev, _)| rank > *prev) {
                best = Some((rank, value));
            }
        }
    }
    best.map(|(_, v)| v)
}
