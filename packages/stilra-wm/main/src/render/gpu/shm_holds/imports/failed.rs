//! The slot and the device latch a failed import leaves behind.
use super::{Imports, Slot};
use crate::handlers::Buffer;
use crate::render::gpu::shm_holds::failure::{Verdict, judge};
use crate::render::gpu::shm_holds::miss::Miss;
use std::cell::RefCell;
use stilra_sys_dmabuf::shm_route::Cause;
use stilra_sys_vulkan::vk::Canvas;
use wayland_server::backend::ObjectId;
use wm_profile_report::gauges::shm_routes;

thread_local! {
    /// The wl_shm format and Vulkan driver of the buffer being imported, for the failure counts.
    static LABELS: RefCell<(&'static str, String)> = const { RefCell::new(("unknown", String::new())) };
}

/// Names the buffer's format; the driver is read once. Counting only.
pub(super) fn name(buffer: Option<&Buffer>, canvas: &Canvas) {
    LABELS.with_borrow_mut(|(format, driver)| {
        *format = match buffer {
            Some(buffer) => match (buffer.ten_bit, buffer.alpha) {
                (true, true) => "argb2101010",
                (true, false) => "xrgb2101010",
                (false, true) => "argb8888",
                (false, false) => "xrgb8888",
            },
            None => "unknown",
        };

        if driver.is_empty() {
            *driver = canvas.device().driver().to_owned();
        }
    });
}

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
        LABELS.with_borrow(|(format, driver)| {
            shm_routes::record(shm_routes::Key {
                step: cause.step.name(),
                errno: cause.errno,
                width: size.0,
                height: size.1,
                bytes: size.2,
                format,
                driver: driver.clone(),
            });
        });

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
