//! Panel dock icons from a fixture icon theme tree
//! (port of scripts/fixtures/panel_icons_flow.py).

use super::images::rgb_png;
use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const PNG_FLAG: u16 = 4;
const BUCKETS: usize = 3;
/// Dock order: icon-less app first, so the last queued load always changes pixels.
pub const DOCK: [&str; 6] = [
    "cache-trap",
    "missing-app",
    "svg-app",
    "inherited-app",
    "desktop-app",
    "wmclass-app",
];
/// Widget center x: rail margin 8, tile 44 px.
pub const CENTER_X: usize = 8 + 14 + 22;

/// Widget center y of dock entry `index` (two switcher pills above).
pub fn center(index: usize) -> usize {
    8 + 87 + 52 * index + 22
}

fn io(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    fs::write(path, bytes).map_err(|e| io(path, e))
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|e| io(path, e))
}

/// Solid opaque RGB PNG.
fn png(color: [u8; 3], side: usize) -> Vec<u8> {
    let row: Vec<u8> = color.repeat(side);

    rgb_png(side, side, &vec![row; side])
}

fn svg(color: &str) -> String {
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">"#,
            r#"<rect width="48" height="48" style="fill:#{}"/></svg>"#
        ),
        color
    )
}

/// GTK's icon name hash: `h = h * 31 + c` over the characters.
fn gtk_hash(name: &str) -> u32 {
    name.chars().fold(0u32, |value, character| {
        value.wrapping_mul(31).wrapping_add(character as u32)
    })
}

fn word(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_be_bytes());
}

fn zero_terminated(out: &mut Vec<u8>, text: &str) {
    out.extend(text.as_bytes());
    out.push(0);
}

/// GTK `icon-theme.cache` bytes; `icons` maps a name to its (directory index, flags) pairs.
fn icon_cache(directories: &[&str], icons: &BTreeMap<&str, Vec<(u16, u16)>>) -> Vec<u8> {
    let table = 12;
    let chains = table + 4 + 4 * BUCKETS;
    let images = chains + 12 * icons.len();
    let strings = images + icons.values().map(|list| 4 + 8 * list.len()).sum::<usize>();
    let names: usize = icons.keys().map(|name| name.len() + 1).sum();
    let directory_table = strings + names;
    let directory_strings = directory_table + 4 + 4 * directories.len();
    let (mut image_at, mut name_at) = (images, strings);
    let mut heads = [u32::MAX; BUCKETS];
    let mut chain_entries = Vec::new();
    let mut image_lists = Vec::new();

    for (index, (name, list)) in icons.iter().enumerate() {
        let bucket = gtk_hash(name) as usize % BUCKETS;
        word(&mut chain_entries, heads[bucket]);
        word(&mut chain_entries, name_at as u32);
        word(&mut chain_entries, image_at as u32);
        heads[bucket] = (chains + 12 * index) as u32;
        word(&mut image_lists, list.len() as u32);

        for (directory, flags) in list {
            image_lists.extend(directory.to_be_bytes());
            image_lists.extend(flags.to_be_bytes());
            word(&mut image_lists, 0);
        }

        image_at += 4 + 8 * list.len();
        name_at += name.len() + 1;
    }

    let mut out = Vec::new();
    out.extend(1u16.to_be_bytes());
    out.extend(0u16.to_be_bytes());
    word(&mut out, table as u32);
    word(&mut out, directory_table as u32);
    word(&mut out, BUCKETS as u32);

    for head in heads {
        word(&mut out, head);
    }

    out.extend(chain_entries);
    out.extend(image_lists);

    for name in icons.keys() {
        zero_terminated(&mut out, name);
    }

    word(&mut out, directories.len() as u32);
    let mut cursor = directory_strings;

    for directory in directories {
        word(&mut out, cursor as u32);
        cursor += directory.len() + 1;
    }

    for directory in directories {
        zero_terminated(&mut out, directory);
    }

    out
}

/// Write index.theme; `directories` lists (path, type, size).
fn theme(
    root: &Path,
    name: &str,
    directories: &[(&str, &str, u32)],
    inherits: &str,
) -> Result<PathBuf> {
    let folder = root.join("icons").join(name);
    make_dir(&folder)?;
    let listing: Vec<&str> = directories.iter().map(|(path, ..)| *path).collect();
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

        make_dir(&folder.join(path))?;
    }

    write(&folder.join("index.theme"), text)?;

    Ok(folder)
}

/// Papirus-Dark (svg) -> Parent (png, cached) -> hicolor (png, wrong size); Plain overrides.
pub fn fixture(root: &Path) -> Result<()> {
    let dark = theme(
        root,
        "Papirus-Dark",
        &[("scalable/apps", "Scalable", 48)],
        "Parent",
    )?;
    write(&dark.join("scalable/apps/svg-app.svg"), svg("ff0000"))?;
    let parent = theme(root, "Parent", &[("32x32/apps", "Fixed", 32)], "")?;
    let blue = png([0, 0, 255], 32);
    write(&parent.join("32x32/apps/inherited-app.png"), &blue)?;
    // The cache is authoritative, as in GTK: this file is not listed, so it is never probed.
    write(&parent.join("32x32/apps/cache-trap.png"), &blue)?;
    let listed = BTreeMap::from([("inherited-app", vec![(0, PNG_FLAG)])]);
    write(
        &parent.join("icon-theme.cache"),
        icon_cache(&["32x32/apps"], &listed),
    )?;
    let base = theme(root, "hicolor", &[("48x48/apps", "Fixed", 48)], "")?;
    write(
        &base.join("48x48/apps/shared-icon.png"),
        png([0, 255, 0], 48),
    )?;
    let plain = theme(root, "Plain", &[("32x32/apps", "Fixed", 32)], "")?;
    write(
        &plain.join("32x32/apps/svg-app.png"),
        png([255, 255, 0], 32),
    )?;
    write(
        &base.join("48x48/apps/class-icon.png"),
        png([0, 255, 255], 48),
    )?;
    let applications = root.join("applications");
    make_dir(&applications)?;
    write(
        &applications.join("desktop-app.desktop"),
        "[Desktop Entry]\nName=Desktop\nName[de]=Anwendung\nIcon=shared-icon\nType=Application\n",
    )?;

    // Bookmarks must be installed apps; these have no `Icon=`, so the app ID names the icon.
    for app in ["cache-trap", "missing-app", "svg-app", "inherited-app"] {
        let entry = format!("[Desktop Entry]\nName={app}\nExec={app}\nType=Application\n");
        write(&applications.join(format!("{app}.desktop")), entry)?;
    }

    // File name does not match the app ID; StartupWMClass does.
    write(
        &applications.join("org.example.Unrelated.desktop"),
        concat!(
            "[Desktop Entry]\nName=Class\nIcon=class-icon\n",
            "StartupWMClass=wmclass-app\nType=Application\n"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_follows_the_gtk_recurrence() {
        assert_eq!(gtk_hash("a"), 97);
        assert_eq!(gtk_hash("ab"), 97 * 31 + 98);
    }

    #[test]
    fn cache_header_and_size_are_consistent() {
        let icons = BTreeMap::from([("x", vec![(0, PNG_FLAG)])]);
        let bytes = icon_cache(&["d"], &icons);

        assert_eq!(&bytes[..4], [0, 1, 0, 0]);
        // header 12 + buckets 16 + one chain 12 + image list 12 + name 2 + dirs 4+4+2
        assert_eq!(bytes.len(), 12 + 16 + 12 + 12 + 2 + 4 + 4 + 2);
    }

    #[test]
    fn centers_step_by_a_tile() {
        assert_eq!(center(1) - center(0), 52);
    }
}
