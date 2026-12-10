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

    /// Composes every frame on the CPU path (`true`), the oracle Vulkan frames are
    /// compared against, or lets the renderer choose; draws the whole output once on the
    /// chosen path.
    pub fn compose_on_cpu(&mut self, on: bool) {
        CPU_COMPOSE.store(on, Ordering::Relaxed);
        self.state.dirty = crate::render::Damage::full(self.state.w, self.state.h);
        self.after_wakeup().expect("draw on the chosen path");
    }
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
