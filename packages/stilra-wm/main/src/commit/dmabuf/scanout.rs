//! Per-surface linux-dmabuf feedback: a SCANOUT tranche for surfaces a display plane
//! could show, so clients allocate buffers the plane accepts and the frame skips
//! composition. The tranche appears once a surface's candidacy has been stable for
//! [`DEBOUNCE_FRAMES`] frames, so a window moving between candidacies does not make
//! its client reallocate. Default feedback is untouched.
use crate::render::planes::Planner;
use crate::state::State;
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1 as feedback;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface;
#[cfg(feature = "unit-tests")]
use wm_commit_model::feedback::DEBOUNCE_FRAMES;
#[cfg(feature = "unit-tests")]
use wm_commit_model::feedback::Debounce;
#[cfg(feature = "unit-tests")]
use wm_commit_model::feedback::Feedback;
use wm_commit_model::feedback::{Tranche, Watch};

/// Most linux-dmabuf feedback objects (default + surface) one client may hold at once.
pub(crate) const MAX_FEEDBACK_PER_CLIENT: usize = 64;

/// `State` operations of this module.
pub(crate) trait DmabufScanoutStateOps {
    /// Prunes dead dmabuf feedback objects and checks whether `obj`'s client is under cap.
    fn can_add_dmabuf_feedback(&mut self, obj: &feedback::ZwpLinuxDmabufFeedbackV1) -> bool;

    /// Registers a surface feedback object. Without the switch it follows the default
    /// feedback.
    fn watch_surface_feedback(
        &mut self,
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        surface: wl_surface::WlSurface,
    );

    /// Per planned frame: sends surface feedback whose scanout candidacy settled.
    fn update_surface_feedback(&mut self, planner: &Planner);
}

impl DmabufScanoutStateOps for State {
    fn can_add_dmabuf_feedback(&mut self, obj: &feedback::ZwpLinuxDmabufFeedbackV1) -> bool {
        self.render.copier.listeners.retain(Resource::is_alive);
        self.render
            .copier
            .watches
            .retain(|watch| watch.obj.is_alive() && watch.surface.is_alive());

        let count = self
            .render
            .copier
            .listeners
            .iter()
            .filter(|known| known.id().same_client_as(&obj.id()))
            .count()
            + self
                .render
                .copier
                .watches
                .iter()
                .filter(|watch| watch.obj.id().same_client_as(&obj.id()))
                .count();

        count < MAX_FEEDBACK_PER_CLIENT
    }

    fn watch_surface_feedback(
        &mut self,
        obj: feedback::ZwpLinuxDmabufFeedbackV1,
        surface: wl_surface::WlSurface,
    ) {
        // opt-switch: owner=lead since=2026-12-17 hw-only
        if stilra_sys::opt!("dmabuf-scanout-feedback") {
            stilra_sys::opt_active!("dmabuf-scanout-feedback");
            let surface_id = self
                .surfaces
                .iter()
                .find(|candidate| candidate.obj == surface)
                .map(|candidate| candidate.id);
            self.render
                .copier
                .watches
                .push(Watch::new(obj, surface, surface_id));
        } else {
            self.render.copier.listeners.push(obj);
        }
    }

    fn update_surface_feedback(&mut self, planner: &Planner) {
        if self.render.copier.watches.is_empty() {
            return;
        }

        let Some(linear) = self.render.copier.linear.clone() else {
            return;
        };

        let mut watches = std::mem::take(&mut self.render.copier.watches);
        let table = self.render.copier.table(&linear);
        let accepted = self.render.copier.accepted_formats();
        let target = self.direct.device.map_or_else(
            || table.device.clone(),
            |device| device.to_ne_bytes().to_vec(),
        );

        watches.retain_mut(|watch| {
            if !watch.obj.is_alive() || !watch.surface.is_alive() {
                return false;
            }

            let indices = watch
                .surface_id
                .and_then(|id| planner.candidate(id))
                .map(|candidate| indices(table, &candidate.formats, accepted))
                .unwrap_or_default();

            if let Some(indices) = watch.debounce.observe(indices) {
                let tranche = (!indices.is_empty()).then_some(Tranche {
                    indices,
                    target: &target,
                });
                table.send_with(watch.obj.clone(), tranche);
            }

            true
        });

        self.render.copier.watches = watches;
    }
}

/// Table positions of the plane `formats` that clients may also allocate.
fn indices(
    table: &wm_commit_model::feedback::Feedback,
    formats: &[crate::render::planes::Format],
    accepted: &[([u8; 4], u64, u32)],
) -> Vec<u16> {
    let plane_formats: std::collections::HashSet<([u8; 4], u64)> =
        formats.iter().map(|f| (f.fourcc, f.modifier)).collect();
    table
        .formats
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

#[cfg(feature = "unit-tests")]
mod tests;
