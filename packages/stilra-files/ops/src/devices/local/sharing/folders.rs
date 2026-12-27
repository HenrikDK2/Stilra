//! Which folders are shared, for the file operations that take a folder
//! away. Asked before every one of them, so no program is started and a file
//! is read again only after it changed.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use stilra_samba_client as bridge;
use stilra_sys::peercred::effective_uid;

use super::{CONFIG, fixture, output};
use crate::fileops::Stamp;

mod system;

const LIMIT: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Keeper {
    /// Made in Files; the helper ends it.
    Helper,
    /// Not shared yet, but people wait for it. The helper forgets them.
    Invitation,
    /// This user's own usershare.
    Usershare,
    /// The system configuration or another user. Files can't end it.
    System,
}

/// One shared folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Folder {
    pub name: String,
    pub path: PathBuf,
    pub keeper: Keeper,
    pub people: Vec<String>,
}

impl Folder {
    /// Whether `path`, whose parent is resolved, is this folder or holds it.
    /// Only usershares made elsewhere can have a link in their path.
    pub fn is_in(&self, path: &Path) -> bool {
        self.path.starts_with(path)
            || matches!(self.keeper, Keeper::Usershare | Keeper::System)
                && fs::canonicalize(&self.path).is_ok_and(|real| real.starts_with(path))
    }
}

type Cache<T> = Mutex<Option<(Stamp, Arc<T>)>>;

/// `read` runs only after `path` changed. A missing file holds nothing.
fn cached<T: Default>(
    cache: &Cache<T>,
    path: &Path,
    read: impl FnOnce() -> io::Result<T>,
) -> io::Result<Arc<T>> {
    let stamp = match fs::metadata(path) {
        Ok(meta) => Stamp::from(&meta),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Arc::default()),
        Err(error) => return Err(error),
    };
    let mut cache = cache.lock().map_err(|_| io::ErrorKind::Other)?;
    if let Some((known, value)) = cache.as_ref()
        && *known == stamp
    {
        return Ok(value.clone());
    }
    let value = Arc::new(read()?);
    *cache = Some((stamp, value.clone()));
    Ok(value)
}

/// Every shared folder on this computer that Files can know of.
pub(crate) fn listed() -> io::Result<Vec<Folder>> {
    if fixture::home().is_some() {
        return Ok(fixture::folders());
    }
    let mut folders = managed()?;
    folders.extend(invited());
    let configured = system::configured();
    folders.extend(configured.folders.iter().cloned());
    if let Some(directory) = &configured.usershares {
        folders.extend(system::usershares(directory));
    }
    Ok(folders)
}

/// The helper's list, which everyone may read. Empty while nothing is shared.
fn managed() -> io::Result<Vec<Folder>> {
    static CACHE: Cache<Vec<bridge::Export>> = Mutex::new(None);
    let file = Path::new(bridge::FILE);
    if fs::metadata(file).is_ok_and(|meta| meta.len() == 0) {
        return Ok(Vec::new());
    }
    let rows = match cached(&CACHE, file, bridge::exports) {
        Ok(rows) => rows,
        Err(_) => return damaged(file),
    };
    if rows.is_empty() || !bridge::enabled() {
        return Ok(Vec::new());
    }
    let me = bridge::owner().unwrap_or_default();
    Ok(rows
        .iter()
        .map(|row| Folder {
            name: row.name.clone(),
            path: row.path.clone(),
            keeper: if row.owner == me {
                Keeper::Helper
            } else {
                Keeper::System
            },
            people: row.people(),
        })
        .collect())
}

/// The helper can't end shares in a list it can't read, so a folder that is
/// still named there stays. Every other folder can go.
fn damaged(file: &Path) -> io::Result<Vec<Folder>> {
    let bytes = stilra_sys::fs::read_regular_limited(file, LIMIT)?;
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| line.strip_prefix("path = "))
        .map(|path| Folder {
            name: path.rsplit('/').next().unwrap_or_default().into(),
            path: path.into(),
            keeper: Keeper::Helper,
            people: Vec::new(),
        })
        .collect())
}

/// Nobody waiting has access, so an unreadable view holds nothing up.
fn invited() -> Vec<Folder> {
    static CACHE: Cache<Vec<bridge::people::Person>> = Mutex::new(None);
    let uid = effective_uid();
    let people = cached(&CACHE, &bridge::view::path(uid), || {
        Ok(bridge::view::read(uid)?.people)
    })
    .unwrap_or_default();
    // Without the helper there is nobody to forget them, and nothing to join.
    if people.iter().all(|p| p.pending.is_none()) || !bridge::enabled() {
        return Vec::new();
    }
    people
        .iter()
        .filter_map(|person| {
            let path = PathBuf::from(person.pending.as_ref()?);
            Some(Folder {
                name: path.file_name()?.to_string_lossy().into_owned(),
                path,
                keeper: Keeper::Invitation,
                people: vec![person.account.clone()],
            })
        })
        .collect()
}

/// With every device refresh: read Samba's configuration ahead of the first
/// file operation, and end the shares of folders that went missing.
pub(crate) fn refresh() -> Option<String> {
    system::configured();
    summary(&prune_missing(), &[])
}

fn failed(error: bridge::Error) -> io::Error {
    io::Error::other(error.message())
}

/// End every share in `folders`, all at or below `path`, that Files can end.
pub(crate) fn withdraw(path: &Path, folders: &[Folder]) -> io::Result<()> {
    if fixture::home().is_some() {
        return fixture::withdraw(path);
    }
    if folders.iter().any(|f| f.keeper == Keeper::Usershare) {
        end_usershares(folders)?;
    }
    let helper = |f: &Folder| matches!(f.keeper, Keeper::Helper | Keeper::Invitation);
    if folders.iter().any(helper) {
        bridge::client::withdraw(path).map_err(failed)?;
    }
    super::refresh_listing();
    // Ask again: only a list without them lets the folder go.
    if listed()?
        .iter()
        .any(|f| f.keeper != Keeper::System && f.is_in(path))
    {
        return Err(failed(bridge::Error::Failed));
    }
    Ok(())
}

fn end_usershares(folders: &[Folder]) -> io::Result<()> {
    for folder in folders.iter().filter(|f| f.keeper == Keeper::Usershare) {
        output(
            "net",
            &["-s", CONFIG, "usershare", "delete", "--", &folder.name],
        )
        .ok_or_else(|| failed(bridge::Error::Failed))?;
    }
    Ok(())
}

/// End the shares in `moved` whose folder is no longer there.
pub(crate) fn prune(moved: &[Folder]) -> io::Result<()> {
    if fixture::home().is_some() {
        return fixture::prune();
    }
    let gone: Vec<_> = moved
        .iter()
        .filter(|f| f.keeper == Keeper::Usershare && !f.path.exists())
        .cloned()
        .collect();
    end_usershares(&gone)?;
    if moved.iter().any(|f| f.keeper == Keeper::Helper) {
        bridge::client::prune().map_err(failed)?;
    }
    super::refresh_listing();
    Ok(())
}

/// End this user's shares whose folder was deleted, renamed or replaced by
/// another program, and say which. Older shares get their folder recorded.
pub(crate) fn prune_missing() -> Vec<Folder> {
    use bridge::folder::Standing;
    /// What the helper was last asked about, so a refusal isn't repeated.
    static ASKED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    if fixture::home().is_some() || managed().map_or(true, |rows| rows.is_empty()) {
        return Vec::new();
    }
    let uid = effective_uid();
    let (Ok((login, home)), Ok(records)) = (bridge::account(uid), bridge::records()) else {
        return Vec::new();
    };
    let missing: Vec<_> = records
        .iter()
        .filter(|r| r.export.owner == login)
        .filter(|r| {
            matches!(
                r.standing(uid, &home),
                Standing::Gone | Standing::Unrecorded
            )
        })
        .map(|r| r.export.path.clone())
        .collect();
    let Ok(mut asked) = ASKED.lock() else {
        return Vec::new();
    };
    if missing == *asked {
        return Vec::new();
    }
    asked.clone_from(&missing);
    drop(asked);
    if missing.is_empty() {
        return Vec::new();
    }
    let before = managed().unwrap_or_default();
    if let Err(error) = bridge::client::prune() {
        stilra_log::warn!(
            "network",
            "ending shares of missing folders failed: {error:?}"
        );
    }
    super::refresh_listing();
    let after = managed().unwrap_or_default();
    before.into_iter().filter(|f| !after.contains(f)).collect()
}

/// One line for the user, or nothing when nothing ended or stayed behind.
pub(crate) fn summary(ended: &[Folder], kept: &[Folder]) -> Option<String> {
    let mut parts = Vec::new();
    let shared: Vec<_> = ended
        .iter()
        .filter(|f| f.keeper != Keeper::Invitation)
        .collect();
    match shared.as_slice() {
        [] => {}
        [one] => parts.push(format!("Sharing of “{}” ended.", one.name)),
        many => parts.push(format!("Sharing of {} folders ended.", many.len())),
    }
    let count = |folders: &mut dyn Iterator<Item = &Folder>| {
        folders
            .flat_map(|f| &f.people)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    match (shared.is_empty(), count(&mut ended.iter())) {
        (_, 0) => {}
        (false, 1) => parts.push("1 person lost access.".into()),
        (false, n) => parts.push(format!("{n} people lost access.")),
        (true, 1) => parts.push("1 invitation ended.".into()),
        (true, n) => parts.push(format!("{n} invitations ended.")),
    }
    match kept {
        [] => {}
        [one] => parts.push(format!(
            "“{}” is still in the system’s Samba configuration.",
            one.name
        )),
        many => parts.push(format!(
            "{} shares are still in the system’s Samba configuration.",
            many.len()
        )),
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests;
