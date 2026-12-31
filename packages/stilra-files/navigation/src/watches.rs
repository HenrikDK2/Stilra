use super::Navigation;
use stilra_sys::inotify::{DirectoryWatch, WatchId};

impl Navigation {
    /// Adding the same inode twice shares a kernel descriptor. Wait until both
    /// consumers have installed their new watches before releasing old ones.
    pub fn release_unused(
        &mut self,
        watch: &DirectoryWatch,
        places_pending: bool,
        sidebar_uses: impl Fn(WatchId) -> bool,
    ) {
        if self.pending.is_some() || places_pending {
            return;
        }

        for id in self.retired.drain() {
            if Some(id) != self.watch
                && !sidebar_uses(id)
                && let Err(error) = watch.remove(id)
            {
                stilra_log::warn!("app", "files: could not retire directory watch: {error}");
            }
        }
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn shared_watch_survives_either_reader_finishing_first() {
    use stilra_os_files::file_tree::Stage;
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".files-watch-").unwrap();
    let mut nav = Navigation::new(stage.path().to_owned());
    let watch = DirectoryWatch::new(&[]).unwrap();
    let id = watch.add(stage.path()).unwrap();
    assert_eq!(watch.add(stage.path()).unwrap(), id);
    nav.retired.insert(id);
    nav.release_unused(&watch, true, |_| false);
    assert!(nav.retired.contains(&id));
    nav.release_unused(&watch, false, |sidebar| sidebar == id);
    assert!(nav.retired.is_empty());
    for name in ["places", "listing"] {
        if name == "listing" {
            nav.watch = Some(id);
            nav.retired.insert(id);
            nav.release_unused(&watch, false, |_| false);
        }

        std::fs::write(stage.path().join(name), b"entry").unwrap();
        let mut received = false;
        watch
            .drain(|event| {
                received |= event.watch == Some(id) && event.name == Some(name.as_ref());
            })
            .unwrap();
        assert!(received);
    }

    nav.watch = None;
    nav.retired.insert(id);
    nav.release_unused(&watch, false, |_| false);
    assert!(watch.remove(id).is_err());
}
