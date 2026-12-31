//! The renderer-facing adapter over [`Device`].
use super::Device;
use std::cell::RefCell;
use std::io::Result;
use stilra_sys_vulkan_api::vk::*;

thread_local! {
    static EARLY: RefCell<Option<(u64, Device)>> = const { RefCell::new(None) };
}

impl RenderDevice for Device {
    #[inline]
    fn open_with_profile_wait(node: u64, probes: bool) -> Result<Self> {
        Self::open_with_profile_wait(node, probes)
    }

    #[inline]
    fn park(self, node: u64) {
        EARLY.with_borrow_mut(|early| *early = Some((node, self)));
    }

    #[inline]
    fn take(node: u64) -> Option<Self> {
        EARLY.with_borrow_mut(|early| match early.take() {
            Some((parked, device)) if parked == node => Some(device),
            other => {
                *early = other;
                None
            }
        })
    }

    #[inline]
    fn discard() {
        EARLY.with_borrow_mut(|early| *early = None);
    }

    #[inline]
    fn global_priority(&self) -> GlobalPriority {
        self.global_priority()
    }

    #[inline]
    fn name(&self) -> &str {
        self.name()
    }

    #[inline]
    fn driver(&self) -> &str {
        self.driver()
    }

    #[inline]
    fn loader(&self) -> &str {
        self.loader()
    }
}
