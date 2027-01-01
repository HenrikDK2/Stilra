//! When client buffers are ready to be read and when they go back to their client.

use crate::release::{OrphanCopy, Release};
use crate::{readback, timing};
use std::io;
use std::rc::{Rc, Weak};
use stilra_sys::event::{Poll, Timer};

pub struct BufferSync<C> {
    pub poll: Rc<Poll>,
    pub release: Release<C>,
    /// The last armed fence timeout, which commits queued shortly after it share (`fence_timeout`).
    pub fence_timer: Option<(Weak<Timer>, u64)>,
    pub readback: readback::Retry,
    pub scheduler: timing::Scheduler,
}

impl<C: OrphanCopy> BufferSync<C> {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            poll: Rc::new(Poll::new()?),
            release: Default::default(),
            fence_timer: None,
            readback: Default::default(),
            scheduler: Default::default(),
        })
    }
}
