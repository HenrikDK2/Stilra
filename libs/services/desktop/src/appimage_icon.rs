//! Choose the application icon inside an AppImage filesystem.
//!
//! Untrusted input: every path comes from the archive. Symlinks resolve only against the
//! archive root (an absolute target means the archive's own `/`, `..` never climbs past
//! it), nothing is ever written to disk, and a candidate over the size bound is skipped
//! before any of its bytes are read.

use std::collections::BTreeMap;

/// Kind of an archive entry that can hold an icon.
pub(crate) enum Kind {
    File,
    Link(String),
}

pub(crate) struct Entry {
    pub path: String,
    pub kind: Kind,
    pub size: u64,
}

/// A read-only view of one filesystem image.
pub(crate) trait Source {
    /// Entries matching shell-style `patterns` (`*` stays inside one path component), or the
    /// single literal `patterns[0]` when `exact`. Directories are not reported.
    fn list(&mut self, patterns: &[&str], exact: bool) -> Result<Vec<Entry>, String>;

    /// Contents of one regular file no larger than `max_bytes`.
    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, String>;
}

const PATTERNS: [&str; 10] = [
    ".DirIcon",
    "*.desktop",
    "*.png",
    "*.svg",
    "usr/share/pixmaps/*.png",
    "usr/share/pixmaps/*.svg",
    "usr/share/icons/*/*/apps/*.png",
    "usr/share/icons/*/*/apps/*.svg",
    "usr/share/icons/*/apps/*/*.png",
    "usr/share/icons/*/apps/*/*.svg",
];
const HOPS: usize = 8;
const DESKTOP_LIMIT: u64 = 64 << 10;

pub(crate) fn find_icon(source: &mut dyn Source, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut entries: BTreeMap<String, (Kind, u64)> = source
        .list(&PATTERNS, false)?
        .into_iter()
        .map(|entry| (entry.path, (entry.kind, entry.size)))
        .collect();
    let mut notes = Vec::new();
    let name = icon_name(source, &entries, &mut notes);
    let mut order = vec![".DirIcon".to_owned()];
    let images = |dir: &str, themed: bool| {
        let mut found: Vec<&String> = entries
            .keys()
            .filter(|path| is_image(path) && in_dir(path, dir, themed))
            .collect();
        found.sort_by_key(|path| (theme_rank(path), path.to_string()));
        found.into_iter().cloned().collect::<Vec<_>>()
    };

    let (root, pixmaps, themed) = (
        images("", false),
        images("usr/share/pixmaps/", false),
        images("usr/share/icons/", true),
    );

    for group in [&root, &pixmaps, &themed] {
        order.extend(group.iter().filter(|path| named(path, &name)).cloned());
    }

    for group in [root, pixmaps, themed] {
        order.extend(group);
    }

    let mut tried = Vec::new();

    for path in order {
        if tried.contains(&path) {
            continue;
        }

        tried.push(path.clone());

        if let Some(bytes) = try_path(source, &mut entries, &path, max_bytes, &mut notes) {
            return Ok(bytes);
        }
    }

    if notes.is_empty() {
        Err("no icon entry (.DirIcon, root png/svg, usr/share/pixmaps, usr/share/icons)".into())
    } else {
        Err(notes.join("; "))
    }
}

fn try_path(
    source: &mut dyn Source,
    entries: &mut BTreeMap<String, (Kind, u64)>,
    start: &str,
    max_bytes: u64,
    notes: &mut Vec<String>,
) -> Option<Vec<u8>> {
    if !entries.contains_key(start) && start == ".DirIcon" {
        return None;
    }

    let outcome = resolve(source, entries, start).and_then(|(path, size)| {
        if size > max_bytes {
            return Err(format!("over size limit ({size} > {max_bytes} bytes)"));
        }

        let bytes = source.read(&path, max_bytes)?;

        if is_png_or_svg(&bytes) {
            Ok(bytes)
        } else {
            Err("not a PNG or SVG".to_owned())
        }
    });

    match outcome {
        Ok(bytes) => Some(bytes),
        Err(reason) => {
            notes.push(format!("{start}: {reason}"));
            None
        }
    }
}

/// Follow archive symlinks from `start` to a regular file, within the archive.
fn resolve(
    source: &mut dyn Source,
    entries: &mut BTreeMap<String, (Kind, u64)>,
    start: &str,
) -> Result<(String, u64), String> {
    let mut path = start.to_owned();

    for _ in 0..HOPS {
        if !entries.contains_key(&path) {
            for entry in source.list(&[&path], true)? {
                entries.insert(entry.path, (entry.kind, entry.size));
            }
        }

        match entries.get(&path) {
            None => return Err("no such entry".into()),
            Some((Kind::File, size)) => return Ok((path, *size)),
            Some((Kind::Link(target), _)) => path = join(&path, target)?,
        }
    }

    Err(format!("symlink chain longer than {HOPS} hops"))
}

/// `target` relative to the directory of `link`, normalised inside the archive.
fn join(link: &str, target: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        let mut parts: Vec<&str> = link.split('/').collect();
        parts.pop();
        parts
    };

    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or("symlink leaves the archive")?;
            }
            part => parts.push(part),
        }
    }

    if parts.is_empty() {
        Err("symlink to the archive root".into())
    } else {
        Ok(parts.join("/"))
    }
}

/// `Icon=` of the first root `.desktop` file, when it is small enough to read.
fn icon_name(
    source: &mut dyn Source,
    entries: &BTreeMap<String, (Kind, u64)>,
    notes: &mut Vec<String>,
) -> String {
    let Some((path, (Kind::File, size))) = entries
        .iter()
        .find(|(path, _)| path.ends_with(".desktop") && !path.contains('/'))
    else {
        return String::new();
    };

    if *size > DESKTOP_LIMIT {
        notes.push(format!("{path}: over size limit"));
        return String::new();
    }

    match source.read(path, DESKTOP_LIMIT) {
        Ok(bytes) => String::from_utf8_lossy(&bytes)
            .lines()
            .find_map(|line| line.strip_prefix("Icon="))
            .map(|name| name.trim().trim_start_matches('/').to_owned())
            .unwrap_or_default(),
        Err(reason) => {
            notes.push(format!("{path}: {reason}"));
            String::new()
        }
    }
}

fn is_image(path: &str) -> bool {
    path.ends_with(".png") || path.ends_with(".svg")
}

/// Whether `path` is directly in `dir`, or under it when `themed`.
fn in_dir(path: &str, dir: &str, themed: bool) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| themed || !rest.contains('/'))
}

fn named(path: &str, name: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);

    !name.is_empty() && file.rsplit_once('.').is_some_and(|(stem, _)| stem == name)
}

/// Closest to 128 px first; scalable art counts as 128.
fn theme_rank(path: &str) -> u32 {
    let size = path
        .split('/')
        .find_map(|part| match part {
            "scalable" => Some(128),
            part => part
                .split_once('x')
                .map_or(part, |(width, _)| width)
                .parse::<u32>()
                .ok(),
        })
        .unwrap_or(128);

    size.abs_diff(128)
}

fn is_png_or_svg(bytes: &[u8]) -> bool {
    let text = bytes.trim_ascii_start();

    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0x1f, 0x8b])
        || (text.starts_with(b"<")
            && text[..text.len().min(1024)]
                .windows(4)
                .any(|window| window == b"<svg"))
}
