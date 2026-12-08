use std::{ffi::OsStr, path::Path};

use files_core::Kind;
use files_ops::thumb::Tile;
use stilra_app::ui::{IconKind, widgets::ItemPreview};

use super::List;

impl List {
    /// Artwork for a row, tile or drag icon: a thumbnail, a folder icon, or the
    /// file's type icon. Names resolve on a worker; until then (or without
    /// theme art) the category glyph comes from the name alone. Only regular
    /// files are typed by name; links and special files stay generic.
    pub(in crate::app) fn preview<'a>(
        &'a self,
        kind: Kind,
        name: Option<&OsStr>,
        tile: Option<&'a Tile>,
    ) -> ItemPreview<'a> {
        match tile {
            Some(tile) => ItemPreview::Image(tile.size, &tile.pixels),
            None if kind.is_directory() => ItemPreview::Icon(folder_icon(name), true),
            None if kind == Kind::File => {
                let Some(name) = name.and_then(OsStr::to_str) else {
                    return ItemPreview::Icon(IconKind::File, false);
                };

                if stilra_desktop::is_app_image(Path::new(name)) {
                    return ItemPreview::Icon(IconKind::Executable, false);
                }

                match self.types.icon(name) {
                    (Some(art), glyph) => ItemPreview::FileIcon(art, glyph),
                    (None, glyph) => ItemPreview::Icon(glyph, false),
                }
            }
            None => ItemPreview::Icon(IconKind::File, false),
        }
    }
}

fn folder_icon(name: Option<&OsStr>) -> IconKind {
    match name.and_then(OsStr::to_str) {
        Some("Desktop") => IconKind::Monitor,
        Some("Downloads") => IconKind::Download,
        Some("Music") => IconKind::Headphones,
        Some("Pictures") => IconKind::Picture,
        Some("Videos") => IconKind::Play,
        _ => IconKind::Folder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(kind: Kind, name: &str) -> Option<IconKind> {
        match List::default().preview(kind, Some(OsStr::new(name)), None) {
            ItemPreview::Icon(glyph, _) => Some(glyph),
            _ => None,
        }
    }

    #[test]
    fn files_by_name_directories_and_links() {
        assert_eq!(glyph(Kind::File, "a.TAR.GZ"), Some(IconKind::ArchiveFile));
        assert_eq!(glyph(Kind::File, "clip.mkv"), Some(IconKind::VideoFile));
        assert_eq!(glyph(Kind::File, ".zip"), Some(IconKind::File));
        assert_eq!(glyph(Kind::File, "x.AppImage"), Some(IconKind::Executable));
        assert_eq!(glyph(Kind::Directory, "foo.zip"), Some(IconKind::Folder));
        assert_eq!(glyph(Kind::Link, "foo.zip"), Some(IconKind::File));
        assert_eq!(glyph(Kind::Other, "foo.zip"), Some(IconKind::File));
    }
}
