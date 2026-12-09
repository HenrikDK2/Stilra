//! Per-pointer-motion evidence: CPU per event, compose damage, cursor path and refusals.
//! Everything is a trace instant gated on the recorder epoch, so idle costs one load.
use std::cell::Cell;
use stilra_trace::profile;

/// Cursor presentation paths, as the `cursor-path` instant's first argument.
pub(crate) const PATH_PLANE: u64 = 0;
pub(crate) const PATH_GPU_PASS: u64 = 1;
pub(crate) const PATH_CPU: u64 = 2;

/// Why a moved cursor needed a full frame instead of a plane-only commit. The report maps
/// the numbers back with `idle_motion.REFUSALS`; keep both in order.
#[derive(Clone, Copy)]
#[repr(u64)]
pub(crate) enum Refusal {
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
    Banner,
    Presented,
    DmaRelease,
    ImagesDirty,
}

/// Thread CPU consumed by one motion event, recorded when the guard drops.
pub(crate) struct MotionCpu(Option<u64>);

impl MotionCpu {
    pub(crate) fn start() -> Self {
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
pub(crate) fn compose(rects: usize, damaged: u64, output: u64) {
    profile::instant!("compose-damage", [rects as u64, damaged, output, 0]);
}

pub(crate) fn cursor_path(path: u64) {
    profile::instant!("cursor-path", [path, 0, 0, 0]);
}

pub(crate) fn refused(reason: Refusal) {
    profile::instant!("cursor-refused", [reason as u64, 0, 0, 0]);
}

thread_local! {
    static LAST_POSITION: Cell<(i32, i32)> = const { Cell::new((i32::MIN, 0)) };
}

impl crate::State {
    /// A headless output has no cursor plane: each frame after a pointer move presents the
    /// cursor through the GPU pass (Vulkan) or a CPU blend (software), and says why.
    pub(crate) fn note_headless_cursor(&self) {
        if !profile::enabled() {
            return;
        }

        let position = (self.host.position.0 as i32, self.host.position.1 as i32);

        if LAST_POSITION.replace(position) != position {
            cursor_path(if self.gpu.is_some() {
                PATH_GPU_PASS
            } else {
                PATH_CPU
            });
            refused(Refusal::NoPlane);
        }
    }

    /// Record the damage the next compose covers; empty damage is a redraw without damage.
    pub(crate) fn note_compose_damage(&self) {
        if !profile::enabled() {
            return;
        }

        let pixels = |rect: wm_core::layout::Rect| (rect.w.max(0) as u64) * (rect.h.max(0) as u64);
        let (rects, damaged) = self.dirty.iter().fold((0, 0), |(count, area), rect| {
            (count + 1, area + pixels(rect))
        });
        compose(rects, damaged, pixels(self.bounds()));
    }
}
