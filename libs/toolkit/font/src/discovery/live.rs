//! Faces of one thread shared by path while their file stays the same.

use super::file_stamp;
use crate::{Font, FontInner};
use std::collections::HashMap;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use stilra_sys::file_map::FileMap;

/// Faces of one thread by path, with the file version a mapped face was made from.
type Live = HashMap<PathBuf, (Option<String>, Weak<FontInner>)>;

thread_local! {
    static LIVE: std::cell::RefCell<Live> = Default::default();
}

/// Independent text caches on one UI thread often use the same font. Keep
/// only weak references: reloading a replaced file must never return the
/// previous face, so each discovery checks the file's stamp (mapped) or bytes (read).
pub(crate) fn shared_font(path: &Path) -> Option<Font> {
    // opt-switch: owner=lead since=2026-12-17
    if stilra_sys::opt!("font-mmap-files")
        && let Some(font) = mapped_font(path)
    {
        return font;
    }

    let mut file = stilra_sys::fs::open_regular_follow_links(path).ok()?;
    let before = file.metadata().ok()?;
    let mut bytes = Vec::new();
    let size = usize::try_from(before.len()).ok()?;
    bytes.try_reserve_exact(size).ok()?;
    bytes.resize(size, 0);
    std::io::Read::read_exact(&mut file, &mut bytes).ok()?;
    if file_stamp(&before) != file_stamp(&file.metadata().ok()?) {
        return None;
    }

    LIVE.with_borrow_mut(|faces| {
        if let Some((_, font)) = faces.get(path)
            && let Some(inner) = font.upgrade()
            && inner.data[..] == bytes
        {
            return Some(Font { inner });
        }

        let font = Font::parse_owned(bytes)?;
        remember(faces, path, None, &font);
        Some(font)
    })
}

/// The face of `path` mapped read-only and shared while its file stamp holds; the outer
/// `None` when the file cannot be mapped and must be read instead.
fn mapped_font(path: &Path) -> Option<Option<Font>> {
    let file = stilra_sys::fs::open_regular_follow_links(path).ok()?;
    let stamp = file_stamp(&file.metadata().ok()?);
    let live = LIVE.with_borrow(|faces| {
        let (known, font) = faces.get(path)?;
        (known.as_ref() == Some(&stamp))
            .then(|| font.upgrade().map(|inner| Font { inner }))
            .flatten()
    });

    if live.is_some() {
        stilra_sys::opt_active!("font-mmap-files");
        return Some(live);
    }

    let map = FileMap::open(&file).ok()?;
    stilra_sys::opt_active!("font-mmap-files");
    let Some(font) = Font::parse_mapped(map) else {
        return Some(None);
    };
    if file_stamp(&file.metadata().ok()?) != stamp {
        return Some(None);
    }

    LIVE.with_borrow_mut(|faces| remember(faces, path, Some(stamp), &font));

    Some(Some(font))
}

fn remember(faces: &mut Live, path: &Path, stamp: Option<String>, font: &Font) {
    faces.retain(|_, (_, face)| face.strong_count() > 0);
    faces.insert(path.to_owned(), (stamp, Arc::downgrade(&font.inner)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::os::unix::fs::FileExt;
    use std::time::UNIX_EPOCH;

    #[test]
    fn live_faces_require_matching_bytes_and_expire_with_their_owners() {
        for mapped in [false, true] {
            stilra_sys::opt::with_opt("font-mmap-files", mapped, live_faces_follow_the_file);
        }
    }

    fn live_faces_follow_the_file() {
        let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".font-").unwrap();
        let path = dir.path().join("font.ttf");
        let mut bytes = include_bytes!("../../tests/fixtures/NotoSans.ttf").to_vec();
        fs::write(&path, &bytes).unwrap();

        let first = shared_font(&path).unwrap();
        let original = Arc::downgrade(&first.inner);
        assert!(Arc::ptr_eq(
            &first.inner,
            &shared_font(&path).unwrap().inner
        ));
        drop(first);
        assert!(original.upgrade().is_none());

        // An installer replaces the file with a new inode; the old face keeps its bytes.
        let old = shared_font(&path).unwrap();
        let old_bytes = old.inner.data[..].to_vec();
        *bytes.last_mut().unwrap() ^= 1;
        let staged = dir.path().join("font.new");
        fs::write(&staged, &bytes).unwrap();
        fs::rename(&staged, &path).unwrap();
        let changed = shared_font(&path).unwrap();
        assert!(!Arc::ptr_eq(&old.inner, &changed.inner));
        assert_eq!(changed.inner.data[..], bytes);
        assert_eq!(old.inner.data[..], old_bytes);
        drop(old);

        // A rewrite in place, seen through its size or modification time.
        let rewritten = shared_font(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all_at(&bytes, 0).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
            .unwrap();
        drop(file);
        let again = shared_font(&path).unwrap();
        assert!(!Arc::ptr_eq(&rewritten.inner, &again.inner));
        assert_eq!(again.inner.data[..], bytes);

        fs::remove_file(&path).unwrap();
        assert!(shared_font(&path).is_none());
    }

    #[test]
    fn font_index_drops_unreferenced_fonts() {
        let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".font-idx-").unwrap();
        let path = dir.path().join("NotoSans.ttf");
        let bytes = include_bytes!("../../tests/fixtures/NotoSans.ttf");
        fs::write(&path, bytes).unwrap();

        let index = crate::FontIndex::scan(&[dir.path().to_path_buf()], None);
        let first = index.load(path.to_str().unwrap(), "Regular").unwrap();
        let second = index.load(path.to_str().unwrap(), "Regular").unwrap();
        assert!(Arc::ptr_eq(&first.inner, &second.inner));
        assert_eq!(index.retained_bytes(&[]), bytes.len());

        let weak = Arc::downgrade(&first.inner);
        drop(first);
        assert!(weak.upgrade().is_some());
        drop(second);
        assert!(weak.upgrade().is_none());
        assert_eq!(index.retained_bytes(&[]), 0);
    }
}
