use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    sync::Arc,
};

use files_ops::properties::PropertyWatch;
use stilra_app::{EventService, Interest};

/// Keep recursive watches separate from navigation, but only allocate an
/// inotify instance while a Properties dialog needs one.
#[derive(Default)]
pub struct Watch {
    key: u32,
    source: Option<Arc<PropertyWatch>>,
}

impl Watch {
    pub fn open(&mut self) -> io::Result<Arc<PropertyWatch>> {
        if let Some(source) = &self.source {
            return Ok(source.clone());
        }
        let source = PropertyWatch::new()?;
        self.key = self.key.wrapping_add(1);
        self.source = Some(source.clone());
        Ok(source)
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.source = None;
        Ok(())
    }
}

impl EventService for Watch {
    type Event = ();

    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        if let Some(source) = &self.source {
            visit(self.key, source.as_fd(), Interest::READ);
        }
    }

    fn ready(&mut self, key: u32) -> io::Result<Option<()>> {
        if let Some(source) = &self.source
            && key == self.key
            && source.changed()?
        {
            return Ok(Some(()));
        }
        Ok(None)
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn recursive_watch_lives_only_for_open_dialogs_and_outstanding_scans() {
    use files_ops::properties::Properties;
    use std::{env, fs, sync::atomic::AtomicBool};
    use stilra_os_files::file_tree::Stage;

    let dir = Stage::with_prefix(&env::temp_dir(), ".files-properties-").unwrap();
    let nested = dir.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let scan = |watch: &mut Watch| {
        Properties::scan(
            &[dir.path().to_owned()],
            &AtomicBool::new(false),
            Some(watch.open().unwrap()),
            |_| {},
        )
        .1
        .unwrap()
    };

    let mut watch = Watch::default();
    watch.interests(&mut |_, _, _| panic!("watch before scan"));
    let first = scan(&mut watch);
    let key = watch.key;
    let second = scan(&mut watch);
    assert_eq!(key, watch.key);
    drop(first);
    fs::write(nested.join("one"), b"a").unwrap();
    assert!(watch.ready(key).unwrap().is_some());

    let source = Arc::downgrade(watch.source.as_ref().unwrap());
    watch.close().unwrap();
    watch.interests(&mut |_, _, _| panic!("watch after close"));
    let _next = scan(&mut watch);
    drop(second);
    assert!(source.upgrade().is_none());
    fs::write(nested.join("two"), b"b").unwrap();
    assert!(watch.ready(key).unwrap().is_none());
    assert!(watch.ready(watch.key).unwrap().is_some());
}
