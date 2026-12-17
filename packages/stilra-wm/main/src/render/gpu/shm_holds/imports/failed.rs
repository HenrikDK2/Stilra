//! The slot and the device latch a failed import leaves behind.
use super::{Imports, Slot};
use crate::render::gpu::shm_holds::failure::{Verdict, judge};
use crate::render::gpu::shm_holds::miss::Miss;
use stilra_sys::shm_route::Cause;
use wayland_server::backend::ObjectId;

impl<S: Clone> Imports<S> {
    /// Records a failed import of the buffer `key`: its slot takes the verdict, and the
    /// device latch the failures that are the device's.
    pub(super) fn import_failed(
        &mut self,
        key: ObjectId,
        cause: Cause,
        (retry, backoff): (bool, Option<u64>),
        size: (u32, u32, u64),
        now: u64,
    ) -> Miss {
        self.failures.failed(retry, cause, size, now);

        match judge(retry, cause, backoff, now) {
            Verdict::Refused => {
                self.slots.insert(key, Slot::Refused(cause));
            }
            Verdict::Retry { retry_at, backoff } => {
                self.slots.insert(
                    key,
                    Slot::Backoff {
                        retry_at,
                        backoff,
                        cause,
                    },
                );
            }
            Verdict::Device => {}
        }

        self.refused(cause)
    }
}
