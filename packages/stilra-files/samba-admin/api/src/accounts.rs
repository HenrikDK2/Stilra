use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use stilra_sys::peercred::effective_uid;

pub(crate) fn login(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 32
        && matches!(bytes.next(), Some(b'a'..=b'z' | b'_'))
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn local(text: &str) -> Vec<(u32, String, PathBuf)> {
    text.lines()
        .filter_map(|line| {
            let [name, _, id, _, _, home, shell] =
                line.split(':').collect::<Vec<_>>().try_into().ok()?;
            let uid = id.parse::<u32>().ok()?;
            if !(1000..60000).contains(&uid)
                || !login(name)
                || shell.ends_with("/nologin")
                || shell.ends_with("/false")
            {
                return None;
            }
            Some((uid, name.to_owned(), PathBuf::from(home)))
        })
        .collect()
}

fn distinct(text: &str) -> io::Result<Vec<(u32, String, PathBuf)>> {
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    for row in text.lines().filter(|line| !line.is_empty()) {
        let mut fields = row.split(':');
        let name = fields.next().ok_or(io::ErrorKind::InvalidData)?;
        let uid = fields
            .nth(1)
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(io::ErrorKind::InvalidData)?;
        if !ids.insert(uid) || !names.insert(name.to_ascii_lowercase()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(local(text))
}

fn allowed(text: &str, data: &[u8]) -> io::Result<Vec<(u32, String, PathBuf)>> {
    let Ok(stilra_json::Value::List(rows)) = stilra_json::parse(data) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let names = rows
        .iter()
        .map(|name| name.as_str().ok_or(io::ErrorKind::InvalidData))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    let mut users = distinct(text)?;
    users.retain(|(_, login, _)| names.contains(login.as_str()));
    Ok(users)
}

fn database() -> io::Result<Vec<(u32, String, PathBuf)>> {
    let file = stilra_os_files::permissions::verified_tool(Path::new(super::USERS))?;
    let names = stilra_sys::fs::read_regular_limited(&file, 256 * 1024)?;
    allowed(&fs::read_to_string("/etc/passwd")?, &names)
}

pub fn accounts() -> io::Result<Vec<String>> {
    Ok(database()?.into_iter().map(|(_, name, _)| name).collect())
}

pub fn account(uid: u32) -> io::Result<(String, PathBuf)> {
    database()?
        .into_iter()
        .find(|(id, _, _)| *id == uid)
        .map(|(_, name, home)| (name, home))
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// An allowed owner's UID by login name.
pub fn uid_of(login: &str) -> Option<u32> {
    database()
        .ok()?
        .into_iter()
        .find_map(|(id, name, _)| (name == login).then_some(id))
}

pub fn owner() -> io::Result<String> {
    Ok(account(effective_uid())?.0)
}

pub fn eligible(path: &Path) -> bool {
    target(effective_uid(), path).is_ok()
}

fn child(dir: &fs::File, name: &std::ffi::OsStr, owner: u32) -> io::Result<fs::File> {
    use std::os::fd::AsRawFd;
    let at = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name);
    let next = stilra_sys::fs::open_directory(&at)?;
    let metadata = next.metadata()?;
    if metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(next)
}

/// Check the actual owner and every directory component again after authorization.
pub fn target(uid: u32, path: &Path) -> io::Result<(u64, u64)> {
    folder(uid, path).map(|meta| (meta.dev(), meta.ino()))
}

/// The checked folder itself, as [`target`] finds it.
pub(crate) fn folder(uid: u32, path: &Path) -> io::Result<fs::Metadata> {
    check_path(uid, path, &account(uid)?.1)
}

/// Setup guidance before the NixOS allowlist exists. Never use this for
/// authorization. Mutations require the allowlisted account via target().
pub fn eligible_path(path: &Path) -> bool {
    let uid = effective_uid();
    fs::read_to_string("/etc/passwd")
        .and_then(|text| distinct(&text))
        .is_ok_and(|rows| {
            rows.into_iter()
                .any(|(id, _, home)| id == uid && check_path(uid, path, &home).is_ok())
        })
}

fn check_path(uid: u32, path: &Path, home: &Path) -> io::Result<fs::Metadata> {
    if !super::config::safe_path(path)
        || !home.starts_with("/home")
        || home.components().count() != 3
        || !path.starts_with(home)
        || path == home
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let source = fs::read("/proc/self/mountinfo")?;
    let mount = stilra_os_files::mountinfo::parse(&source)
        .filter(|m| path.starts_with(&m.point))
        .max_by_key(|m| m.point.components().count())
        .ok_or(io::ErrorKind::InvalidData)?;
    if !home.starts_with(&mount.point)
        || !matches!(
            mount.filesystem.as_str(),
            "ext2"
                | "ext3"
                | "ext4"
                | "xfs"
                | "btrfs"
                | "zfs"
                | "f2fs"
                | "bcachefs"
                | "tmpfs"
                | "overlay"
        )
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut dir = stilra_sys::fs::open_directory(Path::new("/"))?;
    let mut part = PathBuf::from("/");
    for component in path.iter().skip(1) {
        part.push(component);
        let expected = if part.starts_with(home) { uid } else { 0 };
        dir = child(&dir, component, expected)?;
    }
    dir.metadata()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_regular_local_logins_are_candidates() {
        let rows = super::local(
            "root:x:0:0::/root:/bin/sh\nalex:x:1000:100::/home/alex:/bin/sh\ndaemon:x:1200:100::/srv:/bin/nologin\n+group:x:1002:100::/home/user:/bin/sh",
        );
        assert_eq!(rows, [(1000, "alex".into(), "/home/alex".into())]);
    }
}

#[test]
fn ambiguous_local_identifiers_are_rejected_even_for_hidden_users() {
    let owner = "alex:x:1000:100::/home/alex:/bin/sh\n";
    for alias in [
        "Alex:x:123:100::/nonexistent:/bin/false",
        "alias:x:1000:100::/home/alias:/bin/nologin",
    ] {
        assert!(distinct(&format!("{owner}{alias}")).is_err());
    }
}

#[test]
fn only_nixos_normal_users_also_present_locally_are_allowed() {
    let passwd = "alex:x:1000:100::/home/alex:/bin/sh\nbot:x:1200:100::/home/bot:/bin/sh";
    let rows = allowed(passwd, br#"["alex","nonexistent"]"#).unwrap();
    assert_eq!(rows, [(1000, "alex".into(), "/home/alex".into())]);
    assert!(allowed(passwd, b"[null]").is_err());
}

#[test]
fn folder_walk_rejects_links_wrong_owners_and_shared_writable_directories() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp =
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".samba-path-").unwrap();
    let dir = stilra_sys::fs::open_directory(temp.path()).unwrap();
    let nested = temp.path().join("docs");
    fs::create_dir(&nested).unwrap();
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o700)).unwrap();
    symlink("docs", temp.path().join("alias")).unwrap();
    let uid = effective_uid();
    assert!(child(&dir, "docs".as_ref(), uid).is_ok());
    assert!(child(&dir, "alias".as_ref(), uid).is_err());
    assert!(child(&dir, "docs".as_ref(), uid.wrapping_add(1)).is_err());
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o770)).unwrap();
    assert!(child(&dir, "docs".as_ref(), uid).is_err());
}
