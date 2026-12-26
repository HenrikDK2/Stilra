//! The Vulkan device opened while the compositor still holds `CAP_SYS_NICE`.
//!
//! The capability only lets `vkCreateDevice` request a HIGH global queue priority; it is
//! dropped on every thread before any client or D-Bus peer exists. So the device is opened
//! first and parked here until [`Selection::open`](crate::Selection::open) builds the
//! renderer on it. Later devices (GPU reset, hotplug, VT switch) open without it.
use crate::options::Selection;
use std::io::Result;
use stilra_sys_vulkan_api::vk::{GlobalPriority as Outcome, RenderCanvas, RenderDevice};

impl Selection {
    /// Opens the device [`Selection::open`] would choose first: the GPU when wanted,
    /// else lavapipe. `None` when none opened; the renderer then opens it later itself.
    pub fn open_early<C: RenderCanvas>(self, backend: &str) -> Option<Outcome> {
        let gpu = self.wants_gpu(backend).then(|| Self::gpu_node(backend));
        let mut nodes = gpu.into_iter().flat_map(Result::ok).chain([0]);

        let probes = Self::probes(backend);

        nodes.find_map(
            |node| match C::Device::open_with_profile_wait(node, probes) {
                Ok(device) => {
                    stilra_log::info!(
                        "renderer",
                        node = node,
                        loader = device.loader(),
                        "early Vulkan open"
                    );
                    let outcome = device.global_priority();
                    device.park(node);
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
            },
        )
    }
}
