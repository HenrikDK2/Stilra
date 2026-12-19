use std::{ffi::OsStr, path::Path};

use super::super::grid::Thumbnails;
use files_core::{EntryId, Kind};
use stilra_app::ui::{IconKind, widgets::ItemPreview};

use super::List;

impl List {
    /// Artwork for a row, tile or drag icon: a thumbnail, a folder icon, or the
    /// file's type icon. Worker-confirmed programs without artwork use the
    /// executable glyph. Otherwise type icons come from regular file names.
    pub(in crate::app) fn preview<'a>(
        &'a self,
        id: EntryId,
        thumbs: Option<&'a Thumbnails>,
    ) -> ItemPreview<'a> {
        let kind = self.entries.kind(id).unwrap_or(Kind::Other);
        let name = self.entries.name(id);
        match thumbs.and_then(|thumbs| thumbs.tiles.get(id)) {
            Some(tile)
                if name.is_some_and(|name| {
                    !files_ops::thumb::native_candidate(Path::new(name))
                        && files_ops::thumb::video_mime(name).is_some()
                }) =>
            {
                ItemPreview::Film(tile.size, &tile.pixels)
            }
            Some(tile) => ItemPreview::Image(tile.size, &tile.pixels),
            None if kind.is_directory() => ItemPreview::Icon(folder_icon(name), true),
            None if kind == Kind::File && thumbs.is_some_and(|t| t.program(id)) => {
                ItemPreview::Icon(IconKind::Executable, false)
            }
            None if kind == Kind::File => {
                let Some(raw) = name else {
                    return ItemPreview::Icon(IconKind::File, false);
                };

                if stilra_desktop::is_app_image(Path::new(raw)) {
                    return ItemPreview::Icon(IconKind::Executable, false);
                }

                let name = raw.to_string_lossy();
                match self.types.icon(&name) {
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
