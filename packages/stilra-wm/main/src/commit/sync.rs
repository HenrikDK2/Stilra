use std::io;
use std::rc::{Rc, Weak};
use stilra_sys::event::{Poll, Timer};

/// When client buffers are ready to be read and when they go back to their client.
pub(crate) struct BufferSync {
    pub(crate) poll: Rc<Poll>,
    pub(crate) release: crate::commit::dmabuf::Release,
    /// The last armed fence timeout, which commits queued shortly after it share (`fence_timeout`).
    pub(crate) fence_timer: Option<(Weak<Timer>, u64)>,
    pub(crate) readback: crate::commit::dmabuf::ReadbackRetry,
    pub(crate) scheduler: crate::commit::timing::Scheduler,
}

impl BufferSync {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            poll: Rc::new(Poll::new()?),
            release: Default::default(),
            fence_timer: None,
            readback: Default::default(),
            scheduler: Default::default(),
        })
    }
}
