//! File type icons by name. Keys are resolved on a loader worker; painting only
//! reads the resolved map and never touches the MIME database or icon files.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use files_ops::loader::{FileArt, TypeArt};
use stilra_app::ui::IconKind;
use stilra_desktop::{FileCategory, file_category};

/// Longest key kept; longer extensions use the built-in category glyph.
const KEY_BYTES: usize = 40;
/// Distinct keys remembered per session, bounding the map and worker batches.
const MAX_KEYS: usize = 512;
/// Keys per worker task, so a first listing shows common types quickly.
const BATCH: usize = 32;

/// What a key resolved to.
struct Resolved {
    category: FileCategory,
    art: Option<Arc<str>>,
}

#[derive(Default)]
pub(in crate::app) struct FileTypes {
    known: HashMap<Box<str>, Resolved>,
    asked: HashSet<Box<str>>,
}

/// The lowercase lookup key: `.ext` for a name with an extension, otherwise the
/// whole name (`license`, `.bashrc`). `None` when it would not fit `buffer`.
fn key<'a>(name: &str, buffer: &'a mut [u8; KEY_BYTES]) -> Option<&'a str> {
    let source = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[dot..],
        _ => name,
    };

    if source.is_empty() || source.len() > KEY_BYTES {
        return None;
    }

    let target = &mut buffer[..source.len()];
    target.copy_from_slice(source.as_bytes());
    target.make_ascii_lowercase();

    std::str::from_utf8(target).ok()
}

/// Glyph for a category, themed through `FileSymbols` when art is loaded.
pub(in crate::app) fn glyph(category: FileCategory) -> IconKind {
    match category {
        FileCategory::Archive => IconKind::ArchiveFile,
        FileCategory::Video => IconKind::VideoFile,
        FileCategory::Audio => IconKind::AudioFile,
        FileCategory::Image => IconKind::ImageFile,
        FileCategory::Text => IconKind::TextFile,
        FileCategory::Executable => IconKind::Executable,
        FileCategory::Other => IconKind::File,
    }
}

impl FileTypes {
    /// Icon for a regular file: type art by name once resolved, otherwise the
    /// category glyph from the name alone.
    pub fn icon<'a>(&'a self, name: &str) -> (Option<&'a str>, IconKind) {
        let mut buffer = [0; KEY_BYTES];
        let resolved = key(name, &mut buffer).and_then(|key| self.known.get(key));

        match resolved {
            Some(Resolved { category, art }) => (art.as_deref(), glyph(*category)),
            None => (None, glyph(file_category(name))),
        }
    }

    /// Keys of `names` not yet asked about, in batches ready for a worker.
    pub fn unresolved<'a>(&mut self, names: impl Iterator<Item = &'a str>) -> Vec<Vec<String>> {
        let mut fresh: Vec<String> = Vec::new();

        for name in names {
            let mut buffer = [0; KEY_BYTES];

            if self.asked.len() >= MAX_KEYS {
                break;
            }

            if let Some(key) = key(name, &mut buffer)
                && !self.asked.contains(key)
            {
                self.asked.insert(key.into());
                fresh.push(key.to_owned());
            }
        }

        fresh.chunks(BATCH).map(<[String]>::to_vec).collect()
    }

    /// Records worker results and returns the artwork to hand to the painter.
    pub fn resolved(&mut self, types: Vec<TypeArt>) -> Vec<FileArt> {
        let mut art = Vec::new();

        for resolved in types {
            let name = resolved.art.as_ref().map(|art| art.name().clone());
            self.known.insert(
                resolved.key.into(),
                Resolved {
                    category: resolved.category,
                    art: name,
                },
            );
            art.extend(resolved.art);
        }

        art
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_art(key: &str, category: FileCategory) -> TypeArt {
        TypeArt {
            key: key.into(),
            category,
            art: None,
        }
    }

    #[test]
    fn keys_are_extensions_or_whole_names() {
        let mut buffer = [0; KEY_BYTES];
        assert_eq!(key("Photo.JPG", &mut buffer), Some(".jpg"));
        assert_eq!(key("a.tar.GZ", &mut buffer), Some(".gz"));
        assert_eq!(key("LICENSE", &mut buffer), Some("license"));
        assert_eq!(key(".bashrc", &mut buffer), Some(".bashrc"));
        assert_eq!(key("", &mut buffer), None);
        assert_eq!(key(&format!("a.{}", "x".repeat(60)), &mut buffer), None);
    }

    #[test]
    fn unresolved_names_use_category_glyphs() {
        let types = FileTypes::default();
        assert_eq!(types.icon("a.ZIP").1, IconKind::ArchiveFile);
        assert_eq!(types.icon("a.mkv").1, IconKind::VideoFile);
        assert_eq!(types.icon("README").1, IconKind::TextFile);
        assert_eq!(types.icon(".zip").1, IconKind::File);
        assert_eq!(types.icon("blob").1, IconKind::File);
        assert_eq!(types.icon("a.zip").0, None);
    }

    #[test]
    fn asks_once_per_key_in_batches() {
        let mut types = FileTypes::default();
        let names: Vec<String> = (0..70).map(|index| format!("f.e{index}")).collect();
        let batches = types.unresolved(names.iter().map(String::as_str));
        assert_eq!(
            batches.iter().map(Vec::len).collect::<Vec<_>>(),
            [32, 32, 6]
        );
        assert!(
            types
                .unresolved(names.iter().map(String::as_str))
                .is_empty()
        );
    }

    #[test]
    fn resolved_category_overrides_name() {
        let mut types = FileTypes::default();
        types.resolved(vec![type_art(".dat", FileCategory::Video)]);
        assert_eq!(types.icon("clip.DAT").1, IconKind::VideoFile);
    }
}
