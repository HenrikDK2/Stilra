use std::{collections::HashMap, ffi::OsString, io, path::Path};

use files_core::Entries;

/// Folder sizes already known for a listing.
///
/// ```text
/// let sizing = files_ops::listing::Sizing::default();
/// assert!(sizing.known.is_empty());
/// ```
#[derive(Default)]
pub struct Sizing {
    /// Last measured total and folder modification time, by folder name.
    pub known: HashMap<OsString, (u64, Option<i64>)>,
}

/// Lists `path` with every entry's metadata and the folder sizes already known, so a
/// size-sorted view orders remembered folders on its first frame. A known size is reused
/// only while the folder's modification time is unchanged. Other folders stay unmeasured
/// for the folder-size worker, which fills them in after the listing is shown.
pub fn list_sized(path: &Path, sizing: &Sizing) -> io::Result<Entries> {
    let mut entries = super::list(path)?;
    // Keep only IDs across updates. Names stay in the listing's byte arena.
    let mut ids = Vec::with_capacity(entries.len());
    ids.extend(entries.all());
    let mut file = path.to_owned();

    for id in ids {
        let Some(name) = entries.name(id) else {
            continue;
        };
        let Some(data) = super::read_metadata(&mut file, name) else {
            continue;
        };
        let known = if data.kind.is_directory() {
            sizing.known.get(name)
        } else {
            None
        };

        entries.set_kind(id, data.kind);
        entries.set_metadata(id, data.size, data.modified);

        if let Some(&(bytes, modified)) = known
            && modified == data.modified
        {
            entries.set_directory_size(id, Some(bytes));
        }
    }

    Ok(entries)
}

#[test]
fn size_listing_reuses_only_current_folder_sizes_and_preserves_native_names() {
    use files_core::Kind;
    use std::{
        fs,
        os::unix::{ffi::OsStringExt, fs::symlink},
    };

    let dir = stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".sized-").unwrap();
    let root = dir.path();
    let name = OsString::from_vec(vec![b'f', 0xff]);
    fs::write(root.join(&name), b"abc").unwrap();
    fs::create_dir(root.join("current")).unwrap();
    fs::create_dir(root.join("changed")).unwrap();
    symlink("current", root.join("link")).unwrap();

    let mut sizing = Sizing::default();
    for folder in ["current", "changed", "link"] {
        let data = super::read_metadata(&mut root.to_owned(), folder.as_ref()).unwrap();
        let modified = if folder == "changed" {
            Some(-1)
        } else {
            data.modified
        };
        sizing.known.insert(folder.into(), (42, modified));
    }
    let entries = list_sized(root, &sizing).unwrap();
    let find = |name: &std::ffi::OsStr| {
        entries
            .all()
            .find(|&id| entries.name(id) == Some(name))
            .unwrap()
    };
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.size(find(&name)), Some(3));
    assert_eq!(entries.size(find("current".as_ref())), Some(42));
    assert!(entries.needs_directory_size(find("changed".as_ref())));
    assert_eq!(entries.kind(find("link".as_ref())), Some(Kind::Link));
}
