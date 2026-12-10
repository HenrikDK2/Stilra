//! Panel dock icons from a fixture icon theme tree (port of scripts/fixtures/panel_icons_flow.py).

use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};

const PNG_FLAG: u16 = 4;
const RED: [u8; 3] = [0xff, 0, 0];
const GREEN: [u8; 3] = [0, 0xff, 0];
const BLUE: [u8; 3] = [0, 0, 0xff];
const YELLOW: [u8; 3] = [0xff, 0xff, 0];
const CYAN: [u8; 3] = [0, 0xff, 0xff];
const DEFLATE_BLOCK: usize = 0xffff;
const ADLER_MODULUS: u32 = 65521;
/// Dock order: icon-less app first, so the last queued load always changes pixels.
pub const DOCK: [&str; 6] = [
    "cache-trap",
    "missing-app",
    "svg-app",
    "inherited-app",
    "desktop-app",
    "wmclass-app",
];
/// Widget center: rail margin 8, tile 44 px.
pub const CENTER_X: i64 = 8 + 14 + 22;

/// Widget center of dock entry `index`: tile 44 px at 87 + 52 per entry (two switcher pills above).
pub fn center(index: i64) -> i64 {
    8 + 87 + 52 * index + 22
}

fn crc32(data: &[u8]) -> u32 {
    let mut value = u32::MAX;

    for byte in data {
        value ^= u32::from(*byte);

        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
    }

    !value
}

fn adler32(data: &[u8]) -> u32 {
    let (mut low, mut high) = (1_u32, 0_u32);

    for byte in data {
        low = (low + u32::from(*byte)) % ADLER_MODULUS;
        high = (high + low) % ADLER_MODULUS;
    }

    (high << 16) | low
}

/// Zlib stream of stored (uncompressed) blocks.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(DEFLATE_BLOCK).peekable();

    while let Some(block) = blocks.next() {
        let length = block.len() as u16;
        out.push(u8::from(blocks.peek().is_none()));
        out.extend(length.to_le_bytes());
        out.extend((!length).to_le_bytes());
        out.extend(block);
    }

    out.extend(adler32(data).to_be_bytes());

    out
}

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut covered = kind.to_vec();
    covered.extend(body);
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend(&covered);
    out.extend(crc32(&covered).to_be_bytes());

    out
}

/// Solid opaque RGB PNG.
fn png(color: [u8; 3], side: u32) -> Vec<u8> {
    let mut row = vec![0];

    for _ in 0..side {
        row.extend(color);
    }

    let raw: Vec<u8> = (0..side).flat_map(|_| row.clone()).collect();
    let mut header = Vec::new();
    header.extend(side.to_be_bytes());
    header.extend(side.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &header));
    out.extend(chunk(b"IDAT", &zlib_stored(&raw)));
    out.extend(chunk(b"IEND", &[]));

    out
}

fn svg(color: [u8; 3]) -> String {
    let [red, green, blue] = color;

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\">\
         <rect width=\"48\" height=\"48\" style=\"fill:#{red:02x}{green:02x}{blue:02x}\"/></svg>"
    )
}

/// GTK's icon name hash: h = h * 31 + c over the characters.
fn gtk_hash(name: &str) -> u32 {
    let mut chars = name.chars();
    let mut value = chars.next().map_or(0, u32::from);

    for character in chars {
        value = value.wrapping_mul(31).wrapping_add(u32::from(character));
    }

    value
}

/// GTK `icon-theme.cache` bytes; `icons` maps a name to its (directory index, flags) entries.
fn icon_cache(directories: &[&str], icons: &[(&str, Vec<(u16, u16)>)], buckets: u32) -> Vec<u8> {
    let mut icons: Vec<&(&str, Vec<(u16, u16)>)> = icons.iter().collect();
    icons.sort_by_key(|(name, _)| *name);
    let count = icons.len() as u32;
    let table = 12;
    let chains = table + 4 + 4 * buckets;
    let images = chains + 12 * count;
    let image_bytes: Vec<u32> = icons.iter().map(|(_, e)| 4 + 8 * e.len() as u32).collect();
    let strings = images + image_bytes.iter().sum::<u32>();
    let name_bytes: Vec<u32> = icons.iter().map(|(n, _)| n.len() as u32 + 1).collect();
    let directory_table = strings + name_bytes.iter().sum::<u32>();
    let directory_strings = directory_table + 4 + 4 * directories.len() as u32;
    let mut heads = vec![u32::MAX; buckets as usize];
    let (mut image_at, mut name_at) = (images, strings);
    let mut chain_entries = Vec::new();

    for (index, ((name, _), (image, string))) in icons
        .iter()
        .zip(image_bytes.iter().zip(&name_bytes))
        .enumerate()
    {
        let bucket = (gtk_hash(name) % buckets) as usize;
        chain_entries.extend(heads[bucket].to_be_bytes());
        chain_entries.extend(name_at.to_be_bytes());
        chain_entries.extend(image_at.to_be_bytes());
        heads[bucket] = chains + 12 * index as u32;
        image_at += image;
        name_at += string;
    }

    let mut out = Vec::new();
    out.extend(1_u16.to_be_bytes());
    out.extend(0_u16.to_be_bytes());
    out.extend((table).to_be_bytes());
    out.extend(directory_table.to_be_bytes());
    out.extend(buckets.to_be_bytes());

    for head in heads {
        out.extend(head.to_be_bytes());
    }

    out.extend(chain_entries);

    for (_, entries) in &icons {
        out.extend((entries.len() as u32).to_be_bytes());

        for (index, flags) in entries {
            out.extend(index.to_be_bytes());
            out.extend(flags.to_be_bytes());
            out.extend(0_u32.to_be_bytes());
        }
    }

    for (name, _) in &icons {
        out.extend(name.as_bytes());
        out.push(0);
    }

    out.extend((directories.len() as u32).to_be_bytes());
    let mut cursor = directory_strings;

    for directory in directories {
        out.extend(cursor.to_be_bytes());
        cursor += directory.len() as u32 + 1;
    }

    for directory in directories {
        out.extend(directory.as_bytes());
        out.push(0);
    }

    out
}

/// Write `index.theme` and the directories; `directories` lists (path, type, size).
fn theme(
    root: &Path,
    name: &str,
    directories: &[(&str, &str, u32)],
    inherits: &str,
) -> Result<PathBuf> {
    let folder = root.join("icons").join(name);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let listing: Vec<&str> = directories.iter().map(|(path, _, _)| *path).collect();
    let mut text = format!(
        "[Icon Theme]\nName={name}\nDirectories={}\n",
        listing.join(",")
    );

    if !inherits.is_empty() {
        text.push_str(&format!("Inherits={inherits}\n"));
    }

    for (path, kind, size) in directories {
        text.push_str(&format!("\n[{path}]\nSize={size}\nType={kind}\n"));

        if *kind == "Scalable" {
            text.push_str("MinSize=16\nMaxSize=512\n");
        }

        fs::create_dir_all(folder.join(path)).map_err(|e| e.to_string())?;
    }

    fs::write(folder.join("index.theme"), text).map_err(|e| e.to_string())?;

    Ok(folder)
}

fn put(path: PathBuf, data: impl AsRef<[u8]>) -> Result<()> {
    fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))
}

/// Papirus-Dark (svg) -> Parent (png, cached) -> hicolor (png, wrong size); Plain overrides.
pub fn fixture(root: &Path) -> Result<()> {
    let dark = theme(
        root,
        "Papirus-Dark",
        &[("scalable/apps", "Scalable", 48)],
        "Parent",
    )?;
    put(dark.join("scalable/apps/svg-app.svg"), svg(RED))?;
    let parent = theme(root, "Parent", &[("32x32/apps", "Fixed", 32)], "")?;
    put(parent.join("32x32/apps/inherited-app.png"), png(BLUE, 32))?;
    // The cache is authoritative, as in GTK: this file is not listed, so it is never probed.
    put(parent.join("32x32/apps/cache-trap.png"), png(BLUE, 32))?;
    let cache = icon_cache(
        &["32x32/apps"],
        &[("inherited-app", vec![(0, PNG_FLAG)])],
        3,
    );
    put(parent.join("icon-theme.cache"), cache)?;
    let base = theme(root, "hicolor", &[("48x48/apps", "Fixed", 48)], "")?;
    put(base.join("48x48/apps/shared-icon.png"), png(GREEN, 48))?;
    let plain = theme(root, "Plain", &[("32x32/apps", "Fixed", 32)], "")?;
    put(plain.join("32x32/apps/svg-app.png"), png(YELLOW, 32))?;
    put(base.join("48x48/apps/class-icon.png"), png(CYAN, 48))?;
    let applications = root.join("applications");
    fs::create_dir(&applications).map_err(|e| e.to_string())?;
    put(
        applications.join("desktop-app.desktop"),
        "[Desktop Entry]\nName=Desktop\nName[de]=Anwendung\nIcon=shared-icon\nType=Application\n",
    )?;

    // Bookmarks must be installed apps; these have no `Icon=`, so the app ID names the icon.
    for app in ["cache-trap", "missing-app", "svg-app", "inherited-app"] {
        let entry = format!("[Desktop Entry]\nName={app}\nExec={app}\nType=Application\n");
        put(applications.join(format!("{app}.desktop")), entry)?;
    }

    // File name does not match the app ID; StartupWMClass does.
    put(
        applications.join("org.example.Unrelated.desktop"),
        "[Desktop Entry]\nName=Class\nIcon=class-icon\n\
         StartupWMClass=wmclass-app\nType=Application\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_the_reference_values() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn png_is_well_formed() {
        let image = png(RED, 4);
        assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&image[16..24], [0, 0, 0, 4, 0, 0, 0, 4]);
        assert!(image.ends_with(&chunk(b"IEND", &[])));
    }

    #[test]
    fn icon_hash_and_cache_layout() {
        assert_eq!(gtk_hash("a"), 97);
        assert_eq!(gtk_hash("ab"), 97 * 31 + 98);
        let cache = icon_cache(
            &["32x32/apps"],
            &[("inherited-app", vec![(0, PNG_FLAG)])],
            3,
        );
        assert_eq!(&cache[..4], [0, 1, 0, 0]);
        assert!(cache.ends_with(b"32x32/apps\0"));
    }
}
