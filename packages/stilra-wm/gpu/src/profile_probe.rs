//! One-shot profiler perturbations for private headless journeys.
use std::io::Result;
use std::path::Path;
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan_api::vk::{Area, ProbePaint};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    None,
    Submit,
    Dependency,
    Backdrop,
    Pipeline,
    Allocation,
}

impl Probe {
    pub fn take(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::None;
        };

        let Ok(value) = std::fs::read(path) else {
            return Self::None;
        };

        if std::fs::remove_file(path).is_err() {
            return Self::None;
        }

        match value.as_slice() {
            b"submit" => Self::Submit,
            b"dependency" => Self::Dependency,
            b"backdrop" => Self::Backdrop,
            b"pipeline" => Self::Pipeline,
            b"allocation" => Self::Allocation,
            _ => Self::None,
        }
    }

    pub fn before_submit(self, job: u64) {
        if self == Self::Submit {
            let _delay = stilra_trace::profile::span!("gpu-job-submit-delay", [job, 0, 0, 0]);
            let until = monotonic_ns() + 2_000_000;

            while monotonic_ns() < until {
                std::hint::spin_loop();
            }
        }
    }

    pub fn backdrop(self, paint: &mut impl ProbePaint, area: Area) -> Result<()> {
        if self == Self::Backdrop {
            paint.gpu_boundary("gpu-scene", 0);

            // Transparent draws exercise the real blend path without changing pixels.
            for _ in 0..48 {
                paint.fill(area, [0.0; 4])?;
            }

            paint.gpu_boundary("gpu-test-backdrop", 0);
        }

        Ok(())
    }
}
