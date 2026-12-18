use std::{
    ffi::OsStr,
    fs, io,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
};

use super::empty::{record_of, remove_record};

fn unknown() -> io::Error {
    io::Error::other("The original location is unknown")
}

/// Moves a trashed item back to the location its `.trashinfo` records, then drops
/// the record. Never replaces an existing item; missing folders are recreated.
pub(in super::super) fn restore(path: &Path) -> io::Result<()> {
    let record =
        record_of(path, true)?.ok_or_else(|| io::Error::other("This item is not in Trash"))?;
    let destination = destination(path, &fs::read_to_string(&record)?)?;

    if let Some(directory) = destination.parent() {
        fs::create_dir_all(directory)?;
    }

    stilra_sys::rename::exclusive(path, &destination).map_err(|error| match error.kind() {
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
        .and_then(stilra_os::file_uri::decode_field)
        .ok_or_else(unknown)?;
    let recorded = PathBuf::from(recorded);

    if recorded.is_absolute() {
        return Ok(recorded);
    }

    if recorded
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(unknown());
    }

    // files -> `.Trash-UID` or `.Trash/UID`
    let root = payload
        .parent()
        .and_then(Path::parent)
        .ok_or_else(unknown)?;
    let top = if root
        .file_name()
        .is_some_and(|name| name.as_bytes().starts_with(b".Trash-"))
    {
        root.parent()
    } else if root.parent().and_then(Path::file_name) == Some(OsStr::new(".Trash")) {
        root.parent().and_then(Path::parent)
    } else {
        None
    };

    Ok(top.ok_or_else(unknown)?.join(recorded))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(payload: &str, info: &str) -> io::Result<PathBuf> {
        destination(Path::new(payload), info)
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
}
