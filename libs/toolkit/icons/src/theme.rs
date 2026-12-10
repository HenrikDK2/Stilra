//! Icon theme `index.theme` files and the inheritance chain.

use super::{
    index::{self, Entry},
    root::Root,
};

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

/// Theme every chain ends with.
const FALLBACK_THEME: &str = "hicolor";
/// Splits a comma-separated `index.theme` list value.
fn list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

/// Whether `name` is a single path component: no separator, no NUL, not empty.
pub(super) fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\0'])
}

/// Whether `path` stays below its base: relative and without `..` components.
fn is_contained(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && std::path::Path::new(path)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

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
    /// Whether the `Context` is `Applications` (or absent); app icons live there.
    applications: bool,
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
        let wanted = u64::from(size) * u64::from(scale);

        let (low, high) = match self.kind {
            Kind::Fixed => (self.size, self.size),
            Kind::Scalable => (self.min_size, self.max_size),
            Kind::Threshold => (
                self.size.saturating_sub(self.threshold),
                self.size.saturating_add(self.threshold),
            ),
        };

        let below = (u64::from(low) * u64::from(self.scale)).saturating_sub(wanted);
        let above = wanted.saturating_sub(u64::from(high) * u64::from(self.scale));

        u32::try_from(below.max(above)).unwrap_or(u32::MAX)
    }

    /// App icons are searched in these directories first.
    pub fn holds_applications(&self) -> bool {
        self.applications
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
        let index = index::parse(&text)?;
        let listed = [index.directories, index.scaled_directories]
            .into_iter()
            .flat_map(list)
            .filter(|path| is_contained(path));

        let directories: Vec<Directory> = listed
            .filter_map(|path| index.entries.get(path).map(|entry| directory(path, entry)))
            .collect();
        let directory_positions = directories
            .iter()
            .enumerate()
            .map(|(position, directory)| (directory.path.clone(), position))
            .collect();
        let inherits = list(index.inherits)
            .filter(|name| is_plain_name(name) && !matches!(*name, "." | ".."))
            .map(str::to_owned)
            .collect();

        Some(Self {
            name: name.to_owned(),
            roots,
            directories,
            directory_positions,
            inherits,
        })
    }
}

fn directory(path: &str, entry: &Entry) -> Directory {
    let size = entry.size.unwrap_or(0);

    let kind = match entry.kind {
        Some("Fixed") => Kind::Fixed,
        Some("Scalable") => Kind::Scalable,
        _ => Kind::Threshold,
    };

    Directory {
        path: path.to_owned(),
        size,
        applications: entry
            .context
            .is_none_or(|context| context.eq_ignore_ascii_case("applications")),
        scale: entry.scale.unwrap_or(1).max(1),
        kind,
        min_size: entry.min_size.unwrap_or(size),
        max_size: entry.max_size.unwrap_or(size),
        threshold: entry.threshold.unwrap_or(2),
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

#[cfg(test)]
mod tests {
    use super::{Entry, Theme, directory};

    #[test]
    fn index_theme_cannot_point_outside_the_theme() {
        let base = std::env::temp_dir().join(format!("stilra-icons-theme-{}", std::process::id()));
        let root = base.join("evil");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("index.theme"),
            "[Icon Theme]\nInherits=../x,/etc,good\nDirectories=/abs,../up,16x16/apps\n\n\
             [/abs]\nSize=16\n[../up]\nSize=16\n[16x16/apps]\nSize=16\n",
        )
        .unwrap();

        let theme = Theme::load("evil", std::slice::from_ref(&base)).unwrap();
        std::fs::remove_dir_all(&base).unwrap();

        assert_eq!(theme.inherits, ["good"]);
        let paths: Vec<_> = theme.directories.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["16x16/apps"]);
    }

    #[test]
    fn distance_handles_large_theme_metrics() {
        let entry = Entry {
            size: Some(u32::MAX),
            scale: Some(2),
            ..Entry::default()
        };

        let directory = directory("large/apps", &entry);

        assert_eq!(directory.distance(u32::MAX, 2), 0);
        assert_eq!(directory.distance(32, 1), u32::MAX);
    }
}
