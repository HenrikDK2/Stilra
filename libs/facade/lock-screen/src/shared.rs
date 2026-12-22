//! One copy of a backdrop for all the monitors that show the same.

use std::rc::{Rc, Weak};

/// The backdrops in use, held by the screens that show them.
#[derive(Default)]
pub(crate) struct Shared(Vec<Weak<Vec<u32>>>);

impl Shared {
    /// `pixels`, or the copy another monitor has of them already.
    pub(crate) fn keep(&mut self, pixels: Vec<u32>) -> Rc<Vec<u32>> {
        self.0.retain(|kept| kept.strong_count() > 0);

        if let Some(same) = self
            .0
            .iter()
            .filter_map(Weak::upgrade)
            .find(|kept| **kept == pixels)
        {
            return same;
        }

        let kept = Rc::new(pixels);
        self.0.push(Rc::downgrade(&kept));

        kept
    }
}

#[test]
fn equal_backdrops_are_kept_once_and_freed_with_their_last_screen() {
    let mut shared = Shared::default();
    let first = shared.keep(vec![1, 2]);
    let same = shared.keep(vec![1, 2]);
    let other = shared.keep(vec![1, 3]);
    assert!(Rc::ptr_eq(&first, &same));
    assert_eq!((Rc::strong_count(&first), Rc::strong_count(&other)), (2, 1));
    drop((first, same, other));
    shared.keep(Vec::new());
    assert_eq!(shared.0.len(), 1, "the others are forgotten");
}
