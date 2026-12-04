//! Application ID to icon name through `.desktop` files.

use super::ini;
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Entry {
    stem: String,
    lowercase_stem: String,
    path: PathBuf,
}

/// File names of every installed `.desktop` file, read once; contents are read per lookup.
pub struct Applications {
    entries: Vec<Entry>,
}

impl Applications {
    /// Lists `dirs` in priority order.
    pub fn scan(dirs: &[PathBuf]) -> Self {
        let mut entries = Vec::new();

        for dir in dirs {
            let Ok(listing) = fs::read_dir(dir) else {
                continue;
            };

            for file in listing.flatten() {
                let path = file.path();
                let stem = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_suffix(".desktop"));

                if let Some(stem) = stem {
                    entries.push(Entry {
                        stem: stem.to_owned(),
                        lowercase_stem: stem.to_lowercase(),
                        path: path.clone(),
                    });
                }
            }
        }

        // Directory listings are unordered; keep lookups deterministic.
        entries.sort_by(|left, right| left.stem.cmp(&right.stem));

        Self { entries }
    }

    /// The `Icon=` value of the desktop file for `app_id`.
    pub fn icon_name(&self, app_id: &str) -> Option<String> {
        let path = self.find(app_id)?;
        let sections = ini::parse(&fs::read_to_string(path).ok()?);
        let icon = ini::section(&sections, "Desktop Entry")?.get("Icon")?;

        Some(icon.to_owned()).filter(|icon| !icon.is_empty())
    }

    /// Exact file name, then case-insensitive, then reverse-DNS suffix (`org.x.Name`).
    fn find(&self, app_id: &str) -> Option<&Path> {
        let lowercase = app_id.to_lowercase();
        let suffix = format!(".{lowercase}");
        let matchers: [&dyn Fn(&Entry) -> bool; 3] = [
            &|entry| entry.stem == app_id,
            &|entry| entry.lowercase_stem == lowercase,
            &|entry| entry.lowercase_stem.ends_with(&suffix),
        ];

        matchers
            .iter()
            .find_map(|matches| self.entries.iter().find(|entry| matches(entry)))
            .map(|entry| entry.path.as_path())
    }
}
