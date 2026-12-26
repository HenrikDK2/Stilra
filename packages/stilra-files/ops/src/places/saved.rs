use crate::{
    gvfs,
    network::{Entry, Location},
};

/// Read GTK bookmark destinations alongside the existing local bookmarks.
/// A GVfs file bookmark may still identify its share when the mount is gone.
pub(super) fn saved_shares(source: &str) -> Vec<Entry> {
    let mut entries = Vec::<Entry>::new();
    for row in source.lines() {
        let (uri, label) = row.split_once(' ').unwrap_or((row, ""));
        let Some(location) = destination(uri) else {
            continue;
        };
        // perf-ok: small bounded `entries`; linear scan beats building an index
        if entries.iter().any(|entry| {
            entry.location.same_share(&location)
                && entry.location.relative_path() == location.relative_path()
        }) {
            continue;
        }
        let label = label.trim();
        let name = if label.is_empty() || label.contains(char::is_control) {
            location.label()
        } else {
            label.to_owned()
        };
        entries.push(Entry { location, name });
    }
    entries
}

fn destination(uri: &str) -> Option<Location> {
    if let Some(path) = stilra_file_uri::decode(uri) {
        return gvfs::smb_location(&path);
    }
    Location::parse(uri).ok().filter(Location::is_share)
}

// Keep path bookmarks editable. The sidebar supplies availability from its
// mounted drives, without probing remote paths while loading bookmarks.
pub(super) fn bookmark(item: files_core::bookmarks::Bookmark) -> super::Place {
    let path = item.target;
    if let Some(location) = gvfs::smb_location(&path) {
        return super::Place {
            name: item.label.unwrap_or_else(|| location.label()),
            available: false,
            path,
            trash_count: None,
        };
    }
    let name = item.label.unwrap_or_else(|| {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        if name.starts_with("smb-share:")
            && path.parent().and_then(std::path::Path::file_name) == Some("gvfs".as_ref())
        {
            // Unrecognized mount metadata may still contain account names.
            return "Network share".into();
        }
        name.into_owned()
    });
    super::place(name, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_file_uri as file_uri;
    use stilra_os_api::xdg;

    #[test]
    fn saved_destinations_preserve_labels_and_subfolders_without_accounts() {
        let runtime = xdg::runtime_dir()
            .filter(|root| root.is_absolute())
            .unwrap_or_else(|| {
                format!("/run/user/{}", stilra_sys::peercred::effective_uid()).into()
            });
        let share =
            runtime.join("gvfs/smb-share:server=NAS,user=alice,share=Team%20Docs,port=1445");
        let row = |target: std::path::PathBuf| {
            bookmark(files_core::bookmarks::Bookmark {
                target,
                label: None,
            })
        };
        let saved = row(share.clone());
        assert_eq!(saved.name, "Team Docs");
        assert_eq!(saved.path, share);
        assert!(!saved.available);
        assert_eq!(
            row(share.join("Sales & Marketing")).name,
            "Sales & Marketing"
        );
        assert_eq!(row(runtime.join("Documents")).name, "Documents");
        let root = file_uri::encode(&share);
        let child = file_uri::encode(&share.join("Sales & Marketing"));
        let entries = saved_shares(&format!(
            "{root} Team folder\n{child}\nsmb://nas:1445/team%20docs/ Duplicate\n\
             smb://NAS/Team%20Docs/ Another port\nsmb://nas:445/team%20docs\n\
             smb://other/Team%20Docs\nsmb://nas/Team%20Docs/Reports\n"
        ));
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].name, "Team folder");
        assert_eq!(entries[0].location.uri(), "smb://nas:1445/Team%20Docs");
        assert_eq!(entries[1].name, "Sales & Marketing");
        assert_eq!(
            entries[1].location.relative_path().to_str(),
            Some("Sales & Marketing")
        );
        assert_eq!(entries[2].name, "Another port");
        assert_eq!(entries[3].location.uri(), "smb://other/Team%20Docs");
        assert_eq!(entries[4].name, "Reports");
    }

    #[test]
    fn ignore_non_shares_credentials_and_unsafe_paths() {
        assert!(
            saved_shares(
                "smb://user:password@nas/private\nsmb://user@nas/private\n\
             smb://nas\nsmb://nas/share/%2e%2e\nnetwork:///\nfile:///home/test/Docs\n\
             file:///tmp/gvfs/smb-share:server=nas,share=private\n"
            )
            .is_empty()
        );
    }
}
