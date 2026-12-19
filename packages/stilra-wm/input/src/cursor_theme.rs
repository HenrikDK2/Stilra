//! Named cursor images from an installed Xcursor theme.
//!
//! Self-contained: no compositor state. Lookup follows libXcursor: theme from
//! `XCURSOR_THEME` (default `Sunity-cursors`), size from `XCURSOR_SIZE` (default 24),
//! search path from `XCURSOR_PATH` or the XDG icon directories, `Inherits=` in
//! `index.theme`. Files are read with positioned reads, one image per load.

use std::{
    fs::File,
    io::Read,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

/// A cursor image: premultiplied ARGB8888 pixels, row-major, `width * height` long.
#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Pointer position inside the image.
    pub hotspot: (u32, u32),
    pub pixels: Vec<u32>,
}

impl Image {
    /// The built-in arrow: black outline, white fill, tip (hotspot) at the top-left pixel.
    pub fn arrow() -> Self {
        let (width, height) = (10, 20);
        let mut pixels = vec![0; (width * height) as usize];

        for y in 0..height {
            let last = y / 2;

            for x in 0..=last {
                let edge = x == 0 || x == last;
                pixels[(y * width + x) as usize] = if edge { 0xff00_0000 } else { u32::MAX };
            }
        }

        Self {
            width,
            height,
            hotspot: (0, 0),
            pixels,
        }
    }
}

impl Image {
    /// Nearest-neighbour copy scaled by `units_120` / 120, hotspot included.
    pub fn scaled(&self, units_120: u32) -> Self {
        let scale = |value: u32| ((u64::from(value) * u64::from(units_120) + 60) / 120) as u32;
        let width = scale(self.width).max(1);
        let height = scale(self.height).max(1);
        let mut pixels = Vec::with_capacity((width * height) as usize);

        for y in 0..height {
            let source_y = (u64::from(y) * u64::from(self.height) / u64::from(height)) as u32;

            for x in 0..width {
                let source_x = (u64::from(x) * u64::from(self.width) / u64::from(width)) as u32;
                pixels.push(self.pixels[(source_y * self.width + source_x) as usize]);
            }
        }

        Self {
            width,
            height,
            hotspot: (scale(self.hotspot.0), scale(self.hotspot.1)),
            pixels,
        }
    }
}

/// Where and what to look up; `from_env` reads the libXcursor variables.
pub struct Theme {
    name: String,
    size: u32,
    roots: Vec<PathBuf>,
}

const MAGIC: u32 = u32::from_le_bytes(*b"Xcur");
const IMAGE_CHUNK: u32 = 0xfffd_0002;
const MAX_TOC: u32 = 512;
const MAX_SIDE: u32 = 256;
const MAX_INHERIT_DEPTH: usize = 8;
const MAX_INDEX_BYTES: usize = 64 * 1024;

fn is_safe_component(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', '\0']) && name != "." && name != ".."
}

const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;

fn open_regular_nonblocking(path: &Path) -> Option<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK | O_NOCTTY)
        .open(path)
        .ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

fn read_index(path: &Path) -> Option<String> {
    let file = open_regular_nonblocking(path)?;

    let mut bytes = Vec::new();
    file.take(MAX_INDEX_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

impl Theme {
    pub fn new(name: &str, size: u32, roots: Vec<PathBuf>) -> Self {
        Self {
            name: name.to_owned(),
            size: size.max(1),
            roots,
        }
    }

    pub fn selection() -> (String, u32) {
        let name = std::env::var("XCURSOR_THEME")
            .ok()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Sunity-cursors".to_owned());

        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .unwrap_or(24)
            .max(1);

        (name, size)
    }

    pub fn from_env() -> Self {
        let (name, size) = Self::selection();

        Self::new(&name, size, search_roots())
    }

    /// Same theme at the nominal size multiplied by `units_120` / 120.
    pub fn scaled(mut self, units_120: u32) -> Self {
        let size = (u64::from(self.size) * u64::from(units_120) + 60) / 120;
        self.size = (size as u32).max(1);

        self
    }

    /// The first of `names` the theme (or a theme it inherits) has, at the size
    /// nearest the configured one. `None` when no file has a usable image.
    pub fn load(&self, names: &[&str]) -> Option<Image> {
        let mut visited = Vec::new();

        self.load_from(&self.name, names, &mut visited)
    }

    fn load_from(&self, theme: &str, names: &[&str], visited: &mut Vec<String>) -> Option<Image> {
        if !is_safe_component(theme)
            || visited.len() >= MAX_INHERIT_DEPTH
            || visited.iter().any(|seen| seen == theme)
        {
            return None;
        }

        visited.push(theme.to_owned());

        for root in &self.roots {
            let cursors = root.join(theme).join("cursors");

            for name in names {
                if !is_safe_component(name) {
                    continue;
                }
                if let Some(file) = open_regular_nonblocking(&cursors.join(name))
                    && let Some(image) = read_image(&file, self.size)
                {
                    return Some(image);
                }
            }
        }

        for parent in self.inherits(theme) {
            if let Some(image) = self.load_from(&parent, names, visited) {
                return Some(image);
            }
        }

        None
    }

    /// Themes named by `Inherits=` in the first `index.theme` found for `theme`.
    fn inherits(&self, theme: &str) -> Vec<String> {
        if !is_safe_component(theme) {
            return Vec::new();
        }

        let index = self
            .roots
            .iter()
            .find_map(|root| read_index(&root.join(theme).join("index.theme")));

        let Some(index) = index else {
            return Vec::new();
        };

        index
            .lines()
            .filter_map(|line| line.trim().strip_prefix("Inherits"))
            .filter_map(|rest| rest.trim_start().strip_prefix('='))
            .flat_map(|list| list.split([',', ';']))
            .map(str::trim)
            .filter(|name| is_safe_component(name))
            .map(str::to_owned)
            .collect()
    }
}

/// `XCURSOR_PATH`, else the user and system icon directories.
fn search_roots() -> Vec<PathBuf> {
    let home = stilra_os::xdg::home();

    if let Some(path) = std::env::var_os("XCURSOR_PATH") {
        // Xcursor expands a leading ~ in each search directory.
        return std::env::split_paths(&path)
            .filter_map(|root| match root.strip_prefix("~") {
                Ok(rest) => home.as_ref().map(|home| home.join(rest)),
                Err(_) => Some(root),
            })
            .collect();
    }

    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));

    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());

    let mut roots: Vec<PathBuf> = data_home.map(|dir| dir.join("icons")).into_iter().collect();
    roots.extend(home.map(|home| home.join(".icons")));
    roots.extend(std::env::split_paths(&data_dirs).map(|dir| dir.join("icons")));
    roots.push(PathBuf::from("/usr/share/pixmaps"));

    roots
}

fn read_u32s<const N: usize>(file: &File, offset: u64) -> Option<[u32; N]> {
    let mut bytes = [0; 64];
    let bytes = &mut bytes[..N * 4];
    file.read_exact_at(bytes, offset).ok()?;

    let mut words = [0; N];

    for (word, chunk) in words.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *word = u32::from_le_bytes(*chunk);
    }

    Some(words)
}

/// The image of an Xcursor file whose nominal size is nearest `size`
/// (the first frame of an animated cursor).
fn read_image(file: &File, size: u32) -> Option<Image> {
    let [magic, header, _version, count] = read_u32s::<4>(file, 0)?;

    if magic != MAGIC || count > MAX_TOC {
        return None;
    }

    let mut best: Option<(u32, u32)> = None;

    for index in 0..count {
        let [kind, nominal, position] =
            read_u32s::<3>(file, u64::from(header) + u64::from(index) * 12)?;

        if kind != IMAGE_CHUNK {
            continue;
        }

        let nearer = best.is_none_or(|(chosen, _)| nominal.abs_diff(size) < chosen.abs_diff(size));

        if nearer {
            best = Some((nominal, position));
        }
    }

    let (_, position) = best?;
    let [
        _header,
        kind,
        _nominal,
        _version,
        width,
        height,
        x,
        y,
        _delay,
    ] = read_u32s::<9>(file, u64::from(position))?;

    let valid = kind == IMAGE_CHUNK
        && (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && x < width
        && y < height;

    if !valid {
        return None;
    }

    let mut bytes = vec![0; (width * height * 4) as usize];
    file.read_exact_at(&mut bytes, u64::from(position) + 36)
        .ok()?;

    let pixels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();

    Some(Image {
        width,
        height,
        hotspot: (x, y),
        pixels,
    })
}

#[cfg(test)]
#[path = "cursor_theme_tests.rs"]
mod tests;
