//! Simulated Vulkan device loss: the product's own `gpu::lost` check points, armed
//! from the case instead of `WM_TEST_DEVICE_LOST` (which needs a fixture host).

use super::Fixture;
use crate::gpu::lost::{self, Point};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

impl Fixture {
    /// The next frame submission fails like `VK_ERROR_DEVICE_LOST`: the compositor
    /// reopens on lavapipe until its retry (5 s of virtual time).
    pub fn lose_device_on_next_submit(&mut self) {
        let trigger = trigger();
        std::fs::write(&trigger, b"").expect("write the device-loss trigger");
        lost::simulate(Point::Submit, trigger);
    }

    /// The renderer is the lavapipe fallback a device loss put in place; the retry
    /// returns to the GPU.
    pub fn gpu_fallback(&self) -> bool {
        crate::gpu::lost::fallback(&self.state.render.gpu_recovery)
    }

    /// The armed loss has not struck yet.
    pub fn device_loss_pending(&self) -> bool {
        trigger().exists()
    }

    /// A renderer is attached (always, outside a device-loss handover).
    pub fn vulkan(&self) -> bool {
        self.state.render.gpu.is_some()
    }

    /// The latest frame was composed by Vulkan, not by the CPU path beside it.
    pub fn composed_on_gpu(&self) -> bool {
        self.state.gpu_composed()
    }

    /// Boots as on a machine without a usable GPU: opening the GPU fails (at boot and
    /// on every recovery attempt), so the renderer falls back to lavapipe.
    pub fn without_gpu(options: super::Options) -> Self {
        GPU_ABSENT.store(true, Ordering::Relaxed);

        Self::with_options(options)
    }

    /// The renderer composes on lavapipe (Vulkan on the CPU), not a GPU.
    pub fn lavapipe(&self) -> bool {
        self.state
            .render
            .gpu
            .as_ref()
            .is_some_and(crate::gpu::Renderer::lavapipe)
    }

    /// The renderer notice this session showed (composing on lavapipe), if any.
    pub fn renderer_notice(&self) -> Option<&'static str> {
        crate::gpu::lavapipe_noticed().then_some(crate::gpu::LAVAPIPE_NOTICE)
    }

    /// A notice or error banner is on screen.
    pub fn banner_shown(&self) -> bool {
        self.state.banner.is_some()
    }
}

/// While set, opening a GPU fails (`Fixture::without_gpu`).
static GPU_ABSENT: AtomicBool = AtomicBool::new(false);

pub(crate) fn gpu_absent() -> bool {
    GPU_ABSENT.load(Ordering::Relaxed)
}

/// The trigger file the hook consumes when it strikes; one per test process.
fn trigger() -> PathBuf {
    std::env::temp_dir().join(format!("wm-fixture-device-lost-{}", std::process::id()))
}
