//! The Vulkan device opened while the compositor still holds `CAP_SYS_NICE`.
//!
//! The capability only lets `vkCreateDevice` request a HIGH global queue priority; it is
//! dropped on every thread before any client or D-Bus peer exists. So the device is opened
//! first and parked here until [`Selection::open`](crate::Selection::open) builds the
//! renderer on it. Later devices (GPU reset, hotplug, VT switch) open without it.
use crate::options::Selection;
use std::cell::RefCell;
use std::io::Result;
use stilra_sys_vulkan::vk::{Device, GlobalPriority as Outcome};

thread_local! {
    static EARLY: RefCell<Option<(u64, Device)>> = const { RefCell::new(None) };
}

impl Selection {
    /// Opens the device [`Selection::open`] would choose first: the GPU when wanted,
    /// else lavapipe. `None` when none opened; the renderer then opens it later itself.
    pub fn open_early(self, backend: &str) -> Option<Outcome> {
        let gpu = self.wants_gpu(backend).then(|| Self::gpu_node(backend));
        let mut nodes = gpu.into_iter().flat_map(Result::ok).chain([0]);

        let probes = Self::probes(backend);

        nodes.find_map(|node| match Device::open_with_profile_wait(node, probes) {
            Ok(device) => {
                stilra_log::info!(
                    "renderer",
                    node = node,
                    loader = device.loader(),
                    "early Vulkan open"
                );
                let outcome = device.global_priority();
                EARLY.with_borrow_mut(|early| *early = Some((node, device)));
                Some(outcome)
            }
            Err(error) if node != 0 => {
                // `Selection::open` retries the GPU and reports its failure as the warning
                // that it composes on lavapipe.
                stilra_log::info!("renderer", node = node, "early Vulkan open failed: {error}");
                None
            }
            Err(error) => {
                stilra_log::warn!("renderer", node = node, "early Vulkan open failed: {error}");
                None
            }
        })
    }
}

/// The parked device for `node`, once.
pub(crate) fn take(node: u64) -> Option<Device> {
    EARLY.with_borrow_mut(|early| match early.take() {
        Some((parked, device)) if parked == node => Some(device),
        other => {
            *early = other;
            None
        }
    })
}

/// Closes a parked device the renderer did not use.
pub(crate) fn discard() {
    EARLY.with_borrow_mut(|early| *early = None);
}
