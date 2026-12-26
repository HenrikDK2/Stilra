//! Directories followed through every link on their path. A Nix profile switch replaces one
//! link in the middle: the old directory never changes, so watching it alone misses the switch.

use std::{
    ffi::OsString,
    io,
    path::{Component, Path, PathBuf},
    rc::Rc,
};

use stilra_sys::inotify::{DirectoryWatch, WatchId};

#[cfg(test)]
mod tests;

/// As many links as the kernel follows in one path.
const MAX_LINKS: usize = 40;

/// Where a name decides which directory a path reaches.
type Link = (PathBuf, OsString);

pub(super) struct Directories {
    paths: Vec<PathBuf>,
    /// Changes to the entries of the reached directories.
    pub(super) entries: Rc<DirectoryWatch>,
    /// Changes to the links themselves, and to names that do not exist yet.
    pub(super) links: Rc<DirectoryWatch>,
    entry_ids: Vec<WatchId>,
    link_ids: Vec<(WatchId, OsString)>,
    reached: Vec<PathBuf>,
}

impl Directories {
    pub(super) fn new(paths: &[PathBuf]) -> io::Result<Self> {
        let mut directories = Self {
            paths: paths.to_vec(),
            entries: Rc::new(DirectoryWatch::new(&[])?),
            links: Rc::new(DirectoryWatch::nodes(&[])?),
            entry_ids: Vec::new(),
            link_ids: Vec::new(),
            reached: Vec::new(),
        };
        directories.follow();

        Ok(directories)
    }

    /// Drains `entries`; true when a reached directory changed.
    pub(super) fn entries_changed(&mut self) -> io::Result<bool> {
        let (mut changed, mut moved) = (false, false);
        self.entries.drain(|event| {
            let own = event.watch.is_some_and(|id| self.entry_ids.contains(&id));
            moved |= own && event.directory_changed();
            changed |= event.overflow() || own && !event.attributes();
        })?;

        if moved {
            self.follow();
        }

        Ok(changed)
    }

    /// Drains `links`; true when a path now reaches another directory.
    pub(super) fn links_changed(&mut self) -> io::Result<bool> {
        let mut changed = false;
        self.links.drain(|event| {
            changed |= event.overflow()
                || self.link_ids.iter().any(|(id, name)| {
                    event.watch == Some(*id)
                        && (event.directory_changed() || event.name == Some(name.as_os_str()))
                });
        })?;

        if !changed {
            return Ok(false);
        }

        let before = self.reached.clone();
        self.follow();

        Ok(self.reached != before)
    }

    /// Watches the links and directories the paths go through now. Walks again after adding
    /// the watches, because a link replaced in between would go unseen.
    fn follow(&mut self) {
        let mut walk = self.walk();

        for _ in 0..4 {
            self.watch(&walk);
            let again = self.walk();

            if again == walk {
                break;
            }

            walk = again;
        }
    }

    fn walk(&self) -> (Vec<Link>, Vec<PathBuf>) {
        let mut links = Vec::new();
        let reached = self
            .paths
            .iter()
            .filter_map(|path| resolve(path, &mut links))
            .collect();

        (links, reached)
    }

    fn watch(&mut self, (links, reached): &(Vec<Link>, Vec<PathBuf>)) {
        // A directory that cannot be watched stays best effort, like a missing one.
        let entry_ids: Vec<WatchId> = reached
            .iter()
            .filter_map(|directory| self.entries.add(directory).ok())
            .collect();
        let link_ids: Vec<(WatchId, OsString)> = links
            .iter()
            .filter_map(|(parent, name)| Some((self.links.add(parent).ok()?, name.clone())))
            .collect();

        for old in &self.entry_ids {
            if !entry_ids.contains(old) {
                let _ = self.entries.remove(*old);
            }
        }

        for (old, _) in &self.link_ids {
            if !link_ids.iter().any(|(id, _)| id == old) {
                let _ = self.links.remove(*old);
            }
        }

        self.entry_ids = entry_ids;
        self.link_ids = link_ids;
        self.reached = reached.clone();
    }
}

/// The directory `path` reaches. Records every link on the way, or the first missing name.
fn resolve(path: &Path, links: &mut Vec<Link>) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    let mut at = PathBuf::from("/");
    let mut rest: Vec<OsString> = Vec::new();
    let mut followed = 0;
    push(&mut rest, &path);

    while let Some(name) = rest.pop() {
        if name == ".." {
            at.pop();
            continue;
        }

        let next = at.join(&name);

        match next.symlink_metadata() {
            Ok(metadata) if metadata.is_symlink() => {
                let target = next.read_link().ok()?;
                links.push((at.clone(), name));
                followed += 1;

                if followed > MAX_LINKS {
                    return None;
                }

                if target.is_absolute() {
                    at = PathBuf::from("/");
                }

                push(&mut rest, &target);
            }
            Ok(_) => at = next,
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound {
                    links.push((at, name));
                }

                return None;
            }
        }
    }

    at.is_dir().then_some(at)
}

/// Queues the components of `path`, the first one on top.
fn push(rest: &mut Vec<OsString>, path: &Path) {
    let start = rest.len();
    rest.extend(path.components().filter_map(|component| match component {
        Component::Normal(name) => Some(name.to_owned()),
        Component::ParentDir => Some("..".into()),
        _ => None,
    }));
    rest[start..].reverse();
}
