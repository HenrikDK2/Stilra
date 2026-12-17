//! Per-surface linux-dmabuf feedback: a SCANOUT tranche for surfaces a display plane
//! could show, so clients allocate buffers the plane accepts and the frame skips
//! composition. The tranche appears once a surface's candidacy has been stable for
//! [`DEBOUNCE_FRAMES`] frames, so a window moving between candidacies does not make
//! its client reallocate. Default feedback is untouched.
use super::{Feedback, feedback};
use crate::{handlers::*, render::planes::Planner, state::State};
use wayland_server::Resource;

/// Planned frames a candidacy must hold before the tranche is sent or withdrawn
/// (the debounce of wlroots' scene, `DMABUF_FEEDBACK_DEBOUNCE_FRAMES`).
pub(crate) const DEBOUNCE_FRAMES: u32 = 30;

/// A SCANOUT tranche: table `indices` for the display's device `target`.
pub(crate) struct Tranche<'a> {
    pub(crate) indices: &'a [u16],
    pub(crate) target: &'a [u8],
}

impl Tranche<'_> {
    pub(super) fn send(&self, obj: &feedback::ZwpLinuxDmabufFeedbackV1) {
        obj.tranche_target_device(self.target.to_vec());
        obj.tranche_flags(feedback::TrancheFlags::Scanout);
        obj.tranche_formats(
            self.indices
                .iter()
                .copied()
                .flat_map(u16::to_ne_bytes)
                .collect(),
        );
        obj.tranche_done();
    }
}

/// One surface feedback object and what it was last told.
pub(crate) struct Watch {
    pub(super) obj: feedback::ZwpLinuxDmabufFeedbackV1,
    surface: wl_surface::WlSurface,
    debounce: Debounce,
}

/// Candidate table indices of the latest frame, how many frames in a row they held, and
/// what the client holds (empty: the general tranche alone).
#[derive(Default)]
struct Debounce {
    seen: Vec<u16>,
    stable: u32,
    sent: Vec<u16>,
}

impl Watch {
    fn new(obj: feedback::ZwpLinuxDmabufFeedbackV1, surface: wl_surface::WlSurface) -> Self {
        Self {
            obj,
            surface,
            debounce: Debounce::default(),
        }
    }

    /// The client got the plain table again.
    pub(super) fn reset(&mut self) {
        self.debounce = Debounce::default();
    }
}

impl Debounce {
    /// Notes one frame's candidate `indices`; returns them once they differ from what
    /// the client holds and have held for [`DEBOUNCE_FRAMES`] frames.
    fn observe(&mut self, indices: Vec<u16>) -> Option<&[u16]> {
        if indices == self.seen {
            self.stable = self.stable.saturating_add(1);
        } else {
            self.seen = indices;
            self.stable = 0;
        }

        (self.stable >= DEBOUNCE_FRAMES && self.seen != self.sent).then(|| {
            self.sent.clone_from(&self.seen);
            self.sent.as_slice()
        })
    }
}

impl State {
    /// Registers a surface feedback object. Without the switch it follows the default
    /// feedback.
    pub(super) fn watch_surface_feedback(
        &mut self,
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        surface: wl_surface::WlSurface,
    ) {
        // opt-switch: owner=lead since=2026-12-17
        if stilra_sys::opt!("dmabuf-scanout-feedback") {
            stilra_sys::opt_active!("dmabuf-scanout-feedback");
            self.render.copier.watches.push(Watch::new(obj, surface));
        } else {
            self.render.copier.listeners.push(obj);
        }
    }

    /// Per planned frame: sends surface feedback whose scanout candidacy settled.
    pub(crate) fn update_surface_feedback(&mut self, planner: &Planner) {
        if self.render.copier.watches.is_empty() {
            return;
        }

        let Some(linear) = self.render.copier.linear.clone() else {
            return;
        };

        let mut watches = std::mem::take(&mut self.render.copier.watches);
        let table = self.render.copier.table(&linear);
        let accepted = self.render.copier.accepted_formats();
        let target = self.scanout_device.map_or_else(
            || table.device.clone(),
            |device| device.to_ne_bytes().to_vec(),
        );

        for watch in &mut watches {
            let id = self
                .surfaces
                .iter()
                .find(|surface| surface.obj == watch.surface)
                .map(|surface| surface.id);
            let indices = id
                .and_then(|id| planner.candidate(id))
                .map(|candidate| table.indices(&candidate.formats, accepted))
                .unwrap_or_default();

            if watch.obj.is_alive()
                && let Some(indices) = watch.debounce.observe(indices)
            {
                let tranche = (!indices.is_empty()).then_some(Tranche {
                    indices,
                    target: &target,
                });
                table.send_with(watch.obj.clone(), tranche);
            }
        }

        self.render.copier.watches = watches;
    }
}

impl Feedback {
    /// Table positions of the plane `formats` that clients may also allocate.
    fn indices(
        &self,
        formats: &[crate::render::planes::Format],
        accepted: &[([u8; 4], u64, u32)],
    ) -> Vec<u16> {
        let plane_formats: std::collections::HashSet<([u8; 4], u64)> =
            formats.iter().map(|f| (f.fourcc, f.modifier)).collect();
        self.formats
            .iter()
            .enumerate()
            .filter(|&(_, &(fourcc, modifier, _))| {
                accepted
                    .iter()
                    .any(|&(f, m, _)| (f, m) == (fourcc, modifier))
                    && plane_formats.contains(&(fourcc, modifier))
            })
            .map(|(index, _)| index as u16)
            .collect()
    }
}

#[cfg(feature = "unit-tests")]
#[path = "linux_dmabuf_scanout_tests.rs"]
mod tests;
