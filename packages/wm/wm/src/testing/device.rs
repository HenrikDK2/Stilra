//! Simulated Vulkan device loss: the product's own `gpu::lost` check points, armed
//! from the case instead of `WM_TEST_DEVICE_LOST` (which needs a fixture host).

use super::Fixture;
use crate::gpu::lost::{self, Point};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

impl Fixture {
    /// The next frame submission fails like `VK_ERROR_DEVICE_LOST`: the compositor
    /// drops Vulkan and composes in software until its retry (5 s of virtual time).
    pub fn lose_device_on_next_submit(&mut self) {
        let trigger = trigger();
        std::fs::write(&trigger, b"").expect("write the device-loss trigger");
        lost::simulate(Point::Submit, trigger);
    }

    /// The renderer is the lavapipe fallback a device loss put in place; the retry
    /// returns to the GPU.
    pub fn gpu_fallback(&self) -> bool {
        crate::gpu::lost::fallback(&self.state.gpu_recovery)
    }

    /// The armed loss has not struck yet.
    pub fn device_loss_pending(&self) -> bool {
        trigger().exists()
    }

    /// Composition runs on Vulkan (false: software).
    pub fn vulkan(&self) -> bool {
        self.state.gpu.is_some()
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

    /// Composes every frame on the CPU path (`true`), the oracle Vulkan frames are
    /// compared against, or lets the renderer choose; draws the whole output once on the
    /// chosen path.
    pub fn compose_on_cpu(&mut self, on: bool) {
        CPU_COMPOSE.store(on, Ordering::Relaxed);
        self.state.dirty = crate::render::Damage::full(self.state.w, self.state.h);
        self.after_wakeup().expect("draw on the chosen path");
    }
}

/// Every case proves Vulkan composed all its frames: a frame the CPU path composed
/// without `compose_on_cpu` pinning it fails the case when the fixture drops.
impl Drop for Fixture {
    fn drop(&mut self) {
        let frames = crate::render::cpu_frames::total();

        if frames != 0 && !std::thread::panicking() {
            panic!("{frames} frames were composed on the CPU path, not Vulkan");
        }
    }
}

/// While set, opening a GPU fails (`Fixture::without_gpu`).
static GPU_ABSENT: AtomicBool = AtomicBool::new(false);

pub(crate) fn gpu_absent() -> bool {
    GPU_ABSENT.load(Ordering::Relaxed)
}

/// While set, every frame composes on the CPU path (`Fixture::compose_on_cpu`).
static CPU_COMPOSE: AtomicBool = AtomicBool::new(false);

pub(crate) fn cpu_compose() -> bool {
    CPU_COMPOSE.load(Ordering::Relaxed)
}

/// The trigger file the hook consumes when it strikes; one per test process.
fn trigger() -> PathBuf {
    std::env::temp_dir().join(format!("wm-fixture-device-lost-{}", std::process::id()))
}
