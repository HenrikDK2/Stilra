//! Implicit synchronization covers every distinct backing dma-buf.
use super::per_plane::PerPlane;
use super::*;

pub struct Storage(pub(super) PerPlane<OwnedFd>);

impl Storage {
    pub fn waits(&self, implicit: bool) -> impl Iterator<Item = Result<OwnedFd>> + '_ {
        self.waits_with(implicit, |fd| export_sync_file(fd, Access::Read))
    }

    pub(super) fn waits_with<'a>(
        &'a self,
        implicit: bool,
        export: impl Fn(BorrowedFd<'_>) -> Result<OwnedFd> + 'a,
    ) -> impl Iterator<Item = Result<OwnedFd>> + 'a {
        self.0
            .iter()
            .filter(move |_| implicit)
            .map(move |fd| export(fd.as_fd()))
    }

    pub fn publish(&self, completion: BorrowedFd<'_>) -> Result<()> {
        self.publish_each(|fd| import_sync_file(fd, Access::Read, completion))
    }

    fn publish_each(&self, mut publish: impl FnMut(BorrowedFd<'_>) -> Result<()>) -> Result<()> {
        let mut result = Ok(());
        for fd in self.0.iter() {
            // Attempt every backing store even when an earlier import failed.
            result = result.and(publish(fd.as_fd()));
        }
        result
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn secondary_producer_and_publication_are_independent() {
    use stilra_sys::eventfd::EventFd;
    use stilra_sys_dmabuf::dmabuf::sync_file_ready;
    let first = EventFd::new(1, false).unwrap();
    let second = EventFd::new(0, false).unwrap();
    let mut fds = PerPlane::default();
    fds.push(first.into_fd()).unwrap();
    fds.push(second.as_fd().try_clone_to_owned().unwrap())
        .unwrap();
    let storage = Storage(fds);
    let waits = |implicit| {
        storage
            .waits_with(implicit, |fd| fd.try_clone_to_owned())
            .collect::<Result<Vec<_>>>()
            .unwrap()
    };
    assert!(waits(false).is_empty());
    let fences = waits(true);
    assert_eq!(fences.len(), 2);
    assert!(sync_file_ready(fences[0].as_fd()).unwrap());
    assert!(!sync_file_ready(fences[1].as_fd()).unwrap());

    second.signal(1).unwrap();
    assert!(sync_file_ready(fences[1].as_fd()).unwrap());
    let mut seen = Vec::new();
    let result = storage.publish_each(|fd| {
        seen.push(fd.as_raw_fd());
        if seen.len() == 1 {
            Err(Error::other("first import failed"))
        } else {
            Ok(())
        }
    });
    assert!(result.is_err());
    assert_eq!(
        seen,
        storage.0.iter().map(AsRawFd::as_raw_fd).collect::<Vec<_>>()
    );
}
