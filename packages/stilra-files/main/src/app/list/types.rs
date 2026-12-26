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
/// Distinct keys requested per listing, bounding the map and worker batches.
const MAX_KEYS: usize = 512;
/// Keys per worker task, so a first listing shows common types quickly.
const BATCH: usize = 32;

/// What a key resolved to.
struct Resolved {
    category: FileCategory,
    art: Option<Artwork>,
}

// The painter retains a strong reference for each cached raster. A weak
// reference detects eviction without adding another owner of those rasters.
struct Artwork {
    name: Box<str>,
    retained: std::sync::Weak<str>,
}

#[derive(Default)]
pub(in crate::app) struct FileTypes {
    known: HashMap<Box<str>, Resolved>,
    requested: HashSet<Box<str>>,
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
            Some(Resolved { category, art }) => {
                (art.as_ref().map(|art| art.name.as_ref()), glyph(*category))
            }
            None => (None, glyph(file_category(name))),
        }
    }

    /// Keys of `names` not yet asked about, in batches ready for a worker.
    pub fn unresolved(&mut self, names: impl Iterator<Item = impl AsRef<str>>) -> Vec<Vec<String>> {
        let mut fresh: Vec<String> = Vec::new();
        let asked = &mut self.requested;
        asked.clear();

        for name in names {
            let name = name.as_ref();
            let mut buffer = [0; KEY_BYTES];

            if asked.len() >= MAX_KEYS {
                break;
            }

            if let Some(key) = key(name, &mut buffer)
                && !asked.contains(key)
            {
                asked.insert(key.into());
                if self.known.get(key).is_none_or(|resolved| {
                    resolved
                        .art
                        .as_ref()
                        .is_some_and(|art| art.retained.strong_count() == 0)
                }) {
                    fresh.push(key.to_owned());
                }
            }
        }

        self.known.retain(|key, _| asked.contains(key));
        fresh.chunks(BATCH).map(<[String]>::to_vec).collect()
    }

    /// Records worker results and returns the artwork to hand to the painter.
    pub fn resolved(&mut self, types: Vec<TypeArt>) -> Vec<FileArt> {
        let mut art = Vec::new();

        for resolved in types {
            if !self.requested.contains(resolved.key.as_str()) {
                continue;
            }

            let name = resolved.art.as_ref().map(|art| Artwork {
                name: art.name().as_ref().into(),
                retained: Arc::downgrade(art.name()),
            });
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

#[test]
fn later_and_returning_types_can_request_evicted_art() {
    let mut types = FileTypes::default();
    let batch = types.unresolved((0..MAX_KEYS).map(|i| format!("x.{i}")));
    assert_eq!(batch.iter().map(Vec::len).sum::<usize>(), MAX_KEYS);
    for key in ["later.pdf", "x.0"] {
        assert_eq!(types.unresolved([key, key].into_iter()).concat().len(), 1);
    }
}

#[test]
fn resolved_generic_type_is_not_requeued_on_reload() {
    let mut types = FileTypes::default();
    types.known.insert(
        ".txt".into(),
        Resolved {
            category: FileCategory::Text,
            art: None,
        },
    );
    assert!(types.unresolved(["note.txt"].into_iter()).is_empty());
}
#[test]
fn reload_only_requeues_evicted_artwork() {
    let mut types = FileTypes::default();
    let cached: Arc<str> = "text-plain".into();
    types.known.insert(
        ".txt".into(),
        Resolved {
            category: FileCategory::Text,
            art: Some(Artwork {
                name: cached.as_ref().into(),
                retained: Arc::downgrade(&cached),
            }),
        },
    );
    assert!(types.unresolved(["a.txt"].into_iter()).is_empty());
    drop(cached);
    assert_eq!(
        types.unresolved(["a.txt", "b.txt"].into_iter()).concat(),
        [".txt"]
    );
}
