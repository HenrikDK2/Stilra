use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
struct Fake {
    destroyed: Rc<RefCell<Vec<u32>>>,
    refuse_metadata: bool,
}

impl Device for Fake {
    fn mode(&self, _: &drm::Mode) -> io::Result<u32> {
        Ok(11)
    }

    fn metadata(&self, _: &[u8]) -> io::Result<u32> {
        if self.refuse_metadata {
            Err(io::Error::other("HDR blob allocation rejected"))
        } else {
            Ok(12)
        }
    }

    fn destroy(&self, id: u32) -> io::Result<()> {
        self.destroyed.borrow_mut().push(id);
        Ok(())
    }
}

#[test]
fn failed_hdr_allocation_releases_the_already_created_mode_blob() {
    let device = Fake {
        refuse_metadata: true,
        ..Fake::default()
    };
    let result = Blobs::new(device.clone(), &drm::Mode::default(), Some(&[1]));
    assert!(matches!(result, Err(error) if error.to_string() == "HDR blob allocation rejected"));
    assert_eq!(*device.destroyed.borrow(), [11]);
}

#[test]
fn late_preparation_failure_and_hdr_replacement_release_each_owned_blob_once() {
    let device = Fake::default();
    let fail = || -> io::Result<()> {
        let _owned = Blobs::new(device.clone(), &drm::Mode::default(), Some(&[1]))?;
        Err(io::Error::other("property setup rejected"))
    };
    assert!(fail().is_err());
    assert_eq!(*device.destroyed.borrow(), [11, 12]);
    device.destroyed.borrow_mut().clear();

    let mut owned = Blobs::new(device.clone(), &drm::Mode::default(), Some(&[1]))
        .expect("the fake device succeeds");
    assert_eq!((owned.mode(), owned.hdr()), (11, 12));
    owned.replace_hdr(13);
    assert_eq!(*device.destroyed.borrow(), [12]);
    drop(owned);
    assert_eq!(*device.destroyed.borrow(), [12, 11, 13]);
}
