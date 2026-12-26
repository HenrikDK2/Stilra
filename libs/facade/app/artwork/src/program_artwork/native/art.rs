//! Artwork supplied separately from the executable. Never cache under its inode.

use super::{Limits, Tile};
use crate::program_artwork::icon as decode;
use std::{io::Read, path::Path};
use stilra_desktop_entries::{Applications, DesktopEntry, Locale, exec_words};
use stilra_icons_themes::{Desktop, IconLookup};
use stilra_sys::fs::{open_regular, read_regular_limited};

#[derive(Default)]
pub(crate) struct Artwork {
    pub(in crate::program_artwork) installed: Option<Applications>,
    theme: Option<IconLookup>,
}

impl Artwork {
    pub(super) fn find(
        &mut self,
        path: &Path,
        size: (usize, usize),
        limits: Limits,
    ) -> Option<Tile> {
        let limit = limits.bytes.min(4 << 20);
        for extension in ["png", "svg", "ico"] {
            if let Some(tile) = local_bytes(&path.with_added_extension(extension), limit)
                .and_then(|bytes| decode(&bytes, size, limits))
            {
                return Some(tile);
            }
        }
        let name = path.file_name()?.to_str()?;
        if let Some(entry) = launcher(path, limit)
            && let Some(tile) = self.entry_icon(&entry, path, false, size, limits)
        {
            return Some(tile);
        }

        let entry = self
            .installed
            .get_or_insert_with(Applications::installed)
            .find(name)?;
        self.entry_icon(&entry, path, true, size, limits)
    }

    fn entry_icon(
        &mut self,
        entry: &DesktopEntry,
        path: &Path,
        installed: bool,
        size: (usize, usize),
        limits: Limits,
    ) -> Option<Tile> {
        if entry.hidden {
            return None;
        }
        let argv = exec_words(entry.exec.as_deref()?)?;
        let command = Path::new(argv.first()?);
        let name = Path::new(path.file_name()?);
        let matches = if command.is_absolute() {
            command == path
        } else if installed {
            command == name
                && stilra_desktop_entries::executable(argv.first()?).as_deref() == Some(path)
        } else {
            command.strip_prefix(".").unwrap_or(command) == name
        };
        if !matches {
            return None;
        }
        let icon = entry.icon.as_deref()?;
        let source = Path::new(icon);
        let limit = limits.bytes.min(4 << 20);
        let source = if installed && source.is_absolute() {
            source.to_owned()
        } else {
            // A downloaded entry may identify a plain theme name or a sibling
            // asset. No links, traversal or absolute paths from untrusted data.
            if !installed
                && source.file_name() == Some(source.as_os_str())
                && matches!(
                    source.extension().and_then(|e| e.to_str()),
                    Some("png" | "ico" | "svg")
                )
                && let Some(bytes) = local_bytes(&path.with_file_name(icon), limit)
            {
                return decode(&bytes, size, limits);
            }
            self.theme
                .get_or_insert_with(|| IconLookup::new(Desktop::NONE))
                .theme_path(icon, size.0.min(size.1).try_into().ok()?)?
        };
        let bytes = read_regular_limited(&source, limit).ok()?;
        decode(&bytes, size, limits)
    }
}

pub(crate) fn launcher(path: &Path, limit: u64) -> Option<DesktopEntry> {
    let launcher = path.with_added_extension("desktop");
    let bytes = local_bytes(&launcher, limit.min(64 << 10))?;
    DesktopEntry::parse_launcher(
        &launcher,
        std::str::from_utf8(&bytes).ok()?,
        &Locale::from_env(),
    )
    .map(|(entry, _)| entry)
}

fn local_bytes(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = open_regular(path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[test]
fn installed_art_requires_the_exact_executable() {
    use std::fs;
    use stilra_os_files::file_tree::Stage;

    let dir = Stage::with_prefix(&std::env::temp_dir(), ".native-xdg-").unwrap();
    let folder = dir.path();
    let icon = folder.join("art.png");
    let bytes = stilra_image_encode::Png::encode(&stilra_image_api::Image {
        width: 1,
        height: 1,
        pixels: vec![0xffff0000],
    })
    .unwrap();
    fs::write(&icon, bytes).unwrap();
    let program = folder.join("example");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Example\nExec=\"{}\" %F\nIcon={}\n",
        program.display(),
        icon.display()
    );
    fs::write(folder.join("org.example.App.desktop"), entry).unwrap();
    let mut art = Artwork {
        installed: Some(Applications::scan(&[folder.to_owned()])),
        theme: None,
    };
    let lookup = |art: &mut Artwork, path: &Path| art.find(path, (24, 24), Limits::default());
    assert_eq!(lookup(&mut art, &program).unwrap().pixels[0], 0xffff0000);
    assert!(lookup(&mut art, &folder.join("other/example")).is_none());
}
