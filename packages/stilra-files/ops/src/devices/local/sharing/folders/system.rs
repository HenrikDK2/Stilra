//! Shares made outside Files' helper: in Samba's own configuration, or as
//! usershares by this or another user.
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use stilra_sys::peercred::effective_uid;

use super::{CONFIG, Cache, Folder, Keeper, LIMIT, cached};

const USERSHARES: &str = "/var/lib/samba/usershares";

/// What Samba's own configuration shares, and where usershares are kept.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Configured {
    pub folders: Vec<Folder>,
    pub usershares: Option<PathBuf>,
}

pub(super) fn configured() -> Arc<Configured> {
    static CACHE: Cache<Configured> = Mutex::new(None);
    let file = Path::new(CONFIG);
    cached(&CACHE, file, || {
        let bytes = stilra_sys::fs::read_regular_limited(file, LIMIT)?;
        Ok(parse(&String::from_utf8_lossy(&bytes)))
    })
    .unwrap_or_default()
}

/// The file as written, not as `testparm` prints it: names and values of the
/// few settings needed, in any spelling Samba accepts for them.
fn parse(text: &str) -> Configured {
    let mut result = Configured::default();
    let mut directory = PathBuf::from(USERSHARES);
    let mut allowed = false;
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key: String = key.split_whitespace().collect();
        let value = value.trim().trim_matches('"');
        match key.to_ascii_lowercase().as_str() {
            "usersharepath" => directory = value.into(),
            "usersharemaxshares" => allowed = value != "0",
            "path" | "directory"
                if value.starts_with('/')
                    && !value.contains('%')
                    && !["global", "homes", "printers", "stilra-managed-exports"]
                        .iter()
                        .any(|reserved| section.eq_ignore_ascii_case(reserved)) =>
            {
                result.folders.push(Folder {
                    name: section.into(),
                    path: value.into(),
                    keeper: Keeper::System,
                    people: Vec::new(),
                })
            }
            _ => {}
        }
    }
    result.usershares = allowed.then_some(directory);
    result
}

pub(super) fn usershares(directory: &Path) -> Vec<Folder> {
    static CACHE: Cache<Vec<Folder>> = Mutex::new(None);
    cached(&CACHE, directory, || {
        Ok(fs::read_dir(directory)?
            .flatten()
            .filter_map(|entry| usershare(&entry.path()))
            .collect())
    })
    .map(|folders| folders.to_vec())
    .unwrap_or_default()
}

fn usershare(file: &Path) -> Option<Folder> {
    let owner = fs::symlink_metadata(file)
        .ok()
        .filter(|m| m.is_file())?
        .uid();
    let bytes = stilra_sys::fs::read_regular_limited(file, 64 * 1024).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let field = |key| text.lines().find_map(|line| line.strip_prefix(key));
    Some(Folder {
        name: field("sharename=")
            .map(str::to_owned)
            .or_else(|| Some(file.file_name()?.to_str()?.to_owned()))?,
        path: field("path=")?.into(),
        keeper: if owner == effective_uid() {
            Keeper::Usershare
        } else {
            Keeper::System
        },
        people: Vec::new(),
    })
}

#[cfg(test)]
mod tests;
