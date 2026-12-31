//! Per-pointer-motion evidence: CPU per event, compose damage, cursor path and refusals.
//! Everything is a trace instant gated on the recorder epoch, so idle costs one load.
use stilra_trace::profile;

/// Cursor presentation paths, as the `cursor-path` instant's first argument.
pub const PATH_PLANE: u64 = 0;
pub const PATH_GPU_PASS: u64 = 1;
pub const PATH_CPU: u64 = 2;

/// Why a moved cursor needed a full frame instead of a plane-only commit. The report maps
/// the numbers back with `idle_motion.REFUSALS`; keep both in order.
#[derive(Clone, Copy)]
#[repr(u64)]
pub enum Refusal {
    NoPlane = 1,
    NotMoved,
    Dirty,
    NotGpuFrame,
    ScannedOut,
    Modeset,
    Variable,
    NotVsync,
    MayTear,
    Hidden,
    DoesNotFit,
    SoftwareCursor,
    Capture,
    OutputColor,
    SdrOutput,
    Presented,
    DmaRelease,
    ImagesDirty,
}

/// Thread CPU consumed by one motion event, recorded when the guard drops.
pub struct MotionCpu(Option<u64>);

impl MotionCpu {
    pub fn start() -> Self {
        Self(profile::enabled().then(stilra_sys::scheduling::thread_cpu_ns))
    }
}

impl Drop for MotionCpu {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            let used = stilra_sys::scheduling::thread_cpu_ns().saturating_sub(start);
            profile::instant!("motion-cpu", [used, 0, 0, 0]);
        }
    }
}

/// One composed frame's damage: rectangle count, damaged pixels and output pixels.
pub fn compose(rects: usize, damaged: u64, output: u64) {
    profile::instant!("compose-damage", [rects as u64, damaged, output, 0]);
}

pub fn cursor_path(path: u64) {
    profile::instant!("cursor-path", [path, 0, 0, 0]);
}

pub fn refused(reason: Refusal) {
    profile::instant!("cursor-refused", [reason as u64, 0, 0, 0]);
}

#[cfg(test)]
#[path = "../../profile-stacks/src/idle_motion/labels.rs"]
mod labels;

#[test]
fn every_wire_id_decodes_to_its_motion_reason() {
    assert_eq!(
        [PATH_PLANE, PATH_GPU_PASS, PATH_CPU].map(|id| labels::PATHS[id as usize]),
        ["plane", "gpu-pass", "cpu-blend"]
    );
    let reasons = [
        (Refusal::NoPlane, "no-plane"),
        (Refusal::NotMoved, "not-moved"),
        (Refusal::Dirty, "scene-dirty"),
        (Refusal::NotGpuFrame, "not-gpu-frame"),
        (Refusal::ScannedOut, "scanned-out"),
        (Refusal::Modeset, "modeset"),
        (Refusal::Variable, "variable-refresh"),
        (Refusal::NotVsync, "not-vsync"),
        (Refusal::MayTear, "may-tear"),
        (Refusal::Hidden, "plane-hidden"),
        (Refusal::DoesNotFit, "sprite-too-big"),
        (Refusal::SoftwareCursor, "software-cursor-forced"),
        (Refusal::Capture, "capture-blocks"),
        (Refusal::OutputColor, "output-color"),
        (Refusal::SdrOutput, "sdr-output"),
        (Refusal::Presented, "presented-direct"),
        (Refusal::DmaRelease, "dma-release-pending"),
        (Refusal::ImagesDirty, "gpu-images-dirty"),
    ];
    assert_eq!(reasons.len(), labels::REFUSALS.len());
    for (reason, label) in reasons {
        assert_eq!(labels::REFUSALS[reason as usize - 1], label);
    }
}
