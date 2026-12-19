//! Reusable scratch binary syncobj handle pool per render node.
//!
//! Avoids per-frame `SYNCOBJ_CREATE`/`SYNCOBJ_DESTROY` ioctls in `Timeline::state()`
//! and `Timeline::signal_with()`.
use std::{
    io,
    sync::{Mutex, PoisonError},
};

/// Maximum idle scratch binary syncobj handles kept per render node.
pub(super) const MAX_SCRATCH: usize = 4;

pub(super) fn destroy_handle(card: &super::Card, handle: u32) {
    let _ = card.rw(
        super::DRM_IOCTL_SYNCOBJ_DESTROY_NR,
        &mut super::Create { handle, flags: 0 },
    );
}

#[derive(Default)]
pub(super) struct ScratchPool(Mutex<Vec<u32>>);

impl ScratchPool {
    pub(super) fn pop(&self) -> Option<u32> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).pop()
    }

    /// Returns `Some(handle)` if the pool is already full so the caller destroys it.
    pub(super) fn push(&self, handle: u32) -> Option<u32> {
        let mut pool = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if pool.len() < MAX_SCRATCH {
            pool.push(handle);
            None
        } else {
            Some(handle)
        }
    }

    pub(super) fn drain_all(&mut self) -> Vec<u32> {
        self.0
            .get_mut()
            .map(|pool| std::mem::take(pool))
            .unwrap_or_default()
    }

    pub(super) fn with_handle<T>(
        &self,
        create: impl FnOnce() -> io::Result<u32>,
        destroy: impl FnOnce(u32),
        operation: impl FnOnce(u32) -> io::Result<T>,
    ) -> io::Result<T> {
        let handle = match self.pop() {
            Some(handle) => handle,
            None => create()?,
        };
        let result = operation(handle);
        if let Some(overflow) = self.push(handle) {
            destroy(overflow);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_pool_reuses_handles_and_caps_growth() {
        let pool = ScratchPool::default();
        assert_eq!(pool.pop(), None);
        for handle in 1..=MAX_SCRATCH as u32 {
            assert_eq!(pool.push(handle), None);
        }
        assert_eq!(pool.push(99), Some(99));
        assert_eq!(pool.pop(), Some(MAX_SCRATCH as u32));
        assert_eq!(pool.push(99), None);
    }

    #[test]
    fn with_handle_reuses_after_success_and_error() {
        let pool = ScratchPool::default();
        let mut created = 0u32;
        let mut destroyed = Vec::new();
        let first = pool
            .with_handle(
                || {
                    created += 1;
                    Ok(created)
                },
                |handle| destroyed.push(handle),
                |handle| Err::<(), _>(io::Error::from_raw_os_error(handle as i32)),
            )
            .unwrap_err();
        assert_eq!(first.raw_os_error(), Some(1));
        assert_eq!(created, 1);
        assert!(destroyed.is_empty());

        let reused = pool
            .with_handle(
                || {
                    created += 1;
                    Ok(created)
                },
                |handle| destroyed.push(handle),
                Ok,
            )
            .unwrap();
        assert_eq!(reused, 1);
        assert_eq!(created, 1);
        assert!(destroyed.is_empty());
    }
}
