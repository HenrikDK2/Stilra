//! Application launchers are data. Only an explicit open prepares a command.
//! Listing artwork must never execute Exec, TryExec or the launcher itself.
use crate::thumb::{Limits, Tile};
use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
};
use stilra_desktop_entries::{DesktopEntry, Locale, application_dirs};
use stilra_icons_themes::{Desktop, IconLookup};

pub fn is_launcher(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "desktop")
}

pub struct Launcher {
    pub id: String,
    pub argv: Vec<OsString>,
    pub directory: Option<PathBuf>,
    pub terminal: bool,
    pub trusted: bool,
}

fn installed(path: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| application_dirs().iter().any(|dir| dir == parent))
}

const MAX_ENTRY: u64 = 1 << 20;

fn read_entry(path: &Path, target: &Path, limit: u64) -> Option<(DesktopEntry, Option<PathBuf>)> {
    let file = stilra_sys::fs::open_regular(target).ok()?;
    let mut text = String::new();
    if file.take(limit + 1).read_to_string(&mut text).ok()? as u64 > limit {
        return None;
    }
    let (entry, directory) = DesktopEntry::parse_launcher(path, &text, &Locale::from_env())?;
    Some((entry, directory))
}

impl Launcher {
    pub(crate) fn load(path: &Path) -> Option<Self> {
        let target = path.canonicalize().ok()?;
        let (entry, directory) = read_entry(path, &target, MAX_ENTRY)?;
        let argv = entry.launcher_command()?;
        Some(Self {
            id: entry.id,
            argv,
            directory,
            terminal: entry.terminal,
            // The execute bit is not trust: archives and removable or network
            // volumes mark every file executable.
            trusted: installed(path) || installed(&target),
        })
    }
}

/// Named icons resolve in the session theme. Never let a downloaded launcher
/// redirect automatic previews to arbitrary files or remote mounts.
pub(crate) fn icon(
    lookup: &mut Option<IconLookup>,
    path: &Path,
    size: (usize, usize),
    limits: Limits,
) -> Option<Tile> {
    let path_for_read = if path.is_symlink() {
        let target = path.canonicalize().ok()?;
        if !installed(path) && !installed(&target) {
            return None;
        }
        target
    } else {
        path.to_owned()
    };
    let (entry, _) = read_entry(path, &path_for_read, limits.bytes.min(MAX_ENTRY))?;
    if entry.hidden {
        return None;
    }
    let icon_size = size.0.min(size.1).try_into().ok()?;
    let icons = lookup.get_or_insert_with(|| IconLookup::new(Desktop::NONE));
    let name = entry.icon.as_deref().unwrap_or(&entry.id);
    if Path::new(name).is_absolute() && (installed(path) || installed(&path_for_read)) {
        return decode_icon(Path::new(name), size, limits);
    }

    let mut resolve = |name: &str| themed_icon(&icons.theme_path(name, icon_size)?, size, limits);
    resolve(name).or_else(|| {
        if name == entry.id {
            None
        } else {
            resolve(&entry.id)
        }
    })
}

fn themed_icon(source: &Path, size: (usize, usize), limits: Limits) -> Option<Tile> {
    decode_icon(source, size, limits).or_else(|| {
        let alternate = match source.extension()?.to_str()? {
            "png" => "svg",
            "svg" => "png",
            _ => return None,
        };
        decode_icon(&source.with_extension(alternate), size, limits)
    })
}

fn decode_icon(source: &Path, size: (usize, usize), limits: Limits) -> Option<Tile> {
    let bytes = stilra_sys::fs::read_regular_limited(source, limits.bytes.min(4 << 20)).ok()?;
    Tile::decode(&bytes, size, limits.pixels).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn copied_launcher_requires_confirmation_and_preserves_arguments() {
        let dir = std::env::temp_dir().join(format!("files-launch-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("copy.desktop");
        let text = "[Desktop Entry]\nType=Application\nName=Sample App\nTerminal=true\nNoDisplay=true\nPath=/tmp\nExec=sh %c %k %U\n";
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let app = Launcher::load(&path).unwrap();
        assert!(!app.trusted);
        assert!(app.terminal);
        assert_eq!(app.directory.as_deref(), Some(Path::new("/tmp")));
        assert_eq!(
            app.argv,
            [
                OsString::from("sh"),
                "Sample App".into(),
                path.clone().into_os_string()
            ]
        );
        // A copied launcher stays untrusted even with the execute bit set.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!Launcher::load(&path).unwrap().trusted);
        for invalid in [
            text.replace("Type=Application", "Type=Link"),
            text.replace("Type=Application", ""),
            text.replace("NoDisplay", "Hidden"),
            text.replace("Terminal=true", "TryExec=/nonexistent/files-test"),
            text.replace("sh %c", "%f"),
            text.replace("%U", "%Z"),
        ] {
            fs::write(&path, invalid).unwrap();
            assert!(Launcher::load(&path).is_none());
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

#[test]
fn broken_png_retries_bounded_svg() {
    let dir =
        stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".icon-").unwrap();
    let png = dir.path().join("entry.png");
    let svg = png.with_extension("svg");
    std::fs::write(&png, b"not png").unwrap();
    std::fs::write(&svg,br#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="red"/></svg>"#).unwrap();
    let limits = Limits::default();
    let expected = decode_icon(&svg, (32, 32), limits).unwrap();
    assert_eq!(
        themed_icon(&png, (32, 32), limits).unwrap().pixels,
        expected.pixels
    );
    assert!(themed_icon(&png, (32, 32), Limits { bytes: 8, ..limits }).is_none());
}
