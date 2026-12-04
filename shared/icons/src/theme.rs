//! Icon theme `index.theme` files and the inheritance chain.

use super::root::Root;
use shared_desktop::ini::{self, section};
use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

/// Theme every chain ends with.
const FALLBACK_THEME: &str = "hicolor";
/// Inheritance beyond this many themes is cut off.
const MAX_THEMES: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Fixed,
    Scalable,
    Threshold,
}

/// One subdirectory entry of a theme, with the spec's size matching rules.
pub struct Directory {
    pub path: String,
    pub size: u32,
    /// `Context` key; app icons live in `Applications` directories.
    context: Option<String>,
    scale: u32,
    kind: Kind,
    min_size: u32,
    max_size: u32,
    threshold: u32,
}

impl Directory {
    /// Distance in device pixels between this directory's sizes and the request;
    /// zero when the directory matches (freedesktop `DirectorySizeDistance`).
    pub fn distance(&self, size: u32, scale: u32) -> u32 {
        let wanted = size * scale;

        let (low, high) = match self.kind {
            Kind::Fixed => (self.size, self.size),
            Kind::Scalable => (self.min_size, self.max_size),
            Kind::Threshold => (
                self.size.saturating_sub(self.threshold),
                self.size + self.threshold,
            ),
        };

        let below = (low * self.scale).saturating_sub(wanted);
        let above = wanted.saturating_sub(high * self.scale);

        below.max(above)
    }

    /// App icons are searched in these directories first.
    pub fn holds_applications(&self) -> bool {
        self.context
            .as_deref()
            .is_none_or(|context| context.eq_ignore_ascii_case("applications"))
    }

    /// Directories of another scale are only a fallback, ranked after matching ones.
    pub fn scale_penalty(&self, scale: u32) -> u32 {
        u32::from(self.scale != scale)
    }
}

pub struct Theme {
    pub name: String,
    /// `<icon dir>/<name>` for every icon directory that has this theme, highest priority first.
    pub roots: Vec<Root>,
    pub directories: Vec<Directory>,
    /// Position in `directories` by directory path.
    pub directory_positions: HashMap<String, usize>,
    inherits: Vec<String>,
}

impl Theme {
    /// Reads the theme's `index.theme` from the first icon directory that has one.
    pub fn load(name: &str, icon_dirs: &[PathBuf]) -> Option<Self> {
        // The same directory often appears under several data dirs (profile symlinks).
        let mut seen = HashSet::new();
        let roots: Vec<Root> = icon_dirs
            .iter()
            .map(|dir| dir.join(name))
            .filter(|root| {
                root.metadata()
                    .is_ok_and(|info| info.is_dir() && seen.insert((info.dev(), info.ino())))
            })
            .map(Root::open)
            .collect();

        let text = roots
            .iter()
            .find_map(|root| fs::read_to_string(root.path().join("index.theme")).ok())?;
        let sections = ini::parse(&text);
        let header = section(&sections, "Icon Theme")?;
        let listed = ["Directories", "ScaledDirectories"]
            .into_iter()
            .filter_map(|key| header.get(key))
            .flat_map(ini::list);

        let directories: Vec<Directory> = listed
            .filter_map(|path| section(&sections, path).map(|entry| directory(path, entry)))
            .collect();
        let directory_positions = directories
            .iter()
            .enumerate()
            .map(|(position, directory)| (directory.path.clone(), position))
            .collect();
        let inherits = header
            .get("Inherits")
            .map(|value| ini::list(value).map(str::to_owned).collect())
            .unwrap_or_default();

        Some(Self {
            name: name.to_owned(),
            roots,
            directories,
            directory_positions,
            inherits,
        })
    }
}

fn directory(path: &str, entry: &ini::Section) -> Directory {
    let number = |key: &str| entry.get(key).and_then(|value| value.parse::<u32>().ok());
    let size = number("Size").unwrap_or(0);

    let kind = match entry.get("Type") {
        Some("Fixed") => Kind::Fixed,
        Some("Scalable") => Kind::Scalable,
        _ => Kind::Threshold,
    };

    Directory {
        path: path.to_owned(),
        size,
        context: entry.get("Context").map(str::to_owned),
        scale: number("Scale").unwrap_or(1).max(1),
        kind,
        min_size: number("MinSize").unwrap_or(size),
        max_size: number("MaxSize").unwrap_or(size),
        threshold: number("Threshold").unwrap_or(2),
    }
}

/// `requested` themes in order, then everything they inherit, then hicolor.
/// Themes that are not installed are skipped.
pub fn chain(requested: &[&str], icon_dirs: &[PathBuf]) -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::new();
    let mut pending: Vec<String> = requested.iter().map(|name| (*name).to_owned()).collect();
    let mut index = 0;

    // Breadth-first so each requested theme precedes inherited ones.
    while index < pending.len() && themes.len() < MAX_THEMES {
        let name = pending[index].clone();
        index += 1;

        if themes.iter().any(|theme| theme.name == name) {
            continue;
        }

        if let Some(theme) = Theme::load(&name, icon_dirs) {
            pending.extend(theme.inherits.iter().cloned());
            themes.push(theme);
        }
    }

    if !themes.iter().any(|theme| theme.name == FALLBACK_THEME)
        && let Some(theme) = Theme::load(FALLBACK_THEME, icon_dirs)
    {
        themes.push(theme);
    }

    themes
}
