//! Directories followed through every link on their path. A Nix profile switch replaces one
//! link in the middle: the old directory never changes, so watching it alone misses the switch.

use std::{
    collections::{HashMap, HashSet},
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

/// A symlink or missing name, or an existing component on the way to a watched directory.
#[derive(PartialEq)]
enum Link {
    Name(PathBuf, OsString),
    Component(PathBuf, OsString),
}

// One inotify descriptor can serve multiple names under the same parent.
type Names = HashMap<WatchId, HashSet<OsString>>;

pub(super) struct Directories {
    paths: Vec<PathBuf>,
    /// Changes to the entries of the reached directories.
    pub(super) entries: Rc<DirectoryWatch>,
    /// Changes to the links themselves, and to names that do not exist yet.
    pub(super) links: Rc<DirectoryWatch>,
    pub(super) ancestors: Rc<DirectoryWatch>,
    ancestor_ids: Names,
    entry_ids: HashSet<WatchId>,
    link_ids: Names,
    reached: Vec<(PathBuf, Option<WatchId>)>,
}

impl Directories {
    pub(super) fn new(paths: &[PathBuf]) -> io::Result<Self> {
        let mut directories = Self {
            paths: paths.to_vec(),
            entries: Rc::new(DirectoryWatch::new(&[])?),
            links: Rc::new(DirectoryWatch::nodes(&[])?),
            ancestors: Rc::new(DirectoryWatch::nodes(&[])?),
            ancestor_ids: Names::new(),
            entry_ids: HashSet::new(),
            link_ids: Names::new(),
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
            moved |= event.overflow() || own && event.directory_changed();
            changed |= event.overflow() || own && !event.attributes();
        })?;

        if moved {
            self.follow();
        }

        Ok(changed)
    }

    /// Drain both sets of names. True when a path reaches another directory.
    pub(super) fn links_changed(&mut self) -> io::Result<bool> {
        let mut changed = false;
        for (watch, names) in [
            (&self.links, &self.link_ids),
            (&self.ancestors, &self.ancestor_ids),
        ] {
            watch.drain(|event| {
                changed |= event.overflow()
                    || event
                        .watch
                        .and_then(|id| names.get(&id))
                        .is_some_and(|watched| {
                            event.directory_changed()
                                || event.name.is_some_and(|name| watched.contains(name))
                        });
            })?;
        }
        if !changed {
            return Ok(false);
        }

        let before = std::mem::take(&mut self.reached);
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
        // Preserve the path-to-descriptor mapping even when two directories
        // trade places and the set of live descriptors stays the same.
        self.reached = reached
            .iter()
            .map(|directory| (directory.clone(), watch_directory(&self.entries, directory)))
            .collect();
        let entry_ids: HashSet<WatchId> = self.reached.iter().filter_map(|(_, id)| *id).collect();
        let mut ancestor_ids = Names::new();
        let mut link_ids = Names::new();
        for link in links {
            let (watch, ids, parent, name) = match link {
                Link::Component(parent, name) => (&self.ancestors, &mut ancestor_ids, parent, name),
                Link::Name(parent, name) => (&self.links, &mut link_ids, parent, name),
            };
            if let Some(id) = watch_directory(watch, parent) {
                ids.entry(id).or_default().insert(name.clone());
            }
        }

        for old in self.entry_ids.difference(&entry_ids) {
            retire(&self.entries, *old);
        }

        for (watch, previous, current) in [
            (&self.links, &self.link_ids, &link_ids),
            (&self.ancestors, &self.ancestor_ids, &ancestor_ids),
        ] {
            for old in previous.keys() {
                if !current.contains_key(old) {
                    retire(watch, *old);
                }
            }
        }

        self.ancestor_ids = ancestor_ids;
        self.entry_ids = entry_ids;
        self.link_ids = link_ids;
    }
}

/// The directory `path` reaches. Records every component on the way, or the first missing name.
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
                links.push(Link::Name(at.clone(), name));
                followed += 1;

                if followed > MAX_LINKS {
                    return None;
                }

                if target.is_absolute() {
                    at = PathBuf::from("/");
                }

                push(&mut rest, &target);
            }
            Ok(_) => {
                // Watch the name even for the final directory. An open
                // handle can delay its self-deletion event past recreation.
                links.push(Link::Component(at, name));
                at = next;
            }
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound {
                    links.push(Link::Name(at, name));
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

fn watch_directory(watch: &DirectoryWatch, path: &Path) -> Option<WatchId> {
    match watch.add(path) {
        Ok(id) => Some(id),
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                crate::log("directory watch", error);
            }
            None
        }
    }
}

fn retire(watch: &DirectoryWatch, id: WatchId) {
    // Deletion also retires the descriptor in the kernel.
    if let Err(error) = watch.remove(id)
        && error.kind() != io::ErrorKind::InvalidInput
    {
        crate::log("directory unwatch", error);
    }
}
