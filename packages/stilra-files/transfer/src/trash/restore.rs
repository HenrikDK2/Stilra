use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd},
        unix::ffi::OsStrExt,
    },
    path::{Component, Path, PathBuf},
};

use super::empty::{record_of, remove_record};

/// Upper bound on a `.trashinfo` file read during restore.
const MAX_TRASHINFO_BYTES: u64 = 64 * 1024;

fn unknown() -> io::Error {
    io::Error::other("The original location is unknown")
}

/// Reads a `.trashinfo` record without following symlinks and enforces a byte cap.
pub(super) fn read_trashinfo(record: &Path) -> io::Result<String> {
    let file = stilra_sys::fs::open_regular(record)?;

    if file.metadata()?.len() > MAX_TRASHINFO_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Trash record is too large",
        ));
    }

    let mut bytes = Vec::new();
    file.take(MAX_TRASHINFO_BYTES + 1).read_to_end(&mut bytes)?;

    if bytes.len() as u64 > MAX_TRASHINFO_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Trash record is too large",
        ));
    }

    String::from_utf8(bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Trash record is not valid UTF-8",
        )
    })
}

/// Top directory of a volume Trash (`/.Trash-UID/files/...` or `/.Trash/UID/files/...`).
fn volume_top(payload: &Path) -> Option<&Path> {
    let root = payload.parent()?.parent()?;

    if root
        .file_name()
        .is_some_and(|name| name.as_bytes().starts_with(b".Trash-"))
    {
        root.parent()
    } else if root.parent().and_then(Path::file_name) == Some(OsStr::new(".Trash")) {
        root.parent().and_then(Path::parent)
    } else {
        None
    }
}

/// Walks and creates missing directories below `anchor` using `O_DIRECTORY | O_NOFOLLOW`
/// dirfds so no intermediate symlink can redirect the restore outside the destination tree.
pub(super) fn ensure_parent_dir_nofollow(
    anchor: &Path,
    relative_parent: &Path,
) -> io::Result<File> {
    let mut dir = stilra_sys::fs::open_search_directory(anchor)?;

    for component in relative_parent.components() {
        let Component::Normal(part) = component else {
            return Err(unknown());
        };
        let child = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(part);

        dir = match stilra_sys::fs::open_search_directory(&child) {
            Ok(next) => next,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                stilra_sys::fs::create_directory_at(dir.as_fd(), Path::new(part), 0o700)?;
                stilra_sys::fs::open_search_directory(&child)?
            }
            Err(error) => return Err(error),
        };
    }

    Ok(dir)
}

/// Moves a trashed item back to the location its `.trashinfo` records, then drops
/// the record. Never replaces an existing item; missing folders are recreated.
pub fn restore(path: &Path) -> io::Result<()> {
    let record =
        record_of(path, true)?.ok_or_else(|| io::Error::other("This item is not in Trash"))?;
    let destination = destination(path, &read_trashinfo(&record)?)?;

    let (anchor, relative) = match volume_top(path) {
        Some(top) => (top, destination.strip_prefix(top).map_err(|_| unknown())?),
        None => (
            Path::new("/"),
            destination.strip_prefix("/").map_err(|_| unknown())?,
        ),
    };
    let parent_dir =
        ensure_parent_dir_nofollow(anchor, relative.parent().unwrap_or(Path::new("")))?;
    let file_name = relative.file_name().ok_or_else(unknown)?;
    let safe_destination =
        PathBuf::from(format!("/proc/self/fd/{}", parent_dir.as_raw_fd())).join(file_name);

    super::super::relocate(path, &safe_destination).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => io::Error::new(
            error.kind(),
            format!("{} already exists", destination.display()),
        ),
        _ if error.raw_os_error() == Some(18) => io::Error::other(format!(
            "{} is on another volume than the Trash",
            destination.display()
        )),
        _ => error,
    })?;

    remove_record(&record)
}

/// The recorded `Path=` of a trashed `payload`. Volume Trash records are relative to the
/// volume's top directory; home Trash records are absolute.
pub(super) fn destination(payload: &Path, info: &str) -> io::Result<PathBuf> {
    let recorded = info
        .lines()
        .find_map(|line| line.strip_prefix("Path="))
        .and_then(stilra_file_uri::decode_path)
        .ok_or_else(unknown)?;

    if recorded
        .as_os_str()
        .as_bytes()
        .split(|&b| b == b'/')
        .any(|segment| segment == b"." || segment == b"..")
    {
        return Err(unknown());
    }

    if let Some(top) = volume_top(payload) {
        if recorded.is_absolute() {
            return Err(unknown());
        }

        let mut has_normal = false;
        for part in recorded.components() {
            match part {
                Component::Normal(_) => has_normal = true,
                _ => return Err(unknown()),
            }
        }

        if !has_normal {
            return Err(unknown());
        }

        return Ok(top.join(recorded));
    }

    if !recorded.is_absolute() {
        return Err(unknown());
    }

    let mut components = recorded.components();
    if !matches!(components.next(), Some(Component::RootDir)) {
        return Err(unknown());
    }

    let mut has_normal = false;
    for part in components {
        match part {
            Component::Normal(_) => has_normal = true,
            _ => return Err(unknown()),
        }
    }

    if !has_normal {
        return Err(unknown());
    }

    Ok(recorded)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use super::*;
    use std::fs;

    fn at(payload: &str, info: &str) -> io::Result<PathBuf> {
        destination(Path::new(payload), info)
    }

    #[test]
    fn native_paths_survive_trash_records() {
        let home = "/home/me/.local/share/Trash/files/x";
        for bytes in [
            b"/tmp/pic\xff.jpg".as_slice(),
            b"/tmp/Notes\nMay",
            b"/tmp/%FF",
        ] {
            let original = Path::new(OsStr::from_bytes(bytes));
            let info = files_core::trash_info(original, "2025-01-01T00:00:00");
            assert_eq!(at(home, &info).unwrap(), original);
        }
        let volume = "/mnt/usb/.Trash-1000/files/x";
        assert_eq!(
            at(volume, "Path=pic%FF").unwrap().as_os_str().as_bytes(),
            b"/mnt/usb/pic\xff"
        );
        for bad in ["Path=%2e%2E/file", "Path=%00", "Path=%GG", "Path=%2Fetc"] {
            assert!(at(volume, bad).is_err());
        }
    }

    #[test]
    fn home_records_are_absolute_and_percent_decoded() {
        let info =
            "[Trash Info]\nPath=/home/me/My%20Docs/a.txt\nDeletionDate=2026-01-01T00:00:00\n";
        let path = at("/home/me/.local/share/Trash/files/a.txt", info).unwrap();
        assert_eq!(path, Path::new("/home/me/My Docs/a.txt"));
    }

    #[test]
    fn volume_records_resolve_against_the_top_directory() {
        let info = "[Trash Info]\nPath=sub/b.txt\n";
        assert_eq!(
            at("/mnt/usb/.Trash-1000/files/b.txt", info).unwrap(),
            Path::new("/mnt/usb/sub/b.txt")
        );
        assert_eq!(
            at("/mnt/usb/.Trash/1000/files/b.txt", info).unwrap(),
            Path::new("/mnt/usb/sub/b.txt")
        );
    }

    #[test]
    fn unusable_records_are_refused() {
        let escape = "Path=../../etc/x\n";
        assert!(at("/mnt/usb/.Trash-1000/files/x", escape).is_err());
        assert!(at("/mnt/usb/.Trash-1000/files/x", "[Trash Info]\n").is_err());
        // A relative record in the home Trash has no top directory to resolve against.
        assert!(at("/home/me/.local/share/Trash/files/x", "Path=x\n").is_err());
    }

    #[test]
    fn restore_never_replaces_and_keeps_the_record() {
        let home = std::env::temp_dir().join(format!("stilra-restore-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let trash = home.join(".Trash-1");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        fs::write(trash.join("files/a"), "trashed").unwrap();
        fs::write(home.join("a"), "present").unwrap();
        // Not a registered Trash root here, so restoring is refused before touching anything.
        assert!(restore(&trash.join("files/a")).is_err());
        assert_eq!(fs::read_to_string(home.join("a")).unwrap(), "present");
        assert!(trash.join("files/a").exists());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn volume_trash_rejects_absolute_path_and_home_trash_rejects_dotdot() {
        // Volume Trash must never escape via an absolute Path= record.
        assert!(at("/mnt/usb/.Trash-1000/files/x", "Path=/home/me/.bashrc\n").is_err());
        assert!(at("/mnt/usb/.Trash/1000/files/x", "Path=/etc/passwd\n").is_err());
        assert!(at("/mnt/usb/.Trash-1000/files/x", "Path=./sub/x\n").is_err());
        assert!(at("/mnt/usb/.Trash-1000/files/x", "Path=\n").is_err());

        // Home Trash must reject `..`, `.`, and bare `/`.
        assert!(
            at(
                "/home/me/.local/share/Trash/files/x",
                "Path=/home/me/../../etc/passwd\n"
            )
            .is_err()
        );
        assert!(at("/home/me/.local/share/Trash/files/x", "Path=/home/me/./x\n").is_err());
        assert!(at("/home/me/.local/share/Trash/files/x", "Path=/\n").is_err());
    }

    #[test]
    fn read_trashinfo_rejects_symlinks_and_oversize_records() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("stilra-trashinfo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("real.trashinfo");
        std::fs::write(&target, "[Trash Info]\nPath=/home/me/a\n").unwrap();
        let link = dir.join("link.trashinfo");
        symlink(&target, &link).unwrap();

        assert!(read_trashinfo(&target).is_ok());
        assert!(
            read_trashinfo(&link).is_err(),
            "symlink .trashinfo must be rejected"
        );

        let huge = dir.join("huge.trashinfo");
        std::fs::write(&huge, vec![b'a'; (MAX_TRASHINFO_BYTES + 1) as usize]).unwrap();
        assert!(
            read_trashinfo(&huge).is_err(),
            "oversize .trashinfo must be rejected"
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn restore_crosses_folders_that_can_be_entered_but_not_listed() {
        use std::os::unix::fs::PermissionsExt;

        let area =
            stilra_os_files::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".enter-only-")
                .unwrap();
        let shared = area.path().join("shared");
        fs::create_dir_all(shared.join("mine")).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o311)).unwrap();

        let parent = ensure_parent_dir_nofollow(area.path(), Path::new("shared/mine/new"));

        fs::set_permissions(&shared, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(parent.unwrap().metadata().unwrap().is_dir());
        assert!(shared.join("mine/new").is_dir());
    }

    #[test]
    fn ensure_parent_dir_nofollow_rejects_intermediate_symlinks() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("stilra-nofollow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let volume = dir.join("volume");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&volume).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        symlink(&outside, volume.join("sub")).unwrap();

        assert!(
            ensure_parent_dir_nofollow(&volume, Path::new("sub/nested")).is_err(),
            "intermediate symlink must not be traversed"
        );
        assert!(
            !outside.join("nested").exists(),
            "no directory may be created through a symlink outside the volume"
        );

        // Legitimate missing subdirectories under a real directory are created.
        assert!(ensure_parent_dir_nofollow(&volume, Path::new("real/nested")).is_ok());
        assert!(volume.join("real/nested").is_dir());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
